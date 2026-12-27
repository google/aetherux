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
@file:OptIn(
  androidx.compose.ui.ExperimentalComposeUiApi::class,
  androidx.compose.animation.ExperimentalSharedTransitionApi::class,
)

package com.google.aetherux.render

import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateRotation
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import androidx.compose.ui.zIndex
import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.launch

private fun quantizeDragDp(value: Float): Float = kotlin.math.round(value * 10f) / 10f

private fun formatDragDp(quantized: Float): String {
  val intVal = quantized.toInt()
  return if (quantized == intVal.toFloat()) intVal.toString() else quantized.toString()
}

private fun Modifier.aetherHitSlop(
  hitSlop: TypedEdgeInsets?,
  layoutDirection: androidx.compose.ui.unit.LayoutDirection,
  pointerModifier: Modifier,
): Modifier {
  if (hitSlop == null) return this.then(pointerModifier)
  val leftDp = (hitSlop.effectiveLeft(layoutDirection)?.dp ?: 0.dp).coerceAtLeast(0.dp)
  val rightDp = (hitSlop.effectiveRight(layoutDirection)?.dp ?: 0.dp).coerceAtLeast(0.dp)
  val topDp = (hitSlop.top?.dp ?: 0.dp).coerceAtLeast(0.dp)
  val bottomDp = (hitSlop.bottom?.dp ?: 0.dp).coerceAtLeast(0.dp)
  if (leftDp == 0.dp && rightDp == 0.dp && topDp == 0.dp && bottomDp == 0.dp) {
    return this.then(pointerModifier)
  }
  return this.layout { measurable, constraints ->
      val leftPx = leftDp.roundToPx()
      val rightPx = rightDp.roundToPx()
      val topPx = topDp.roundToPx()
      val bottomPx = bottomDp.roundToPx()
      val placeable = measurable.measure(constraints.offset(leftPx + rightPx, topPx + bottomPx))
      layout(
        (placeable.width - leftPx - rightPx).coerceAtLeast(0),
        (placeable.height - topPx - bottomPx).coerceAtLeast(0),
      ) {
        placeable.place(-leftPx, -topPx)
      }
    }
    .then(pointerModifier)
    .layout { measurable, constraints ->
      val leftPx = leftDp.roundToPx()
      val rightPx = rightDp.roundToPx()
      val topPx = topDp.roundToPx()
      val bottomPx = bottomDp.roundToPx()
      val placeable =
        measurable.measure(constraints.offset(-(leftPx + rightPx), -(topPx + bottomPx)))
      layout(placeable.width + leftPx + rightPx, placeable.height + topPx + bottomPx) {
        placeable.place(leftPx, topPx)
      }
    }
}

private class ComposeDragDropNodeRef(
  var node: UpbNode,
  var boundsInWindow: androidx.compose.ui.geometry.Rect = androidx.compose.ui.geometry.Rect.Zero,
  var positionInWindow: Offset = Offset.Zero,
  var dispatchTrigger: (String, String) -> Unit = { _, _ -> },
  val displacementX: androidx.compose.runtime.MutableFloatState =
    androidx.compose.runtime.mutableFloatStateOf(0f),
  val displacementY: androidx.compose.runtime.MutableFloatState =
    androidx.compose.runtime.mutableFloatStateOf(0f),
  val animateDisplacement: androidx.compose.runtime.MutableState<Boolean> = mutableStateOf(false),
)

private val composeDropTargetsByVp =
  java.util.concurrent.ConcurrentHashMap<
    Long,
    java.util.concurrent.ConcurrentHashMap<String, ComposeDragDropNodeRef>,
  >()

