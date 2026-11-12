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

import Foundation

/// The animation playback (STATE_SEMANTICS.md §16) for native view packages with
/// `"playback": true` (native_views/README.md §6.4), e.g. `@aether/lottie`: the package feeds the
/// standard playback props each frame and renders `Frame.progress`, so its player never runs its
/// own clock.
///
/// The same model as the core's `playback::Playback` (`core/src/playback.rs`), the web
/// runtime's `playback.ts` and Android's `Playback`, held to it by
/// `conformance/testdata/playback_corpus.json`. It integrates `dt × speed` at the previous
/// frame's speed (a speed change never jumps), wraps and counts loops, freezes when paused, rests
/// at the range start when stopped, and resumes from a scrubbed progress.
public struct Playback: Sendable {
  /// The playback state prop. Anything unrecognized is `.stopped`, the default.
  public enum State: Sendable {
    case playing
    case paused
    case stopped

    public static func parse(_ value: String?) -> State {
      switch value?.trimmingCharacters(in: .whitespaces) {
      case "playing", "PLAYING", "play": return .playing
      case "paused", "PAUSED", "pause": return .paused
      default: return .stopped
      }
    }
  }

  /// One frame's playback props. `durationMs` is the whole animation at speed 1.
  public struct Inputs: Sendable {
    public var tMs: Double
    public var durationMs: Double
    public var progress: Double?
    public var progressStart: Double
    public var progressEnd: Double
    public var speed: Double
    public var state: State
    public var looping: Bool

    public init(
      tMs: Double, durationMs: Double, progress: Double? = nil, progressStart: Double = 0,
      progressEnd: Double = 1, speed: Double = 1, state: State = .stopped, looping: Bool = false
    ) {
      self.tMs = tMs
      self.durationMs = durationMs
      self.progress = progress
      self.progressStart = progressStart
      self.progressEnd = progressEnd
      self.speed = speed
      self.state = state
      self.looping = looping
    }
  }

  /// The resolved frame. Hosts keep a display link running while `playing`, fire the per-loop
  /// completion event when `loops` changes, and the end event when `completed` becomes true.
  public struct Frame: Equatable, Sendable {
    public var progress: Double
    public var playing: Bool
    public var completed: Bool
    public var stopped: Bool
    public var loops: Int
  }

  private static let rangeEps = 1e-6
  private static let scrubEps = 1e-4

  private var lastTMs: Double?
  private var position = 0.0
  private var initialized = false
  private var loops = 0
  private var lastTicking = false
  private var lastSpeed = 0.0

  public init() {}

  /// Advances to `inputs.tMs` and resolves the frame.
  public mutating func advance(_ inputs: Inputs) -> Frame {
    let pStart = min(max(Self.finiteOr(inputs.progressStart, 0), 0), 1)
    let pEnd = min(max(Self.finiteOr(inputs.progressEnd, 1), pStart), 1)
    let speed = Self.finiteOr(inputs.speed, 1)
    let tMs = inputs.tMs

    if inputs.state == .stopped {
      self = Playback()
      lastTMs = tMs
      return Frame(
        progress: speed < 0 ? pEnd : pStart, playing: false, completed: false, stopped: true,
        loops: 0)
    }

    if let scrub = inputs.progress, scrub.isFinite {
      // Playing again after a scrub continues from the scrubbed frame.
      let eff = min(max(scrub, pStart), pEnd)
      position = eff
      initialized = true
      lastTMs = tMs
      lastTicking = false
      let completed = speed < 0 ? eff <= pStart + Self.scrubEps : eff >= pEnd - Self.scrubEps
      return Frame(progress: eff, playing: false, completed: completed, stopped: false, loops: 0)
    }

    let durationMs = Self.finiteOr(inputs.durationMs, 0)
    if durationMs <= 0 {
      return Frame(progress: pStart, playing: false, completed: false, stopped: false, loops: 0)
    }

    let span = pEnd - pStart
    if span * durationMs <= Self.rangeEps {
      return Frame(
        progress: speed < 0 ? pStart : pEnd, playing: false, completed: true, stopped: false,
        loops: 0)
    }

    // Paused (or speed 0) holds the frame but never reports playing.
    let ticking = inputs.state == .playing && speed != 0
    if !initialized {
      position = speed < 0 ? pEnd : pStart
      initialized = true
      loops = 0
    }
    // A clock that went backwards (host reset) or a first frame moves nothing.
    var dtMs = 0.0
    if let last = lastTMs, tMs.isFinite, tMs > last { dtMs = tMs - last }
    lastTMs = tMs
    let wasTicking = lastTicking
    let dtSpeed = lastSpeed
    lastTicking = ticking
    lastSpeed = speed

    var p = min(max(position, pStart), pEnd)
    if wasTicking && dtMs > 0 {
      p += dtMs * dtSpeed / durationMs
      if inputs.looping {
        // Wrap into the range, counting each pass in either direction.
        let rel = (p - pStart) / span
        let wraps = rel.rounded(.down)
        if wraps != 0 {
          loops += Int(min(abs(wraps), Double(Int32.max)))
        }
        p = pStart + (rel - wraps) * span
      } else {
        p = min(max(p, pStart), pEnd)
      }
    }
    position = p
    let completed =
      !inputs.looping && (speed < 0 ? p <= pStart + Self.rangeEps : p >= pEnd - Self.rangeEps)
    return Frame(
      progress: p, playing: ticking && !completed, completed: completed, stopped: false,
      loops: loops)
  }

  private static func finiteOr(_ v: Double, _ fallback: Double) -> Double {
    v.isFinite ? v : fallback
  }
}
