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

@file:Suppress("PackageName")

package com.google.aetherux.render

import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.Trace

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
  @Volatile private var generation = 0
  @Volatile private var released = false

  /** Scenes the native side reported built. Read for tests and diagnostics. */
  @Volatile
  var builds = 0
    private set

  /** Native prefetch calls made. Read for tests and diagnostics. */
  @Volatile
  var calls = 0
    private set

  /**
   * Replaces any pending work with building [items] (in order). All items must share the viewport
   * and environment of the first one, as the adapter's do. Call on the UI thread.
   */
  fun request(items: List<FlatSceneParams>) {
    if (released || items.isEmpty()) return
    val env = items[0]
    val handles = LongArray(items.size) { items[it].item }
    val gen = ++generation
    handler.removeCallbacksAndMessages(null)
    handler.post {
      FastTextFontRegistry.ensureInitialized()
      var from = 0
      while (from < handles.size) {
        if (released || gen != generation) return@post
        val to = minOf(from + CHUNK, handles.size)
        val built =
          try {
            // A root slice on this thread lets trace tools (e.g. a benchmark aggregator)
            // attribute prefetch CPU to the scroll turn that requested it.
            Trace.beginSection(TRACE_SECTION)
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
          } catch (_: UnsatisfiedLinkError) {
            return@post
          } finally {
            Trace.endSection()
          }
        calls++
        if (built > 0) builds += built
        from = to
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
