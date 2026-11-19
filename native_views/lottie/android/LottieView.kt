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

package com.google.aetherux.views.lottie

import android.graphics.Color as AndroidColor
import android.graphics.PointF
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import com.airbnb.lottie.LottieProperty
import com.airbnb.lottie.compose.LottieAnimation
import com.airbnb.lottie.compose.LottieCompositionSpec
import com.airbnb.lottie.compose.LottieDynamicProperties
import com.airbnb.lottie.compose.LottieDynamicProperty
import com.airbnb.lottie.compose.rememberLottieComposition
import com.airbnb.lottie.model.KeyPath
import com.airbnb.lottie.value.ScaleXY
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewProps
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.Playback

/** Payloads larger than this are not parsed (native_views/lottie/README.md, Security). */
private const val MAX_LOTTIE_BYTES = 4 * 1024 * 1024

private val LOTTIE_POLICY =
  NativeViewPolicy(
    declaredCapabilities = setOf("network"),
    untrustedAllow = setOf("network"),
    untrustedBlocked = false,
    networkSchemes = setOf("https"),
    gatedProps = mapOf("url" to setOf("network")),
  )

/** Registers `@aether/lottie` (`component: "Lottie"`). Called by the generated registry. */
fun registerLottie() {
  NativeViews.register("Lottie", policy = LOTTIE_POLICY) { modifier -> LottieView(modifier) }
}

@Composable
private fun com.google.aetherux.render.NativeViewScope.LottieView(modifier: Modifier) {
  val src = props.string("src")
  val url = props.string("url")?.takeIf { isNetworkUrlAllowed(it) }
  val resource = props.string("resource")
  val spec =
    when {
      !src.isNullOrEmpty() && src.length <= MAX_LOTTIE_BYTES ->
        LottieCompositionSpec.JsonString(src)
      !url.isNullOrEmpty() -> LottieCompositionSpec.Url(url)
      !resource.isNullOrEmpty() -> LottieCompositionSpec.Asset(resource)
      else -> null
    }
  if (spec == null) {
    Fallback(modifier)
    return
  }
  val cache = props.boolean("cache") ?: true
  val result = rememberLottieComposition(spec, cacheKey = if (cache) spec.toString() else null)
  val composition = result.value

  // onLoad / onLoadError, once per source.
  LaunchedEffect(spec, composition != null, result.isFailure) {
    if (composition != null) dispatch("onLoad")
    if (result.isFailure) {
      dispatch("onLoadError", "message" to (result.error?.message ?: "load failed"))
    }
  }

  if (composition == null) {
    // The `fallback` (poster) while loading and after a failure.
    Fallback(modifier)
    return
  }

  val startFrame = composition.startFrame.toDouble()
  val frameSpan = (composition.endFrame - composition.startFrame).toDouble()
  fun normFrame(f: Double?): Double? = f?.let {
    if (frameSpan > 0.0) ((it - startFrame) / frameSpan).coerceIn(0.0, 1.0) else 0.0
  }

  val inputs =
    Playback.Inputs(
      tMs = 0.0,
      durationMs = composition.duration.toDouble(),
      progress = props.number("progress") ?: normFrame(props.number("frame")),
      progressStart = props.number("progressStart") ?: normFrame(props.number("frameStart")) ?: 0.0,
      progressEnd = props.number("progressEnd") ?: normFrame(props.number("frameEnd")) ?: 1.0,
      speed = props.number("playbackSpeed") ?: 1.0,
      state = Playback.State.parse(props.string("playbackState")),
      looping = props.boolean("loop") ?: false,
    )
  val currentInputs by rememberUpdatedState(inputs)
  val playback = remember(composition) { Playback() }
  var progress by remember(composition) { mutableDoubleStateOf(0.0) }
  val edges = remember(composition) { CompletionEdges() }
  val dispatchRef by rememberUpdatedState(this)

  // One frame on every prop change, then a frame loop while playing (STATE_SEMANTICS.md §16).
  LaunchedEffect(composition, inputs) {
    fun step(tMs: Double): Boolean {
      val frame = playback.advance(currentInputs.copy(tMs = tMs))
      progress = frame.progress
      val loopEnded = edges.lastLoops >= 0 && frame.loops != edges.lastLoops && !frame.stopped
      edges.lastLoops = frame.loops
      val completedEdge = frame.completed && !edges.fired
      if (!frame.completed) edges.fired = false
      if (completedEdge || loopEnded) {
        if (frame.completed) edges.fired = true
        dispatchRef.dispatch(
          "onAnimationComplete",
          "progress" to frame.progress,
          "playing" to frame.playing,
        )
      }
      return frame.playing
    }
    var playing = withFrameNanos { step(it / 1_000_000.0) }
    while (playing) {
      playing = withFrameNanos { step(it / 1_000_000.0) }
    }
  }

  val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
  val flip = rtl && (props.boolean("flipForRtl") ?: false)
  Box(modifier) {
    LottieAnimation(
      composition = composition,
      progress = { progress.toFloat() },
      modifier = if (flip) Modifier.scale(scaleX = -1f, scaleY = 1f) else Modifier,
      dynamicProperties = valueOverrides(props),
      contentScale = contentScale(props.string("contentMode")),
      safeMode = true,
    )
  }
}

