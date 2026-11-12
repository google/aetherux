/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.render

import android.graphics.Rect
import android.view.View

/** `FLAT_VISIBILITY_*` (flat_scene.rs): which lifecycle and visibility triggers a node has. */
internal const val FLAT_VISIBILITY_APPEAR = 1
internal const val FLAT_VISIBILITY_DISAPPEAR = 2
internal const val FLAT_VISIBILITY_RATIO = 4

/**
 * Runs the lifecycle and visibility triggers (STATE_SEMANTICS.md §11) of the nodes a flat scene
 * draws, which have no composable of their own, as the Compose renderer runs them
 * (NodeRenderer.kt):
 * - `onAppear` when a node first shows in the host's scenes (Compose: `LaunchedEffect(nodeId)` on
 *   entering composition); `onDisappear` when it leaves them, the host is recycled for another
 *   item, or unbound (`DisposableEffect` on leaving composition).
 * - Visibility triggers through one [VisibilityTracker] per node, fed the node's visible ratio in
 *   the window ([update]) on every bind, layout and scroll (`Modifier.aetherVisibility`), and
 *   disposed without firing when the node leaves.
 *
 * Nodes are keyed by id, as the Compose renderer keys them, so rebinding the same item (an edit, a
 * press re-snapshot) neither fires `onAppear` again nor resets a tracker's entered state.
 *
 * [host] supplies the window geometry; node rects are in its coordinates offset by ([originX],
 * [originY]) (a row of a flat scroll view sits below the rows above it).
 */
internal class FlatSceneVisibility(private val host: View) {
  private class Node(var handle: Long, val key: String, var mask: Int) {
    var l = 0f
    var t = 0f
    var r = 0f
    var b = 0f
    var tracker: VisibilityTracker? = null
    var seen = false
  }

  private val nodes = LinkedHashMap<String, Node>()
  private var env: FlatActionEnv? = null
  private var vp = 0L
  private var originX = 0f
  private var originY = 0f
  private val hostRect = Rect()
  private val location = IntArray(2)

  /** Whether any bound node has visibility triggers (so the host should report scrolls). */
  val tracksRatio: Boolean
    get() = nodes.values.any { it.tracker != null }

  /** Whether any node is bound. */
  val isEmpty: Boolean
    get() = nodes.isEmpty()

  /**
   * Binds [scene]'s visibility nodes. Nodes that left fire `onDisappear` and drop their trackers;
   * nodes that arrived fire `onAppear` and start tracking; nodes that stayed keep their state.
   */
  fun bind(
    env: FlatActionEnv,
    vp: Long,
    scene: FlatScene,
    originX: Float = 0f,
    originY: Float = 0f,
  ) {
    this.env = env
    this.vp = vp
    this.originX = originX
    this.originY = originY
    for (n in nodes.values) n.seen = false
    val arrived = ArrayList<Node>()
    for (i in 0 until scene.visibilityNodeCount) {
      val handle = scene.visibilityHandle(i)
      val id = scene.visibilityId(i)
      val key = id.ifEmpty { "#$handle" }
      var n = nodes[key]
      if (n == null) {
        n = Node(handle, key, scene.visibilityMask(i))
        nodes[key] = n
        arrived += n
      }
      n.handle = handle
      n.mask = scene.visibilityMask(i)
      n.l = scene.visibilityLeft(i)
      n.t = scene.visibilityTop(i)
      n.r = scene.visibilityRight(i)
      n.b = scene.visibilityBottom(i)
      n.seen = true
      if ((n.mask and FLAT_VISIBILITY_RATIO) != 0) {
        if (n.tracker == null) n.tracker = newTracker(env, vp, n)
      } else {
        n.tracker?.dispose()
        n.tracker = null
      }
    }
    val it = nodes.values.iterator()
    while (it.hasNext()) {
      val n = it.next()
      if (!n.seen) {
        it.remove()
        leave(n)
      }
    }
    for (n in arrived) {
      if ((n.mask and FLAT_VISIBILITY_APPEAR) != 0) fire(n, "onAppear")
    }
    update()
  }

  /** Moves the bound nodes by a new origin (a scroll view row that moved) and re-measures. */
  fun moveTo(originX: Float, originY: Float) {
    if (this.originX == originX && this.originY == originY) return
    this.originX = originX
    this.originY = originY
    update()
  }

  /**
   * Feeds every tracker its node's visible ratio in the window: the node's rect intersected with
   * [host]'s visible rect (`getGlobalVisibleRect`, already clipped by every scrolling ancestor), as
   * Compose's `boundsInWindow` is. A detached or hidden host reports nothing.
   */
  fun update() {
    if (nodes.isEmpty() || !tracksRatio) return
    if (!host.isAttachedToWindow || !host.isShown) return
    val visible = host.getGlobalVisibleRect(hostRect)
    host.getLocationInWindow(location)
    val ox = location[0] + originX
    val oy = location[1] + originY
    for (n in nodes.values) {
      val tracker = n.tracker ?: continue
      val l = n.l + ox
      val t = n.t + oy
      val r = n.r + ox
      val b = n.b + oy
      val w = r - l
      val h = b - t
      val il = maxOf(l, hostRect.left.toFloat())
      val it = maxOf(t, hostRect.top.toFloat())
      val ir = minOf(r, hostRect.right.toFloat())
      val ib = minOf(b, hostRect.bottom.toFloat())
      val ratio =
        when {
          !visible -> 0f
          w <= 0f || h <= 0f ->
            if (
              l >= hostRect.left && l <= hostRect.right && t >= hostRect.top && t <= hostRect.bottom
            )
              1f
            else 0f
          else -> (maxOf(0f, ir - il) * maxOf(0f, ib - it) / (w * h)).coerceIn(0f, 1f)
        }
      tracker.update(ratio)
      tracker.updateGroup(
        androidx.compose.ui.geometry.Rect(il, it, maxOf(il, ir), maxOf(it, ib)),
        maxOf(0f, w) * maxOf(0f, h),
      )
    }
  }

  /** Every bound node leaves (`onDisappear`, trackers disposed). */
  fun unbind() {
    if (nodes.isEmpty()) return
    val gone = ArrayList(nodes.values)
    nodes.clear()
    for (n in gone) leave(n)
  }

  private fun leave(n: Node) {
    n.tracker?.dispose()
    n.tracker = null
    if ((n.mask and FLAT_VISIBILITY_DISAPPEAR) != 0) fire(n, "onDisappear")
  }

  private fun fire(n: Node, trigger: String) {
    val e = env ?: return
    FlatNodeActions.runTrigger(e, vp, n.handle, trigger, actionKey = "${n.key}:$trigger")
  }

  private fun newTracker(env: FlatActionEnv, vp: Long, n: Node): VisibilityTracker? {
    val node = UpbNode(n.handle)
    if (vp == 0L || !node.isValid) return null
    val tracker =
      VisibilityTracker(
        node.protoActionsList(vp, env.viewportState),
        env.coroutineScope,
        key = "${System.identityHashCode(env.viewportState)}:${n.key}",
        viewportKey = System.identityHashCode(env.viewportState),
      ) { action, event ->
        FlatNodeActions.runNodeAction(
          env,
          vp,
          n.handle,
          action,
          actionKey = "${n.key}:${action.trigger}:${action.intersectionRatio}",
          event = event,
        )
      }
    return if (tracker.isEmpty) null else tracker
  }
}
