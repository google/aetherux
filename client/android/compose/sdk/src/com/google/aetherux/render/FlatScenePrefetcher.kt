// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.content.Context
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.Trace
import com.google.aetherux.adapter.PlatformAdapterRegistry
import java.nio.charset.StandardCharsets
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Builds the flat scenes of the items just beyond a flat canvas list's visible range on one
 * dedicated thread (flat canvas plan section 3.6), so binding them is a cache hit.
 *
 * The scenes are built by [FlatSceneBridge.nativePrefetchFlatScenes] into the viewport's native
 * scene cache, keyed like [FlatSceneParams] plus the tree revision. Nothing is copied to Kotlin:
 * the bind path's [FlatSceneParams.build] finds the cached scene and only copies it out.
 *
 * Contract with the native side (flat_scene.rs):
 * - One prefetch thread per list. FastText's shaping caches and the solve context are thread-local,
 *   so a single long-lived thread keeps one warm cache where a pool would keep several cold ones.
 * - Prefetch never hands out scene pointers, so there is nothing to release here.
 * - `nativeFlatSceneLastFallback` is per thread and is not set by prefetch; the UI thread's
 *   fallback reasons are unaffected.
 * - A data update bumps the tree revision, so a scene prefetched before it is never served.
 * - Viewport handles are generation-checked slots (`HandleTable`, `jni_bridge.rs`): a prefetch
 *   against a closed viewport resolves nothing, and a close during a running prefetch frees the
 *   viewport once the prefetch call returns (`prefetch_survives_edits_and_a_concurrent_close` in
 *   `jni_node_tree.rs`, run by `aether_client_core_jni_test`).
 */
internal class FlatScenePrefetcher {
  private val thread =
    HandlerThread("AetherFlatPrefetch", Process.THREAD_PRIORITY_DEFAULT).also { it.start() }
  private val handler = Handler(thread.looper)

  /** Bumped per [request]; a running batch stops between chunks when a newer one is queued. */
  @Volatile private var generation = 0L
  @Volatile private var released = false
  @Volatile private var layoutCacheRef: LayoutCache? = null
  private var imagePrefetcher: FlatImagePrefetcher? = null

  /** Scenes the native side reported built. Read for tests and diagnostics. */
  @Volatile
  var builds = 0
    private set

  /** Native prefetch calls made. Read for tests and diagnostics. */
  @Volatile
  var calls = 0
    private set

  /**
   * Configures lazy low-priority image prefetching for upcoming scenes. Safe to call repeatedly on
   * the UI thread; retains only [Context.getApplicationContext].
   */
  fun configureImagePrefetch(context: Context, layoutCache: LayoutCache?) {
    layoutCacheRef = layoutCache
    if (released || imagePrefetcher != null) return
    val appContext = context.applicationContext ?: context
    imagePrefetcher =
      FlatImagePrefetcher(
        isCached = { bitmapCache.containsKey(ImageCache.cacheKey(it)) },
        loader = { url ->
          val result =
            loadImageSource(
              url = url,
              nodeId = "",
              androidCtx = appContext,
              layoutCache = layoutCacheRef,
              fetchOptions = ImageFetchOptions(fetchPriority = FETCH_PRIORITY_LOW),
            )
          !result.failed
        },
      )
  }

  /**
   * Drops queued (unstarted) image prefetch URLs without cancelling in-flight downloads. Call on
   * the UI thread when a fast fling pauses image prefetching and no scene builds are needed.
   */
  fun clearPendingImages() {
    if (released) return
    val gen = ++generation
    handler.removeCallbacksAndMessages(null)
    imagePrefetcher?.clearPending(gen)
  }

  /**
   * Advances to an empty image-prefetch window (dropping stale pending URLs and incrementing
   * hysteresis miss counts for active downloads). Call on the UI thread when the lookahead window
   * needs no scene builds and contains no memoized images.
   */
  fun advanceEmptyImageWindow() {
    if (released) return
    val gen = ++generation
    handler.removeCallbacksAndMessages(null)
    val imgPf = imagePrefetcher ?: return
    imgPf.beginWindow(gen)
    imgPf.finishWindow(gen)
  }

