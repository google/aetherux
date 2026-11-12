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

//! Declarative transition semantics shared by every client (STATE_SEMANTICS.md §17).
//!
//! The clients animate with their own toolkits (CSS transitions, Compose `Animatable`,
//! SwiftUI animations) and mirror these functions: curve parsing and sampling, per-track
//! timing resolution, and the end of a batch for `onTransitionComplete`. This module is the
//! reference that `conformance/testdata/transition_vectors.json` pins; the Kotlin and Swift
//! tests replay the same vectors.

/// Cubic Bézier control points `(x1, y1, x2, y2)` of a timing curve.
pub type CurvePoints = [f64; 4];

/// CSS `ease-in-out`, the fallback for an empty or unknown curve.
pub const EASE_IN_OUT: CurvePoints = [0.42, 0.0, 0.58, 1.0];

/// The control points of `curve` (§17.2). Keywords have their CSS definitions; underscore,
/// camelCase and upper-case spellings are accepted. `cubic-bezier(x1, y1, x2, y2)` clamps the
/// x coordinates to [0, 1]. Anything else is `ease-in-out`.
pub fn parse_curve(curve: &str) -> CurvePoints {
    let trimmed = curve.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(args) = lower.strip_prefix("cubic-bezier(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<Option<f64>> =
            args.split(',').map(|p| p.trim().parse::<f64>().ok()).collect();
        if parts.len() == 4 && parts.iter().all(|p| p.map(f64::is_finite).unwrap_or(false)) {
            let v: Vec<f64> = parts.into_iter().map(Option::unwrap).collect();
            return [v[0].clamp(0.0, 1.0), v[1], v[2].clamp(0.0, 1.0), v[3]];
        }
        return EASE_IN_OUT;
    }
    let key: String = lower.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    match key.as_str() {
        "linear" => [0.0, 0.0, 1.0, 1.0],
        "ease" => [0.25, 0.1, 0.25, 1.0],
        "easein" => [0.42, 0.0, 1.0, 1.0],
        "easeout" => [0.0, 0.0, 0.58, 1.0],
        _ => EASE_IN_OUT,
    }
}

fn bezier(p1: f64, p2: f64, u: f64) -> f64 {
    let v = 1.0 - u;
    3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
}

fn bezier_derivative(p1: f64, p2: f64, u: f64) -> f64 {
    let v = 1.0 - u;
    3.0 * v * v * p1 + 6.0 * v * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// The eased progress of `curve` at linear progress `t` (§17.2): solves `x(u) = t` by
/// Newton-Raphson (8 iterations) with a bisection fallback, then returns `y(u)`. `t` is
/// clamped to [0, 1]; the endpoints map to 0 and 1 exactly.
pub fn sample_curve(points: CurvePoints, t: f64) -> f64 {
    let [x1, y1, x2, y2] = points;
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    const EPS: f64 = 1e-6;
    let mut u = t;
    for _ in 0..8 {
        let x = bezier(x1, x2, u) - t;
        if x.abs() < EPS {
            return bezier(y1, y2, u);
        }
        let d = bezier_derivative(x1, x2, u);
        if d.abs() < EPS {
            break;
        }
        u -= x / d;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    u = t;
    while hi - lo > EPS {
        let x = bezier(x1, x2, u);
        if (x - t).abs() < EPS {
            break;
        }
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) / 2.0;
    }
    bezier(y1, y2, u)
}

/// A transition track's resolved timing (§17.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackTiming {
    pub duration_ms: i32,
    pub delay_ms: i32,
    pub curve: String,
}

/// Resolves a track's timing: the track's own values, else the enclosing `AnimationConfig`,
/// else `LayoutStyle.transition_duration_ms`, else 1000 ms / `ease-in-out`.
pub fn resolve_timing(
    track_duration_ms: i32,
    track_delay_ms: i32,
    track_curve: &str,
    animation_duration_ms: i32,
    animation_delay_ms: i32,
    animation_curve: &str,
    transition_duration_ms: i32,
) -> TrackTiming {
    let duration_ms = if track_duration_ms > 0 {
        track_duration_ms
    } else if animation_duration_ms > 0 {
        animation_duration_ms
    } else if transition_duration_ms > 0 {
        transition_duration_ms
    } else {
        1000
    };
    let delay_ms = if track_delay_ms > 0 { track_delay_ms } else { animation_delay_ms.max(0) };
    let curve = if !track_curve.is_empty() {
        track_curve
    } else if !animation_curve.is_empty() {
        animation_curve
    } else {
        "ease-in-out"
    };
    TrackTiming { duration_ms, delay_ms, curve: curve.to_string() }
}

