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

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.IntSize

// When a LAZY_VIEW starts its first load (`conformance/STATE_SEMANTICS.md` "Lazy view loading"):
// at mount for `loading="eager"`, otherwise once its box comes within one viewport of the visible
// viewport. Under a pending SUSPENSE the content has no box, so the FALLBACK on screen in its
// place decides.

/** Whether a lazy view with this `loading_strategy` waits to come near the viewport. */
internal fun lazyViewWaitsForViewport(strategy: LoadingStrategy): Boolean =
  strategy != LoadingStrategy.LOADING_STRATEGY_EAGER

/**
 * Whether a box at [left], [top] of [width] x [height] intersects the viewport of [viewportWidth] x
 * [viewportHeight] at the origin grown by one viewport on every side. Edges touching count, as an
 * IntersectionObserver's `isIntersecting` does, so a zero-size box at the margin is near.
 */
internal fun isNearViewport(
  left: Float,
  top: Float,
  width: Float,
  height: Float,
  viewportWidth: Float,
  viewportHeight: Float,
): Boolean =
  left + width >= -viewportWidth &&
    left <= 2f * viewportWidth &&
    top + height >= -viewportHeight &&
    top <= 2f * viewportHeight

/**
 * [isNearViewport] for a placed layout: its unclipped position in the composition root (scroll
 * offsets included) against the [viewport] (the window's container size; the root's size when it
 * has none).
 */
internal fun isNearViewport(coords: LayoutCoordinates, viewport: IntSize): Boolean {
  if (!coords.isAttached) return false
  val root = coords.findRootCoordinates()
  val pos = root.localPositionOf(coords, Offset.Zero)
  val size = if (viewport.width > 0 && viewport.height > 0) viewport else root.size
  return isNearViewport(
    pos.x,
    pos.y,
    coords.size.width.toFloat(),
    coords.size.height.toFloat(),
    size.width.toFloat(),
    size.height.toFloat(),
  )
}

/**
 * Reports whether this layout is near the viewport ([isNearViewport]) to [onNear] while [enabled]:
 * whenever it is placed (a layout change or a scroll), and when the viewport resizes, which
 * re-checks a box that did not move (STATE_SEMANTICS.md "Lazy view loading" rule 1).
 */
@Composable
internal fun Modifier.nearViewportProbe(enabled: Boolean, onNear: (Boolean) -> Unit): Modifier {
  val viewport = LocalWindowInfo.current.containerSize
  val placed = remember { arrayOfNulls<LayoutCoordinates>(1) }
  val currentOnNear by rememberUpdatedState(onNear)
  val currentViewport by rememberUpdatedState(viewport)
  LaunchedEffect(viewport, enabled) {
    if (!enabled) return@LaunchedEffect
    // After the relayout the resize causes (two frames: recomposition, then layout).
    withFrameNanos {}
    withFrameNanos {}
    placed[0]?.let { if (it.isAttached) currentOnNear(isNearViewport(it, currentViewport)) }
  }
  if (!enabled) return this
  return onGloballyPositioned {
    placed[0] = it
    currentOnNear(isNearViewport(it, currentViewport))
  }
}

/**
 * The ids of the `SUSPENSE`s whose content holds [node] in viewport [vp], nearest first: each
 * `SUSPENSE` ancestor with a `FALLBACK`, reached through its content (a `FALLBACK`'s subtree shows
 * while its suspense is pending, so it is not hidden by it). A pending one hides [node].
 */
internal fun hidingSuspenseCandidates(vp: Long, node: UpbNode): List<String> {
  val out = ArrayList<String>(0)
  var prev = node
  var parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, node.handle))
  var depth = 0
  while (parent.isValid && depth++ < HIDING_SUSPENSE_MAX_DEPTH) {
    if (
      parent.nodeTypeVal(vp) == ClientNodeType.SUSPENSE &&
        prev.nodeTypeVal(vp) != ClientNodeType.FALLBACK
    ) {
      var hasFallback = false
      parent.forEachChild(vp) {
        if (it.nodeTypeVal(vp) == ClientNodeType.FALLBACK) hasFallback = true
      }
      val id = parent.id(vp)
      if (hasFallback && id.isNotEmpty()) out.add(id)
    }
    prev = parent
    parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, parent.handle))
  }
  return out
}

/**
 * The `SUSPENSE` whose `FALLBACK` stands in for a node with these [candidates]
 * ([hidingSuspenseCandidates]) while [pending] (the [SUSPENSE_PENDING_KEY] value) lists them: the
 * outermost pending one, as everything inside its content is hidden. Null when none is pending.
 */
internal fun hidingSuspenseId(pending: String?, candidates: List<String>): String? =
  candidates.lastOrNull {
    isPendingSuspense(pending, it)
  }

/**
 * Reports whether the `FALLBACK` [node] of a `SUSPENSE` is near the viewport into
 * [AetherHostState.suspenseFallbackNear], for the lazy views its suspense hides. [node]'s parent
 * decides the key; anything but a `SUSPENSE`'s `FALLBACK` returns [modifier] unchanged.
 */
@Composable
internal fun suspenseFallbackProbe(
  vp: Long,
  node: UpbNode,
  viewportState: AetherHostState,
  modifier: Modifier,
): Modifier {
  val parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, node.handle))
  if (!parent.isValid || parent.nodeTypeVal(vp) != ClientNodeType.SUSPENSE) return modifier
  val suspenseId = parent.id(vp)
  if (suspenseId.isEmpty()) return modifier
  val near = viewportState.suspenseFallbackNear
  DisposableEffect(suspenseId) { onDispose { near.remove(suspenseId) } }
  return modifier.nearViewportProbe(enabled = true) { isNear ->
    if (near[suspenseId] != isNear) near[suspenseId] = isNear
  }
}

private const val HIDING_SUSPENSE_MAX_DEPTH = 256
