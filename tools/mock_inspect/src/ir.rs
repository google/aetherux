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

//! MockIR: the versioned, format-neutral JSON contract produced by `aether inspect` and
//! consumed by emitters and other tools (`schema/mock_ir.v1.schema.json`).

use serde::{Deserialize, Serialize};

use crate::content::TextLine;
use crate::report::{Border, ColorSample, Gradient, LayoutBand, Shadow, StateDelta, SurfaceRegion};

/// Schema identifier. Additive changes keep `v1`; breaking changes bump the major version.
pub const SCHEMA: &str = "aether.mock_ir.v1";

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MockIr {
    pub schema: String,
    pub frame: FrameInfo,
    pub palette: Vec<PaletteColor>,
    pub type_styles: Vec<TypeStyle>,
    pub root: Node,
    pub assets: Vec<AssetSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<StateDiff>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub responsive: Vec<ResponsiveFrame>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguities: Vec<Ambiguity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub perf: Perf,
    /// Raw pixel-level detections (flat lists) for debugging and calibration tooling.
    pub detections: Detections,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameInfo {
    pub name: String,
    pub file: String,
    pub width_px: u32,
    pub height_px: u32,
    pub width_dp: f32,
    pub height_dp: f32,
    pub scale: f32,
    pub scale_confidence: String,
    pub scale_source: String,
    /// `light` | `dark` (from canvas luminance).
    pub mode: String,
    pub canvas_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_token: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub transparent_canvas: bool,
    /// Font family whose metrics were assumed for font-size estimation.
    pub font_family: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteColor {
    pub id: String,
    pub hex: String,
    pub role: String,
    pub uses: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// `exact` (ΔE < 1) | `near` (ΔE < 3) | `off-token`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_match: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeStyle {
    pub id: String,
    pub font_size_dp: f32,
    pub font_weight: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height_dp: Option<f32>,
    pub uses: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Fill {
    /// `solid` | `linear-gradient` | `image`.
    pub kind: String,
    pub hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Layout {
    /// `vertical` | `horizontal` | `overlay` | `none` (single child or empty).
    pub axis: String,
    /// `[top, right, bottom, left]`.
    pub padding_dp: [f32; 4],
    /// Median gap between children (snapped to the 4dp grid when within 1dp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_dp: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_token: Option<String>,
    /// All gaps when they are not uniform (spread > 2dp).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps_dp: Vec<f32>,
    /// Cross-axis alignment: `start` | `center` | `end` | `stretch` | `mixed`.
    pub align: String,
    /// Main-axis distribution: `start` | `center` | `end` | `space-between`.
    pub justify: String,
    /// Child indices preceded by a flexible spacer (large free-space gap).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spacer_before: Vec<usize>,
    pub confidence: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sizing {
    /// `fill` | `fixed`.
    pub width: String,
    /// `fill` | `fixed`.
    pub height: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TextInfo {
    pub style: String,
    pub font_size_dp: f32,
    pub font_weight: u16,
    pub color_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height_dp: Option<f32>,
    /// `start` | `center` | `end`.
    pub align: String,
    pub block: usize,
    pub glyphs: usize,
    pub confidence: f32,
    #[serde(default)]
    pub weight_confidence: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IconInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint_token: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepeatInfo {
    pub count: usize,
    pub pitch_dp: f32,
    pub axis: String,
    pub item_bounds_dp: Vec<[f32; 4]>,
}

/// A node of the inferred layout tree.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    /// `frame` | `surface` | `stack` | `text` | `icon` | `image` | `divider` | `repeat`.
    pub kind: String,
    pub bounds_dp: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_dp: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radii_dp: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizing: Option<Sizing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatInfo>,
    /// Inferred grouping with no visible surface of its own.
    #[serde(default, rename = "virtual", skip_serializing_if = "is_false")]
    pub is_virtual: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
}

impl Node {
    /// Pre-order traversal.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node, usize)) {
        fn go<'a>(n: &'a Node, depth: usize, f: &mut dyn FnMut(&'a Node, usize)) {
            f(n, depth);
            for c in &n.children {
                go(c, depth + 1, f);
            }
        }
        go(self, 0, f);
    }

    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Node)) {
        f(self);
        for c in &mut self.children {
            c.walk_mut(f);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Placement {
    pub bounds_dp: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_dp: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetSummary {
    pub name: String,
    pub native_px: [u32; 2],
    pub role: String,
    pub located: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub located_in_state: Option<String>,
    pub placements: Vec<Placement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementChange {
    /// Primary-frame node id (absent for appeared elements).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: String,
    /// `fill` | `color` | `asset` | `appeared` | `disappeared` | `moved` | `resized`.
    pub change: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub bounds_dp: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDiff {
    pub name: String,
    pub file: String,
    pub viewport_dp: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_bbox_dp: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dominant_colors_hex: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<ElementChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponsiveElement {
    pub id: String,
    /// `fill` (tracks frame width) | `fixed` | `changed`.
    pub width: String,
    pub widths_dp: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponsiveFrame {
    pub name: String,
    pub file: String,
    pub width_dp: f32,
    pub height_dp: f32,
    pub root_axis: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<ResponsiveElement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ambiguity {
    pub id: String,
    pub ids: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Perf {
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub degraded: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Detections {
    pub surfaces: Vec<SurfaceRegion>,
    pub foreground_colors: Vec<ColorSample>,
    pub layout_bands: Vec<LayoutBand>,
    pub text_lines: Vec<TextLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub state_deltas: Vec<StateDelta>,
}