/// Whether a track is a transition track (§17): any phase flag makes it one.
pub fn is_transition_track(
    transition_on_change: bool,
    animate_on_mount: bool,
    animate_on_unmount: bool,
) -> bool {
    transition_on_change || animate_on_mount || animate_on_unmount
}

/// The end of a batch, in ms after it began (§17.5): the latest `delay + duration` over the
/// started tracks. 0 when nothing started (and then nothing dispatches).
pub fn batch_end_ms(started: &[(i32, i32)]) -> i32 {
    started.iter().map(|&(delay, duration)| delay.max(0) + duration.max(0)).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> serde_json::Value {
        serde_json::from_str(include_str!(env!("TRANSITION_VECTORS_JSON"))).unwrap()
    }

    #[test]
    fn curve_vectors() {
        let v = vectors();
        let curves = v["curves"].as_array().unwrap();
        assert!(curves.len() >= 15);
        for c in curves {
            let name = c["curve"].as_str().unwrap();
            let pts = parse_curve(name);
            let want: Vec<f64> =
                c["points"].as_array().unwrap().iter().map(|p| p.as_f64().unwrap()).collect();
            for i in 0..4 {
                assert!((pts[i] - want[i]).abs() < 1e-6, "{name}: points {pts:?} want {want:?}");
            }
            for s in c["samples"].as_array().unwrap() {
                let t = s[0].as_f64().unwrap();
                let y = s[1].as_f64().unwrap();
                let got = sample_curve(pts, t);
                assert!((got - y).abs() < 1e-4, "{name} at {t}: got {got} want {y}");
            }
        }
    }

    #[test]
    fn timing_vectors() {
        let v = vectors();
        for c in v["timing"].as_array().unwrap() {
            let num = |o: &serde_json::Value, k: &str| {
                o.get(k).and_then(|x| x.as_i64()).unwrap_or(0) as i32
            };
            let st = |o: &serde_json::Value, k: &str| {
                o.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
            };
            let (tr, an, want) = (&c["track"], &c["animation"], &c["want"]);
            let got = resolve_timing(
                num(tr, "duration_ms"),
                num(tr, "delay_ms"),
                &st(tr, "curve"),
                num(an, "duration_ms"),
                num(an, "delay_ms"),
                &st(an, "curve"),
                c["transition_duration_ms"].as_i64().unwrap() as i32,
            );
            let expected = TrackTiming {
                duration_ms: num(want, "duration_ms"),
                delay_ms: num(want, "delay_ms"),
                curve: st(want, "curve"),
            };
            assert_eq!(got, expected, "{}", c["name"]);
        }
    }

    #[test]
    fn batch_vectors() {
        let v = vectors();
        for c in v["batches"].as_array().unwrap() {
            let started: Vec<(i32, i32)> = c["started"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_i64().unwrap() as i32, p[1].as_i64().unwrap() as i32))
                .collect();
            assert_eq!(
                batch_end_ms(&started),
                c["end_ms"].as_i64().unwrap() as i32,
                "{}",
                c["name"]
            );
        }
    }

    #[test]
    fn transition_track_flags() {
        assert!(!is_transition_track(false, false, false));
        assert!(is_transition_track(true, false, false));
        assert!(is_transition_track(false, true, false));
        assert!(is_transition_track(false, false, true));
    }

    #[test]
    fn sampling_is_monotonic_for_monotonic_curves() {
        for pts in [
            parse_curve("ease"),
            parse_curve("cubic-bezier(0.4, 0, 0.2, 1)"),
            parse_curve("linear"),
        ] {
            let mut prev = 0.0;
            for i in 0..=100 {
                let y = sample_curve(pts, i as f64 / 100.0);
                assert!(y + 1e-9 >= prev, "{pts:?} not monotonic at {i}");
                prev = y;
            }
        }
    }
}
