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

//! Dual-thumb range slider math (STATE_SEMANTICS.md §33).
//!
//! Reference quantization, clamping, minimum-distance enforcement, and accessible step adjustments
//! mirrored by Android, iOS, Flutter, and Web and pinned by
//! `conformance/testdata/range_slider_vectors.json`.

fn quantize(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let clamped = if v.is_finite() { v.clamp(min, max) } else { min };
    if step.is_finite() && step > 0.0 {
        let snapped = min + ((clamped - min) / step).round() * step;
        snapped.clamp(min, max)
    } else {
        clamped
    }
}

/// Clamps and quantizes `(start, end)` to `[min, max]` with `end - start >= min_distance`.
/// When the thumbs would violate `min_distance`, the moved thumb (`moved_start`) yields to the
/// stationary thumb.
pub fn clamp_range(
    start: f64,
    end: f64,
    min: f64,
    max: f64,
    step: f64,
    min_distance: f64,
    moved_start: bool,
) -> (f64, f64) {
    if !min.is_finite() || !max.is_finite() || max <= min {
        return (min, min);
    }
    let span = max - min;
    let dist = if min_distance.is_finite() && min_distance > 0.0 {
        min_distance.min(span)
    } else {
        0.0
    };
    let mut s = quantize(start, min, max, step);
    let mut e = quantize(end, min, max, step);
    if e - s < dist {
        if moved_start {
            s = quantize(e - dist, min, max, step);
            if e - s < dist {
                s = (e - dist).max(min);
            }
        } else {
            e = quantize(s + dist, min, max, step);
            if e - s < dist {
                e = (s + dist).min(max);
            }
        }
    }
    if e < s {
        if moved_start {
            s = e;
        } else {
            e = s;
        }
    }
    (s, e)
}

/// Adjusts one thumb by `delta_steps` (default increment: `step` when `> 0`, else `(max - min) / 10`).
pub fn step_range(
    start: f64,
    end: f64,
    min: f64,
    max: f64,
    step: f64,
    min_distance: f64,
    thumb_start: bool,
    delta_steps: i32,
) -> (f64, f64) {
    if !min.is_finite() || !max.is_finite() || max <= min {
        return (min, min);
    }
    let inc = if step.is_finite() && step > 0.0 { step } else { (max - min) / 10.0 };
    let delta = inc * (delta_steps as f64);
    if thumb_start {
        clamp_range(start + delta, end, min, max, step, min_distance, true)
    } else {
        clamp_range(start, end + delta, min, max, step, min_distance, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> serde_json::Value {
        serde_json::from_str(include_str!(env!("RANGE_SLIDER_VECTORS_JSON"))).unwrap()
    }

    #[test]
    fn clamp_and_step_vectors() {
        let v = vectors();
        for c in v["clamp"].as_array().unwrap() {
            let (s, e) = clamp_range(
                c["start"].as_f64().unwrap(),
                c["end"].as_f64().unwrap(),
                c["min"].as_f64().unwrap(),
                c["max"].as_f64().unwrap(),
                c["step"].as_f64().unwrap(),
                c["min_distance"].as_f64().unwrap(),
                c["moved_start"].as_bool().unwrap(),
            );
            let exp_s = c["expected_start"].as_f64().unwrap();
            let exp_e = c["expected_end"].as_f64().unwrap();
            assert!((s - exp_s).abs() <= 1e-4 && (e - exp_e).abs() <= 1e-4, "{c}: got ({s}, {e})");
        }
        for c in v["step"].as_array().unwrap() {
            let (s, e) = step_range(
                c["start"].as_f64().unwrap(),
                c["end"].as_f64().unwrap(),
                c["min"].as_f64().unwrap(),
                c["max"].as_f64().unwrap(),
                c["step"].as_f64().unwrap(),
                c["min_distance"].as_f64().unwrap(),
                c["thumb_start"].as_bool().unwrap(),
                c["delta_steps"].as_i64().unwrap() as i32,
            );
            let exp_s = c["expected_start"].as_f64().unwrap();
            let exp_e = c["expected_end"].as_f64().unwrap();
            assert!((s - exp_s).abs() <= 1e-4 && (e - exp_e).abs() <= 1e-4, "{c}: got ({s}, {e})");
        }
    }
}