  /**
   * Replaces any pending work with building [items] (in order). All items must share the viewport
   * and environment of the first one, as the adapter's do. When [prefetchImages] and
   * [imagePrefetchEnabled] are both true, also queues `OP_DRAW_IMAGE_SLOT` URLs from
   * [seedImageUrls] and each prefetched scene chunk via [FlatImagePrefetcher]. Call on the UI
   * thread.
   */
  fun request(
    items: List<FlatSceneParams>,
    prefetchImages: Boolean = false,
    seedImageUrls: List<String> = emptyList(),
  ) {
    val shouldPrefetchImages = prefetchImages && imagePrefetchEnabled
    if (released || (items.isEmpty() && (!shouldPrefetchImages || seedImageUrls.isEmpty()))) return
    val env = items.firstOrNull()
    val handles = if (items.isEmpty()) LongArray(0) else LongArray(items.size) { items[it].item }
    val gen = ++generation
    val imgPf = imagePrefetcher
    val allowRemote = PlatformAdapterRegistry.imageLoader == null
    if (imgPf != null) {
      if (shouldPrefetchImages) {
        imgPf.beginWindow(gen)
        if (seedImageUrls.isNotEmpty()) {
          imgPf.enqueue(gen, seedImageUrls, allowRemote = allowRemote)
        }
      } else {
        imgPf.clearPending(gen)
      }
    }
    handler.removeCallbacksAndMessages(null)
    if (env == null || handles.isEmpty()) {
      if (shouldPrefetchImages) imgPf?.finishWindow(gen)
      return
    }
    handler.post {
      FastTextFontRegistry.ensureInitialized()
      var from = 0
      val outBuilt = if (shouldPrefetchImages && imgPf != null) IntArray(1) else null
      while (from < handles.size) {
        if (released || gen != generation) return@post
        val to = minOf(from + CHUNK, handles.size)
        var urlBytes: ByteArray? = null
        val built =
          try {
            // A root slice on this thread lets trace tools (e.g. a benchmark aggregator)
            // attribute prefetch CPU to the scroll turn that requested it.
            Trace.beginSection(TRACE_SECTION)
            if (outBuilt != null) {
              outBuilt[0] = 0
              urlBytes =
                FlatSceneBridge.nativePrefetchFlatScenesWithUrls(
                  env.vp,
                  handles,
                  from,
                  to,
                  env.widthPx,
                  env.density,
                  env.fontScale,
                  env.isRtl,
                  env.dark,
                  PerfFlags.androidNativeTextParity,
                  outBuilt,
                )
              outBuilt[0]
            } else {
              FlatSceneBridge.nativePrefetchFlatScenes(
                env.vp,
                handles,
                from,
                to,
                env.widthPx,
                env.density,
                env.fontScale,
                env.isRtl,
                env.dark,
                PerfFlags.androidNativeTextParity,
              )
            }
          } catch (_: UnsatisfiedLinkError) {
            return@post
          } finally {
            Trace.endSection()
          }
        calls++
        if (built > 0) builds += built
        if (imgPf != null && shouldPrefetchImages && urlBytes != null) {
          val decoded = FlatImagePrefetcher.decodeNulUrls(urlBytes)
          if (decoded.isNotEmpty()) {
            imgPf.enqueue(gen, decoded, allowRemote = allowRemote)
          }
        }
        from = to
      }
      if (shouldPrefetchImages && !released && gen == generation) {
        imgPf?.finishWindow(gen)
      }
    }
  }

  /** Runs [block] on the prefetch thread after the work queued so far, for tests. */
  internal fun postForTest(block: () -> Unit) {
    handler.post(block)
  }

  /** Stops the thread; pending work is dropped. Call once, when the list leaves composition. */
  fun release() {
    if (released) return
    released = true
    generation++
    handler.removeCallbacksAndMessages(null)
    imagePrefetcher?.release()
    imagePrefetcher = null
    layoutCacheRef = null
    thread.quitSafely()
  }

