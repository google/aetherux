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

import android.os.Build
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.animateColor
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.repeatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.parseColor

/**
 * The Compose easing of an animation curve (STATE_SEMANTICS.md §17.2). Keywords have their CSS
 * definitions, as on the web and iOS (`ease-in-out` is (0.42, 0, 0.58, 1), not Material's
 * `FastOutSlowInEasing`); `cubic-bezier(x1, y1, x2, y2)` is honored; anything else is
 * `ease-in-out`. Parsing is [TransitionMath.parseCurve], which mirrors `core/src/transitions.rs`.
 */
internal fun resolveComposeEasing(curve: String?): androidx.compose.animation.core.Easing {
  val p = TransitionMath.parseCurve(curve)
  if (p[0] == 0f && p[1] == 0f && p[2] == 1f && p[3] == 1f) {
    return androidx.compose.animation.core.LinearEasing
  }
  return androidx.compose.animation.core.Easing { t -> TransitionMath.sample(p, t) }
}

/**
 * Emits [PressInteraction]s into [interactionSource] for every pointer press on this node so that
 * `collectIsPressedAsState()` reflects the typed `active_style`. Events are only observed, never
 * consumed, so the node's `detectTapGestures` handler (and any scrolling parent) keeps working.
 */
fun Modifier.observePressInteractions(interactionSource: MutableInteractionSource): Modifier =
  this.pointerInput(interactionSource) {
    awaitEachGesture {
      val down = awaitFirstDown(requireUnconsumed = false)
      val press = PressInteraction.Press(down.position)
      // `emit` is a suspending call that is not allowed inside the restricted pointer scope.
      interactionSource.tryEmit(press)
      try {
        val up = waitForUpOrCancellation()
        interactionSource.tryEmit(
          if (up != null) PressInteraction.Release(press) else PressInteraction.Cancel(press)
        )
      } catch (c: kotlinx.coroutines.CancellationException) {
        interactionSource.tryEmit(PressInteraction.Cancel(press))
        throw c
      }
    }
  }

internal class NodeKeyframeAnimationStates(
  val alpha: State<Float>? = null,
  val scaleX: State<Float>? = null,
  val scaleY: State<Float>? = null,
  val rotationZ: State<Float>? = null,
  val translationX: State<Float>? = null,
  val translationY: State<Float>? = null,
  val bgColor: State<Color>? = null,
) {
  val hasTransformOrAlpha: Boolean
    get() =
      alpha != null ||
        scaleX != null ||
        scaleY != null ||
        rotationZ != null ||
        translationX != null ||
        translationY != null
}

internal fun resolveKeyframeStopColor(
  stop: TypedKeyframeStop,
  viewportState: AetherHostState? = null,
): Color =
  when {
    stop.hasColorValueTokenKey ->
      resolveTokenKeyToColor(stop.colorValueTokenKey, viewportState)
        ?: if (stop.hasColorValueArgb) {
          Color(stop.colorValueArgb.toLong() and 0xFFFFFFFFL)
        } else {
          parseColor(stop.rawValue)
        }
    stop.hasColorValueArgb -> Color(stop.colorValueArgb.toLong() and 0xFFFFFFFFL)
    else -> parseColor(stop.rawValue)
  }

@Composable
private fun animateKeyframeTrackFloat(
  infiniteTransition: androidx.compose.animation.core.InfiniteTransition,
  finiteIterations: Int?,
  finiteStarted: Boolean,
  initialValue: Float,
  targetValue: Float,
  keyframeSpec: androidx.compose.animation.core.KeyframesSpec<Float>,
  repeatMode: RepeatMode,
  label: String,
): State<Float> =
  if (finiteIterations != null) {
    animateFloatAsState(
      targetValue = if (finiteStarted) targetValue else initialValue,
      animationSpec =
        repeatable(
          iterations = finiteIterations,
          animation = keyframeSpec,
          repeatMode = repeatMode,
        ),
      label = label,
    )
  } else {
    infiniteTransition.animateFloat(
      initialValue = initialValue,
      targetValue = targetValue,
      animationSpec = infiniteRepeatable(animation = keyframeSpec, repeatMode = repeatMode),
      label = label,
    )
  }

@Composable
private fun animateKeyframeTrackColor(
  infiniteTransition: androidx.compose.animation.core.InfiniteTransition,
  finiteIterations: Int?,
  finiteStarted: Boolean,
  initialValue: Color,
  targetValue: Color,
  keyframeSpec: androidx.compose.animation.core.KeyframesSpec<Color>,
  repeatMode: RepeatMode,
  label: String,
): State<Color> =
  if (finiteIterations != null) {
    animateColorAsState(
      targetValue = if (finiteStarted) targetValue else initialValue,
      animationSpec =
        repeatable(
          iterations = finiteIterations,
          animation = keyframeSpec,
          repeatMode = repeatMode,
        ),
      label = label,
    )
  } else {
    infiniteTransition.animateColor(
      initialValue = initialValue,
      targetValue = targetValue,
      animationSpec = infiniteRepeatable(animation = keyframeSpec, repeatMode = repeatMode),
      label = label,
    )
  }

@Composable
internal fun rememberNodeKeyframeAnimationStates(
  node: UpbNode,
  vp: Long = LocalViewportHandle.current,
  viewportState: AetherHostState? = null,
): NodeKeyframeAnimationStates? {
  val anim = node.animationVal(vp, viewportState) ?: return null
  if (anim.tracksCount == 0 || anim.triggerStateKey.isNotEmpty()) return null
  // Declarative transition tracks are not keyframe animations (STATE_SEMANTICS.md §17): they
  // are run by `rememberNodeTransitionStates`. Looping them here played an entrance
  // transition forever.
  val keyframeTracks = anim.tracksList.filter { !it.isTransition }
  if (keyframeTracks.isEmpty()) return null

  val durationMs = if (anim.durationMs > 0) anim.durationMs else 1000
  val repeatMode =
    if (
      anim.direction == AnimationDirection.ANIMATION_DIRECTION_ALTERNATE ||
        anim.direction == AnimationDirection.ANIMATION_DIRECTION_ALTERNATE_REVERSE
    ) {
      RepeatMode.Reverse
    } else {
      RepeatMode.Restart
    }
  val finiteIterations: Int? =
    when {
      anim.repeatMode == 1 -> 1
      anim.repeatMode == 2 || anim.repeatCount < 0 -> null
      anim.repeatMode == 3 || anim.repeatCount > 0 -> maxOf(anim.repeatCount, 1)
      else -> null
    }
  val easing = resolveComposeEasing(anim.curve)

  val infiniteTransition = rememberInfiniteTransition(label = "anim_${anim.name}")
  var finiteStarted by remember(node.handle, anim.name) { mutableStateOf(false) }
  if (finiteIterations != null) {
    LaunchedEffect(node.handle, anim.name) { finiteStarted = true }
  }

  // Store `State<Float>` / `State<Color>` handles without reading `.value` during Composition so
  // that 60/120fps animation frames only invalidate the Draw phase (`graphicsLayer` /
  // `drawBehind`).
  var animatedAlphaState: State<Float>? = null
  var animatedScaleXState: State<Float>? = null
  var animatedScaleYState: State<Float>? = null
  var animatedRotationZState: State<Float>? = null
  var animatedTranslationXState: State<Float>? = null
  var animatedTranslationYState: State<Float>? = null
  var animatedBgColorState: State<Color>? = null

  for (track in keyframeTracks) {
    val stops = track.stopsList
    if (stops.isEmpty()) continue

    when (track.property) {
      AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.toFloatOrNull() ?: 1.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.toFloatOrNull() ?: 1.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.toFloatOrNull() ?: 1.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        animatedAlphaState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_opacity",
          )
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_SCALE -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.toFloatOrNull() ?: 1.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.toFloatOrNull() ?: 1.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.toFloatOrNull() ?: 1.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        val animState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_scale",
          )
        animatedScaleXState = animState
        animatedScaleYState = animState
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_X,
      AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.toFloatOrNull() ?: 1.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.toFloatOrNull() ?: 1.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.toFloatOrNull() ?: 1.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        val animState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_${track.property.name.lowercase()}",
          )
        if (track.property == AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_X) {
          animatedScaleXState = animState
        } else {
          animatedScaleYState = animState
        }
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.toFloatOrNull() ?: 0.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.toFloatOrNull() ?: 360.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.toFloatOrNull() ?: 0.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        animatedRotationZState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_rotation",
          )
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_Y -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        animatedTranslationYState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_translation_y",
          )
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_X -> {
        val initialVal =
          if (stops.first().hasFloatValue) {
            stops.first().floatValue
          } else {
            stops.first().rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
          }
        val targetVal =
          if (stops.last().hasFloatValue) {
            stops.last().floatValue
          } else {
            stops.last().rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
          }
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val stopVal =
              if (stop.hasFloatValue) {
                stop.floatValue
              } else {
                stop.rawValue.replace("px", "").replace("%", "").toFloatOrNull() ?: 0.0f
              }
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            stopVal at stopTimeMs using easing
          }
        }
        animatedTranslationXState =
          animateKeyframeTrackFloat(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialVal,
            targetValue = targetVal,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_translation_x",
          )
      }
      AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR -> {
        val initialColor = resolveKeyframeStopColor(stops.first(), viewportState)
        val targetColor = resolveKeyframeStopColor(stops.last(), viewportState)
        val spec = keyframes {
          this.durationMillis = durationMs
          for (stop in stops) {
            val c = resolveKeyframeStopColor(stop, viewportState)
            val stopTimeMs = (stop.offset * durationMs).toInt().coerceIn(0, durationMs)
            c at stopTimeMs using easing
          }
        }
        animatedBgColorState =
          animateKeyframeTrackColor(
            infiniteTransition = infiniteTransition,
            finiteIterations = finiteIterations,
            finiteStarted = finiteStarted,
            initialValue = initialColor,
            targetValue = targetColor,
            keyframeSpec = spec,
            repeatMode = repeatMode,
            label = "track_bg_color",
          )
      }
      else -> {}
    }
  }

  if (
    animatedAlphaState == null &&
      animatedScaleXState == null &&
      animatedScaleYState == null &&
      animatedRotationZState == null &&
      animatedTranslationXState == null &&
      animatedTranslationYState == null &&
      animatedBgColorState == null
  ) {
    return null
  }
  return NodeKeyframeAnimationStates(
    alpha = animatedAlphaState,
    scaleX = animatedScaleXState,
    scaleY = animatedScaleYState,
    rotationZ = animatedRotationZState,
    translationX = animatedTranslationXState,
    translationY = animatedTranslationYState,
    bgColor = animatedBgColorState,
  )
}

