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

import java.util.Collections
import java.util.WeakHashMap

/**
 * Test-only hook that lets the layout-bounds conformance tests (`FlexLayoutBoundsTest`) measure
 * every node while the production fast paths ([PerfFlags.leanComposeNode],
 * [PerfFlags.flattenBoxStack], [PerfFlags.flatCanvasLists]) stay on.
 *
 * While [enabled]:
 * - every Compose node with an id records its `LayoutCoordinates` in `ScrollRegistry`, including
 *   compiler-generated ids and nodes the lean path would skip (it only records human-authored ids
 *   of nodes that may be invalidated, for scroll-to-id);
 * - every flat canvas host ([FlatHostView]) is tracked, so [collectFlatNodeBounds] can report the
 *   border box of each node its scene lays out (`FLAT_ARRAY_NODE_BOUNDS`), though those nodes have
 *   no view of their own.
 *
 * It never changes which render path a node takes. Off (the default) it costs one volatile read per
 * node.
 */
object LayoutBoundsProbe {
  @JvmField @Volatile var enabled: Boolean = false

  /** One node a flat canvas lays out: its border box in window pixels. */
  data class FlatNodeBounds(
    val nodeId: String,
    val left: Float,
    val top: Float,
    val width: Float,
    val height: Float,
  )

  private val hosts: MutableSet<FlatHostView> =
    Collections.synchronizedSet(Collections.newSetFromMap(WeakHashMap()))

  /** Called by [FlatHostView] when it binds a scene while [enabled]. */
  internal fun track(host: FlatHostView) {
    hosts.add(host)
  }

  /** Forgets every tracked flat host. */
  fun clear() {
    hosts.clear()
  }

  /**
   * Number of on-screen flat hosts showing a scene of viewport [viewportHandle], for asserting that
   * a flat path engaged.
   */
  fun attachedFlatHostCount(viewportHandle: Long): Int =
    synchronized(hosts) { hosts.count { isOnScreen(it) && it.params?.vp == viewportHandle } }

  /**
   * Whether [host] shows its bound scene now: attached, laid out and visible. A RecyclerView keeps
   * scrapped and prefetched holders attached but hidden or unplaced; their bounds would be stale.
   */
  private fun isOnScreen(host: FlatHostView): Boolean =
    host.params != null &&
      host.isAttachedToWindow &&
      host.isLaidOut &&
      !host.isLayoutRequested &&
      host.isShown &&
      host.getGlobalVisibleRect(android.graphics.Rect())

  /**
   * The border box, in window pixels, of every node drawn by an on-screen flat canvas host of the
   * viewport [viewportHandle] (`UiViewportState.getRawHandleOrZero`; hosts pooled from an earlier
   * screen are skipped). Call on the UI thread: it rebuilds each host's scene (a cache hit for an
   * unchanged tree), and FastText's shaping caches are thread-local.
   */
  fun collectFlatNodeBounds(viewportHandle: Long): List<FlatNodeBounds> {
    val snapshot = synchronized(hosts) { hosts.toList() }
    val out = ArrayList<FlatNodeBounds>()
    val loc = IntArray(2)
    for (host in snapshot) {
      if (!isOnScreen(host)) continue
      val p = host.params ?: continue
      if (p.vp != viewportHandle) continue
      FastTextFontRegistry.ensureInitialized()
      val ptr =
        FlatSceneBridge.nativeBuildFlatScene(
          p.vp,
          p.item,
          p.widthPx,
          p.density,
          p.fontScale,
          p.isRtl,
          p.dark,
          PerfFlags.androidNativeTextParity,
          0L,
        )
      if (ptr == 0L) continue
      try {
        val n = FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_NODE_BOUNDS)
        if (n <= 0) continue
        val words = IntArray(n)
        FlatSceneBridge.nativeFlatSceneCopyInts(ptr, FlatSceneBridge.ARRAY_NODE_BOUNDS, words)
        host.getLocationInWindow(loc)
        var i = 0
        while (i + FlatSceneBridge.INTS_PER_NODE_BOUNDS <= n) {
          val handle = (words[i + 1].toLong() shl 32) or (words[i].toLong() and 0xFFFF_FFFFL)
          val l = java.lang.Float.intBitsToFloat(words[i + 2])
          val t = java.lang.Float.intBitsToFloat(words[i + 3])
          val r = java.lang.Float.intBitsToFloat(words[i + 4])
          val b = java.lang.Float.intBitsToFloat(words[i + 5])
          val id = UpbNode(handle).id(p.vp)
          if (id.isNotEmpty()) {
            out.add(FlatNodeBounds(id, loc[0] + l, loc[1] + t, r - l, b - t))
          }
          i += FlatSceneBridge.INTS_PER_NODE_BOUNDS
        }
      } finally {
        FlatSceneBridge.nativeReleaseFlatScene(ptr)
      }
    }
    return out
  }
}
