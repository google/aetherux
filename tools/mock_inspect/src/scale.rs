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

//! Export-scale (`px` per `dp`) detection.

use serde::{Deserialize, Serialize};

use crate::io::Frame;

/// Detected export scale and how it was determined.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleInfo {
    pub scale: f32,
    /// `high` | `medium` | `low`.
    pub confidence: String,
    /// `explicit` | `filename_suffix` | `png_phys` | `device_width` | `default`.
    pub source: String,
}

/// Common logical frame widths (`dp`) for phones, tablets, and desktops.
const DEVICE_WIDTHS_DP: &[f32] = &[
    320.0, 360.0, 375.0, 390.0, 393.0, 400.0, 411.0, 412.0, 414.0, 428.0, 430.0, 600.0, 744.0,
    768.0, 800.0, 820.0, 834.0, 1024.0, 1280.0, 1366.0, 1440.0, 1920.0,
];

/// Candidate export scales, integer scales first.
const SCALES: &[f32] = &[2.0, 3.0, 1.0, 4.0, 1.5, 2.625, 3.5];

fn info(scale: f32, confidence: &str, source: &str) -> ScaleInfo {
    ScaleInfo { scale, confidence: confidence.to_string(), source: source.to_string() }
}

/// Detects the export scale of `frame`, preferring an explicit value.
pub fn detect_scale(frame: &Frame, explicit: Option<f32>) -> ScaleInfo {
    if let Some(s) = explicit.filter(|s| s.is_finite() && *s > 0.0) {
        return info(s, "high", "explicit");
    }
    if let Some(s) = frame.suffix_scale {
        return info(s, "high", "filename_suffix");
    }
    if let Some(s) = frame.phys_scale {
        return info(s, "high", "png_phys");
    }
    let w = frame.rgba.width() as f32;
    let h = frame.rgba.height() as f32;
    let candidates: Vec<f32> = SCALES
        .iter()
        .copied()
        .filter(|s| DEVICE_WIDTHS_DP.iter().any(|d| (w / s - d).abs() <= 0.51))
        .collect();
    match candidates.as_slice() {
        [] => info(1.0, "low", "default"),
        [only] => info(*only, "medium", "device_width"),
        many => {
            // Tall (portrait) frames are usually phone exports at higher scales; wide frames
            // are usually desktop exports at 1x.
            let portrait = h > w * 1.3;
            let pick = if portrait {
                many.iter().copied().fold(f32::MIN, f32::max)
            } else {
                many.iter().copied().fold(f32::MAX, f32::min)
            };
            info(pick, "low", "device_width")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn frame(w: u32, h: u32, suffix: Option<f32>) -> Frame {
        Frame {
            name: "f".into(),
            file_name: "f.png".into(),
            rgba: RgbaImage::new(w, h),
            transparent: false,
            suffix_scale: suffix,
            phys_scale: None,
        }
    }

    #[test]
    fn detects_scale_from_suffix_and_device_widths() {
        assert_eq!(detect_scale(&frame(10, 10, Some(3.0)), None).scale, 3.0);
        assert_eq!(detect_scale(&frame(10, 10, None), Some(1.5)).source, "explicit");
        let iphone = detect_scale(&frame(1170, 2532, None), None);
        assert_eq!((iphone.scale, iphone.source.as_str()), (3.0, "device_width"));
        assert_eq!(detect_scale(&frame(750, 1334, None), None).scale, 2.0);
        assert_eq!(detect_scale(&frame(480, 300, None), None).scale, 1.5);
        let desktop = detect_scale(&frame(1440, 900, None), None);
        assert_eq!(desktop.scale, 1.0);
        assert_eq!(detect_scale(&frame(517, 300, None), None).source, "default");
    }
}