@Composable
@NonRestartableComposable
internal fun rememberDragDropModifiers(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  lean: Boolean,
  env: LeanRenderEnv?,
  dragNodeId: String,
  isDraggable: Boolean,
  hasDragStartAction: Boolean,
  hasDropAction: Boolean,
): Pair<Modifier, Modifier> {
  var dragDropPositionAndInputModifier: Modifier = Modifier
  var dragDropVisualLayerModifier: Modifier = Modifier
  val targetKey = dragNodeId.ifEmpty { "h_${node.handle}" }
  val coroutineScope =
    env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val namespace = if (lean && env != null) env.activeNamespace else LocalActiveNamespace.current
  val activePath = if (lean && env != null) env.activePath else LocalActivePath.current
  val onStateChanged =
    if (lean && env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val currentContext = if (lean && env != null) env.androidContext else LocalContext.current
  val engine = if (lean && env != null) env.engine else LocalEngine.current

  val dragOffsetX =
    remember(styleVp, targetKey) { androidx.compose.runtime.mutableFloatStateOf(0f) }
  val dragOffsetY =
    remember(styleVp, targetKey) { androidx.compose.runtime.mutableFloatStateOf(0f) }
  val isBeingDragged = remember(styleVp, targetKey) { mutableStateOf(false) }
  val nodeRef = remember(styleVp, targetKey) { ComposeDragDropNodeRef(node) }
  nodeRef.node = node
  nodeRef.dispatchTrigger = { lookupTrigger, keyTrigger ->
    val action = nodeRef.node.findProtoAction(styleVp, lookupTrigger, viewportState = viewportState)
    if (action != null) {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        viewportState = viewportState,
        scope = coroutineScope,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
        namespace = namespace,
        context = currentContext,
        onStateChanged = onStateChanged,
        engine = engine,
        currentPath = activePath,
        actionKey = "$dragNodeId:$keyTrigger",
      )
    }
  }

  if (hasDropAction) {
    val dropMap =
      composeDropTargetsByVp.getOrPut(styleVp) { java.util.concurrent.ConcurrentHashMap() }
    dropMap[targetKey] = nodeRef
    DisposableEffect(styleVp, targetKey) {
      dropMap[targetKey] = nodeRef
      onDispose { composeDropTargetsByVp[styleVp]?.remove(targetKey, nodeRef) }
    }
  }

  dragDropPositionAndInputModifier =
    Modifier.onGloballyPositioned { coords ->
        if (coords.isAttached) {
          nodeRef.positionInWindow = coords.localToWindow(Offset.Zero)
          if (
            hasDropAction &&
              !isBeingDragged.value &&
              nodeRef.displacementX.floatValue == 0f &&
              nodeRef.displacementY.floatValue == 0f
          ) {
            nodeRef.boundsInWindow = coords.boundsInWindow()
          }
        }
      }
      .then(
        if (isDraggable) {
          Modifier.pointerInput(styleVp, targetKey, isDraggable, hasDragStartAction) {
            var currentHoverTargetKey: String? = null
            var pointerWindowPos = Offset.Zero
            val hitTestDropTarget: (Offset) -> Map.Entry<String, ComposeDragDropNodeRef>? =
              { winPos ->
                val map = composeDropTargetsByVp[styleVp]
                map
                  ?.entries
                  ?.filter { (_, entry) ->
                    !entry.boundsInWindow.isEmpty && entry.boundsInWindow.contains(winPos)
                  }
                  ?.minByOrNull { (_, entry) ->
                    entry.boundsInWindow.width * entry.boundsInWindow.height
                  }
              }
            val updateSiblingDisplacements: (String?) -> Unit = { overKey ->
              val map = composeDropTargetsByVp[styleVp]
              if (map != null) {
                val sorted =
                  map.entries
                    .filter { !it.value.boundsInWindow.isEmpty }
                    .sortedWith(
                      compareBy<Map.Entry<String, ComposeDragDropNodeRef>> {
                          it.value.boundsInWindow.top
                        }
                        .thenBy { it.value.boundsInWindow.left }
                    )
                val activeIdx = sorted.indexOfFirst { it.key == targetKey }
                val overIdx = if (overKey != null) sorted.indexOfFirst { it.key == overKey } else -1
                for (i in sorted.indices) {
                  val entry = sorted[i].value
                  var dx = 0f
                  var dy = 0f
                  if (activeIdx >= 0 && overIdx >= 0 && overIdx != activeIdx && i != activeIdx) {
                    if (activeIdx < overIdx && i in (activeIdx + 1)..overIdx) {
                      dx = sorted[i - 1].value.boundsInWindow.left - entry.boundsInWindow.left
                      dy = sorted[i - 1].value.boundsInWindow.top - entry.boundsInWindow.top
                    } else if (activeIdx > overIdx && i in overIdx until activeIdx) {
                      dx = sorted[i + 1].value.boundsInWindow.left - entry.boundsInWindow.left
                      dy = sorted[i + 1].value.boundsInWindow.top - entry.boundsInWindow.top
                    }
                  }
                  entry.animateDisplacement.value = true
                  entry.displacementX.floatValue = dx
                  entry.displacementY.floatValue = dy
                }
              }
            }
            val resetSiblingDisplacements: () -> Unit = {
              composeDropTargetsByVp[styleVp]?.values?.forEach { entry ->
                entry.animateDisplacement.value = false
                entry.displacementX.floatValue = 0f
                entry.displacementY.floatValue = 0f
              }
            }
            val finishDrag: (Boolean) -> Unit = { performDrop ->
              val hit = hitTestDropTarget(pointerWindowPos)
              resetSiblingDisplacements()
              if (performDrop && hit != null) {
                hit.value.dispatchTrigger("onDrop", "onDrop")
              } else if (currentHoverTargetKey != null) {
                composeDropTargetsByVp[styleVp]
                  ?.get(currentHoverTargetKey!!)
                  ?.dispatchTrigger
                  ?.invoke("onDragLeave", "onDragLeave")
              }
              currentHoverTargetKey = null
              dragOffsetX.floatValue = 0f
              dragOffsetY.floatValue = 0f
              isBeingDragged.value = false
              nodeRef.dispatchTrigger("onDragEnd", if (performDrop) "onDragEnd" else "onDragCancel")
            }
            detectDragGestures(
              onDragStart = { startOffset ->
                dragOffsetX.floatValue = 0f
                dragOffsetY.floatValue = 0f
                isBeingDragged.value = true
                pointerWindowPos = nodeRef.positionInWindow + startOffset
                currentHoverTargetKey = null
                nodeRef.dispatchTrigger("onDragStart", "onDragStart")
                val initialHit = hitTestDropTarget(pointerWindowPos)
                if (initialHit != null) {
                  currentHoverTargetKey = initialHit.key
                  initialHit.value.dispatchTrigger("onDragEnter", "onDragEnter")
                }
                updateSiblingDisplacements(currentHoverTargetKey)
              },
              onDragEnd = { finishDrag(true) },
              onDragCancel = { finishDrag(false) },
              onDrag = { change, dragAmount ->
                change.consume()
                dragOffsetX.floatValue += dragAmount.x
                dragOffsetY.floatValue += dragAmount.y
                pointerWindowPos += dragAmount
                val hit = hitTestDropTarget(pointerWindowPos)
                val nextKey = hit?.key
                if (nextKey != currentHoverTargetKey) {
                  if (currentHoverTargetKey != null) {
                    composeDropTargetsByVp[styleVp]
                      ?.get(currentHoverTargetKey!!)
                      ?.dispatchTrigger
                      ?.invoke("onDragLeave", "onDragLeave")
                  }
                  currentHoverTargetKey = nextKey
                  if (hit != null) {
                    hit.value.dispatchTrigger("onDragEnter", "onDragEnter")
                  }
                  updateSiblingDisplacements(currentHoverTargetKey)
                }
                if (hit != null) {
                  hit.value.dispatchTrigger("onDragOver", "onDragOver")
                }
              },
            )
          }
        } else {
          Modifier
        }
      )

  if (isDraggable || hasDropAction) {
    val animatedDisplacementX by
      animateFloatAsState(
        targetValue = nodeRef.displacementX.floatValue,
        animationSpec = tween(durationMillis = if (nodeRef.animateDisplacement.value) 180 else 0),
        label = "dndDisplacementX",
      )
    val animatedDisplacementY by
      animateFloatAsState(
        targetValue = nodeRef.displacementY.floatValue,
        animationSpec = tween(durationMillis = if (nodeRef.animateDisplacement.value) 180 else 0),
        label = "dndDisplacementY",
      )
    dragDropVisualLayerModifier =
      (if (isBeingDragged.value) Modifier.zIndex(1000f) else Modifier).graphicsLayer {
        translationX =
          if (isBeingDragged.value) dragOffsetX.floatValue
          else if (nodeRef.animateDisplacement.value) animatedDisplacementX
          else nodeRef.displacementX.floatValue
        translationY =
          if (isBeingDragged.value) dragOffsetY.floatValue
          else if (nodeRef.animateDisplacement.value) animatedDisplacementY
          else nodeRef.displacementY.floatValue
        if (isBeingDragged.value) {
          scaleX = 1.02f
          scaleY = 1.02f
          shadowElevation = 12f
        }
      }
  }
  return dragDropPositionAndInputModifier to dragDropVisualLayerModifier
}

