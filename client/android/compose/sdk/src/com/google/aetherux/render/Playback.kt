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

import kotlin.math.abs
import kotlin.math.floor

/**
 * The animation playback (STATE_SEMANTICS.md §16) for native view packages with `"playback": true`
 * (native_views/README.md §6.4), e.g. `@aether/lottie`: the package feeds the standard playback
 * props each frame and renders [Frame.progress], so its player never runs its own clock.
 *
 * The same model as the core's `playback::Playback` (`core/src/playback.rs`), the web runtime's
 * `playback.ts` and iOS `Playback`, held to it by `conformance/testdata/playback_corpus.json`. It
 * integrates `dt × speed` at the previous frame's speed (a speed change never jumps), wraps and
 * counts loops, freezes when paused, rests at the range start when stopped, and resumes from a
 * scrubbed progress.
 */
class Playback {
  /** The playback state prop. Anything unrecognized is [STOPPED], the default. */
  enum class State {
    PLAYING,
    PAUSED,
    STOPPED;

    companion object {
      fun parse(value: String?): State =
        when (value?.trim()) {
          "playing",
          "PLAYING",
          "play" -> PLAYING
          "paused",
          "PAUSED",
          "pause" -> PAUSED
          else -> STOPPED
        }
    }
  }

  /** One frame's playback props. [durationMs] is the whole animation at speed 1. */
  data class Inputs(
    val tMs: Double,
    val durationMs: Double,
    val progress: Double? = null,
    val progressStart: Double = 0.0,
    val progressEnd: Double = 1.0,
    val speed: Double = 1.0,
    val state: State = State.STOPPED,
    val looping: Boolean = false,
  )

  /**
   * The resolved frame. Hosts keep a frame loop running while [playing], fire the per-loop
   * completion event when [loops] changes, and the end event when [completed] becomes true.
   */
  data class Frame(
    val progress: Double,
    val playing: Boolean,
    val completed: Boolean,
    val stopped: Boolean,
    val loops: Int,
  )

  private var lastTMs: Double? = null
  private var position = 0.0
  private var initialized = false
  private var loops = 0
  private var lastTicking = false
  private var lastSpeed = 0.0

  /** Advances to [Inputs.tMs] and resolves the frame. */
  fun advance(inputs: Inputs): Frame {
    val pStart = finiteOr(inputs.progressStart, 0.0).coerceIn(0.0, 1.0)
    val pEnd = finiteOr(inputs.progressEnd, 1.0).coerceIn(pStart, 1.0)
    val speed = finiteOr(inputs.speed, 1.0)
    val tMs = inputs.tMs

    if (inputs.state == State.STOPPED) {
      reset()
      lastTMs = tMs
      return Frame(
        progress = if (speed < 0) pEnd else pStart,
        playing = false,
        completed = false,
        stopped = true,
        loops = 0,
      )
    }

    val scrub = inputs.progress?.takeIf { it.isFinite() }
    if (scrub != null) {
      // Playing again after a scrub continues from the scrubbed frame.
      val eff = scrub.coerceIn(pStart, pEnd)
      position = eff
      initialized = true
      lastTMs = tMs
      lastTicking = false
      val completed = if (speed < 0) eff <= pStart + SCRUB_EPS else eff >= pEnd - SCRUB_EPS
      return Frame(eff, playing = false, completed = completed, stopped = false, loops = 0)
    }

    val durationMs = finiteOr(inputs.durationMs, 0.0)
    if (durationMs <= 0) {
      return Frame(pStart, playing = false, completed = false, stopped = false, loops = 0)
    }

    val span = pEnd - pStart
    if (span * durationMs <= RANGE_EPS) {
      return Frame(
        progress = if (speed < 0) pStart else pEnd,
        playing = false,
        completed = true,
        stopped = false,
        loops = 0,
      )
    }

    // Paused (or speed 0) holds the frame but never reports playing.
    val ticking = inputs.state == State.PLAYING && speed != 0.0
    if (!initialized) {
      position = if (speed < 0) pEnd else pStart
      initialized = true
      loops = 0
    }
    // A clock that went backwards (host reset) or a first frame moves nothing.
    val last = lastTMs
    val dtMs = if (last != null && tMs.isFinite() && tMs > last) tMs - last else 0.0
    lastTMs = tMs
    val wasTicking = lastTicking
    val dtSpeed = lastSpeed
    lastTicking = ticking
    lastSpeed = speed

    var p = position.coerceIn(pStart, pEnd)
    if (wasTicking && dtMs > 0) {
      p += dtMs * dtSpeed / durationMs
      if (inputs.looping) {
        // Wrap into the range, counting each pass in either direction.
        val rel = (p - pStart) / span
        val wraps = floor(rel)
        if (wraps != 0.0) {
          loops += minOf(abs(wraps), Int.MAX_VALUE.toDouble()).toInt()
        }
        p = pStart + (rel - wraps) * span
      } else {
        p = p.coerceIn(pStart, pEnd)
      }
    }
    position = p
    val completed =
      !inputs.looping && (if (speed < 0) p <= pStart + RANGE_EPS else p >= pEnd - RANGE_EPS)
    return Frame(p, playing = ticking && !completed, completed = completed, stopped = false, loops)
  }

  private fun reset() {
    lastTMs = null
    position = 0.0
    initialized = false
    loops = 0
    lastTicking = false
    lastSpeed = 0.0
  }

  private companion object {
    const val RANGE_EPS = 1e-6
    const val SCRUB_EPS = 1e-4

    fun finiteOr(v: Double, fallback: Double): Double = if (v.isFinite()) v else fallback
  }
}
