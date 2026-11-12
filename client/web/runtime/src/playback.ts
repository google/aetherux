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

/**
 * The animation playback (STATE_SEMANTICS.md §16) for native view packages
 * with `"playback": true` (native_views/README.md §6.4), e.g.
 * `@aether/lottie`: the package feeds the standard playback props each frame
 * and renders `frame.progress`, so its player never runs its own clock.
 *
 * The same model as the core's `Playback`
 * (`core/src/playback.rs`), Android's and iOS's `Playback`, held to
 * it by `conformance/testdata/playback_corpus.json`. It integrates
 * `dt × speed` at the previous frame's speed (a speed change never jumps),
 * wraps and counts loops, freezes when paused, rests at the range start when
 * stopped, and resumes from a scrubbed progress.
 */

export type PlaybackState = 'playing' | 'paused' | 'stopped';

/** Parses the playback state prop; anything unrecognized is `stopped`. */
export function parsePlaybackState(value: unknown): PlaybackState {
  const s = typeof value === 'string' ? value.trim() : '';
  if (s === 'playing' || s === 'PLAYING' || s === 'play') return 'playing';
  if (s === 'paused' || s === 'PAUSED' || s === 'pause') return 'paused';
  return 'stopped';
}

/** One frame's playback props. `durationMs` is the whole animation at speed 1. */
export interface PlaybackInputs {
  tMs: number;
  durationMs: number;
  progress?: number | null;
  progressStart?: number;
  progressEnd?: number;
  speed?: number;
  state?: PlaybackState;
  looping?: boolean;
}

/**
 * The resolved frame. Hosts keep a frame loop running while `playing`, fire
 * the per-loop completion event when `loops` changes, and the end event when
 * `completed` becomes true.
 */
export interface PlaybackFrame {
  progress: number;
  playing: boolean;
  completed: boolean;
  stopped: boolean;
  loops: number;
}

const RANGE_EPS = 1e-6;
const SCRUB_EPS = 1e-4;

function finiteOr(v: number | undefined | null, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}

export class Playback {
  private lastTMs: number | null = null;
  private position = 0;
  private initialized = false;
  private loops = 0;
  private lastTicking = false;
  private lastSpeed = 0;

  /** Advances to `inputs.tMs` and resolves the frame. */
  advance(inputs: PlaybackInputs): PlaybackFrame {
    const pStart = clamp(finiteOr(inputs.progressStart, 0), 0, 1);
    const pEnd = clamp(finiteOr(inputs.progressEnd, 1), pStart, 1);
    const speed = finiteOr(inputs.speed, 1);
    const tMs = inputs.tMs;
    const state = inputs.state ?? 'stopped';

    if (state === 'stopped') {
      this.reset();
      this.lastTMs = tMs;
      return {
        progress: speed < 0 ? pEnd : pStart,
        playing: false,
        completed: false,
        stopped: true,
        loops: 0,
      };
    }

    const scrub = inputs.progress;
    if (typeof scrub === 'number' && Number.isFinite(scrub)) {
      // Playing again after a scrub continues from the scrubbed frame.
      const eff = clamp(scrub, pStart, pEnd);
      this.position = eff;
      this.initialized = true;
      this.lastTMs = tMs;
      this.lastTicking = false;
      const completed =
        speed < 0 ? eff <= pStart + SCRUB_EPS : eff >= pEnd - SCRUB_EPS;
      return {
        progress: eff,
        playing: false,
        completed,
        stopped: false,
        loops: 0,
      };
    }

    const durationMs = finiteOr(inputs.durationMs, 0);
    if (durationMs <= 0) {
      return {
        progress: pStart,
        playing: false,
        completed: false,
        stopped: false,
        loops: 0,
      };
    }

    const span = pEnd - pStart;
    if (span * durationMs <= RANGE_EPS) {
      return {
        progress: speed < 0 ? pStart : pEnd,
        playing: false,
        completed: true,
        stopped: false,
        loops: 0,
      };
    }

    // Paused (or speed 0) holds the frame but never reports playing.
    const ticking = state === 'playing' && speed !== 0;
    if (!this.initialized) {
      this.position = speed < 0 ? pEnd : pStart;
      this.initialized = true;
      this.loops = 0;
    }
    // A clock that went backwards (host reset) or a first frame moves nothing.
    const last = this.lastTMs;
    const dtMs =
      last !== null && Number.isFinite(tMs) && tMs > last ? tMs - last : 0;
    this.lastTMs = tMs;
    const wasTicking = this.lastTicking;
    const dtSpeed = this.lastSpeed;
    this.lastTicking = ticking;
    this.lastSpeed = speed;

    let p = clamp(this.position, pStart, pEnd);
    if (wasTicking && dtMs > 0) {
      p += (dtMs * dtSpeed) / durationMs;
      if (inputs.looping) {
        // Wrap into the range, counting each pass in either direction.
        const rel = (p - pStart) / span;
        const wraps = Math.floor(rel);
        if (wraps !== 0) this.loops += Math.abs(wraps);
        p = pStart + (rel - wraps) * span;
      } else {
        p = clamp(p, pStart, pEnd);
      }
    }
    this.position = p;
    const completed =
      !inputs.looping &&
      (speed < 0 ? p <= pStart + RANGE_EPS : p >= pEnd - RANGE_EPS);
    return {
      progress: p,
      playing: ticking && !completed,
      completed,
      stopped: false,
      loops: this.loops,
    };
  }

  private reset(): void {
    this.lastTMs = null;
    this.position = 0;
    this.initialized = false;
    this.loops = 0;
    this.lastTicking = false;
    this.lastSpeed = 0;
  }
}
