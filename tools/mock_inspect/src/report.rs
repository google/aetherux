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

//! Low-level detection result types shared by the pixel, asset, and state passes.

use serde::{Deserialize, Serialize};

/// Detected solid-fill container, pill, card, button, or divider in a mock.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceRegion {
    pub bounds_dp: [f32; 4],
    pub fill_hex: String,
    pub estimated_corner_radius_dp: f32,
    pub kind: String,
    /// Per-corner radii `[top-left, top-right, bottom-right, bottom-left]` when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radii_dp: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    /// Pixel bounds `[x0, y0, x1, y1)`.
    #[serde(skip)]
    pub(crate) px: [u32; 4],
    /// Packed `0xFFRRGGBB` fill (gradient: first stop).
    #[serde(skip)]
    pub(crate) fill_rgb: u32,
}

/// Linear gradient fill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    /// CSS angle: `180` = top-to-bottom, `90` = left-to-right.
    pub angle_deg: f32,
    pub stops: Vec<GradientStop>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub hex: String,
}

/// Uniform stroke around a surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub width_dp: f32,
    pub hex: String,
}

/// Drop shadow estimated from the falloff outside a surface edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub x_dp: f32,
    pub y_dp: f32,
    pub blur_dp: f32,
    pub color: String,
}

/// High-contrast foreground (text or icon) color cluster in a mock.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorSample {
    pub hex: String,
    pub sample_bounds_dp: [f32; 4],
    pub pixel_count: usize,
    pub backdrop_hex: String,
    /// Fraction of this cluster's extremum pixels that exactly equal `hex`. Solid glyph
    /// stems repeat one exact color (high share), while anti-aliasing halos spread across
    /// many neighboring shades (low share).
    #[serde(skip)]
    pub(crate) exact_share: f32,
}

/// Matched location and dimensions of a spec image asset (`assets/*.png`) inside a golden image.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetMatch {
    pub asset_name: String,
    pub native_px: [u32; 2],
    pub rendered_bounds_dp: [f32; 4],
    pub estimated_corner_radius_dp: f32,
    pub tint_hex: Option<String>,
    /// `false` when the asset could not be located in the primary frame or any state frame;
    /// `rendered_bounds_dp` then only carries its native `dp` size.
    #[serde(default = "default_true")]
    pub located: bool,
    /// State frame in which the asset was located when it does not appear in the primary
    /// frame (e.g. a filled/checked state icon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub located_in_state: Option<String>,
    /// `"icon"` (small monochrome/alpha glyph) or `"image"`.
    #[serde(default)]
    pub role: String,
    /// Match quality `0..1` (used to resolve overlapping placements of different assets).
    #[serde(skip)]
    pub(crate) score: f32,
}

fn default_true() -> bool {
    true
}

impl AssetMatch {
    /// Whether `rendered_bounds_dp` refers to a real placement inside the primary frame.
    pub(crate) fn is_in_primary_frame(&self) -> bool {
        self.located && self.located_in_state.is_none()
    }
}

/// Horizontal layout band segmented by background rows or dividers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutBand {
    pub y_start_dp: f32,
    pub y_end_dp: f32,
    pub height_dp: f32,
    pub background_hex: String,
    pub content_x_range_dp: [f32; 2],
}

/// Pixel delta summary between consecutive state frames.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDelta {
    pub step_index: usize,
    pub command: String,
    pub golden_file: String,
    pub viewport_dp: [f32; 2],
    pub changed_bbox_dp: Option<[f32; 4]>,
    pub dominant_colors_hex: Vec<String>,
}
