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

import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext

/**
 * The viewport of the nearest enclosing scroll view, for scroll transitions (STATE_SEMANTICS.md
 * §13): its window bounds, recorded each time it is positioned, and its axis.
 */
internal class ScrollTransitionViewport(val horizontal: Boolean, val rtl: Boolean) {
  var bounds: Rect? = null
}

internal val LocalScrollTransitionViewport =
  staticCompositionLocalOf<ScrollTransitionViewport?> { null }

/** A scroll view's modifier recording its window bounds into [viewport]. */
internal fun Modifier.scrollTransitionViewport(viewport: ScrollTransitionViewport): Modifier =
  onGloballyPositioned { c ->
    val p = c.positionInWindow()
    viewport.bounds = Rect(p.x, p.y, p.x + c.size.width, p.y + c.size.height)
  }

/**
 * Whether any descendant of [scrollNode] (stopping at nested scroll views) carries a
 * `scroll_transition`, or an unexpanded `EACH` repeater that could later materialize one. Used to
 * keep scroll views without scroll transitions off the extra [CompositionLocalProvider] and
 * `onGloballyPositioned` path.
 */
internal fun hasScrollTransitionDescendant(scrollNode: UpbNode, vp: Long): Boolean {
  var found = false
  fun visit(n: UpbNode) {
    if (found) return
    val count = n.childCount(vp)
    if (count == 0 && n.type(vp) == NodeType.NODE_TYPE_EACH_VALUE) {
      found = true
      return
    }
    n.forEachChild(vp) { child ->
      if (found) return@forEachChild
      if (child.hasScrollTransition(vp)) {
        found = true
        return@forEachChild
      }
      if (child.type(vp) != NodeType.NODE_TYPE_SCROLL_VIEW_VALUE) {
        visit(child)
      }
    }
  }
  visit(scrollNode)
  return found
}

/** One edge of a node's scroll transition: opacity, scale, offset x / y (dp), rotation (deg). */
internal class ScrollTransitionEdge(
  val opacity: Float?,
  val scale: Float?,
  val offsetX: Float?,
  val offsetY: Float?,
  val rotation: Float?,
)

/** The phase of a node at [item] in [viewport] (window bounds), on the viewport's logical axis. */
internal fun scrollTransitionPhaseOf(item: Rect, viewport: ScrollTransitionViewport): Float {
  val vp = viewport.bounds ?: return 0f
  return when {
    !viewport.horizontal -> ScrollPrimitives.scrollTransitionPhase(item.top, item.bottom, vp.top, vp.bottom)
    viewport.rtl ->
      ScrollPrimitives.scrollTransitionPhase(vp.right - item.right, vp.right - item.left, 0f, vp.width)
    else -> ScrollPrimitives.scrollTransitionPhase(item.left, item.right, vp.left, vp.right)
  }
}

/**
 * A node's scroll transition (STATE_SEMANTICS.md §13): a draw-phase layer whose opacity, scale,
 * translation and rotation follow the node's phase in the nearest scroll view's viewport. The
 * node's position is recorded before the layer (so the effect never feeds back into it) and the
 * layer reads it, with the viewport's, at draw time, after every positioning callback of the
 * frame. With reduced motion only opacity applies. Nothing outside a scroll view.
 */
@Composable
internal fun Modifier.aetherScrollTransition(node: UpbNode, vp: Long): Modifier {
  if (!node.hasScrollTransition(vp)) return this
  val viewport = LocalScrollTransitionViewport.current ?: return this
  val context = LocalContext.current
  val reducedMotion =
    remember(context) {
      try {
        Settings.Global.getFloat(
          context.contentResolver,
          Settings.Global.ANIMATOR_DURATION_SCALE,
          1f,
        ) == 0f
      } catch (_: RuntimeException) {
        false
      }
    }
  val edges =
    remember(node.handle, vp) {
      fun opt(has: Boolean, v: Float) = if (has && v.isFinite()) v else null
      ScrollTransitionEdge(
        opt(node.hasScrollTransitionLeadingOpacity(vp), node.scrollTransitionLeadingOpacity(vp)),
        opt(node.hasScrollTransitionLeadingScale(vp), node.scrollTransitionLeadingScale(vp)),
        opt(node.hasScrollTransitionLeadingOffsetX(vp), node.scrollTransitionLeadingOffsetX(vp)),
        opt(node.hasScrollTransitionLeadingOffsetY(vp), node.scrollTransitionLeadingOffsetY(vp)),
        opt(
          node.hasScrollTransitionLeadingRotationDeg(vp),
          node.scrollTransitionLeadingRotationDeg(vp),
        ),
      ) to
        ScrollTransitionEdge(
          opt(node.hasScrollTransitionTrailingOpacity(vp), node.scrollTransitionTrailingOpacity(vp)),
          opt(node.hasScrollTransitionTrailingScale(vp), node.scrollTransitionTrailingScale(vp)),
          opt(node.hasScrollTransitionTrailingOffsetX(vp), node.scrollTransitionTrailingOffsetX(vp)),
          opt(node.hasScrollTransitionTrailingOffsetY(vp), node.scrollTransitionTrailingOffsetY(vp)),
          opt(
            node.hasScrollTransitionTrailingRotationDeg(vp),
            node.scrollTransitionTrailingRotationDeg(vp),
          ),
        )
    }
  val coords = remember { arrayOfNulls<LayoutCoordinates>(1) }
  val moved = remember { mutableIntStateOf(0) }
  return this.onGloballyPositioned {
      coords[0] = it
      moved.intValue++
    }
    .graphicsLayer {
      moved.intValue
      val c = coords[0]
      if (c == null || !c.isAttached) return@graphicsLayer
      val p = c.positionInWindow()
      val item = Rect(p.x, p.y, p.x + c.size.width, p.y + c.size.height)
      val phase = scrollTransitionPhaseOf(item, viewport)
      val (leading, trailing) = edges
      fun v(identity: Float, l: Float?, t: Float?) =
        ScrollPrimitives.scrollTransitionValue(phase, identity, l, t)
      alpha = v(1f, leading.opacity, trailing.opacity).coerceIn(0f, 1f)
      if (!reducedMotion) {
        val s = v(1f, leading.scale, trailing.scale)
        scaleX = s
        scaleY = s
        translationX = v(0f, leading.offsetX, trailing.offsetX) * density
        translationY = v(0f, leading.offsetY, trailing.offsetY) * density
        rotationZ = v(0f, leading.rotation, trailing.rotation)
      }
    }
}