/** The completion edges already reported (per-loop and end-of-range, STATE_SEMANTICS.md §16). */
private class CompletionEdges(var lastLoops: Int = -1, var fired: Boolean = false)

private fun contentScale(mode: String?): ContentScale =
  when (mode) {
    "fill" -> ContentScale.Crop
    "stretch" -> ContentScale.FillBounds
    "center" -> ContentScale.None
    else -> ContentScale.Fit
  }

/**
 * `valueOverrides` ([{keyPath, property, value}]) as lottie-android dynamic properties. Colors are
 * `#RRGGBB` / `#AARRGGBB` strings or ARGB integers; opacities are 0..100.
 */
@Suppress("UNCHECKED_CAST")
private fun valueOverrides(props: NativeViewProps): LottieDynamicProperties? {
  val list = props.list("valueOverrides") ?: return null
  val out = ArrayList<LottieDynamicProperty<*>>()
  for (item in list) {
    val o = item as? Map<String, Any?> ?: continue
    val keys = (o["keyPath"] as? List<Any?>)?.map { it.toString() }?.toTypedArray() ?: arrayOf("**")
    val keyPath = KeyPath(*keys)
    val value = o["value"]
    val num = (value as? Number)?.toDouble() ?: value?.toString()?.toDoubleOrNull()
    when (o["property"]) {
      "color" ->
        color(value)?.let { out.add(LottieDynamicProperty(LottieProperty.COLOR, keyPath, it)) }
      "stroke_color" ->
        color(value)?.let {
          out.add(LottieDynamicProperty(LottieProperty.STROKE_COLOR, keyPath, it))
        }
      "opacity" ->
        num?.let { out.add(LottieDynamicProperty(LottieProperty.OPACITY, keyPath, it.toInt())) }
      "transform_opacity" ->
        num?.let {
          out.add(LottieDynamicProperty(LottieProperty.TRANSFORM_OPACITY, keyPath, it.toInt()))
        }
      "stroke_width" ->
        num?.let {
          out.add(LottieDynamicProperty(LottieProperty.STROKE_WIDTH, keyPath, it.toFloat()))
        }
      "transform_rotation" ->
        num?.let {
          out.add(LottieDynamicProperty(LottieProperty.TRANSFORM_ROTATION, keyPath, it.toFloat()))
        }
      "transform_position" ->
        point(value)?.let {
          out.add(LottieDynamicProperty(LottieProperty.TRANSFORM_POSITION, keyPath, it))
        }
      "transform_anchor" ->
        point(value)?.let {
          out.add(LottieDynamicProperty(LottieProperty.TRANSFORM_ANCHOR_POINT, keyPath, it))
        }
      "transform_scale" ->
        point(value)?.let {
          out.add(
            LottieDynamicProperty(
              LottieProperty.TRANSFORM_SCALE,
              keyPath,
              ScaleXY(it.x / 100f, it.y / 100f),
            )
          )
        }
    }
  }
  return if (out.isEmpty()) null else LottieDynamicProperties(out)
}

private fun color(value: Any?): Int? =
  when (value) {
    is Number -> value.toLong().toInt()
    is String -> runCatching { AndroidColor.parseColor(value) }.getOrNull()
    else -> null
  }

@Suppress("UNCHECKED_CAST")
private fun point(value: Any?): PointF? {
  val l = value as? List<Any?> ?: return null
  val x =
    (l.getOrNull(0) as? Number)?.toFloat()
      ?: l.getOrNull(0)?.toString()?.toFloatOrNull()
      ?: return null
  val y =
    (l.getOrNull(1) as? Number)?.toFloat()
      ?: l.getOrNull(1)?.toString()?.toFloatOrNull()
      ?: return null
  return PointF(x, y)
}
