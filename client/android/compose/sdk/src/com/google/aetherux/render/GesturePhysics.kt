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

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sign

/** A node's `GestureConfig` physics (STATE_SEMANTICS.md §31), `null` fields when unset. */
internal data class GesturePhysicsSpec(
  val minX: Float? = null,
  val maxX: Float? = null,
  val minY: Float? = null,
  val maxY: Float? = null,
  val hasBounds: Boolean = false,
  val behavior: Int = 0,
  val coefficient: Float? = null,
  val snapX: List<Float> = emptyList(),
  val snapY: List<Float> = emptyList(),
  /** Snap points as fractions of the node's width / height (§31.3). */
  val snapFractionsX: List<Float> = emptyList(),
  val snapFractionsY: List<Float> = emptyList(),
  val releaseSpring: SpringFields? = null,
  val snapIndexKey: String? = null,
  val scaleKey: String? = null,
  val rotationKey: String? = null,
  val minScale: Float? = null,
  val maxScale: Float? = null,
  val minRotation: Float? = null,
  val maxRotation: Float? = null,
  val transformBehavior: Int = 0,
) {
  /** Whether a release can move the drag keys (bounds or snap points). */
  val settlesOnRelease: Boolean
    get() =
      hasBounds ||
        snapX.isNotEmpty() ||
        snapY.isNotEmpty() ||
        snapFractionsX.isNotEmpty() ||
        snapFractionsY.isNotEmpty()

  /** The x snap points for a node [widthDp] wide (§31.3): dp points, then fractions × width. */
  fun resolvedSnapX(widthDp: Float): List<Float> =
    GesturePhysics.resolveSnapPoints(snapX, snapFractionsX, widthDp)

  /** The y snap points for a node [heightDp] tall. */
  fun resolvedSnapY(heightDp: Float): List<Float> =
    GesturePhysics.resolveSnapPoints(snapY, snapFractionsY, heightDp)

  /** The release spring (§31.3): the authored one, else the platform default. */
  fun releaseParams(apple: Boolean = false): SpringMath.Params =
    SpringMath.resolve(releaseSpring, effectsProperty = false, apple = apple)
      ?: SpringMath.resolve(SpringFields(preset = SpringMath.PLATFORM_DEFAULT), false, apple)!!
}

/** One keyed axis of a release (§31.3): its key, released value, target and velocity (dp/s). */
internal data class ReleaseMove(val key: String, val from: Double, val to: Double, val v: Double)

/**
 * Springs every [moves] key from its value and velocity to its target on [params], writing each
 * frame's values in one batch through [write], then calling [onFrame] (§31.3, §31.4).
 */
internal suspend fun runReleaseSprings(
  moves: List<ReleaseMove>,
  params: SpringMath.Params,
  stateStore: StateStore,
  write: (String, Double) -> Unit,
  onFrame: () -> Unit,
) {
  val plans =
    moves.map { m ->
      val travel = m.to - m.from
      val v0 = if (abs(travel) > 1e-6) m.v / travel else 0.0
      Triple(m, v0, SpringMath.settleMs(params, v0))
    }
  val hasClock =
    kotlin.coroutines.coroutineContext[androidx.compose.runtime.MonotonicFrameClock] != null
  val startNanos = System.nanoTime()
  while (true) {
    if (hasClock) {
      androidx.compose.runtime.withFrameNanos {}
    } else {
      kotlinx.coroutines.delay(16L)
    }
    val ms = (System.nanoTime() - startNanos) / 1_000_000.0
    var done = true
    stateStore.beginBatch()
    try {
      for ((m, v0, settle) in plans) {
        val travel = m.to - m.from
        if (abs(travel) <= 1e-6 || ms >= settle) {
          write(m.key, m.to)
        } else {
          done = false
          write(m.key, m.from + travel * SpringMath.state(params, v0, ms / 1000.0).first)
        }
      }
    } finally {
      stateStore.commitBatch()
    }
    onFrame()
    if (done) break
  }
}

