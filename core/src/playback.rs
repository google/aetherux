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

//! The animation playback (STATE_SEMANTICS.md §16), independent of what it
//! animates.
//!
//! SVG playback (`canvas2d.rs`) and native view packages with
//! `"playback": true` (native_views/README.md §6.4, e.g. `@aether/lottie`)
//! share this model. The web runtime (`playback.ts`), Android
//! (`Playback.kt`) and iOS (`Playback.swift`) implement the same
//! model and are held to it by one corpus,
//! `conformance/testdata/playback_corpus.json`.
//!
//! The playback integrates `dt × speed` (at the previous frame's speed, so a
//! speed change never jumps), wraps and counts loops, freezes when paused,
//! rests at the start of the range when stopped, and resumes from a scrubbed
//! `progress`.

/// The playback state prop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackState {
    /// Parses the wire spelling; anything unrecognized is `Stopped`, the
    /// default for an unset playback state.
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "playing" | "PLAYING" | "play" => Self::Playing,
            "paused" | "PAUSED" | "pause" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// One frame's playback props.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackInputs {
    /// The host's monotonic clock, in ms.
    pub t_ms: f64,
    /// Length of the whole animation (progress 0..1) at speed 1, in ms.
    pub duration_ms: f64,
    /// A scrubbed position (`progress` prop), which overrides playback.
    pub progress: Option<f64>,
    pub progress_start: f64,
    pub progress_end: f64,
    pub speed: f64,
    pub state: PlaybackState,
    pub looping: bool,
}

impl Default for PlaybackInputs {
    fn default() -> Self {
        Self {
            t_ms: 0.0,
            duration_ms: 0.0,
            progress: None,
            progress_start: 0.0,
            progress_end: 1.0,
            speed: 1.0,
            state: PlaybackState::Stopped,
            looping: false,
        }
    }
}

/// The resolved frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackFrame {
    /// Normalized position to render, in `[progress_start, progress_end]`.
    pub progress: f64,
    /// The playback is advancing (drives the host's frame loop).
    pub playing: bool,
    /// A non-looping playback reached the end of the range for its direction
    /// (or a scrub sits there).
    pub completed: bool,
    pub stopped: bool,
    /// Completed passes through the range while looping. Hosts fire the
    /// per-loop completion event when this changes.
    pub loops: u32,
}

/// The playback's state between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playback {
    /// The clock at the previous frame.
    pub last_t_ms: Option<f64>,
    /// Normalized position.
    pub progress: f64,
    /// Whether `progress` has been placed (at the start of the range for the
    /// playback direction) yet.
    pub initialized: bool,
    pub loops: u32,
    /// Whether the playback was moving since `last_t_ms`, and at what speed:
    /// the interval to this frame is integrated at the previous frame's speed.
    pub last_ticking: bool,
    pub last_speed: f64,
}

const RANGE_EPS: f64 = 1e-6;
const SCRUB_EPS: f64 = 1e-4;