  companion object {
    /** Items prefetched beyond the visible range, in scroll direction. */
    const val AHEAD = 12

    /**
     * Items prefetched beyond the visible range before the list's first scroll: enough for the
     * first frames of a scroll, without building [AHEAD] scenes for a list that may never move. The
     * first nonzero scroll widens the window to [AHEAD].
     */
    const val INITIAL_AHEAD = 2

    /** Items per native call; a newer [request] takes over between calls. */
    const val CHUNK = 4

    /** Trace section around each native prefetch call (one per [CHUNK]). */
    const val TRACE_SECTION = "AetherFlatPrefetch::BuildScenes"

    /** Trace section around background engine cold boot and initial scene pre-build. */
    const val COLD_BOOT_TRACE_SECTION = "AetherFlatPrefetch::ColdBootMount"

    /**
     * Whether flat lists prefetch scenes off the UI thread. On by default (it only runs on the flat
     * canvas path); `-Daether.flatScenePrefetch=false` or tests switch it off.
     */
    @Volatile var enabled: Boolean = System.getProperty("aether.flatScenePrefetch") != "false"

    /**
     * Whether flat lists prefetch `OP_DRAW_IMAGE_SLOT` images ahead of the viewport into
     * [bitmapCache] at [FETCH_PRIORITY_LOW]. `-Daether.flatImagePrefetch=false` disables it.
     */
    @Volatile
    var imagePrefetchEnabled: Boolean = System.getProperty("aether.flatImagePrefetch") != "false"

    @Volatile private var sharedHandler: Handler? = null

    /**
     * Starts the shared `"AetherFlatPrefetch"` thread if not already running and returns its
     * [Handler]. Calling this from fixture setup warms the OS thread before the first measured
     * cold-boot turn.
     */
    fun ensureSharedThreadStarted(): Handler {
      sharedHandler?.let {
        return it
      }
      synchronized(this) {
        sharedHandler?.let {
          return it
        }
        val t =
          HandlerThread("AetherFlatPrefetch", Process.THREAD_PRIORITY_DISPLAY).also { it.start() }
        return Handler(t.looper).also { sharedHandler = it }
      }
    }

    /** Posts [block] to the shared `"AetherFlatPrefetch"` background thread. */
    fun postColdBoot(block: () -> Unit) {
      ensureSharedThreadStarted().post(block)
    }
  }
}

/**
 * Bounded, window-scoped image prefetcher for flat-canvas lists.
 *
 * Kept separate from visible [FlatImageLoader] jobs so a visible load never awaits a
 * [FETCH_PRIORITY_LOW] prefetch coroutine (which yields to [FETCH_PRIORITY_HIGH]).
 *
 * - At most [maxConcurrent] coroutines run concurrently; queued URLs are dropped immediately when a
 *   newer scroll window starts ([beginWindow]) or pauses ([clearPending]).
 * - Active downloads stay alive across [hysteresisWindows] consecutive completed windows that omit
 *   them before being cancelled, avoiding churn during brief jitter or direction reversals.
 * - Failed URLs are backed off for [failedTtlMs] (bounded to [failedCapacity] entries). Cancelled
 *   jobs are never recorded as failures.
 * - [isCached] and [Job.cancel] are always invoked outside [lock] to prevent lock-ordering cycles
 *   with [bitmapCache] or synchronous test dispatchers.
 */
