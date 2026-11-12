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

@file:Suppress("GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.content.Context
import android.media.MediaPlayer
import java.lang.reflect.Proxy
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asExecutor

/**
 * One-time, per-process warm-up of the platform stacks behind embedded web and media views.
 *
 * The first `WebView`, `VideoView` or `MediaPlayer` in a process pays for loading and initialising
 * its framework (Chromium, the media codecs and the mediaserver binding), which costs hundreds of
 * milliseconds on the main thread if it happens inside the first frame of a screen. Starting those
 * stacks in the background as soon as a layout that needs them is applied -- or earlier, if the
 * host calls [prewarm] at launch or when idle -- moves that cost off the frame.
 */
object MediaPrewarm {

  /** A platform stack that can be warmed. */
  enum class Kind {
    /** Chromium, behind `WebView` (HTML nodes). */
    WEB,
    /** The media framework and mediaserver binding, behind `VideoView` and `MediaPlayer`. */
    MEDIA,
  }

  private val warmed: Map<Kind, AtomicBoolean> = Kind.entries.associateWith { AtomicBoolean(false) }
  private val startCounts: Map<Kind, AtomicInteger> =
    Kind.entries.associateWith { AtomicInteger(0) }

  /**
   * Runs warm-up tasks on the IO pool. A failure is logged rather than rethrown: warm-up is only an
   * optimisation, and an exception escaping onto a pool thread would crash the process.
   */
  private val backgroundExecutor = Executor { task ->
    Dispatchers.IO.asExecutor().execute {
      try {
        task.run()
      } catch (t: Throwable) {
        Log.e("Media prewarm task failed", t)
      }
    }
  }

  /**
   * The stacks the render tree of viewport [vp] needs: [Kind.WEB] if any node is HTML or a custom
   * `html` / `iframe` node, [Kind.MEDIA] if any node is a video or a custom `video` / `audio` node.
   * Empty if [vp] is 0 or has no tree.
   */
  fun kindsInTree(vp: Long): Set<Kind> {
    if (vp == 0L) return emptySet()
    val root = upbRoot(vp)
    if (!root.isValid) return emptySet()
    var web = false
    var media = false
    // Iterative so a deeply nested tree cannot overflow the stack of the calling thread.
    val pending = ArrayDeque<UpbNode>()
    pending.addLast(root)
    while (pending.isNotEmpty() && !(web && media)) {
      val n = pending.removeLast()
      if (!n.isValid) continue
      when (n.nodeTypeVal(vp)) {
        ClientNodeType.HTML -> web = true
        ClientNodeType.VIDEO,
        ClientNodeType.AUDIO -> media = true
        else -> {}
      }
      val count = n.childCount(vp)
      for (i in 0 until count) {
        pending.addLast(n.child(vp, i))
      }
    }
    return buildSet {
      if (web) add(Kind.WEB)
      if (media) add(Kind.MEDIA)
    }
  }

  /**
   * Starts the background-capable part of each stack in [kinds]. Hosts may call this at launch or
   * when idle to take the cost out of the first screen that embeds web or media content.
   *
   * Safe to call from any thread and as often as convenient: each kind is started at most once per
   * process, and the call itself only enqueues work.
   */
  fun prewarm(context: Context, kinds: Set<Kind>) {
    for (kind in kinds) {
      if (!warmed.getValue(kind).compareAndSet(false, true)) continue
      startCounts.getValue(kind).incrementAndGet()
      // Robolectric has no Chromium or mediaserver to start; the request is still recorded above
      // so tests can observe it.
      if (isRobolectric()) continue
      when (kind) {
        Kind.WEB -> startWebView(context.applicationContext)
        Kind.MEDIA -> backgroundExecutor.execute { MediaPlayer().release() }
      }
    }
  }

  /**
   * Warms whatever stacks the tree of viewport [vp] needs. Returns without walking the tree once
   * every kind has been warmed, so it is cheap to call on every layout apply.
   */
  fun prewarmIfNeeded(context: Context, vp: Long) {
    if (warmed.values.all { it.get() }) return
    prewarm(context, kindsInTree(vp))
  }

  private fun startWebView(appContext: Context) {
    try {
      // Runs the parts of Chromium's startup that can leave the UI thread on the IO pool; the
      // rest still runs on the UI thread, but no longer inside the first frame of a screen.
      val configClass = Class.forName("androidx.webkit.WebViewStartUpConfig")
      val configBuilderClass = Class.forName("androidx.webkit.WebViewStartUpConfig\$Builder")
      val builder =
        configBuilderClass.getConstructor(Executor::class.java).newInstance(backgroundExecutor)
      val config = configBuilderClass.getMethod("build").invoke(builder) ?: return
      val receiverClass = Class.forName("androidx.webkit.WebViewOutcomeReceiver")
      val receiver =
        Proxy.newProxyInstance(receiverClass.classLoader, arrayOf(receiverClass)) { _, method, args
          ->
          if (method.name == "onError" && args != null && args.isNotEmpty()) {
            (args[0] as? Throwable)?.let { Log.e("WebView startup failed", it) }
          }
          null
        }
      Class.forName("androidx.webkit.WebViewCompat")
        .getMethod("startUpWebView", Context::class.java, configClass, receiverClass)
        .invoke(null, appContext, config, receiver)
    } catch (e: Throwable) {
      Log.e("WebView startup could not be scheduled", e)
    }
  }

  private fun isRobolectric(): Boolean = android.os.Build.FINGERPRINT == "robolectric"

  /** The kinds a warm-up has been requested for since the last [resetForTest]. */
  internal fun requestedKindsForTest(): Set<Kind> = warmed.filterValues { it.get() }.keys

  /** How many times warm-up of [kind] has started since the last [resetForTest]. */
  internal fun startCountForTest(kind: Kind): Int = startCounts.getValue(kind).get()

  /** Forgets every warm-up request, so each test starts from a cold process. */
  internal fun resetForTest() {
    warmed.values.forEach { it.set(false) }
    startCounts.values.forEach { it.set(0) }
  }
}