impl Playback {
    /// Advances to `inputs.t_ms` and resolves the frame.
    pub fn advance(&mut self, inputs: &PlaybackInputs) -> PlaybackFrame {
        let p_start = finite_or(inputs.progress_start, 0.0).clamp(0.0, 1.0);
        let p_end = finite_or(inputs.progress_end, 1.0).clamp(p_start, 1.0);
        let speed = finite_or(inputs.speed, 1.0);
        let t_ms = inputs.t_ms;

        if inputs.state == PlaybackState::Stopped {
            *self = Playback { last_t_ms: Some(t_ms), ..Default::default() };
            return PlaybackFrame {
                progress: if speed < 0.0 { p_end } else { p_start },
                playing: false,
                completed: false,
                stopped: true,
                loops: 0,
            };
        }

        if let Some(p) = inputs.progress.filter(|p| p.is_finite()) {
            // Playing again after a scrub continues from the scrubbed frame.
            let eff = p.clamp(p_start, p_end);
            self.progress = eff;
            self.initialized = true;
            self.last_t_ms = Some(t_ms);
            self.last_ticking = false;
            let completed =
                if speed < 0.0 { eff <= p_start + SCRUB_EPS } else { eff >= p_end - SCRUB_EPS };
            return PlaybackFrame {
                progress: eff,
                playing: false,
                completed,
                stopped: false,
                loops: 0,
            };
        }

        let duration_ms = finite_or(inputs.duration_ms, 0.0);
        if duration_ms <= 0.0 {
            return PlaybackFrame {
                progress: p_start,
                playing: false,
                completed: false,
                stopped: false,
                loops: 0,
            };
        }

        let span = p_end - p_start;
        if span * duration_ms <= RANGE_EPS {
            return PlaybackFrame {
                progress: if speed < 0.0 { p_start } else { p_end },
                playing: false,
                completed: true,
                stopped: false,
                loops: 0,
            };
        }

        // Paused (or speed 0) holds the frame but never reports `playing`.
        let ticking = inputs.state == PlaybackState::Playing && speed != 0.0;
        if !self.initialized {
            self.progress = if speed < 0.0 { p_end } else { p_start };
            self.initialized = true;
            self.loops = 0;
        }
        // A clock that went backwards (host reset) or a first frame moves nothing.
        let dt_ms = match self.last_t_ms {
            Some(last) if t_ms.is_finite() && t_ms > last => t_ms - last,
            _ => 0.0,
        };
        self.last_t_ms = Some(t_ms);
        let (was_ticking, dt_speed) = (self.last_ticking, self.last_speed);
        self.last_ticking = ticking;
        self.last_speed = speed;

        let mut p = self.progress.clamp(p_start, p_end);
        if was_ticking && dt_ms > 0.0 {
            p += dt_ms * dt_speed / duration_ms;
            if inputs.looping {
                // Wrap into the range, counting each pass in either direction.
                let rel = (p - p_start) / span;
                let wraps = rel.floor();
                if wraps != 0.0 {
                    self.loops = self.loops.wrapping_add(wraps.abs().min(u32::MAX as f64) as u32);
                }
                p = p_start + (rel - wraps) * span;
            } else {
                p = p.clamp(p_start, p_end);
            }
        }
        self.progress = p;
        let completed = !inputs.looping
            && if speed < 0.0 { p <= p_start + RANGE_EPS } else { p >= p_end - RANGE_EPS };
        PlaybackFrame {
            progress: p,
            playing: ticking && !completed,
            completed,
            stopped: false,
            loops: self.loops,
        }
    }
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `conformance/testdata/playback_corpus.json`, the corpus the
    /// web, Android and iOS playbacks run too.
    #[test]
    fn conformance_corpus() {
        let text = include_str!(env!("PLAYBACK_CORPUS_JSON"));
        let corpus: serde_json::Value = serde_json::from_str(text).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 10, "corpus too small");
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let mut ph = Playback::default();
            for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
                let input = &step["in"];
                let num = |k: &str, d: f64| input.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
                let inputs = PlaybackInputs {
                    t_ms: num("t", 0.0),
                    duration_ms: num("duration", case["duration"].as_f64().unwrap_or(1000.0)),
                    progress: input.get("progress").and_then(|v| v.as_f64()),
                    progress_start: num("start", 0.0),
                    progress_end: num("end", 1.0),
                    speed: num("speed", 1.0),
                    state: PlaybackState::parse(
                        input.get("state").and_then(|v| v.as_str()).unwrap_or("playing"),
                    ),
                    looping: input.get("loop").and_then(|v| v.as_bool()).unwrap_or(false),
                };
                let got = ph.advance(&inputs);
                let want = &step["out"];
                let ctx = format!("{name} step {i}: {inputs:?} -> {got:?}");
                let wp = want["progress"].as_f64().unwrap();
                assert!((got.progress - wp).abs() < 1e-9, "{ctx}: progress want {wp}");
                for (k, g) in [
                    ("playing", got.playing),
                    ("completed", got.completed),
                    ("stopped", got.stopped),
                ] {
                    if let Some(w) = want.get(k).and_then(|v| v.as_bool()) {
                        assert_eq!(g, w, "{ctx}: {k}");
                    }
                }
                if let Some(w) = want.get("loops").and_then(|v| v.as_u64()) {
                    assert_eq!(got.loops as u64, w, "{ctx}: loops");
                }
            }
        }
    }

    #[test]
    fn parse_playback_state() {
        assert_eq!(PlaybackState::parse("playing"), PlaybackState::Playing);
        assert_eq!(PlaybackState::parse("PAUSED"), PlaybackState::Paused);
        assert_eq!(PlaybackState::parse(""), PlaybackState::Stopped);
        assert_eq!(PlaybackState::parse("bogus"), PlaybackState::Stopped);
    }
}