/** Default swipe distance (dp) when a node carries no `swipe-threshold-px` data attribute. */
internal const val SWIPE_DEFAULT_DISTANCE_DP = 48f

/** A fling at least this short (dp) still reads as a swipe when fast enough. */
internal const val SWIPE_MIN_FLING_DISTANCE_DP = 16f

/** Dominant-axis release velocity (dp/s) at which a short drag counts as a swipe. */
internal const val SWIPE_MIN_FLING_VELOCITY_DP_S = 300f

/** A pointer resting this long (ms) before lift has no release velocity. */
internal const val SWIPE_VELOCITY_STALE_MS = 100L

/**
 * Classifies a finished pointer drag as a swipe, shared with the web and iOS runtimes: the dominant
 * axis decides the direction, and the drag is a swipe when it travelled at least the threshold, or
 * at least [SWIPE_MIN_FLING_DISTANCE_DP] at [SWIPE_MIN_FLING_VELOCITY_DP_S] or faster along that
 * axis. Returns `""` when the drag is not a swipe.
 */
internal fun classifySwipeDirection(
  dxDp: Float,
  dyDp: Float,
  velocityXDp: Float,
  velocityYDp: Float,
  thresholdDp: Float?,
): String {
  val distThresh =
    if (thresholdDp != null && thresholdDp.isFinite() && thresholdDp > 0f) thresholdDp
    else SWIPE_DEFAULT_DISTANCE_DP
  val absDx = kotlin.math.abs(dxDp)
  val absDy = kotlin.math.abs(dyDp)
  val horizontal = absDx >= absDy
  val dist = if (horizontal) absDx else absDy
  val axisVelocity = kotlin.math.abs(if (horizontal) velocityXDp else velocityYDp)
  val isSwipe =
    dist > 0f &&
      (dist >= distThresh ||
        (dist >= SWIPE_MIN_FLING_DISTANCE_DP && axisVelocity >= SWIPE_MIN_FLING_VELOCITY_DP_S))
  if (!isSwipe) return ""
  return if (horizontal) {
    if (dxDp < 0f) "left" else "right"
  } else {
    if (dyDp < 0f) "up" else "down"
  }
}