/** The [GesturePhysicsSpec] of [this] node, `null` when it sets no physics. */
internal fun UpbNode.gesturePhysicsSpec(vp: Long): GesturePhysicsSpec? {
  if (!isValid) return null
  val snapX = List(gestureSnapPointsXCount(vp)) { gestureSnapPointsX(vp, it) }
  val snapY = List(gestureSnapPointsYCount(vp)) { gestureSnapPointsY(vp, it) }
  val fracX = List(gestureSnapFractionsXCount(vp)) { gestureSnapFractionsX(vp, it) }
  val fracY = List(gestureSnapFractionsYCount(vp)) { gestureSnapFractionsY(vp, it) }
  val minX = if (hasGestureBoundsMinX(vp)) gestureBoundsMinX(vp) else null
  val maxX = if (hasGestureBoundsMaxX(vp)) gestureBoundsMaxX(vp) else null
  val minY = if (hasGestureBoundsMinY(vp)) gestureBoundsMinY(vp) else null
  val maxY = if (hasGestureBoundsMaxY(vp)) gestureBoundsMaxY(vp) else null
  val hasBounds = minX != null || maxX != null || minY != null || maxY != null
  val scaleKey = gestureScaleKey(vp).ifEmpty { null }
  val rotationKey = gestureRotationKey(vp).ifEmpty { null }
  val snapIndexKey = gestureSnapIndexKey(vp).ifEmpty { null }
  if (
    !hasBounds &&
      snapX.isEmpty() &&
      snapY.isEmpty() &&
      fracX.isEmpty() &&
      fracY.isEmpty() &&
      scaleKey == null &&
      rotationKey == null &&
      snapIndexKey == null
  ) {
    return null
  }
  return GesturePhysicsSpec(
    minX = minX,
    maxX = maxX,
    minY = minY,
    maxY = maxY,
    hasBounds = hasBounds,
    behavior = gestureBoundsBehavior(vp),
    coefficient =
      if (hasGestureBoundsRubberBandCoefficient(vp)) gestureBoundsRubberBandCoefficient(vp)
      else null,
    snapX = snapX,
    snapY = snapY,
    snapFractionsX = fracX,
    snapFractionsY = fracY,
    releaseSpring =
      SpringFields(
        preset = gestureReleaseSpringPreset(vp),
        stiffness =
          if (hasGestureReleaseSpringStiffness(vp)) gestureReleaseSpringStiffness(vp) else null,
        dampingRatio =
          if (hasGestureReleaseSpringDampingRatio(vp)) gestureReleaseSpringDampingRatio(vp)
          else null,
        mass = if (hasGestureReleaseSpringMass(vp)) gestureReleaseSpringMass(vp) else null,
        restThreshold =
          if (hasGestureReleaseSpringRestThreshold(vp)) gestureReleaseSpringRestThreshold(vp)
          else null,
      ),
    snapIndexKey = snapIndexKey,
    scaleKey = scaleKey,
    rotationKey = rotationKey,
    minScale = if (hasGestureMinScale(vp)) gestureMinScale(vp) else null,
    maxScale = if (hasGestureMaxScale(vp)) gestureMaxScale(vp) else null,
    minRotation = if (hasGestureMinRotation(vp)) gestureMinRotation(vp) else null,
    maxRotation = if (hasGestureMaxRotation(vp)) gestureMaxRotation(vp) else null,
    transformBehavior = gestureTransformBehavior(vp),
  )
}

/**
 * Gesture physics (STATE_SEMANTICS.md §31), mirroring `common/src/gestures.rs` and pinned by
 * `conformance/testdata/gesture_vectors.json` (`AetherHostCommandTest`). Lengths are dp and
 * velocities dp/s. Android is the Material family: drags clamp at their bounds by default and a
 * release projects with the spline-based decay Android scrolling uses. [apple] gives the Apple
 * family the other clients use on Apple hosts.
 */
internal object GesturePhysics {
  const val CLAMP = 2
  const val RUBBER_BAND = 3
  const val DEFAULT_RUBBER_BAND_COEFFICIENT = 0.55
  const val DEFAULT_RUBBER_BAND_DIMENSION = 400.0
  const val APPLE_DECELERATION_RATE = 0.998
  const val MATERIAL_SCROLL_FRICTION = 0.015
  private const val MATERIAL_INFLEXION = 0.35
  private const val MATERIAL_PHYSICAL_COEFF = 9.80665 * 39.37 * 160.0 * 0.84

  fun isRubberBand(behavior: Int, apple: Boolean = false): Boolean =
    when (behavior) {
      CLAMP -> false
      RUBBER_BAND -> true
      else -> apple
    }

  /**
   * The rubber band's dimension (§31.2): the node's size along the axis measured at drag start
   * ([measured], dp), else the bounds' span, else the default.
   */
  fun rubberBandDimension(measured: Double?, min: Double?, max: Double?): Double =
    measured?.takeIf { it.isFinite() && it >= 1.0 }
      ?: if (min != null && max != null && max - min >= 1.0) max - min
      else DEFAULT_RUBBER_BAND_DIMENSION

  /** The presented value of a drag whose unbounded value is [raw] (§31.2). */
  fun applyBounds(
    raw: Double,
    min: Double?,
    max: Double?,
    behavior: Int,
    coefficient: Double?,
    apple: Boolean = false,
    dimension: Double? = null,
  ): Double =
    bounded(
      raw,
      min,
      max,
      isRubberBand(behavior, apple),
      coefficient,
      rubberBandDimension(dimension, min, max),
    )