@Composable
fun applyNodeAnimation(
  node: UpbNode,
  modifier: Modifier,
  vp: Long = LocalViewportHandle.current,
  viewportState: AetherHostState? = null,
): Modifier {
  val states = rememberNodeKeyframeAnimationStates(node, vp, viewportState) ?: return modifier
  var res = modifier
  val bgColorState = states.bgColor
  if (bgColorState != null) {
    res = res.drawBehind { drawRect(bgColorState.value) }
  }
  if (states.hasTransformOrAlpha) {
    res = res.graphicsLayer {
      states.alpha?.let { alpha = it.value }
      states.scaleX?.let { scaleX = it.value }
      states.scaleY?.let { scaleY = it.value }
      states.rotationZ?.let { rotationZ = it.value }
      states.translationX?.let { translationX = it.value * density }
      states.translationY?.let { translationY = it.value * density }
    }
  }
  return res
}

internal fun UpbNode.isVerticallyScrollableStack(
  vp: Long,
  renderFlags: Long,
  nodeType: ClientNodeType,
  lean: Boolean = PerfFlags.leanComposeNode,
): Boolean {
  if (nodeType != ClientNodeType.STACK) return false
  if (isHorizontalStack(vp, renderFlags, lean)) return false
  val hasLayoutStyle = (renderFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) != 0L
  return hasLayoutStyle && (overflowYVal(vp) in 3..4 || overflowVal(vp) in 3..4)
}