@Composable
@NonRestartableComposable
internal fun Modifier.applyNodeGesturesAndInert(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  lean: Boolean,
  env: LeanRenderEnv?,
  renderFlags: Long,
  nodeType: ClientNodeType,
  effectiveLayoutDirection: androidx.compose.ui.unit.LayoutDirection,
  isInert: Boolean,
  dragXKey: String?,
  dragYKey: String?,
  committedDragX: androidx.compose.runtime.MutableFloatState?,
  committedDragY: androidx.compose.runtime.MutableFloatState?,
  liveDragTargetX: androidx.compose.runtime.MutableFloatState?,
  liveDragTargetY: androidx.compose.runtime.MutableFloatState?,
  hasDragStartAction: Boolean = false,
  hasDragEndAction: Boolean = false,
  dragAxis: Int = 0,
  physics: GesturePhysicsSpec? = null,
  hasTransformEndAction: Boolean = false,
  hasTapAction: Boolean,
  hasDoubleTapAction: Boolean,
  hasLongPressAction: Boolean,
  eagerTapAction: ClientAction?,
  navTarget: String?,
  linkNav: TypedLinkNavigation?,
  tapNodeId: String,
): Modifier {
  var layoutModifier = this
  if (isInert) {
    layoutModifier =
      layoutModifier
        .semantics { hideFromA11yCompat() }
        .focusProperties { canFocus = false }
        .pointerInput(Unit) {
          awaitPointerEventScope {
            while (true) {
              val event = awaitPointerEvent(PointerEventPass.Initial)
              event.changes.forEach { it.consume() }
            }
          }
        }
  } else {
    if (dragXKey != null || dragYKey != null || hasDragStartAction || hasDragEndAction) {
      val onStateChanged =
        if (lean && env != null) env.onStateChanged else LocalOnStateStoreChanged.current
      val density = LocalDensity.current.density
      val dragScope =
        env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
      val namespace = if (lean && env != null) env.activeNamespace else LocalActiveNamespace.current
      val activePath = if (lean && env != null) env.activePath else LocalActivePath.current
      val currentContext = if (lean && env != null) env.androidContext else LocalContext.current
      val engine = if (lean && env != null) env.engine else LocalEngine.current
      val isRtl = effectiveLayoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
      val reducedMotion = rememberSystemReducedMotion()
      val effectiveDragAxis =
        if (dragAxis != 0) {
          dragAxis
        } else if (hasDragEndAction && !hasDragStartAction) {
          val hasGeneric =
            node.findProtoAction(styleVp, "onDragEnd", viewportState = viewportState) != null ||
              node.findProtoAction(styleVp, "onSwipe", viewportState = viewportState) != null
          val hasHoriz =
            node.findProtoAction(styleVp, "onSwipeLeft", viewportState = viewportState) != null ||
              node.findProtoAction(styleVp, "onSwipeRight", viewportState = viewportState) != null
          val hasVert =
            node.findProtoAction(styleVp, "onSwipeUp", viewportState = viewportState) != null ||
              node.findProtoAction(styleVp, "onSwipeDown", viewportState = viewportState) != null
          when {
            !hasGeneric && hasHoriz && !hasVert && dragYKey == null -> 1
            !hasGeneric && hasVert && !hasHoriz && dragXKey == null -> 2
            else -> 0
          }
        } else {
          0
        }
      layoutModifier =
        layoutModifier.then(
          Modifier.pointerInput(
            node.handle,
            styleVp,
            dragXKey,
            dragYKey,
            hasDragStartAction,
            hasDragEndAction,
            effectiveDragAxis,
            isRtl,
            physics,
            reducedMotion,
          ) {
            var accumulatedDragX = 0f
            var accumulatedDragY = 0f
            var lastWrittenX = Float.NaN
            var lastWrittenY = Float.NaN
            var frameFlushScheduled = false
            var frameFlushJob: kotlinx.coroutines.Job? = null
            var startPosPx = Offset.Zero
            var currentPosPx = Offset.Zero
            var totalDxDp = 0f
            var totalDyDp = 0f
            var velocityXDp = 0f
            var velocityYDp = 0f
            var lastMoveUptimeMs = 0L
            // Gesture physics (STATE_SEMANTICS.md §31): the unbounded drag value, the release
            // spring in flight, and the snap index a release chose.
            var rawDragX = 0f
            var rawDragY = 0f
            var releaseJob: kotlinx.coroutines.Job? = null
            var releaseSnapIndex = -1
            var dimXDp = 0f
            var dimYDp = 0f
            val buildDragEvent: (Boolean) -> InteractionEvent = { includeSwipeDir ->
              val absDx = kotlin.math.abs(totalDxDp)
              val absDy = kotlin.math.abs(totalDyDp)
              val direction =
                if (!includeSwipeDir) {
                  ""
                } else {
                  classifySwipeDirection(
                    totalDxDp,
                    totalDyDp,
                    velocityXDp,
                    velocityYDp,
                    node.dataAttribute(styleVp, "swipe-threshold-px")?.toFloatOrNull(),
                  )
                }
              val fields =
                InteractionEvent.of(
                "x" to (currentPosPx.x / density).toDouble(),
                "y" to (currentPosPx.y / density).toDouble(),
                "startX" to (startPosPx.x / density).toDouble(),
                "startY" to (startPosPx.y / density).toDouble(),
                "endX" to (currentPosPx.x / density).toDouble(),
                "endY" to (currentPosPx.y / density).toDouble(),
                "dx" to totalDxDp.toDouble(),
                "dy" to totalDyDp.toDouble(),
                "velocityX" to velocityXDp.toDouble(),
                "velocityY" to velocityYDp.toDouble(),
                "direction" to direction,
                "swipe_distance" to kotlin.math.max(absDx, absDy).toDouble(),
                "is_rtl" to isRtl,
              )
              if (releaseSnapIndex >= 0) {
                InteractionEvent(fields.fields + ("snapIndex" to releaseSnapIndex.toDouble()))
              } else {
                fields
              }
            }
            // Release (§31.3): each keyed axis springs from its released value and velocity to the
            // snap point nearest its Material spline-decay projection, or back inside its bounds.
            // The snap index is written at once; the values once per frame.
            val settleRelease: () -> Unit = settle@{
              val spec = physics ?: return@settle
              if (!spec.settlesOnRelease) return@settle
              val moves = mutableListOf<ReleaseMove>()
              var snapIndex = -1
              // Fraction snap points resolve against the size measured at drag start (§31.3).
              val snapXs = spec.resolvedSnapX(dimXDp)
              val snapYs = spec.resolvedSnapY(dimYDp)
              fun axis(key: String?, from: Float, v: Float, pts: List<Float>, lo: Float?, hi: Float?, x: Boolean) {
                if (key.isNullOrEmpty()) return
                val t =
                  GesturePhysics.releaseTarget(
                    from.toDouble(),
                    v.toDouble(),
                    pts,
                    lo?.toDouble(),
                    hi?.toDouble(),
                  ) ?: return
                if (t.second >= 0 && (snapIndex < 0 || x || snapXs.isEmpty())) {
                  snapIndex = t.second
                }
                moves += ReleaseMove(key, from.toDouble(), t.first, v.toDouble())
              }
              axis(dragXKey, accumulatedDragX, velocityXDp, snapXs, spec.minX, spec.maxX, true)
              axis(dragYKey, accumulatedDragY, velocityYDp, snapYs, spec.minY, spec.maxY, false)
              releaseSnapIndex = snapIndex
              val trusted = viewportState.isTrusted
              val write: (String, Double) -> Unit = { key, value ->
                stateStore.writeGatedState(
                  key,
                  formatDragDp(quantizeDragDp(value.toFloat())),
                  StateWriteSource.LAYOUT_COMMAND,
                  trusted,
                )
              }
              val indexKey = spec.snapIndexKey
              if (snapIndex >= 0 && indexKey != null) {
                stateStore.writeGatedState(
                  indexKey,
                  snapIndex.toString(),
                  StateWriteSource.LAYOUT_COMMAND,
                  trusted,
                )
              }
              if (moves.isEmpty()) {
                onStateChanged?.invoke()
                return@settle
              }
              if (reducedMotion) {
                moves.forEach { write(it.key, it.to) }
                onStateChanged?.invoke()
                return@settle
              }
              val params = spec.releaseParams()
              releaseJob =
                dragScope.launch {
                  runReleaseSprings(moves, params, stateStore, write) { onStateChanged?.invoke() }
                }
            }
            val flushDragKeys: (Boolean) -> Unit = flush@{ force ->
              val qx = if (dragXKey != null) quantizeDragDp(accumulatedDragX) else Float.NaN
              val qy = if (dragYKey != null) quantizeDragDp(accumulatedDragY) else Float.NaN
              val writeX = !dragXKey.isNullOrEmpty() && (force || qx != lastWrittenX)
              val writeY = !dragYKey.isNullOrEmpty() && (force || qy != lastWrittenY)
              if (!writeX && !writeY) return@flush
              val trusted = viewportState.isTrusted
              if (writeX && writeY) {
                stateStore.beginBatch()
                try {
                  stateStore.writeGatedState(
                    dragXKey!!,
                    formatDragDp(qx),
                    StateWriteSource.LAYOUT_COMMAND,
                    trusted,
                  )
                  stateStore.writeGatedState(
                    dragYKey!!,
                    formatDragDp(qy),
                    StateWriteSource.LAYOUT_COMMAND,
                    trusted,
                  )
                } finally {
                  stateStore.commitBatch()
                }
                lastWrittenX = qx
                lastWrittenY = qy
                committedDragX?.let { it.floatValue = qx }
                committedDragY?.let { it.floatValue = qy }
              } else if (writeX) {
                stateStore.writeGatedState(
                  dragXKey!!,
                  formatDragDp(qx),
                  StateWriteSource.LAYOUT_COMMAND,
                  trusted,
                )
                lastWrittenX = qx
                committedDragX?.let { it.floatValue = qx }
              } else {
                stateStore.writeGatedState(
                  dragYKey!!,
                  formatDragDp(qy),
                  StateWriteSource.LAYOUT_COMMAND,
                  trusted,
                )
                lastWrittenY = qy
                committedDragY?.let { it.floatValue = qy }
              }
            }
            val handleDragStart: (Offset) -> Unit = { startOffset ->
              startPosPx = startOffset
              currentPosPx = startOffset
              totalDxDp = 0f
              totalDyDp = 0f
              velocityXDp = 0f
              velocityYDp = 0f
              lastMoveUptimeMs = android.os.SystemClock.uptimeMillis()
              releaseSnapIndex = -1
              // The node's laid-out size: the rubber band's dimension (§31.2).
              dimXDp = size.width / density
              dimYDp = size.height / density
              // A new touch catches a release spring in flight.
              releaseJob?.cancel()
              releaseJob = null
              if (dragXKey != null || dragYKey != null) {
                val trusted = viewportState.isTrusted
                val currentX =
                  if (dragXKey != null)
                    stateStore.getState(controlReadKey(dragXKey, trusted))?.toFloatOrNull() ?: 0f
                  else 0f
                val currentY =
                  if (dragYKey != null)
                    stateStore.getState(controlReadKey(dragYKey, trusted))?.toFloatOrNull() ?: 0f
                  else 0f
                accumulatedDragX = currentX
                accumulatedDragY = currentY
                rawDragX = currentX
                rawDragY = currentY
                lastWrittenX = quantizeDragDp(currentX)
                lastWrittenY = quantizeDragDp(currentY)
                committedDragX?.let { it.floatValue = lastWrittenX }
                committedDragY?.let { it.floatValue = lastWrittenY }
                liveDragTargetX?.let { it.floatValue = currentX }
                liveDragTargetY?.let { it.floatValue = currentY }
              }
              if (hasDragStartAction) {
                val startAction =
                  node.findProtoAction(styleVp, "onDragStart", viewportState = viewportState)
                if (startAction != null) {
                  handleProtoAction(
                    action = startAction,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = dragScope,
                    navigationListener = navigationListener,
                    layoutCache = layoutCache,
                    namespace = namespace,
                    context = currentContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    currentPath = activePath,
                    actionKey = "$tapNodeId:onDragStart",
                    event = buildDragEvent(false),
                  )
                }
              }
            }
            val handleDragCancel: () -> Unit = {
              if (dragXKey != null || dragYKey != null) {
                frameFlushScheduled = false
                frameFlushJob?.cancel()
                frameFlushJob = null
                flushDragKeys(true)
                liveDragTargetX?.let { it.floatValue = Float.NaN }
                liveDragTargetY?.let { it.floatValue = Float.NaN }
                committedDragX?.let { it.floatValue = Float.NaN }
                committedDragY?.let { it.floatValue = Float.NaN }
                onStateChanged?.invoke()
                // A cancelled drag still settles back inside its bounds, without a fling.
                velocityXDp = 0f
                velocityYDp = 0f
                settleRelease()
              }
            }
            val handleDragEnd: () -> Unit = {
              if (dragXKey != null || dragYKey != null) {
                frameFlushScheduled = false
                frameFlushJob?.cancel()
                frameFlushJob = null
                flushDragKeys(true)
                liveDragTargetX?.let { it.floatValue = Float.NaN }
                liveDragTargetY?.let { it.floatValue = Float.NaN }
                committedDragX?.let { it.floatValue = Float.NaN }
                committedDragY?.let { it.floatValue = Float.NaN }
                onStateChanged?.invoke()
              }
              // A pointer that rested before lifting has no release velocity.
              if (
                android.os.SystemClock.uptimeMillis() - lastMoveUptimeMs > SWIPE_VELOCITY_STALE_MS
              ) {
                velocityXDp = 0f
                velocityYDp = 0f
              }
              if (dragXKey != null || dragYKey != null) settleRelease()
              if (hasDragEndAction) {
                val ev = buildDragEvent(true)
                val endAction =
                  node.findProtoAction(styleVp, "onDragEnd", viewportState = viewportState)
                if (endAction != null) {
                  handleProtoAction(
                    action = endAction,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = dragScope,
                    navigationListener = navigationListener,
                    layoutCache = layoutCache,
                    namespace = namespace,
                    context = currentContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    currentPath = activePath,
                    actionKey = "$tapNodeId:onDragEnd",
                    event = ev,
                  )
                }
                val direction = ev.fields["direction"] as? String ?: ""
                if (direction.isNotEmpty()) {
                  val swipeAction =
                    node.findProtoAction(styleVp, "onSwipe", viewportState = viewportState)
                  if (swipeAction != null) {
                    handleProtoAction(
                      action = swipeAction,
                      stateStore = stateStore,
                      viewportState = viewportState,
                      scope = dragScope,
                      navigationListener = navigationListener,
                      layoutCache = layoutCache,
                      namespace = namespace,
                      context = currentContext,
                      onStateChanged = onStateChanged,
                      engine = engine,
                      currentPath = activePath,
                      actionKey = "$tapNodeId:onSwipe",
                      event = ev,
                    )
                  }
                  val dirTrigger =
                    when (direction) {
                      "left" -> "onSwipeLeft"
                      "right" -> "onSwipeRight"
                      "up" -> "onSwipeUp"
                      "down" -> "onSwipeDown"
                      else -> null
                    }
                  val dirAction =
                    if (dirTrigger != null)
                      node.findProtoAction(styleVp, dirTrigger, viewportState = viewportState)
                    else null
                  if (dirAction != null && dirTrigger != null) {
                    handleProtoAction(
                      action = dirAction,
                      stateStore = stateStore,
                      viewportState = viewportState,
                      scope = dragScope,
                      navigationListener = navigationListener,
                      layoutCache = layoutCache,
                      namespace = namespace,
                      context = currentContext,
                      onStateChanged = onStateChanged,
                      engine = engine,
                      currentPath = activePath,
                      actionKey = "$tapNodeId:$dirTrigger",
                      event = ev,
                    )
                  }
                }
              }
            }
            val handleDragDelta:
              (androidx.compose.ui.input.pointer.PointerInputChange, Float, Float) -> Unit =
              { change, dragAmountX, dragAmountY ->
                change.consume()
                currentPosPx = change.position
                val stepDxDp = dragAmountX / density
                val stepDyDp = dragAmountY / density
                totalDxDp += stepDxDp
                totalDyDp += stepDyDp
                val dtMs = (change.uptimeMillis - change.previousUptimeMillis).coerceAtLeast(1L)
                lastMoveUptimeMs = change.uptimeMillis
                val instVx = (stepDxDp / dtMs.toFloat()) * 1000f
                val instVy = (stepDyDp / dtMs.toFloat()) * 1000f
                velocityXDp = if (velocityXDp == 0f) instVx else velocityXDp * 0.4f + instVx * 0.6f
                velocityYDp = if (velocityYDp == 0f) instVy else velocityYDp * 0.4f + instVy * 0.6f
                if (dragXKey != null || dragYKey != null) {
                  val spec = physics
                  if (spec != null && spec.hasBounds) {
                    rawDragX += stepDxDp
                    rawDragY += stepDyDp
                    accumulatedDragX =
                      GesturePhysics.applyBounds(
                          rawDragX.toDouble(),
                          spec.minX?.toDouble(),
                          spec.maxX?.toDouble(),
                          spec.behavior,
                          spec.coefficient?.toDouble(),
                          dimension = dimXDp.toDouble(),
                        )
                        .toFloat()
                    accumulatedDragY =
                      GesturePhysics.applyBounds(
                          rawDragY.toDouble(),
                          spec.minY?.toDouble(),
                          spec.maxY?.toDouble(),
                          spec.behavior,
                          spec.coefficient?.toDouble(),
                          dimension = dimYDp.toDouble(),
                        )
                        .toFloat()
                  } else {
                    accumulatedDragX += stepDxDp
                    accumulatedDragY += stepDyDp
                  }
                  liveDragTargetX?.let { it.floatValue = accumulatedDragX }
                  liveDragTargetY?.let { it.floatValue = accumulatedDragY }
                  if (!frameFlushScheduled) {
                    frameFlushScheduled = true
                    frameFlushJob = dragScope.launch {
                      if (coroutineContext[androidx.compose.runtime.MonotonicFrameClock] != null) {
                        androidx.compose.runtime.withFrameNanos {}
                      } else {
                        kotlinx.coroutines.yield()
                      }
                      if (frameFlushScheduled) {
                        frameFlushScheduled = false
                        flushDragKeys(false)
                      }
                    }
                  }
                }
              }
            when (effectiveDragAxis) {
              1 ->
                detectHorizontalDragGestures(
                  onDragStart = handleDragStart,
                  onDragCancel = handleDragCancel,
                  onDragEnd = handleDragEnd,
                  onHorizontalDrag = { change, dragAmount ->
                    handleDragDelta(change, dragAmount, 0f)
                  },
                )
              2 ->
                detectVerticalDragGestures(
                  onDragStart = handleDragStart,
                  onDragCancel = handleDragCancel,
                  onDragEnd = handleDragEnd,
                  onVerticalDrag = { change, dragAmount ->
                    handleDragDelta(change, 0f, dragAmount)
                  },
                )
              else ->
                detectDragGestures(
                  onDragStart = handleDragStart,
                  onDragCancel = handleDragCancel,
                  onDragEnd = handleDragEnd,
                  onDrag = { change, dragAmount ->
                    handleDragDelta(change, dragAmount.x, dragAmount.y)
                  },
                )
            }
          }
        )
    }

    val pinchSpec =
      (physics ?: if (hasTransformEndAction) GesturePhysicsSpec() else null)?.takeIf {
        it.scaleKey != null || it.rotationKey != null || hasTransformEndAction
      }
    if (pinchSpec != null) {
      val onStateChanged =
        if (lean && env != null) env.onStateChanged else LocalOnStateStoreChanged.current
      val pinchScope =
        env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
      val namespace = if (lean && env != null) env.activeNamespace else LocalActiveNamespace.current
      val activePath = if (lean && env != null) env.activePath else LocalActivePath.current
      val currentContext = if (lean && env != null) env.androidContext else LocalContext.current
      val engine = if (lean && env != null) env.engine else LocalEngine.current
      val reducedMotion = rememberSystemReducedMotion()
      layoutModifier =
        layoutModifier.then(
          Modifier.pointerInput(node.handle, styleVp, pinchSpec, reducedMotion) {
            // Pinch and rotate (STATE_SEMANTICS.md §31.4): only while two or more fingers are
            // down, so a one-finger drag on the same node keeps working; the scale multiplies the
            // key's value at the second touch, and the rotation adds degrees. Past a limit the
            // value rubber-bands (or clamps); when the fingers lift it springs back inside, and
            // `onPinchEnd` / `onRotateEnd` run once.
            val trusted = viewportState.isTrusted
            var settleJob: kotlinx.coroutines.Job? = null
            fun read(key: String?, fallback: Double): Double =
              key?.let { stateStore.getState(controlReadKey(it, trusted))?.toDoubleOrNull() }
                ?: fallback
            fun writeScale(key: String, s: Double) =
              stateStore.writeGatedState(
                key,
                formatDragDp(kotlin.math.round(s.toFloat() * 1000f) / 1000f),
                StateWriteSource.LAYOUT_COMMAND,
                trusted,
              )
            fun writeRotation(key: String, d: Double) =
              stateStore.writeGatedState(
                key,
                formatDragDp(quantizeDragDp(d.toFloat())),
                StateWriteSource.LAYOUT_COMMAND,
                trusted,
              )
            awaitEachGesture {
              awaitFirstDown(requireUnconsumed = false)
              var startScale = Double.NaN
              var startRotation = 0.0
              var zoom = 1.0
              var rotation = 0.0
              var focal = androidx.compose.ui.geometry.Offset.Zero
              while (true) {
                val event = awaitPointerEvent()
                // Lifting one of two fingers ends nothing: the gesture ends when the last
                // pointer lifts (§31.4), and the focal point stays where both fingers left it.
                if (event.changes.count { it.pressed } < 2) {
                  if (event.changes.none { it.pressed }) break
                  continue
                }
                if (startScale.isNaN()) {
                  settleJob?.cancel()
                  startScale = read(pinchSpec.scaleKey, 1.0)
                  startRotation = read(pinchSpec.rotationKey, 0.0)
                }
                zoom *= event.calculateZoom().toDouble()
                rotation += event.calculateRotation().toDouble()
                focal = event.calculateCentroid(useCurrent = true)
                pinchSpec.scaleKey?.let {
                  writeScale(
                    it,
                    GesturePhysics.boundedScale(
                      startScale,
                      zoom,
                      pinchSpec.minScale?.toDouble(),
                      pinchSpec.maxScale?.toDouble(),
                      pinchSpec.transformBehavior,
                    ),
                  )
                }
                pinchSpec.rotationKey?.let {
                  writeRotation(
                    it,
                    GesturePhysics.boundedRotation(
                      startRotation,
                      rotation,
                      pinchSpec.minRotation?.toDouble(),
                      pinchSpec.maxRotation?.toDouble(),
                      pinchSpec.transformBehavior,
                    ),
                  )
                }
                onStateChanged?.invoke()
                event.changes.forEach { if (it.positionChanged()) it.consume() }
              }
              if (startScale.isNaN()) return@awaitEachGesture
              // The last pointer lifted: spring back inside the limits, then report once,
              // `onPinchEnd` before `onRotateEnd`.
              val moves = mutableListOf<ReleaseMove>()
              fun settle(key: String?, fallback: Double, lo: Float?, hi: Float?): Double {
                val from = read(key, fallback)
                val to =
                  GesturePhysics.transformSettleTarget(from, lo?.toDouble(), hi?.toDouble())
                    ?: return from
                if (key != null) moves += ReleaseMove(key, from, to, 0.0)
                return to
              }
              val scale = settle(pinchSpec.scaleKey, 1.0, pinchSpec.minScale, pinchSpec.maxScale)
              val angle =
                settle(pinchSpec.rotationKey, 0.0, pinchSpec.minRotation, pinchSpec.maxRotation)
              if (moves.isNotEmpty()) {
                val write: (String, Double) -> Unit = { key, v ->
                  if (key == pinchSpec.scaleKey) writeScale(key, v) else writeRotation(key, v)
                }
                if (reducedMotion) {
                  moves.forEach { write(it.key, it.to) }
                  onStateChanged?.invoke()
                } else {
                  settleJob =
                    pinchScope.launch {
                      runReleaseSprings(moves, pinchSpec.releaseParams(), stateStore, write) {
                        onStateChanged?.invoke()
                      }
                    }
                }
              }
              if (hasTransformEndAction) {
                val fields =
                  mapOf(
                    "scale" to scale,
                    "rotation" to angle,
                    "focalX" to kotlin.math.round(focal.x / density).toDouble(),
                    "focalY" to kotlin.math.round(focal.y / density).toDouble(),
                  )
                for (trigger in listOf("onPinchEnd", "onRotateEnd")) {
                  val action =
                    node.findProtoAction(styleVp, trigger, viewportState = viewportState) ?: continue
                  handleProtoAction(
                    action = action,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = pinchScope,
                    navigationListener = navigationListener,
                    layoutCache = layoutCache,
                    namespace = namespace,
                    context = currentContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    currentPath = activePath,
                    actionKey = "$tapNodeId:$trigger",
                    event = InteractionEvent(fields + ("type" to trigger)),
                  )
                }
              }
            }
          }
        )
    }

    if (
      hasTapAction ||
        hasDoubleTapAction ||
        hasLongPressAction ||
        navTarget != null ||
        linkNav != null
    ) {
      val coroutineScope =
        env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
      val namespace = if (lean && env != null) env.activeNamespace else LocalActiveNamespace.current
      val activePath = if (lean && env != null) env.activePath else LocalActivePath.current
      val onStateChanged =
        if (lean && env != null) env.onStateChanged else LocalOnStateStoreChanged.current
      val currentContext = if (lean && env != null) env.androidContext else LocalContext.current
      val engine = if (lean && env != null) env.engine else LocalEngine.current
      val prefetchCoordinator =
        if (lean && env != null) env.prefetchCoordinator else LocalPrefetchCoordinator.current
      val hitSlopInsets = node.hitSlopInsets(styleVp, viewportState)
      val tapPointerModifier =
        Modifier.pointerInput(
          node.handle,
          styleVp,
          hasTapAction,
          hasDoubleTapAction,
          hasLongPressAction,
          navTarget,
          linkNav,
        ) {
          detectTapGestures(
            onPress = {
              val prefetchJob =
                startNodePressPrefetch(
                  linkNav = linkNav,
                  navTarget = navTarget,
                  scope = coroutineScope,
                  prefetchCoordinator = prefetchCoordinator,
                  stateStore = stateStore,
                  layoutCache = layoutCache,
                )
              val released = tryAwaitRelease()
              if (!released) {
                prefetchJob?.cancel()
              }
            },
            onTap =
              if (hasTapAction || linkNav != null) {
                { offset ->
                  // Shared with the flat host view (FlatNodeActions.click).
                  performNodeTap(
                    node = node,
                    vp = styleVp,
                    tapNodeId = tapNodeId,
                    hasTapAction = hasTapAction,
                    eagerTapAction = eagerTapAction,
                    linkNav = linkNav,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = coroutineScope,
                    navigationListener = navigationListener,
                    layoutCache = layoutCache,
                    namespace = namespace,
                    context = currentContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    currentPath = activePath,
                    event = tapEvent(offset, density),
                  )
                }
              } else {
                null
              },
            onDoubleTap =
              if (hasDoubleTapAction) {
                { offset ->
                  val doubleTapAction = node.findProtoAction(styleVp, "onDoubleTap", "onDblClick")
                  if (doubleTapAction != null) {
                    val doubleTapTelemetry =
                      com.google.aetherux.adapter.Telemetry.logInteraction(
                        tapNodeId,
                        "DOUBLE_TAP",
                        node.telemetryMetadata(styleVp),
                        node.loggingPayload(styleVp),
                      )
                    handleProtoAction(
                      action = doubleTapAction,
                      stateStore = stateStore,
                      viewportState = viewportState,
                      scope = coroutineScope,
                      navigationListener = navigationListener,
                      layoutCache = layoutCache,
                      namespace = namespace,
                      context = currentContext,
                      onStateChanged = onStateChanged,
                      engine = engine,
                      currentPath = activePath,
                      actionKey = "$tapNodeId:onDoubleTap",
                      event = tapEvent(offset, density),
                      telemetry = doubleTapTelemetry,
                    )
                  }
                }
              } else {
                null
              },
            onLongPress =
              if (hasLongPressAction) {
                { offset ->
                  // Shared with the flat host view (FlatNodeActions.longClick).
                  performNodeLongPress(
                    node = node,
                    vp = styleVp,
                    tapNodeId = tapNodeId,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = coroutineScope,
                    navigationListener = navigationListener,
                    layoutCache = layoutCache,
                    namespace = namespace,
                    context = currentContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    currentPath = activePath,
                    event = tapEvent(offset, density),
                  )
                }
              } else {
                null
              },
          )
        }
      layoutModifier =
        layoutModifier.aetherHitSlop(hitSlopInsets, effectiveLayoutDirection, tapPointerModifier)
      // Raw gestures expose nothing to accessibility services, so TalkBack could neither find nor
      // activate the node. Expose it as `clickable` would: one merged node with click (and long
      // click) actions that run what a touch runs. Controls that bring their own semantics keep
      // theirs.
      if (
        (hasTapAction || linkNav != null || hasLongPressAction) && nodeType !in SELF_SEMANTIC_TYPES
      ) {
        val explicitRole =
          (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L && node.a11yRole(styleVp).isNotBlank()
        val a11yDensity = LocalDensity.current.density
        layoutModifier =
          layoutModifier.semantics(mergeDescendants = true) {
            if (!explicitRole) {
              if (linkNav != null) {
                aetherRoleDescription = "link"
              } else {
                role = Role.Button
              }
            }
            if (hasTapAction || linkNav != null) {
              onClick {
                performNodeTap(
                  node = node,
                  vp = styleVp,
                  tapNodeId = tapNodeId,
                  hasTapAction = hasTapAction,
                  eagerTapAction = eagerTapAction,
                  linkNav = linkNav,
                  stateStore = stateStore,
                  viewportState = viewportState,
                  scope = coroutineScope,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = namespace,
                  context = currentContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  currentPath = activePath,
                  event = tapEvent(Offset.Zero, a11yDensity),
                )
                true
              }
            }
            if (hasLongPressAction) {
              onLongClick {
                performNodeLongPress(
                  node = node,
                  vp = styleVp,
                  tapNodeId = tapNodeId,
                  stateStore = stateStore,
                  viewportState = viewportState,
                  scope = coroutineScope,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = namespace,
                  context = currentContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  currentPath = activePath,
                  event = tapEvent(Offset.Zero, a11yDensity),
                )
                true
              }
            }
          }
      }
    }
  }
  return layoutModifier
}