  private fun bounded(
    raw: Double,
    min: Double?,
    max: Double?,
    rubber: Boolean,
    coefficient: Double?,
    d: Double,
  ): Double {
    val c =
      coefficient?.takeIf { it.isFinite() && it > 0.0 } ?: DEFAULT_RUBBER_BAND_COEFFICIENT
    fun band(x: Double) = (1.0 - 1.0 / (x * c / d + 1.0)) * d
    if (min != null && raw < min) return if (rubber) min - band(min - raw) else min
    if (max != null && raw > max) return if (rubber) max + band(raw - max) else max
    return raw
  }

  /** How far a fling at [velocity] carries (§31.3). */
  fun flingDistance(velocity: Double, apple: Boolean = false): Double {
    if (!velocity.isFinite() || velocity == 0.0) return 0.0
    if (apple) {
      val r = APPLE_DECELERATION_RATE
      return velocity / 1000.0 * r / (1.0 - r)
    }
    val decel = ln(0.78) / ln(0.9)
    val fc = MATERIAL_SCROLL_FRICTION * MATERIAL_PHYSICAL_COEFF
    val l = ln(MATERIAL_INFLEXION * abs(velocity) / fc)
    return sign(velocity) * fc * exp(decel / (decel - 1.0) * l)
  }

  /**
   * The snap points of one axis (§31.3): [points] (dp), then each of [fractions] times [size],
   * the node's size along the axis measured at drag start (0 when not finite and positive).
   */
  fun resolveSnapPoints(points: List<Float>, fractions: List<Float>, size: Float): List<Float> {
    if (fractions.isEmpty()) return points
    val dim = if (size.isFinite() && size > 0f) size else 0f
    return points + fractions.map { it * dim + 0f }
  }

  /** The index of the snap point nearest [value] (ties: lower index), or -1. */
  fun nearestSnap(value: Double, points: List<Float>): Int {
    var best = -1
    var bestD = Double.MAX_VALUE
    points.forEachIndexed { i, p ->
      val d = abs(p - value)
      if (d < bestD) {
        best = i
        bestD = d
      }
    }
    return best
  }

  /**
   * Where a release comes to rest (§31.3): `(target, snapIndex)` (index -1 without snap points),
   * or `null` when the value stays where it was released.
   */
  fun releaseTarget(
    position: Double,
    velocity: Double,
    points: List<Float>,
    min: Double?,
    max: Double?,
    apple: Boolean = false,
  ): Pair<Double, Int>? {
    if (points.isNotEmpty()) {
      var p = position + flingDistance(velocity, apple)
      if (min != null) p = max(p, min)
      if (max != null) p = min(p, max)
      val i = nearestSnap(p, points)
      return points[i].toDouble() to i
    }
    if (min != null && position < min) return min to -1
    if (max != null && position > max) return max to -1
    return null
  }

  /** A pinch's scale (§31.4): start × gesture scale, within the limits. */
  fun pinchScale(start: Double, gestureScale: Double, min: Double?, max: Double?): Double {
    var s = start * gestureScale
    if (max != null) s = min(s, max)
    if (min != null) s = max(s, min)
    return s
  }

  val SCALE_RUBBER_BAND_DIMENSION = ln(2.0)
  const val ROTATION_RUBBER_BAND_DIMENSION = 90.0

  /**
   * Whether `transform_behavior` rubber-bands pinch and rotation (§31.4): only an explicit clamp
   * clamps, in either family, as both platforms' photo viewers over-scale and spring back.
   */
  fun isTransformRubberBand(behavior: Int): Boolean = behavior != CLAMP

  /** A pinch's presented scale (§31.4), rubber-banded in log space. */
  fun boundedScale(
    start: Double,
    gestureScale: Double,
    min: Double?,
    max: Double?,
    behavior: Int,
  ): Double {
    val s = start * gestureScale
    if (!isTransformRubberBand(behavior)) return pinchScale(start, gestureScale, min, max)
    if (s.isNaN() || s <= 0.0) return min ?: s
    val lo = min?.takeIf { it > 0.0 }?.let { ln(it) }
    val hi = max?.takeIf { it > 0.0 }?.let { ln(it) }
    val d = if (lo != null && hi != null && hi - lo > 1e-6) hi - lo else SCALE_RUBBER_BAND_DIMENSION
    return exp(bounded(ln(s), lo, hi, true, null, d))
  }

  /** A rotation's presented angle in degrees (§31.4). */
  fun boundedRotation(
    start: Double,
    gestureDegrees: Double,
    min: Double?,
    max: Double?,
    behavior: Int,
  ): Double {
    val d = if (min != null && max != null && max - min >= 1.0) max - min
      else ROTATION_RUBBER_BAND_DIMENSION
    return bounded(start + gestureDegrees, min, max, isTransformRubberBand(behavior), null, d)
  }

  /** The limit a pinch or rotation springs back to, or `null` (§31.4). */
  fun transformSettleTarget(value: Double, min: Double?, max: Double?): Double? =
    when {
      min != null && value < min -> min
      max != null && value > max -> max
      else -> null
    }
}
