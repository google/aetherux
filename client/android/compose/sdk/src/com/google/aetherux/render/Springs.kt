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

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.sin
import kotlin.math.sqrt

/** A `SpringSpec` as authored (STATE_SEMANTICS.md §30): unset numbers are `null`. */
data class SpringFields(
  val preset: Int = 0,
  val stiffness: Float? = null,
  val dampingRatio: Float? = null,
  val mass: Float? = null,
  val restThreshold: Float? = null,
)

/**
 * Physics springs (STATE_SEMANTICS.md §30), mirroring `common/src/spring.rs` and pinned by
 * `conformance/testdata/spring_vectors.json` (`TransitionsTest`). Positions are normalized: a
 * spring starts at 0 and settles at 1, velocities in travel per second.
 */
internal object SpringMath {
  const val UNSPECIFIED = 0
  const val PLATFORM_DEFAULT = 1
  const val SNAPPY = 2
  const val BOUNCY = 3
  const val GENTLE = 4
  const val EFFECTS = 5
  const val DEFAULT_REST_THRESHOLD = 0.001
  const val MAX_SETTLE_MS = 10_000

  /** A resolved spring. */
  data class Params(
    val stiffness: Double,
    val dampingRatio: Double,
    val mass: Double,
    val restThreshold: Double,
  ) {
    val omega0: Double
      get() = sqrt(stiffness / mass)
  }

  /**
   * `(dampingRatio, stiffness)` of a preset (§30.1). Android resolves with the Material 3 motion
   * scheme springs; [apple] gives the SwiftUI table the other clients use on Apple hosts.
   */
  fun presetValues(preset: Int, apple: Boolean = false): Pair<Double, Double> {
    if (apple) {
      fun swiftui(duration: Double, bounce: Double): Pair<Double, Double> {
        val w = 2.0 * PI / duration
        return (1.0 - bounce) to w * w
      }
      return when (preset) {
        SNAPPY -> swiftui(0.5, 0.15)
        BOUNCY -> swiftui(0.5, 0.3)
        GENTLE -> swiftui(0.8, 0.0)
        else -> swiftui(0.5, 0.0)
      }
    }
    return when (preset) {
      SNAPPY -> 0.9 to 1400.0
      BOUNCY -> 0.6 to 800.0
      GENTLE -> 0.9 to 300.0
      EFFECTS -> 1.0 to 1600.0
      else -> 0.9 to 700.0
    }
  }

  /**
   * Resolves [fields] (§30.1), or `null` when they name no spring (no preset, stiffness or damping
   * ratio). [effectsProperty]: opacity and color, whose platform default is the effects spring.
   */
  fun resolve(fields: SpringFields?, effectsProperty: Boolean, apple: Boolean = false): Params? {
    if (fields == null) return null
    if (fields.preset == UNSPECIFIED && fields.stiffness == null && fields.dampingRatio == null) {
      return null
    }
    val base =
      when {
        fields.preset in SNAPPY..EFFECTS -> fields.preset
        effectsProperty -> EFFECTS
        else -> PLATFORM_DEFAULT
      }
    val (z, k) = presetValues(base, apple)
    fun positive(v: Float?, d: Double): Double =
      v?.toDouble()?.takeIf { it.isFinite() && it > 0.0 } ?: d
    return Params(
      stiffness = positive(fields.stiffness, k),
      dampingRatio = positive(fields.dampingRatio, z),
      mass = positive(fields.mass, 1.0),
      restThreshold = positive(fields.restThreshold, DEFAULT_REST_THRESHOLD),
    )
  }

  /** The normalized `(position, velocity)` [t] seconds after starting at 0 with velocity [v0]. */
  fun state(p: Params, v0: Double, t: Double): Pair<Double, Double> {
    if (t <= 0.0) return 0.0 to v0
    val w0 = p.omega0
    val z = p.dampingRatio
    val y0 = -1.0
    if (abs(z - 1.0) < 1e-6) {
      val e = exp(-w0 * t)
      val b = v0 + w0 * y0
      return (1.0 + e * (y0 + b * t)) to e * (b - w0 * (y0 + b * t))
    }
    if (z < 1.0) {
      val wd = w0 * sqrt(1.0 - z * z)
      val b = (v0 + z * w0 * y0) / wd
      val e = exp(-z * w0 * t)
      val c = cos(wd * t)
      val s = sin(wd * t)
      return (1.0 + e * (y0 * c + b * s)) to
        e * ((b * wd - z * w0 * y0) * c - (y0 * wd + z * w0 * b) * s)
    }
    val root = sqrt(z * z - 1.0)
    val r1 = -w0 * (z - root)
    val r2 = -w0 * (z + root)
    val c2 = (v0 - r1 * y0) / (r2 - r1)
    val c1 = y0 - c2
    val e1 = exp(r1 * t)
    val e2 = exp(r2 * t)
    return (1.0 + c1 * e1 + c2 * e2) to c1 * r1 * e1 + c2 * r2 * e2
  }

  /**
   * The first whole millisecond at which the spring is within `restThreshold` of its target and
   * slower than `restThreshold · ω0` (§30.2): when a spring track's batch ends.
   */
  fun settleMs(p: Params, v0: Double = 0.0): Int {
    val r = p.restThreshold
    val vmax = r * p.omega0
    for (ms in 0..MAX_SETTLE_MS) {
      val (x, v) = state(p, v0, ms / 1000.0)
      if (abs(x - 1.0) < r && abs(v) < vmax) return ms
    }
    return MAX_SETTLE_MS
  }

  /**
   * The Compose animation spec of a resolved timing (§30.3): a Compose `spring` for a spring track
   * (`Animatable.animateTo` keeps the in-flight velocity when a change re-targets it), else the
   * exact timing curve. A spring has no delay of its own: callers wait `timing.delayMs` first
   * ([awaitSpringDelay]).
   */
  fun <T> spec(timing: TransitionMath.Timing): FiniteAnimationSpec<T> {
    val p =
      timing.spring
        ?: return tween(timing.durationMs, timing.delayMs, resolveComposeEasing(timing.curve))
    return spring(dampingRatio = p.dampingRatio.toFloat(), stiffness = (p.stiffness / p.mass).toFloat())
  }

  /**
   * [spec] for a `Float` track: the spring's rest threshold, a fraction of the travel, scaled to
   * [travel] in the property's units.
   */
  fun floatSpec(timing: TransitionMath.Timing, travel: Float): FiniteAnimationSpec<Float> {
    val p =
      timing.spring
        ?: return tween(timing.durationMs, timing.delayMs, resolveComposeEasing(timing.curve))
    return spring(
      dampingRatio = p.dampingRatio.toFloat(),
      stiffness = (p.stiffness / p.mass).toFloat(),
      visibilityThreshold = (p.restThreshold * abs(travel)).toFloat().coerceAtLeast(1e-4f),
    )
  }

  /** Waits a spring track's delay, which a Compose `spring` cannot carry itself. */
  suspend fun awaitSpringDelay(timing: TransitionMath.Timing) {
    if (timing.spring != null && timing.delayMs > 0) kotlinx.coroutines.delay(timing.delayMs.toLong())
  }
}