private fun UpbNode.isHorizontalStack(vp: Long, renderFlags: Long, lean: Boolean): Boolean =
  if (lean) {
    (renderFlags and RENDER_FLAG_IS_HORIZONTAL_STACK) != 0L
  } else {
    (renderFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L && directionStr(vp) == "horizontal"
  }

/** Whether the node is a row that scrolls its items sideways (`overflow-x: auto` or `scroll`). */
internal fun UpbNode.isHorizontallyScrollableRow(
  vp: Long,
  renderFlags: Long,
  lean: Boolean = PerfFlags.leanComposeNode,
): Boolean {
  if ((renderFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) == 0L) return false
  if (!isHorizontalStack(vp, renderFlags, lean) || flexWrapVal(vp)) return false
  val overflowX = overflowXVal(vp)
  return (if (overflowX != 0) overflowX else overflowVal(vp)) in 3..4
}

/** Whether the node is a stack that scrolls its own content, which applies its padding inside. */
internal fun UpbNode.isScrollableStack(
  vp: Long,
  renderFlags: Long,
  nodeType: ClientNodeType,
  lean: Boolean = PerfFlags.leanComposeNode,
): Boolean =
  nodeType == ClientNodeType.STACK &&
    (isVerticallyScrollableStack(vp, renderFlags, nodeType, lean) ||
      isHorizontallyScrollableRow(vp, renderFlags, lean))

internal fun buildLeanVisualModifier(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  baseModifier: Modifier,
  nodeType: ClientNodeType,
  rawParentHandle: Long,
  env: LeanRenderEnv,
): Modifier {
  val viewportState = env.viewportState
  val colorScheme = env.colorScheme
  val merged = PerfFlags.mergedModifiers
  val hasSemanticsExtras = (renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L
  val effectiveLayoutDirection =
    (if (hasSemanticsExtras) node.layoutDirectionVal(styleVp) else null) ?: env.layoutDirection

  val hasRadius = (renderFlags and RENDER_FLAG_STYLE_RADIUS) != 0L
  // Merged path: paint values shared per paint facet id (null when the node has none).
  val paint =
    if (merged) leanPaintEntry(node, styleVp, renderFlags, env, effectiveLayoutDirection) else null
  val (shape, hasRoundedCorners) =
    if (paint != null) {
      paint.shape to paint.hasRoundedCorners
    } else {
      resolveNodeCornerShape(
        node = node,
        styleVp = styleVp,
        viewportState = viewportState,
        hasRadius = hasRadius,
        interactionCornerRadius = null,
        effectiveLayoutDirection = effectiveLayoutDirection,
      )
    }

  val mirrorScaleX =
    if (
      hasSemanticsExtras &&
        node.mirrorInRtlVal(styleVp) &&
        effectiveLayoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
    ) {
      -1.0f
    } else {
      1.0f
    }

  val outerLayerModifier: Modifier =
    if (
      (renderFlags and (RENDER_FLAG_HAS_OPACITY or RENDER_FLAG_STYLE_TRANSFORM)) != 0L ||
        mirrorScaleX != 1.0f
    ) {
      val rawOpacity =
        if ((renderFlags and RENDER_FLAG_HAS_OPACITY) != 0L) node.opacityVal(styleVp) ?: 1.0f
        else 1.0f
      val typedTransform =
        if ((renderFlags and RENDER_FLAG_STYLE_TRANSFORM) != 0L) {
          if (merged) node.transformVal(styleVp, viewportState, renderFlags)
          else node.transformVal(styleVp, viewportState)
        } else {
          null
        }
      val baseScaleX = (typedTransform?.scaleX ?: 1.0f) * mirrorScaleX
      val baseScaleY = typedTransform?.scaleY ?: 1.0f
      val baseRotZ = typedTransform?.rotateDeg ?: 0f
      val layerTxDp = typedTransform?.translateXDp?.value ?: 0f
      val layerTyDp = typedTransform?.translateYDp?.value ?: 0f
      val layerTxFraction = typedTransform?.translateXFraction ?: 0f
      val layerTyFraction = typedTransform?.translateYFraction ?: 0f
      val baseSkewX = typedTransform?.skewXDeg ?: 0f
      val baseSkewY = typedTransform?.skewYDeg ?: 0f
      val parsedTransformOrigin = parseTransformOrigin(node.transformOriginStr(styleVp))
      val gfxMod =
        if (
          rawOpacity != 1.0f ||
            baseScaleX != 1.0f ||
            baseScaleY != 1.0f ||
            baseRotZ != 0f ||
            layerTxDp != 0f ||
            layerTyDp != 0f ||
            layerTxFraction != 0f ||
            layerTyFraction != 0f
        ) {
          Modifier.graphicsLayer {
            alpha = rawOpacity
            transformOrigin = parsedTransformOrigin.resolve(size.width, size.height, density)
            scaleX = baseScaleX
            scaleY = baseScaleY
            if (baseRotZ != 0f) rotationZ = baseRotZ
            // A percentage translate is a fraction of the layer's own size (CSS `translate(-50%)`).
            if (layerTxDp != 0f || layerTxFraction != 0f) {
              translationX = layerTxDp * density + layerTxFraction * size.width
            }
            if (layerTyDp != 0f || layerTyFraction != 0f) {
              translationY = layerTyDp * density + layerTyFraction * size.height
            }
          }
        } else {
          Modifier
        }
      gfxMod.aetherSkew(baseSkewX, baseSkewY, parsedTransformOrigin)
    } else {
      Modifier
    }

  val containingBlock = node.flexContainingBlock(styleVp, renderFlags, baseModifier)
  val isButtonNode =
    nodeType == ClientNodeType.BUTTON ||
      nodeType == ClientNodeType.PICKER ||
      nodeType == ClientNodeType.DATE_PICKER
  val isScrollContainer =
    nodeType == ClientNodeType.SCROLL_VIEW ||
      node.isScrollableStack(styleVp, renderFlags, nodeType, lean = true)
  if (merged) {
    val needMargin = (renderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L
    val needPadding =
      (renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L && !isScrollContainer && !isButtonNode
    val needSizes =
      (renderFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L &&
        ((renderFlags and RENDER_FLAG_IS_FULL_WIDTH) == 0L ||
          (renderFlags and
            (RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
              RENDER_FLAG_HAS_MIN_MAX_WIDTH or
              RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0L)
    val kinds =
      if (needMargin || needPadding || needSizes) node.edgeKinds(styleVp) else UNKNOWN_EDGE_KINDS

    val margin =
      if (needMargin) {
        node.marginInsets(styleVp, viewportState, renderFlags, kinds)
      } else {
        null
      }
    val padding =
      if (needPadding) {
        node.paddingInsets(styleVp, viewportState, renderFlags, kinds)
      } else {
        null
      }
    // Applied after the semantics (see `borderInsetModifier` in the decorated path).
    val borderInset =
      if (!isScrollContainer && !isButtonNode) {
        node.paddingWithBorder(styleVp, viewportState, renderFlags, null, effectiveLayoutDirection)
      } else {
        null
      }
    fun Modifier.thenBorderInset(): Modifier =
      if (borderInset != null) applyResolvedEdgeInsets(borderInset) else this

    var isFullWidth = false
    var widthFraction: Float? = null
    var widthDp: Dp? = null
    var heightFraction: Float? = null
    var heightDp: Dp? = null
    var minWidthDp: Dp? = null
    var maxWidthDp: Dp? = null
    var minHeightDp: Dp? = null
    var maxHeightDp: Dp? = null
    var minWidthFraction: Float? = null
    var maxWidthFraction: Float? = null
    var minHeightFraction: Float? = null
    var maxHeightFraction: Float? = null

    if ((renderFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L) {
      if ((renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L) {
        isFullWidth = true
      } else if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L) {
        widthFraction = node.widthFraction(styleVp, kinds)
        if (widthFraction == null) {
          widthDp = node.widthDp(styleVp, viewportState, kinds)
        }
      }
      if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L) {
        heightFraction = node.heightFraction(styleVp, kinds)
        if (heightFraction == null) {
          heightDp = node.heightDp(styleVp, viewportState, kinds)
        }
      }
      if ((renderFlags and RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0L) {
        minWidthDp = node.minWidthDp(styleVp, viewportState, kinds)
        maxWidthDp = node.maxWidthDp(styleVp, viewportState, kinds)
        minWidthFraction = node.minWidthFraction(styleVp, kinds)
        maxWidthFraction = node.maxWidthFraction(styleVp, kinds)
      }
      if ((renderFlags and RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0L) {
        minHeightDp = node.minHeightDp(styleVp, viewportState, kinds)
        maxHeightDp = node.maxHeightDp(styleVp, viewportState, kinds)
        minHeightFraction = node.minHeightFraction(styleVp, kinds)
        maxHeightFraction = node.maxHeightFraction(styleVp, kinds)
      }
    }

    val hasSize =
      isFullWidth ||
        widthFraction != null ||
        widthDp != null ||
        heightFraction != null ||
        heightDp != null ||
        minWidthDp != null ||
        maxWidthDp != null ||
        minHeightDp != null ||
        maxHeightDp != null ||
        minWidthFraction != null ||
        maxWidthFraction != null ||
        minHeightFraction != null ||
        maxHeightFraction != null

    var offX = 0.dp
    var offY = 0.dp
    if ((renderFlags and RENDER_FLAG_STYLE_INSET) != 0L) {
      val posCode = node.positionVal(styleVp)
      if (posCode == 1 || posCode == 2 || posCode == 3) {
        val insetLeft =
          node.effectiveInsetLeftDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
        val insetRight =
          node.effectiveInsetRightDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
        val insetTop = node.insetTopDp(styleVp, viewportState) ?: 0.dp
        val insetBottom = node.insetBottomDp(styleVp, viewportState) ?: 0.dp
        offX = if (insetLeft != 0.dp) insetLeft else -insetRight
        offY = if (insetTop != 0.dp) insetTop else -insetBottom
      }
    }
    val hasOffset = offX != 0.dp || offY != 0.dp

    val aspectRatio =
      if ((renderFlags and RENDER_FLAG_HAS_ASPECT_RATIO) != 0L) {
        node.aspectRatioVal(styleVp)?.takeIf { it > 0f }
      } else {
        null
      }

    val shadows =
      when {
        paint != null -> paint.shadows
        (renderFlags and RENDER_FLAG_STYLE_BOX_SHADOWS) != 0L ->
          node.boxShadowsList(styleVp, viewportState, colorScheme, renderFlags)
        else -> emptyList()
      }
    val outline =
      when {
        paint != null -> paint.outline
        (renderFlags and RENDER_FLAG_STYLE_OUTLINE) != 0L ->
          node.outlineVal(styleVp, viewportState, colorScheme, renderFlags)?.takeIf {
            it.width > 0.dp
          }
        else -> null
      }
    val hasBgFlag = (renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L
    val uncachedRawBgColor =
      if (!isButtonNode && paint == null && hasBgFlag) {
        node.backgroundColorVal(styleVp, viewportState, colorScheme)
      } else {
        null
      }
    val uncachedSurfaceMaterial =
      if (!isButtonNode && paint == null && hasBgFlag) {
        node.surfaceMaterialVal(styleVp, viewportState)
      } else {
        SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
      }
    val uncachedBackdropBlur =
      if (!isButtonNode && paint == null && hasBgFlag) {
        node.backdropBlurDp(styleVp, viewportState)
      } else {
        null
      }
    val bgColor =
      when {
        isButtonNode -> Color.Transparent
        paint != null -> paint.bgColor
        hasBgFlag ->
          resolveEffectiveSurfaceBgColor(
            uncachedRawBgColor,
            uncachedSurfaceMaterial,
            uncachedBackdropBlur,
            colorScheme,
          )
        else -> Color.Transparent
      }
    val backdropBlurRadiusDp =
      when {
        isButtonNode -> null
        paint != null -> paint.backdropBlurRadiusDp
        hasBgFlag ->
          resolveSurfaceMaterialBlurRadiusDp(uncachedSurfaceMaterial, uncachedBackdropBlur)
        else -> null
      }
    val blurredTintColor =
      when {
        isButtonNode -> Color.Transparent
        paint != null -> paint.blurredTintColor
        hasBgFlag ->
          resolveBlurredSurfaceTintColor(
            uncachedRawBgColor,
            uncachedSurfaceMaterial,
            uncachedBackdropBlur,
            colorScheme,
          )
        else -> Color.Transparent
      }
    val backdropScope = viewportState.backdropBlurScope
    val bgGradient =
      when {
        paint != null -> paint.bgGradient
        (renderFlags and RENDER_FLAG_STYLE_BACKGROUND_GRADIENT) != 0L ->
          node.backgroundGradientVal(styleVp, viewportState, colorScheme, renderFlags)?.let {
            GradientBrush(it)
          }
        else -> null
      }
    // Border width and style are layout, its color paint: shared per (layout id, paint id).
    val borderEntry =
      if (merged && !isButtonNode) leanBorderEntry(node, styleVp, renderFlags, env) else null
    val border =
      when {
        isButtonNode -> null
        borderEntry != null -> borderEntry.border
        (renderFlags and RENDER_FLAG_STYLE_BORDER) != 0L ->
          node.borderVal(styleVp, viewportState, colorScheme, renderFlags)
        else -> null
      }
    val borderSides =
      when {
        borderEntry != null -> borderEntry.borderSides
        (renderFlags and RENDER_FLAG_STYLE_BORDER_SIDES) != 0L ->
          node.borderSidesVal(styleVp, viewportState, colorScheme, renderFlags)
        else -> null
      }

    val isOverflowHidden = (renderFlags and RENDER_FLAG_IS_OVERFLOW_HIDDEN) != 0L
    val needsClip =
      isOverflowHidden ||
        (hasRoundedCorners &&
          (nodeType == ClientNodeType.IMAGE || nodeType == ClientNodeType.VIDEO))
    val hasPaint =
      shadows.isNotEmpty() ||
        outline != null ||
        bgColor != Color.Transparent ||
        backdropBlurRadiusDp != null ||
        bgGradient != null ||
        border != null ||
        borderSides != null
    val hasBoxModel = margin != null || hasSize || padding != null || hasOffset

    var result = baseModifier.then(outerLayerModifier)
    if (aspectRatio == null && !needsClip) {
      if (hasBoxModel && hasPaint) {
        result =
          result.then(
            BoxStyleElement(
              margin = margin,
              isFullWidth = isFullWidth,
              widthDp = widthDp,
              widthFraction = widthFraction,
              heightDp = heightDp,
              heightFraction = heightFraction,
              minWidthDp = minWidthDp,
              maxWidthDp = maxWidthDp,
              minHeightDp = minHeightDp,
              maxHeightDp = maxHeightDp,
              minWidthFraction = minWidthFraction,
              maxWidthFraction = maxWidthFraction,
              minHeightFraction = minHeightFraction,
              maxHeightFraction = maxHeightFraction,
              offsetX = offX,
              offsetY = offY,
              padding = padding,
              containingBlock = containingBlock,
              shadows = shadows,
              outline = outline,
              backgroundColor = bgColor,
              backgroundGradient = bgGradient,
              border = border,
              borderSides = borderSides,
              shape = shape,
              backdropBlurRadiusDp = backdropBlurRadiusDp,
              blurredTintColor = blurredTintColor,
              backdropScope = backdropScope,
            )
          )
      } else if (hasBoxModel) {
        result =
          result.then(
            BoxModelElement(
              margin = margin,
              isFullWidth = isFullWidth,
              widthDp = widthDp,
              widthFraction = widthFraction,
              heightDp = heightDp,
              heightFraction = heightFraction,
              minWidthDp = minWidthDp,
              maxWidthDp = maxWidthDp,
              minHeightDp = minHeightDp,
              maxHeightDp = maxHeightDp,
              minWidthFraction = minWidthFraction,
              maxWidthFraction = maxWidthFraction,
              minHeightFraction = minHeightFraction,
              maxHeightFraction = maxHeightFraction,
              offsetX = offX,
              offsetY = offY,
              padding = padding,
              containingBlock = containingBlock,
            )
          )
      } else if (hasPaint) {
        result =
          result.then(
            PaintElement(
              shadows = shadows,
              outline = outline,
              backgroundColor = bgColor,
              backgroundGradient = bgGradient,
              border = border,
              borderSides = borderSides,
              shape = shape,
              backdropBlurRadiusDp = backdropBlurRadiusDp,
              blurredTintColor = blurredTintColor,
              backdropScope = backdropScope,
            )
          )
      }
      return applyA11ySemanticsModifier(node, styleVp, renderFlags, rawParentHandle, env, result)
        .thenBorderInset()
    }

    if (margin != null || hasSize || hasOffset) {
      result =
        result.then(
          BoxModelElement(
            margin = margin,
            isFullWidth = isFullWidth,
            widthDp = widthDp,
            widthFraction = widthFraction,
            heightDp = heightDp,
            heightFraction = heightFraction,
            minWidthDp = minWidthDp,
            maxWidthDp = maxWidthDp,
            minHeightDp = minHeightDp,
            maxHeightDp = maxHeightDp,
            minWidthFraction = minWidthFraction,
            maxWidthFraction = maxWidthFraction,
            minHeightFraction = minHeightFraction,
            maxHeightFraction = maxHeightFraction,
            offsetX = offX,
            offsetY = offY,
            padding = null,
            containingBlock = containingBlock,
          )
        )
    }
    if (aspectRatio != null) {
      result = result.then(Modifier.aspectRatio(aspectRatio))
    }
    if (needsClip) {
      if (shadows.isNotEmpty() || outline != null) {
        result = result.then(PaintElement(shadows = shadows, outline = outline, shape = shape))
      }
      result =
        if (hasRoundedCorners) result.then(Modifier.clip(shape))
        else result.then(Modifier.clipToBounds())
      if (
        bgColor != Color.Transparent ||
          backdropBlurRadiusDp != null ||
          bgGradient != null ||
          border != null ||
          borderSides != null
      ) {
        result =
          result.then(
            PaintElement(
              backgroundColor = bgColor,
              backgroundGradient = bgGradient,
              border = border,
              borderSides = borderSides,
              shape = shape,
              backdropBlurRadiusDp = backdropBlurRadiusDp,
              blurredTintColor = blurredTintColor,
              backdropScope = backdropScope,
            )
          )
      }
    } else if (hasPaint) {
      result =
        result.then(
          PaintElement(
            shadows = shadows,
            outline = outline,
            backgroundColor = bgColor,
            backgroundGradient = bgGradient,
            border = border,
            borderSides = borderSides,
            shape = shape,
            backdropBlurRadiusDp = backdropBlurRadiusDp,
            blurredTintColor = blurredTintColor,
            backdropScope = backdropScope,
          )
        )
    }
    if (padding != null) {
      result = result.applyResolvedEdgeInsets(padding, containingBlock)
    }
    return applyA11ySemanticsModifier(node, styleVp, renderFlags, rawParentHandle, env, result)
      .thenBorderInset()
  }

  var sizeModifier: Modifier = Modifier
  if ((renderFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L) {
    if ((renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L) {
      sizeModifier = sizeModifier.fillMaxWidth()
    } else if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L) {
      val widthFraction = node.widthFraction(styleVp)
      if (widthFraction != null) {
        sizeModifier =
          if (widthFraction >= 1.0f) sizeModifier.fillMaxWidth()
          else sizeModifier.fillMaxWidth(widthFraction)
      } else {
        node.widthDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.width(it) }
      }
    }
    if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L) {
      val heightFraction = node.heightFraction(styleVp)
      if (heightFraction != null) {
        sizeModifier =
          if (heightFraction >= 1.0f) sizeModifier.fillMaxHeight()
          else sizeModifier.fillMaxHeight(heightFraction)
      } else {
        node.heightDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.height(it) }
      }
    }
    val hasMinMaxW = (renderFlags and RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0L
    val hasMinMaxH = (renderFlags and RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0L
    if (hasMinMaxW) {
      val minW = node.minWidthDp(styleVp, viewportState)
      val maxW = node.maxWidthDp(styleVp, viewportState)
      if (minW != null || maxW != null) {
        sizeModifier =
          sizeModifier.widthIn(min = minW ?: Dp.Unspecified, max = maxW ?: Dp.Unspecified)
      }
    }
    if (hasMinMaxH) {
      val minH = node.minHeightDp(styleVp, viewportState)
      val maxH = node.maxHeightDp(styleVp, viewportState)
      if (minH != null || maxH != null) {
        sizeModifier =
          sizeModifier.heightIn(min = minH ?: Dp.Unspecified, max = maxH ?: Dp.Unspecified)
      }
    }
    if (hasMinMaxW || hasMinMaxH) {
      val minWFrac = if (hasMinMaxW) node.minWidthFraction(styleVp) else null
      val maxWFrac = if (hasMinMaxW) node.maxWidthFraction(styleVp) else null
      val minHFrac = if (hasMinMaxH) node.minHeightFraction(styleVp) else null
      val maxHFrac = if (hasMinMaxH) node.maxHeightFraction(styleVp) else null
      if (minWFrac != null || maxWFrac != null || minHFrac != null || maxHFrac != null) {
        sizeModifier =
          sizeModifier.fractionalSizeConstraints(minWFrac, maxWFrac, minHFrac, maxHFrac)
      }
    }
  }

  var layoutModifier =
    (if ((renderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L)
        node.marginInsets(styleVp, viewportState, renderFlags)?.let {
          Modifier.applyResolvedEdgeInsets(it, containingBlock)
        } ?: Modifier
      else Modifier)
      .then(sizeModifier)

  if ((renderFlags and RENDER_FLAG_STYLE_INSET) != 0L) {
    val posCode = node.positionVal(styleVp)
    if (posCode == 1 || posCode == 2 || posCode == 3) {
      val insetLeft =
        node.effectiveInsetLeftDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
      val insetRight =
        node.effectiveInsetRightDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
      val insetTop = node.insetTopDp(styleVp, viewportState) ?: 0.dp
      val insetBottom = node.insetBottomDp(styleVp, viewportState) ?: 0.dp
      val offX = if (insetLeft != 0.dp) insetLeft else -insetRight
      val offY = if (insetTop != 0.dp) insetTop else -insetBottom
      if (offX != 0.dp || offY != 0.dp) {
        layoutModifier = layoutModifier.then(Modifier.absoluteOffset(x = offX, y = offY))
      }
    }
  }

  if ((renderFlags and RENDER_FLAG_HAS_ASPECT_RATIO) != 0L) {
    val ratio = node.aspectRatioVal(styleVp)
    if (ratio != null && ratio > 0f) {
      layoutModifier = layoutModifier.then(Modifier.aspectRatio(ratio))
    }
  }

  if ((renderFlags and RENDER_FLAG_STYLE_BOX_SHADOWS) != 0L) {
    for (shadow in node.boxShadowsList(styleVp, viewportState, colorScheme)) {
      // `aetherShadow` draws outer shadows only; an inset one is not drawn as an outer one.
      if (shadow.inset) continue
      layoutModifier =
        layoutModifier.aetherShadow(
          color = shadow.color,
          blurRadius = shadow.blurRadius.value,
          offsetX = shadow.offsetX.value,
          offsetY = shadow.offsetY.value,
          spreadRadius = shadow.spreadRadius.value,
          shape = shape,
        )
    }
  }

  if ((renderFlags and RENDER_FLAG_STYLE_OUTLINE) != 0L) {
    val typedOutline = node.outlineVal(styleVp, viewportState, colorScheme)
    if (typedOutline != null && typedOutline.width > 0.dp) {
      layoutModifier = layoutModifier.aetherOutline(typedOutline, shape)
    }
  }

  if (hasRoundedCorners) {
    layoutModifier = layoutModifier.then(Modifier.clip(shape))
  } else if ((renderFlags and RENDER_FLAG_IS_OVERFLOW_HIDDEN) != 0L) {
    layoutModifier = layoutModifier.then(Modifier.clipToBounds())
  }

  if ((renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L) {
    val rawBgColor = node.backgroundColorVal(styleVp, viewportState, colorScheme)
    val surfaceMaterial = node.surfaceMaterialVal(styleVp, viewportState)
    val backdropBlur = node.backdropBlurDp(styleVp, viewportState)
    val bgColor =
      resolveEffectiveSurfaceBgColor(rawBgColor, surfaceMaterial, backdropBlur, colorScheme)
    if (bgColor != Color.Transparent) {
      layoutModifier = layoutModifier.then(Modifier.background(bgColor))
    }
  }

  if ((renderFlags and RENDER_FLAG_STYLE_BACKGROUND_GRADIENT) != 0L) {
    node.backgroundGradientVal(styleVp, viewportState, colorScheme)?.let {
      layoutModifier = layoutModifier.then(Modifier.background(GradientBrush(it)))
    }
  }

  if ((renderFlags and RENDER_FLAG_STYLE_BORDER) != 0L) {
    node.borderVal(styleVp, viewportState, colorScheme)?.let { typedBorder ->
      layoutModifier =
        layoutModifier.aetherBorder(
          typedBorder.width,
          typedBorder.color,
          typedBorder.styleCode,
          shape,
        )
    }
  }

  if ((renderFlags and RENDER_FLAG_STYLE_BORDER_SIDES) != 0L) {
    node.borderSidesVal(styleVp, viewportState, colorScheme)?.let { borderSides ->
      layoutModifier = layoutModifier.aetherBorderSides(borderSides)
    }
  }

  layoutModifier = baseModifier.then(outerLayerModifier).then(layoutModifier)

  if (!isScrollContainer) {
    if ((renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
      node.paddingInsets(styleVp, viewportState, renderFlags)?.let {
        layoutModifier = layoutModifier.applyResolvedEdgeInsets(it, containingBlock)
      }
    }
  }

  val withSemantics =
    applyA11ySemanticsModifier(node, styleVp, renderFlags, rawParentHandle, env, layoutModifier)
  // The border inset goes after the semantics so their bounds stay the border box.
  if (!isScrollContainer) {
    val border =
      node.paddingWithBorder(styleVp, viewportState, renderFlags, null, effectiveLayoutDirection)
    if (border != null) return withSemantics.applyResolvedEdgeInsets(border)
  }
  return withSemantics
}

internal class DecoratedNodeModifiers(
  val layoutModifier: Modifier,
  val contentPaddingModifier: Modifier,
  val typedBorder: TypedBorderInfo?,
  val colorScheme: ColorScheme,
  val nodeLayoutDirection: androidx.compose.ui.unit.LayoutDirection?,
  val isInert: Boolean,
  val interactionTextColor: Color?,
  val boundsFlipOffset: BoundsFlipOffset?,
  val cachedNodeId: String?,
)

@Composable
@NonRestartableComposable
internal fun rememberDecoratedNodeModifiers(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier,
  layoutCache: LayoutCache?,
  parentHandle: Long,
  renderFlags: Long,
  nodeType: ClientNodeType,
  parentInert: Boolean,
  initialNodeId: String?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv?,
  lean: Boolean,
  merged: Boolean,
  hasActions: Boolean,
  actionMask: Int,
  visibilityModifier: Modifier?,
  isExiting: Boolean,
  onUnmountFinished: (() -> Unit)?,
): DecoratedNodeModifiers {
  var cachedNodeId: String? = initialNodeId
  val upbNode = node.upb(styleVp)
  val hasHoverOrActiveFlag = (renderFlags and RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE) != 0L
  val colorScheme = if (lean && env != null) env.colorScheme else Theme.colorScheme
  val baseTouchFeedback: TypedTouchFeedbackInfo? =
    if (hasHoverOrActiveFlag) {
      node.touchFeedbackVal(styleVp, viewportState, colorScheme)
    } else {
      null
    }
  // The `STYLE_STATE_*` bits the node styles: only these are tracked. A set's states come with
  // one linked combo per subset, so hovered-and-pressed or focused-and-hovered read the cascade's
  // own result for that combination ([UpbNode.stateStyle]) rather than one state winning.
  val styledStates = if (hasHoverOrActiveFlag) upbNode.interactionStates(styleVp) else 0
  val stylesHover = (styledStates and STYLE_STATE_HOVER) != 0
  val stylesPressed =
    (styledStates and STYLE_STATE_PRESSED) != 0 ||
      (baseTouchFeedback != null && baseTouchFeedback.enabled != false)
  val stylesFocus = (styledStates and (STYLE_STATE_FOCUS or STYLE_STATE_FOCUS_VISIBLE)) != 0
  val interactionSource =
    if (stylesHover || stylesPressed) remember { MutableInteractionSource() } else null
  val isHovered =
    if (stylesHover && interactionSource != null) {
      interactionSource.collectIsHoveredAsState().value
    } else {
      false
    }
  val isPressed =
    if (stylesPressed && interactionSource != null) {
      interactionSource.collectIsPressedAsState().value
    } else {
      false
    }
  // `:focus` follows the focus target the node's own modifiers (clickable, text input) create;
  // a node with none never matches, as on the web. `:focus-visible` is focus reached by keyboard.
  val focusState = if (stylesFocus) remember { mutableStateOf(false) } else null
  val isFocused = focusState?.value == true
  val isFocusVisible =
    isFocused &&
      androidx.compose.ui.platform.LocalInputModeManager.current.inputMode ==
        androidx.compose.ui.input.InputMode.Keyboard
  val activeMask =
    (if (isHovered) STYLE_STATE_HOVER else 0) or
      (if (isPressed) STYLE_STATE_PRESSED else 0) or
      (if (isFocused) STYLE_STATE_FOCUS else 0) or
      (if (isFocusVisible) STYLE_STATE_FOCUS_VISIBLE else 0)
  // The node's style under `activeMask`; invalid while no styled state is on (or the mask names
  // only states the node does not style), so the base accessors below apply.
  val stateUpb =
    if (activeMask != 0) {
      upbNode.stateStyle(styleVp, activeMask).let {
        if (it.handle == upbNode.handle) UpbNode(0L) else it
      }
    } else {
      UpbNode(0L)
    }
  val inState = stateUpb.isValid
  val activeTouchFeedback: TypedTouchFeedbackInfo? =
    if (hasHoverOrActiveFlag) {
      (if (inState) stateUpb.touchFeedbackVal(styleVp, viewportState, colorScheme) else null)
        ?: baseTouchFeedback
    } else {
      null
    }

  // The Rust core owns the style cascade: class styles (including `class.<id>.<cls>` toggles),
  // inline styles and reactive bindings are merged into the node's `layout_style`,
  // `hover_style` and `active_style` at mount and on every data update, so the accessors
  // below already return the resolved values.
  val baseBgColor: Color? =
    if ((renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L) {
      node.backgroundColorVal(styleVp, viewportState, colorScheme)
    } else {
      null
    }
  val activeSurfaceMaterial: SurfaceMaterial =
    if ((renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L) {
      val stateMat =
        if (inState) stateUpb.surfaceMaterialVal(styleVp, viewportState)
        else SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
      if (stateMat != SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED) stateMat
      else node.surfaceMaterialVal(styleVp, viewportState)
    } else {
      SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
    }
  val activeBackdropBlur: Dp? =
    if ((renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L) {
      (if (inState) stateUpb.backdropBlurDp(styleVp, viewportState) else null)
        ?: node.backdropBlurDp(styleVp, viewportState)
    } else {
      null
    }
  val baseOpacity: Float =
    if ((renderFlags and RENDER_FLAG_HAS_OPACITY) != 0L) node.opacityVal(styleVp) ?: 1.0f else 1.0f

  val rawActiveBgColor: Color? =
    if (inState) {
      stateUpb.backgroundColorVal(styleVp, viewportState, colorScheme) ?: baseBgColor
    } else {
      baseBgColor
    }
  val activeBgColor: Color =
    resolveEffectiveSurfaceBgColor(
      baseBgColor = rawActiveBgColor,
      surfaceMaterial = activeSurfaceMaterial,
      backdropBlur = activeBackdropBlur,
      colorScheme = colorScheme,
    )
  val activeBackdropBlurRadiusDp: Dp? =
    resolveSurfaceMaterialBlurRadiusDp(activeSurfaceMaterial, activeBackdropBlur)
  val activeBlurredTintColor: Color =
    resolveBlurredSurfaceTintColor(
      baseBgColor = rawActiveBgColor,
      surfaceMaterial = activeSurfaceMaterial,
      backdropBlur = activeBackdropBlur,
      colorScheme = colorScheme,
    )
  // On a translucent surface, background animations run on the author's color and the paint node
  // resolves each frame for the blurred or fallback path (`SurfaceTint`).
  val activeSurfaceTint: SurfaceTint? =
    SurfaceTint.forSurface(activeSurfaceMaterial, activeBackdropBlur, colorScheme)
  val animatableBgColor: Color =
    if (activeSurfaceTint != null) rawActiveBgColor ?: Color.Transparent else activeBgColor

  val transitionDurationMs =
    if ((renderFlags and RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION) != 0L) {
      node.transitionDurationMsVal(styleVp)
    } else {
      0
    }

  val rawOpacity =
    when {
      inState -> stateUpb.opacityVal(styleVp) ?: baseOpacity
      else -> baseOpacity
    }
  val animatedOpacityState: State<Float>? =
    if (transitionDurationMs > 0) {
      animateFloatAsState(
        targetValue = rawOpacity,
        animationSpec = tween(durationMillis = transitionDurationMs),
        label = "hover_opacity",
      )
    } else {
      null
    }

  // The hover/active sub-node is a full LayoutStyle (web emits it as a `:hover` / `:active`
  // rule), so border, corner radius and text colour override the base style while active too.
  // `null` means "no override for this field".
  val interactionBorder: TypedBorderInfo? =
    when {
      inState -> stateUpb.borderVal(styleVp, viewportState, colorScheme)
      else -> null
    }
  val interactionCornerRadius: Dp? =
    when {
      inState -> stateUpb.cornerRadiusDp(styleVp, viewportState)
      else -> null
    }
  val interactionTextColor: Color? =
    when {
      inState ->
        stateUpb.textColorVal(styleVp, viewportState, colorScheme)?.takeIf {
          it != node.textColorVal(styleVp, viewportState, colorScheme)
        }
      else -> null
    }

  val finalScale = 1.0f

  // Background: a typed `background_gradient` (static or reactive, resolved by the Rust core)
  // paints over the solid colour; otherwise the typed background_color (or its hover/active
  // override) is a solid fill.
  val backgroundGradient =
    if ((renderFlags and RENDER_FLAG_STYLE_BACKGROUND_GRADIENT) != 0L) {
      if (merged) node.backgroundGradientVal(styleVp, viewportState, colorScheme, renderFlags)
      else node.backgroundGradientVal(styleVp, viewportState, colorScheme)
    } else {
      null
    }
  val hoverAnimBgColorState: State<Color>? =
    if (transitionDurationMs > 0) {
      animateColorAsState(
        targetValue = animatableBgColor,
        animationSpec = tween(durationMillis = transitionDurationMs),
        label = "hover_bg",
      )
    } else {
      null
    }

  // Declarative style animations (Phase 3): store `State<Float>` / `State<Color>` handles and read
  // `.value` inside the node's outer `Modifier.graphicsLayer { ... }` and `PaintElement`
  // Draw-phase callbacks so 60/120fps frames do not trigger Composition or Layout passes.
  val hasAnimation = (renderFlags and RENDER_FLAG_HAS_ANIMATION) != 0L
  val animTriggerKey = if (hasAnimation) node.animationTriggerStateKeyStr(styleVp) else null
  val keyframeStates =
    if (hasAnimation && animTriggerKey == null) {
      rememberNodeKeyframeAnimationStates(node, styleVp, viewportState)
    } else {
      null
    }
  var isOpacityAnimated = keyframeStates?.alpha != null
  var triggeredAlphaState: State<Float>? = null
  var triggeredScaleXState: State<Float>? = null
  var triggeredScaleYState: State<Float>? = null
  var triggeredRotationZState: State<Float>? = null
  var triggeredTranslationXState: State<Float>? = null
  var triggeredTranslationYState: State<Float>? = null
  var triggeredBgColorState: State<Color>? = null
  if (animTriggerKey != null) {
    val animStateVal = stateStore.observeState(animTriggerKey).value
    val animTrigger = animStateVal == "true"

    val animDurationMs = upbNode.animationDurationMsVal(styleVp) ?: 300
    val animCurve = node.animationCurveStr(styleVp) ?: "ease_in_out"
    val easing = resolveComposeEasing(animCurve)

    val upbTracks = node.animationTracksList(styleVp)
    if (upbTracks.isNotEmpty()) {
      val triggerSpec = tween<Float>(durationMillis = animDurationMs, easing = easing)
      for (track in upbTracks) {
        // Declarative transition tracks are run by `rememberNodeTransitionStates` (§17).
        if (track.isTransition || track.stops.size < 2) continue
        val property = track.property
        if (property == AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR) {
          val protoTrack =
            node.animationVal(styleVp, viewportState)?.tracksList?.firstOrNull {
              it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR
            }
          val startColor =
            if (protoTrack != null && protoTrack.stopsCount >= 2) {
              resolveKeyframeStopColor(protoTrack.stopsList.first(), viewportState)
            } else {
              parseColor(track.stops.first().rawValue)
            }
          val endColor =
            if (protoTrack != null && protoTrack.stopsCount >= 2) {
              resolveKeyframeStopColor(protoTrack.stopsList.last(), viewportState)
            } else {
              parseColor(track.stops.last().rawValue)
            }
          triggeredBgColorState =
            animateColorAsState(
              targetValue = if (animTrigger) endColor else startColor,
              animationSpec = tween(durationMillis = animDurationMs, easing = easing),
              label = "trigger_bg_color",
            )
          continue
        }
        val neutral =
          when (property) {
            AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY,
            AnimatedPropertyType.ANIMATED_PROPERTY_SCALE,
            AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_X,
            AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y -> 1.0f
            else -> 0.0f
          }
        val startVal = track.stops.first().floatOr(neutral)
        val endVal = track.stops.last().floatOr(neutral)
        val animatedState =
          animateFloatAsState(
            targetValue = if (animTrigger) endVal else startVal,
            animationSpec = triggerSpec,
            label = "trigger_${property.name}",
          )
        when (property) {
          AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY -> {
            isOpacityAnimated = true
            triggeredAlphaState = animatedState
          }
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE -> {
            triggeredScaleXState = animatedState
            triggeredScaleYState = animatedState
          }
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_X -> triggeredScaleXState = animatedState
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y -> triggeredScaleYState = animatedState
          AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG ->
            triggeredRotationZState = animatedState
          AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_X ->
            triggeredTranslationXState = animatedState
          AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_Y ->
            triggeredTranslationYState = animatedState
          else -> {}
        }
      }
    }
  }
  val hasSemanticsExtras = (renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L
  val nodeLayoutDirection = if (hasSemanticsExtras) node.layoutDirectionVal(styleVp) else null
  val effectiveLayoutDirection =
    nodeLayoutDirection
      ?: (if (lean && env != null) env.layoutDirection else LocalLayoutDirection.current)

  // Declarative transitions (STATE_SEMANTICS.md §17): presented values of the node's transition
  // tracks, animating from `enter_from` on mount and toward the resting style on change.
  val transitionStates: NodeTransitionStates? =
    if (hasAnimation) {
      val restingTransform =
        if ((renderFlags and RENDER_FLAG_STYLE_TRANSFORM) != 0L) {
          if (merged) node.transformVal(styleVp, viewportState, renderFlags)
          else node.transformVal(styleVp, viewportState)
        } else {
          null
        }
      val posCode =
        if ((renderFlags and RENDER_FLAG_STYLE_INSET) != 0L) node.positionVal(styleVp) else 0
      val restingBoundsXDp =
        if (posCode == 1 || posCode == 2 || posCode == 3) {
          val insetLeft =
            node.effectiveInsetLeftDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
          val insetRight =
            node.effectiveInsetRightDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
          (if (insetLeft != 0.dp) insetLeft else -insetRight).value
        } else {
          Float.NaN
        }
      val restingBoundsYDp =
        if (posCode == 1 || posCode == 2 || posCode == 3) {
          val insetTop = node.insetTopDp(styleVp, viewportState) ?: 0.dp
          val insetBottom = node.insetBottomDp(styleVp, viewportState) ?: 0.dp
          (if (insetTop != 0.dp) insetTop else -insetBottom).value
        } else {
          Float.NaN
        }
      val restingBoundsWDp =
        if (
          (renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L &&
            node.widthFraction(styleVp) == null
        ) {
          node.widthDp(styleVp, viewportState)?.value ?: Float.NaN
        } else {
          Float.NaN
        }
      val restingBoundsHDp =
        if (
          (renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L &&
            node.heightFraction(styleVp) == null
        ) {
          node.heightDp(styleVp, viewportState)?.value ?: Float.NaN
        } else {
          Float.NaN
        }
      // dp margins only: percentage / `auto` margins resolve at layout time and count as 0.
      val restingMargin =
        if ((renderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L) {
          node.marginInsets(styleVp, viewportState, renderFlags)
        } else {
          null
        }
      val marginLeftDp = restingMargin?.effectiveLeft(effectiveLayoutDirection)?.dp?.value ?: 0f
      val marginRightDp = restingMargin?.effectiveRight(effectiveLayoutDirection)?.dp?.value ?: 0f
      val marginTopDp = restingMargin?.top?.dp?.value ?: 0f
      val marginBottomDp = restingMargin?.bottom?.dp?.value ?: 0f
      val onTransitionComplete =
        if (hasActions) {
          rememberTransitionCompleteDispatcher(
            node,
            styleVp,
            stateStore,
            viewportState,
            navigationListener,
            layoutCache,
          )
        } else {
          null
        }
      rememberNodeTransitionStates(
        node = node,
        vp = styleVp,
        resting =
          TransitionRestingValues(
            alpha = rawOpacity,
            scaleX = restingTransform?.scaleX ?: 1.0f,
            scaleY = restingTransform?.scaleY ?: 1.0f,
            rotationDeg = restingTransform?.rotateDeg ?: 0f,
            translationXDp = restingTransform?.translateXDp?.value ?: 0f,
            translationYDp = restingTransform?.translateYDp?.value ?: 0f,
            bgColor = if (baseBgColor != null) animatableBgColor else null,
            textColor =
              if (hasTextColorTransition(node, styleVp)) {
                node.textColorVal(styleVp, viewportState, Theme.colorScheme)
              } else {
                null
              },
            boundsXDp = restingBoundsXDp,
            boundsYDp = restingBoundsYDp,
            boundsWidthDp = restingBoundsWDp,
            boundsHeightDp = restingBoundsHDp,
            marginLeftDp = marginLeftDp,
            marginTopDp = marginTopDp,
            marginHorizontalDp = marginLeftDp + marginRightDp,
            marginVerticalDp = marginTopDp + marginBottomDp,
          ),
        isExiting = isExiting,
        onUnmountFinished = onUnmountFinished,
        onComplete = onTransitionComplete,
      )
    } else {
      null
    }
  val animBgColorState: State<Color>? =
    keyframeStates?.bgColor
      ?: triggeredBgColorState
      ?: transitionStates?.bgColor
      ?: hoverAnimBgColorState

  val hasTapOrNav = (renderFlags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L
  val pointerEventsNone = node.isPointerEventsNone(styleVp, renderFlags)
  val hasGesturesOrDrag = !pointerEventsNone && (renderFlags and RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0L
  val isInert = parentInert || isExiting || (hasGesturesOrDrag && node.inertVal(styleVp))
  val dragXKey = if (hasGesturesOrDrag && !isInert) node.gestureDragXKeyStr(styleVp) else null
  val dragYKey = if (hasGesturesOrDrag && !isInert) node.gestureDragYKeyStr(styleVp) else null
  val dragAxis = if (hasGesturesOrDrag && !isInert) node.gestureDragAxis(styleVp) else 0
  val hasDragStartAction = !pointerEventsNone && (actionMask and CANVAS_ACTION_ON_DRAG_START) != 0
  // `draggable` opts a node into drag-and-drop. With drag state keys and no `onDragStart`, the
  // drag drives the keys instead (pointer drag path). A plain `onDragStart` / `onDragEnd` /
  // swipe handler without `draggable` is a pointer drag, never drag-and-drop.
  val isDraggable =
    hasGesturesOrDrag &&
      node.draggable(styleVp) &&
      ((dragXKey == null && dragYKey == null) || hasDragStartAction)
  val hasDragEndAction = !pointerEventsNone && (actionMask and CANVAS_ACTION_ON_DRAG_END) != 0
  val hasDropAction = !pointerEventsNone && (actionMask and CANVAS_ACTION_ON_DROP) != 0
  val rawLinkNav =
    if (!pointerEventsNone && hasTapOrNav) node.linkNavigationVal(styleVp)
    else null
  // Standard BUTTON nodes handle click/tap actions, typed link navigation, and press/viewport
  // route prefetching inside `RenderButtonNode`'s `Surface(onClick = onClick)`. Attaching an
  // outer `detectTapGestures` pointer input on the same layout node duplicates tap detection.
  val isStandardButton =
    nodeType == ClientNodeType.BUTTON &&
      ((env != null && !env.hasCustomComponentOverrides) ||
        !ComponentRegistry.hasCustomOverride("BUTTON"))
  // SVG nodes with `SvgElement.hit_regions` resolve taps per region inside `svgBuilder`
  // (STATE_SEMANTICS.md §16.1), suppressing taps outside all regions and exposing per-region
  // button semantics instead of merging the whole SVG into one button.
  val isHitRegionSvg =
    nodeType == ClientNodeType.SVG &&
      node.svgElementHitRegionsCount(styleVp) > 0 &&
      ((env != null && !env.hasCustomComponentOverrides) ||
        !ComponentRegistry.hasCustomOverride("SVG"))
  val handlesOwnPrimaryTap = isStandardButton || isHitRegionSvg
  val hasTapAction = !pointerEventsNone && !handlesOwnPrimaryTap && (actionMask and CANVAS_ACTION_ON_TAP) != 0
  val eagerTapAction =
    if (hasTapAction && rawLinkNav == null && layoutCache != null) {
      node.findProtoAction(styleVp, "onTap", "onPress", "onClick")
    } else {
      null
    }
  val hasDoubleTapAction = !pointerEventsNone && (actionMask and CANVAS_ACTION_ON_DOUBLE_TAP) != 0
  val hasLongPressAction = !pointerEventsNone && (actionMask and CANVAS_ACTION_ON_LONG_PRESS) != 0
  val linkNav = if (!handlesOwnPrimaryTap) rawLinkNav else null
  val navTarget =
    if (!handlesOwnPrimaryTap) {
      rawLinkNav?.url ?: extractNavTargetFromAction(eagerTapAction)
    } else {
      null
    }
  val hasPointerInputBetweenBoxAndPadding =
    (!pointerEventsNone && interactionSource != null) ||
      isInert ||
      dragXKey != null ||
      dragYKey != null ||
      isDraggable ||
      hasDragStartAction ||
      hasDragEndAction ||
      hasDropAction ||
      hasTapAction ||
      hasDoubleTapAction ||
      hasLongPressAction ||
      navTarget != null ||
      linkNav != null

  val hasRadius = (renderFlags and RENDER_FLAG_STYLE_RADIUS) != 0L
  val (shape, hasRoundedCorners) =
    resolveNodeCornerShape(
      node = node,
      styleVp = styleVp,
      viewportState = viewportState,
      hasRadius = hasRadius,
      interactionCornerRadius = interactionCornerRadius,
      effectiveLayoutDirection = effectiveLayoutDirection,
    )

  val typedBorder =
    interactionBorder
      ?: if ((renderFlags and RENDER_FLAG_STYLE_BORDER) != 0L) {
        if (merged) node.borderVal(styleVp, viewportState, colorScheme, renderFlags)
        else node.borderVal(styleVp, viewportState, colorScheme)
      } else {
        null
      }

  // Hover/press detection feeds `isHovered` / `isPressed` above. `hoverable` covers mouse/stylus
  // hover; presses are observed (never consumed) so the tap handler further down still fires.
  // Focus is observed the same way: `onFocusChanged` reports the focus target after it in the
  // chain without making the node focusable.
  val interactionModifier: Modifier =
    (if (!pointerEventsNone && interactionSource != null) {
        Modifier.hoverable(interactionSource, enabled = stylesHover)
          .then(
            if (stylesPressed) Modifier.observePressInteractions(interactionSource) else Modifier
          )
      } else {
        Modifier
      })
      .then(
        if (focusState != null) {
          Modifier.onFocusChanged { focusState.value = it.isFocused }
        } else {
          Modifier
        }
      )

  val containingBlock = node.flexContainingBlock(styleVp, renderFlags, modifier)
  // The border inset is not part of it: it goes after the semantics (`borderInsetModifier`), and
  // SCROLL_VIEW content padding is not widened by the border, which belongs to the viewport.
  val resolvedPadding =
    if (merged && (renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
      node.paddingInsets(styleVp, viewportState, renderFlags)
    } else {
      null
    }

  var layoutModifier: Modifier =
    buildDecoratedPaintAndPositionModifier(
      node = node,
      styleVp = styleVp,
      viewportState = viewportState,
      renderFlags = renderFlags,
      lean = lean,
      merged = merged,
      nodeType = nodeType,
      effectiveLayoutDirection = effectiveLayoutDirection,
      colorScheme = colorScheme,
      shape = shape,
      hasRoundedCorners = hasRoundedCorners,
      activeBgColor = activeBgColor,
      animBgColorState = animBgColorState,
      backgroundGradient = backgroundGradient,
      typedBorder = typedBorder,
      interactionModifier = interactionModifier,
      resolvedPadding = resolvedPadding,
      hasPointerInputBetweenBoxAndPadding = hasPointerInputBetweenBoxAndPadding,
      containingBlock = containingBlock,
      backdropBlurRadiusDp = activeBackdropBlurRadiusDp,
      blurredTintColor = activeBlurredTintColor,
      surfaceTint = activeSurfaceTint,
    )
  if (isPressed && activeTouchFeedback != null && activeTouchFeedback.enabled != false) {
    val tfColor = activeTouchFeedback.color ?: colorScheme.onSurface.copy(alpha = 0.12f)
    val tfShape = activeTouchFeedback.cornerRadius?.let { RoundedCornerShape(it) } ?: shape
    val tfRadius = activeTouchFeedback.radius
    layoutModifier = layoutModifier.drawWithContent {
      drawContent()
      if (tfRadius != null && tfRadius > 0.dp) {
        drawCircle(color = tfColor, radius = tfRadius.toPx(), center = center)
      } else {
        val outline = tfShape.createOutline(size, layoutDirection, this)
        drawOutline(outline = outline, color = tfColor)
      }
    }
  }

  val hasTransformFlag = (renderFlags and RENDER_FLAG_STYLE_TRANSFORM) != 0L
  // When a draggable node binds its own reactive transform alongside `gesture_drag_x_key` /
  // `gesture_drag_y_key`, feed the live pointer coordinate directly into the outer
  // `Modifier.graphicsLayer` Draw-phase lambda so 120 Hz touch samples translate on the same
  // vsync frame without waiting for the async state-derivation round-trip.
  val hasSelfDragTransform =
    hasTransformFlag &&
      (renderFlags and RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE) != 0L &&
      (dragXKey != null || dragYKey != null)
  val hasDirectDragTranslateX =
    hasSelfDragTransform && dragXKey != null && node.hasLayoutStyleTransformTranslateXDp(styleVp)
  val hasDirectDragTranslateY =
    hasSelfDragTransform && dragYKey != null && node.hasLayoutStyleTransformTranslateYDp(styleVp)
  val liveDragTargetX =
    if (hasSelfDragTransform && dragXKey != null) {
      remember(node.handle) { androidx.compose.runtime.mutableFloatStateOf(Float.NaN) }
    } else {
      null
    }
  val liveDragTargetY =
    if (hasSelfDragTransform && dragYKey != null) {
      remember(node.handle) { androidx.compose.runtime.mutableFloatStateOf(Float.NaN) }
    } else {
      null
    }
  val committedDragX =
    if (hasSelfDragTransform && dragXKey != null) {
      remember(node.handle) { androidx.compose.runtime.mutableFloatStateOf(Float.NaN) }
    } else {
      null
    }
  val committedDragY =
    if (hasSelfDragTransform && dragYKey != null) {
      remember(node.handle) { androidx.compose.runtime.mutableFloatStateOf(Float.NaN) }
    } else {
      null
    }

  val typedTransform =
    if (hasTransformFlag) {
      if (merged) node.transformVal(styleVp, viewportState, renderFlags)
      else node.transformVal(styleVp, viewportState)
    } else {
      null
    }
  val mirrorScaleX =
    if (
      hasSemanticsExtras &&
        node.mirrorInRtlVal(styleVp) &&
        effectiveLayoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
    ) {
      -1.0f
    } else {
      1.0f
    }
  val baseScaleX = (typedTransform?.scaleX ?: 1.0f) * mirrorScaleX
  val baseScaleY = typedTransform?.scaleY ?: 1.0f
  val baseRotZ = typedTransform?.rotateDeg ?: 0f
  val layerTxDp = typedTransform?.translateXDp?.value ?: 0f
  val layerTyDp = typedTransform?.translateYDp?.value ?: 0f
  val layerTxFraction = typedTransform?.translateXFraction ?: 0f
  val layerTyFraction = typedTransform?.translateYFraction ?: 0f
  val baseSkewX = typedTransform?.skewXDeg ?: 0f
  val baseSkewY = typedTransform?.skewYDeg ?: 0f
  val parsedTransformOrigin = parseTransformOrigin(node.transformOriginStr(styleVp))
  val hasTriggeredAnimation =
    triggeredAlphaState != null ||
      triggeredScaleXState != null ||
      triggeredScaleYState != null ||
      triggeredRotationZState != null ||
      triggeredTranslationXState != null ||
      triggeredTranslationYState != null
  val hasKeyframeTransform =
    keyframeStates != null &&
      (keyframeStates.alpha != null ||
        keyframeStates.scaleX != null ||
        keyframeStates.scaleY != null ||
        keyframeStates.rotationZ != null ||
        keyframeStates.translationX != null ||
        keyframeStates.translationY != null)
  val needsOuterLayer =
    hasTriggeredAnimation ||
      hasKeyframeTransform ||
      transitionStates?.hasTransformOrAlpha == true ||
      hasSelfDragTransform ||
      animatedOpacityState != null ||
      rawOpacity != 1.0f ||
      baseScaleX != 1.0f ||
      baseScaleY != 1.0f ||
      baseRotZ != 0f ||
      layerTxDp != 0f ||
      layerTyDp != 0f ||
      layerTxFraction != 0f ||
      layerTyFraction != 0f
  val outerGfxModifier: Modifier =
    if (needsOuterLayer) {
      Modifier.graphicsLayer {
        transformOrigin = parsedTransformOrigin.resolve(size.width, size.height, density)
        val baseAlpha =
          triggeredAlphaState?.value
            ?: transitionStates?.alpha?.value
            ?: if (isOpacityAnimated) 1.0f else (animatedOpacityState?.value ?: rawOpacity)
        alpha = keyframeStates?.alpha?.value?.let { baseAlpha * it } ?: baseAlpha
        val kfScaleX = keyframeStates?.scaleX?.value ?: 1.0f
        val kfScaleY = keyframeStates?.scaleY?.value ?: 1.0f
        // A transition presents the style value itself (it animates toward it).
        val styleScaleX = transitionStates?.scaleX?.value?.let { it * mirrorScaleX } ?: baseScaleX
        val styleScaleY = transitionStates?.scaleY?.value ?: baseScaleY
        scaleX = (triggeredScaleXState?.value ?: finalScale) * styleScaleX * kfScaleX
        scaleY = (triggeredScaleYState?.value ?: finalScale) * styleScaleY * kfScaleY
        val rotZ =
          (triggeredRotationZState?.value ?: 0f) +
            (keyframeStates?.rotationZ?.value ?: 0f) +
            (transitionStates?.rotationZ?.value ?: baseRotZ)
        if (rotZ != 0f) rotationZ = rotZ
        val canUseLiveX =
          hasDirectDragTranslateX &&
            liveDragTargetX != null &&
            !liveDragTargetX.floatValue.isNaN() &&
            (committedDragX == null ||
              committedDragX.floatValue.isNaN() ||
              kotlin.math.abs(layerTxDp - committedDragX.floatValue) <= 0.15f)
        val canUseLiveY =
          hasDirectDragTranslateY &&
            liveDragTargetY != null &&
            !liveDragTargetY.floatValue.isNaN() &&
            (committedDragY == null ||
              committedDragY.floatValue.isNaN() ||
              kotlin.math.abs(layerTyDp - committedDragY.floatValue) <= 0.15f)
        val effTxDp =
          if (canUseLiveX) liveDragTargetX!!.floatValue
          else transitionStates?.translationXDp?.value ?: layerTxDp
        val effTyDp =
          if (canUseLiveY) liveDragTargetY!!.floatValue
          else transitionStates?.translationYDp?.value ?: layerTyDp
        val tx =
          (triggeredTranslationXState?.value ?: 0f) +
            (keyframeStates?.translationX?.value ?: 0f) +
            effTxDp
        val ty =
          (triggeredTranslationYState?.value ?: 0f) +
            (keyframeStates?.translationY?.value ?: 0f) +
            effTyDp
        // The style's percentage translate (a fraction of the layer's own size) holds while no
        // drag presents another translation. A translation transition animates the dp part
        // only, so the percentage (`translate(-50%, -50%)` centering) stays under it.
        val txFraction = if (canUseLiveX) 0f else layerTxFraction
        val tyFraction = if (canUseLiveY) 0f else layerTyFraction
        // A size-relative mount / unmount slide (§17.3) adds its fraction of the layer's size.
        val txSlide = transitionStates?.translationXFraction?.value ?: 0f
        val tySlide = transitionStates?.translationYFraction?.value ?: 0f
        val txFrac = txFraction + txSlide
        val tyFrac = tyFraction + tySlide
        if (tx != 0f || txFrac != 0f) translationX = tx * density + txFrac * size.width
        if (ty != 0f || tyFrac != 0f) translationY = ty * density + tyFrac * size.height
      }
    } else {
      Modifier
    }
  val outerLayerModifier: Modifier =
    outerGfxModifier
      .aetherSkew(baseSkewX, baseSkewY, parsedTransformOrigin)
      .aetherScrollTransition(node, styleVp)
  val sharedTag = if (hasSemanticsExtras) node.sharedElementTagStr(styleVp) else null
  val sharedElementModifier: Modifier =
    if (lean) {
      if (sharedTag != null) {
        val sharedScope =
          if (env != null) env.sharedTransitionScope else LocalSharedTransitionScope.current
        val visibilityScope =
          if (env != null) env.animatedVisibilityScope else LocalAnimatedVisibilityScope.current
        if (sharedScope != null && visibilityScope != null) {
          with(sharedScope) {
            Modifier.sharedElement(
              rememberSharedContentState(key = sharedTag),
              animatedVisibilityScope = visibilityScope,
            )
          }
        } else {
          Modifier
        }
      } else {
        Modifier
      }
    } else {
      val sharedScope = LocalSharedTransitionScope.current
      val visibilityScope = LocalAnimatedVisibilityScope.current
      if (sharedTag != null && sharedScope != null && visibilityScope != null) {
        with(sharedScope) {
          Modifier.sharedElement(
            rememberSharedContentState(key = sharedTag),
            animatedVisibilityScope = visibilityScope,
          )
        }
      } else {
        Modifier
      }
    }
  val hasBoundsTransition = transitionStates?.hasBounds == true
  val boundsTestTagMod =
    if (
      hasBoundsTransition &&
        !isInert &&
        (!lean || (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L)
    ) {
      val testIdVal = node.testId(styleVp)
      if (testIdVal.isNotEmpty()) Modifier.testTag(testIdVal) else Modifier
    } else {
      Modifier
    }
  val (dragDropPositionAndInputModifier, dragDropVisualLayerModifier) =
    if (!isInert && (isDraggable || hasDropAction)) {
      val dragNodeId = cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
      rememberDragDropModifiers(
        node = node,
        styleVp = styleVp,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        lean = lean,
        env = env,
        dragNodeId = dragNodeId,
        isDraggable = isDraggable,
        hasDragStartAction = hasDragStartAction,
        hasDropAction = hasDropAction,
      )
    } else {
      Modifier to Modifier
    }

  layoutModifier =
    modifier
      .then(sharedElementModifier)
      .then(transitionStates?.boundsPositionProbe ?: Modifier)
      .then(dragDropPositionAndInputModifier)
      .then(dragDropVisualLayerModifier)
      .then(outerLayerModifier)
      .then(boundsTestTagMod)
      .then(transitionStates?.boundsOuterModifier ?: Modifier)
      .then(layoutModifier)
  if (visibilityModifier != null) {
    layoutModifier = layoutModifier.then(visibilityModifier)
  }

  val pointerDragStartAction = !isDraggable && hasDragStartAction
  val pointerDragEndAction = !isDraggable && hasDragEndAction
  val tapNodeId =
    if (
      !isInert &&
        (hasTapAction ||
          hasDoubleTapAction ||
          hasLongPressAction ||
          pointerDragStartAction ||
          pointerDragEndAction ||
          navTarget != null ||
          linkNav != null)
    ) {
      cachedNodeId ?: node.id(styleVp).also { cachedNodeId = it }
    } else {
      ""
    }
  layoutModifier =
    layoutModifier.applyNodeGesturesAndInert(
      node = node,
      styleVp = styleVp,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      lean = lean,
      env = env,
      renderFlags = renderFlags,
      nodeType = nodeType,
      effectiveLayoutDirection = effectiveLayoutDirection,
      isInert = isInert,
      dragXKey = dragXKey,
      dragYKey = dragYKey,
      committedDragX = committedDragX,
      committedDragY = committedDragY,
      liveDragTargetX = liveDragTargetX,
      liveDragTargetY = liveDragTargetY,
      hasDragStartAction = pointerDragStartAction,
      hasDragEndAction = pointerDragEndAction,
      dragAxis = dragAxis,
      physics = if (hasGesturesOrDrag && !isInert) node.gesturePhysicsSpec(styleVp) else null,
      hasTransformEndAction = (actionMask and CANVAS_ACTION_ON_TRANSFORM_END) != 0,
      hasTapAction = hasTapAction,
      hasDoubleTapAction = hasDoubleTapAction,
      hasLongPressAction = hasLongPressAction,
      eagerTapAction = eagerTapAction,
      navTarget = navTarget,
      linkNav = linkNav,
      tapNodeId = tapNodeId,
    )

  var contentPaddingModifier: Modifier = Modifier
  // The border-width inset, applied after the test tag and semantics below so their bounds stay
  // the border box (web `getBoundingClientRect`). Insets add, so the content lands where a single
  // padding of `padding + border` would put it.
  var borderInsetModifier: Modifier = Modifier
  if ((renderFlags and PADDING_OR_BORDER_FLAGS) != 0L) {
    val isScrollContainer =
      nodeType == ClientNodeType.SCROLL_VIEW ||
        node.isScrollableStack(styleVp, renderFlags, nodeType, lean)
    val skipsOuterBoxPadding =
      isScrollContainer ||
        nodeType == ClientNodeType.BUTTON ||
        nodeType == ClientNodeType.PICKER ||
        nodeType == ClientNodeType.DATE_PICKER
    if (!skipsOuterBoxPadding) {
      node
        .paddingWithBorder(styleVp, viewportState, renderFlags, null, effectiveLayoutDirection)
        ?.let { borderInsetModifier = Modifier.applyResolvedEdgeInsets(it) }
    }
    if (merged) {
      if (resolvedPadding != null) {
        if (isScrollContainer) {
          contentPaddingModifier = Modifier.applyResolvedEdgeInsets(resolvedPadding)
        } else if (hasPointerInputBetweenBoxAndPadding && !skipsOuterBoxPadding) {
          layoutModifier = layoutModifier.applyResolvedEdgeInsets(resolvedPadding, containingBlock)
        }
      }
    } else if (!skipsOuterBoxPadding) {
      if ((renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
        node.paddingInsets(styleVp, viewportState, renderFlags)?.let {
          layoutModifier = layoutModifier.applyResolvedEdgeInsets(it, containingBlock)
        }
      }
    } else if (isScrollContainer && (renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
      contentPaddingModifier =
        if (lean) {
          Modifier.resolvePaddingModifier(
            node,
            styleVp,
            viewportState,
            renderFlags,
            isMargin = false,
          )
        } else {
          Modifier.resolvePaddingModifier(node, isMargin = false)
        }
    }
  }

  layoutModifier =
    layoutModifier.applyDecoratedA11ySemantics(
      node = node,
      styleVp = styleVp,
      renderFlags = renderFlags,
      lean = lean,
      parentHandle = parentHandle,
      cachedNodeId = cachedNodeId,
      hasBoundsTransition = hasBoundsTransition,
      viewportState = viewportState,
    )
  // The core flags a node with a `cursor` as tap-or-nav, so only those pay for the read.
  if (hasTapOrNav && !pointerEventsNone) {
    aetherPointerIcon(node.layoutStyleCursor(styleVp))?.let {
      layoutModifier = layoutModifier.pointerHoverIcon(it)
    }
  }

  if ((renderFlags and RENDER_FLAG_HAS_LOGGING) != 0L) {
    layoutModifier = layoutModifier.trackImpression(node, styleVp)
  }
  if (
    hasGesturesOrDrag &&
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
      node.dataAttribute(styleVp, "android-gesture-exclusion") == "true"
  ) {
    layoutModifier = layoutModifier.systemGestureExclusion()
  }

  val prefetchInfo = extractPrefetchInfoFrom(rawLinkNav, eagerTapAction)
  val hasPrefetch = prefetchInfo != null && prefetchInfo.prefetchMode == PREFETCH_VIEWPORT
  if (hasPrefetch) {
    val prefetchScope =
      if (lean)
        (env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope())
      else rememberCoroutineScope()
    layoutModifier =
      layoutModifier.trackPrefetch(node, stateStore, layoutCache, prefetchScope, prefetchInfo, env)
  }
  layoutModifier = layoutModifier.then(borderInsetModifier)

  return DecoratedNodeModifiers(
    layoutModifier = layoutModifier,
    contentPaddingModifier = contentPaddingModifier,
    typedBorder = typedBorder,
    colorScheme = colorScheme,
    nodeLayoutDirection = nodeLayoutDirection,
    isInert = isInert,
    interactionTextColor = interactionTextColor,
    boundsFlipOffset = transitionStates?.boundsFlipOffset,
    cachedNodeId = cachedNodeId,
  )
}

/**
 * CSS `cursor` (`LayoutStyle.cursor`, a `CssCursor`) as the mouse / stylus pointer shown over the
 * node (ChromeOS, desktop mode, a connected mouse), or `null` for `auto` / unset, which leaves the
 * system's choice. Every keyword has an `android.view.PointerIcon` type; `none` hides the pointer.
 * iOS maps the interactive ones to a hover highlight (`NodeCursorModifier`).
 */
internal fun aetherPointerIcon(cursor: Int): PointerIcon? {
  val type =
    when (cursor) {
      2 -> android.view.PointerIcon.TYPE_ARROW // default
      3 -> android.view.PointerIcon.TYPE_NULL // none
      4 -> android.view.PointerIcon.TYPE_CONTEXT_MENU
      5 -> android.view.PointerIcon.TYPE_HELP
      6 -> android.view.PointerIcon.TYPE_HAND // pointer
      7,
      8 -> android.view.PointerIcon.TYPE_WAIT // progress, wait
      9 -> android.view.PointerIcon.TYPE_CELL
      10 -> android.view.PointerIcon.TYPE_CROSSHAIR
      11 -> android.view.PointerIcon.TYPE_TEXT
      12 -> android.view.PointerIcon.TYPE_VERTICAL_TEXT
      13 -> android.view.PointerIcon.TYPE_ALIAS
      14 -> android.view.PointerIcon.TYPE_COPY
      15,
      20 -> android.view.PointerIcon.TYPE_ALL_SCROLL // move, all-scroll
      16,
      17 -> android.view.PointerIcon.TYPE_NO_DROP // no-drop, not-allowed
      18 -> android.view.PointerIcon.TYPE_GRAB
      19 -> android.view.PointerIcon.TYPE_GRABBING
      21,
      24,
      26,
      31 -> android.view.PointerIcon.TYPE_HORIZONTAL_DOUBLE_ARROW // col / e / w / ew-resize
      22,
      23,
      25,
      32 -> android.view.PointerIcon.TYPE_VERTICAL_DOUBLE_ARROW // row / n / s / ns-resize
      27,
      30,
      33 -> android.view.PointerIcon.TYPE_TOP_RIGHT_DIAGONAL_DOUBLE_ARROW // ne / sw / nesw-resize
      28,
      29,
      34 -> android.view.PointerIcon.TYPE_TOP_LEFT_DIAGONAL_DOUBLE_ARROW // nw / se / nwse-resize
      35 -> android.view.PointerIcon.TYPE_ZOOM_IN
      36 -> android.view.PointerIcon.TYPE_ZOOM_OUT
      else -> return null // auto (1), unset
    }
  return PointerIcon(type)
}

internal fun UpbNode.isPointerEventsNone(
  vp: Long,
  renderFlags: Long = renderFlags(vp),
): Boolean =
  (renderFlags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L && layoutStylePointerEvents(vp) == 2