internal class FlatImagePrefetcher(
  private val isCached: (String) -> Boolean,
  private val loader: suspend (String) -> Boolean,
  private val maxConcurrent: Int = MAX_CONCURRENT,
  private val hysteresisWindows: Int = HYSTERESIS_WINDOWS,
  private val maxUrlsPerWindow: Int = MAX_URLS_PER_WINDOW,
  private val failedTtlMs: Long = FAILED_TTL_MS,
  private val failedCapacity: Int = FAILED_CAPACITY,
  private val clockMs: () -> Long = { System.nanoTime() / 1_000_000L },
  scope: CoroutineScope? = null,
) {
  private class ActiveEntry(val token: Long) {
    var job: Job? = null
    var cancelled: Boolean = false
  }

  private val ownsScope = scope == null
  private val scope: CoroutineScope = scope ?: CoroutineScope(SupervisorJob() + Dispatchers.IO)
  private val lock = Any()
  private var generation = 0L
  private var nextToken = 0L
  private var released = false

  private val currentWindow = HashSet<String>()
  private val pending = ArrayDeque<String>()
  private val pendingSet = HashSet<String>()
  private val active = HashMap<String, ActiveEntry>()
  private val missedWindows = HashMap<String, Int>()
  private val failedUrls = LinkedHashMap<String, Long>()

  /** Starts a new prefetch window [gen], dropping queued (unstarted) URLs from earlier windows. */
  fun beginWindow(gen: Long) {
    synchronized(lock) {
      if (released || gen <= generation) return
      generation = gen
      currentWindow.clear()
      pending.clear()
      pendingSet.clear()
    }
  }

  /**
   * Advances to [gen] and drops queued (unstarted) URLs without touching active jobs or hysteresis
   * counters. Earlier generations' late [enqueue] and [finishWindow] calls are ignored.
   */
  fun clearPending(gen: Long) {
    synchronized(lock) {
      if (released || gen <= generation) return
      generation = gen
      currentWindow.clear()
      pending.clear()
      pendingSet.clear()
    }
  }

  /** Enqueues distinct prefetchable URLs from [urls] into window [gen] and drains idle slots. */
  fun enqueue(gen: Long, urls: List<String>, allowRemote: Boolean = true) {
    if (urls.isEmpty()) return
    val candidates = ArrayList<String>()
    val seenCandidates = HashSet<String>()
    synchronized(lock) {
      if (released || gen != generation) return
      val now = clockMs()
      for (i in 0 until urls.size) {
        val url = urls[i]
        if (!isPrefetchableImageUrl(url)) continue
        if (!allowRemote && !url.startsWith("asset://")) continue
        if (active.containsKey(url)) {
          currentWindow.add(url)
          missedWindows.remove(url)
          continue
        }
        if (currentWindow.contains(url) || pendingSet.contains(url)) continue
        if (currentWindow.size + candidates.size >= maxUrlsPerWindow) continue
        if (isFailedRecentlyLocked(url, now)) continue
        if (seenCandidates.add(url)) {
          candidates.add(url)
        }
      }
    }
    if (candidates.isEmpty()) return
    val uncached = ArrayList<String>(candidates.size)
    for (i in 0 until candidates.size) {
      val url = candidates[i]
      if (!isCached(url)) uncached.add(url)
    }
    if (uncached.isEmpty()) return
    val toLaunch: List<Pair<String, ActiveEntry>>
    synchronized(lock) {
      if (released || gen != generation) return
      for (i in 0 until uncached.size) {
        val url = uncached[i]
        if (active.containsKey(url)) {
          currentWindow.add(url)
          missedWindows.remove(url)
          continue
        }
        if (currentWindow.contains(url) || pendingSet.contains(url)) continue
        if (currentWindow.size >= maxUrlsPerWindow) break
        currentWindow.add(url)
        pendingSet.add(url)
        pending.addLast(url)
      }
      toLaunch = drainLocked()
    }
    launchEntries(toLaunch)
  }

  /**
   * Completes window [gen]. Active downloads absent from this window increment their miss counter
   * and are cancelled once they reach [hysteresisWindows] consecutive misses.
   */
  fun finishWindow(gen: Long) {
    val toCancel = ArrayList<Job>()
    val toLaunch: List<Pair<String, ActiveEntry>>
    synchronized(lock) {
      if (released || gen != generation) return
      val it = active.entries.iterator()
      while (it.hasNext()) {
        val (url, entry) = it.next()
        if (currentWindow.contains(url)) {
          missedWindows.remove(url)
        } else {
          val misses = (missedWindows[url] ?: 0) + 1
          if (misses >= hysteresisWindows) {
            entry.cancelled = true
            entry.job?.let { toCancel.add(it) }
            it.remove()
            missedWindows.remove(url)
          } else {
            missedWindows[url] = misses
          }
        }
      }
      toLaunch = drainLocked()
    }
    for (i in 0 until toCancel.size) {
      toCancel[i].cancel()
    }
    launchEntries(toLaunch)
  }

  /** Cancels all active downloads and drops all queued state. Idempotent. */
  fun release() {
    val toCancel = ArrayList<Job>()
    synchronized(lock) {
      if (released) return
      released = true
      generation++
      currentWindow.clear()
      pending.clear()
      pendingSet.clear()
      for (entry in active.values) {
        entry.cancelled = true
        entry.job?.let { toCancel.add(it) }
      }
      active.clear()
      missedWindows.clear()
      failedUrls.clear()
    }
    for (i in 0 until toCancel.size) {
      toCancel[i].cancel()
    }
    if (ownsScope) {
      scope.cancel()
    }
  }

  private fun isFailedRecentlyLocked(url: String, nowMs: Long): Boolean {
    val failedAt = failedUrls[url] ?: return false
    if (nowMs - failedAt < failedTtlMs) return true
    failedUrls.remove(url)
    return false
  }

  private fun recordFailureLocked(url: String, nowMs: Long) {
    if (failedCapacity <= 0) return
    failedUrls.remove(url)
    if (failedUrls.size >= failedCapacity) {
      val it = failedUrls.entries.iterator()
      while (it.hasNext() && failedUrls.size >= failedCapacity) {
        val entry = it.next()
        if (nowMs - entry.value >= failedTtlMs) {
          it.remove()
        } else {
          break
        }
      }
      while (failedUrls.size >= failedCapacity && failedUrls.isNotEmpty()) {
        val eldest = failedUrls.keys.iterator().next()
        failedUrls.remove(eldest)
      }
    }
    failedUrls[url] = nowMs
  }

  private fun drainLocked(): List<Pair<String, ActiveEntry>> {
    if (released || active.size >= maxConcurrent || pending.isEmpty()) return emptyList()
    val batch = ArrayList<Pair<String, ActiveEntry>>()
    while (!released && active.size < maxConcurrent && pending.isNotEmpty()) {
      val url = pending.removeFirst()
      pendingSet.remove(url)
      if (active.containsKey(url)) continue
      val entry = ActiveEntry(++nextToken)
      active[url] = entry
      batch.add(url to entry)
    }
    return batch
  }

  private fun launchEntries(entries: List<Pair<String, ActiveEntry>>) {
    for (i in 0 until entries.size) {
      val (url, entry) = entries[i]
      val token = entry.token
      val shouldStart =
        synchronized(lock) { !released && !entry.cancelled && active[url] === entry }
      if (!shouldStart) continue
      val job =
        scope.launch {
          var succeeded = false
          var wasCancelled = false
          try {
            val stillActive =
              synchronized(lock) { !released && !entry.cancelled && active[url]?.token == token }
            if (!stillActive) {
              wasCancelled = true
              return@launch
            }
            succeeded = loader(url)
          } catch (e: CancellationException) {
            wasCancelled = true
            throw e
          } catch (_: Throwable) {
            // Recorded as a failure below; sibling prefetches continue.
          } finally {
            val next: List<Pair<String, ActiveEntry>>
            synchronized(lock) {
              if (entry.cancelled || !coroutineContext.isActive) wasCancelled = true
              if (active[url]?.token == token) {
                active.remove(url)
                missedWindows.remove(url)
              }
              if (!released && !wasCancelled && !succeeded) {
                recordFailureLocked(url, clockMs())
              }
              next = drainLocked()
            }
            if (next.isNotEmpty()) {
              launchEntries(next)
            }
          }
        }
      var cancelNow = false
      synchronized(lock) {
        if (released || entry.cancelled || active[url] !== entry) {
          cancelNow = true
        } else {
          entry.job = job
        }
      }
      if (cancelNow) {
        job.cancel()
      }
    }
  }

  companion object {
    const val MAX_CONCURRENT = 3
    const val HYSTERESIS_WINDOWS = 2
    const val MAX_URLS_PER_WINDOW = 64
    const val FAILED_TTL_MS = 60_000L
    const val FAILED_CAPACITY = 512

    internal fun isPrefetchableImageUrl(url: String): Boolean {
      if (url.isEmpty() || url.indexOf('\u0000') >= 0) return false
      return url.startsWith("https://") ||
        url.startsWith("http://") ||
        (url.startsWith("/") && !url.startsWith("//")) ||
        url.startsWith("asset://")
    }

    internal fun decodeNulUrls(bytes: ByteArray?): List<String> {
      if (bytes == null || bytes.isEmpty()) return emptyList()
      val out = ArrayList<String>()
      var start = 0
      for (i in 0..bytes.size) {
        if (i == bytes.size || bytes[i] == 0.toByte()) {
          if (i > start) {
            out.add(String(bytes, start, i - start, StandardCharsets.UTF_8))
          }
          start = i + 1
        }
      }
      return out
    }
  }
}
