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

//! `aether_mock_inspect`: a format-neutral inspector for exported UI mocks
//! (Figma/Sketch/Penpot PNG/SVG exports, screenshots, and reference goldens).
//!
//! The crate measures layout structure (containment tree, stacks, padding, gaps,
//! alignment, repeats), surfaces (fills, gradients, radii, borders, shadows), text
//! (font size/weight/line height/color), icons, images, asset placements, design-token
//! matches, and interaction-state / responsive diffs from pixels alone. It produces
//! [`ir::MockIr`] (versioned JSON), a budgeted Markdown summary, and annotated overlays,
//! and compares renders against mocks ([`fidelity`]). It has no knowledge of any authoring
//! format or evaluation suite.

pub mod assets;
pub mod content;
pub mod diff;
pub mod emit_markdown;
pub mod emit_overlay;
pub mod fidelity;
pub mod io;
pub mod ir;
pub mod layout;
pub mod pixel;
pub mod report;
pub mod scale;
pub mod semantics;
pub mod states;
pub mod surfaces;
pub mod util;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use image::RgbaImage;

pub use assets::StateImage;
use content::{Content, FontMetrics};
use io::{AssetImage, Frame, SvgRasterizer};
use ir::*;
pub use report::*;
use semantics::Tokens;

/// Explicit inputs for an inspection run.
#[derive(Debug, Clone, Default)]
pub struct InspectInputs {
    /// Primary frame PNG.
    pub frame: PathBuf,
    /// Ordered interaction states `(name, png)`.
    pub states: Vec<(String, PathBuf)>,
    /// Responsive variants `(name, png)` of the same screen at other widths.
    pub frames: Vec<(String, PathBuf)>,
    /// Asset files or directories (`.png`, `.svg`).
    pub assets: Vec<PathBuf>,
    /// W3C DTCG `tokens.json`.
    pub tokens: Option<PathBuf>,
}

/// Inspection options.
#[derive(Clone)]
pub struct InspectOptions {
    /// Explicit export scale (`None` = auto-detect).
    pub scale: Option<f32>,
    /// Font family whose metrics convert glyph heights into font sizes.
    pub font_family: String,
    /// Optional SVG rasterizer for `.svg` assets.
    pub svg: Option<Arc<SvgRasterizer>>,
    /// Soft time budget; exceeding it is reported in `perf.degraded`.
    pub time_budget_ms: u64,
}

impl Default for InspectOptions {
    fn default() -> Self {
        Self { scale: None, font_family: "roboto".into(), svg: None, time_budget_ms: 1500 }
    }
}

impl std::fmt::Debug for InspectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InspectOptions")
            .field("scale", &self.scale)
            .field("font_family", &self.font_family)
            .field("svg", &self.svg.is_some())
            .finish()
    }
}

/// A state frame with its element-level comparison, kept for overlay rendering.
#[derive(Debug, Clone)]
pub struct StateView {
    pub file_name: String,
    pub rgba: RgbaImage,
    pub matched: Vec<(String, [f32; 4])>,
    pub changes: Vec<ElementChange>,
}

/// Inspection result: the IR plus decoded images needed by pixel emitters.
#[derive(Debug, Clone)]
pub struct Inspection {
    pub ir: MockIr,
    pub frame: Frame,
    pub states: Vec<StateView>,
}

/// Per-frame pixel analysis.
pub struct FrameAnalysis {
    pub canvas_bg: u32,
    pub surfaces: Vec<SurfaceRegion>,
    pub content: Content,
    pub foreground_colors: Vec<ColorSample>,
    pub layout_bands: Vec<LayoutBand>,
    pub asset_matches: Vec<AssetMatch>,
    pub root: Node,
}

fn inside(inner: [u32; 4], outer: [u32; 4]) -> bool {
    inner[0] >= outer[0] && inner[1] >= outer[1] && inner[2] <= outer[2] && inner[3] <= outer[3]
}

/// Runs every pixel pass and builds the layout tree for one frame.
pub fn analyze_frame(
    rgba: &RgbaImage,
    scale: f32,
    assets: &[AssetImage],
    asset_states: &[StateImage],
    metrics: FontMetrics,
) -> FrameAnalysis {
    let inv = 1.0 / scale;
    let canvas_bg = util::detect_canvas_background_rgb(rgba);
    let asset_matches = if assets.is_empty() {
        Vec::new()
    } else {
        assets::match_spec_assets(rgba, canvas_bg, scale, assets, asset_states)
    };
    let layout_bands = pixel::detect_layout_bands(rgba, canvas_bg, inv);
    let mut surfaces = pixel::detect_surface_regions(rgba, canvas_bg, inv, &asset_matches);
    let asset_px: Vec<[u32; 4]> = asset_matches
        .iter()
        .filter(|a| a.is_in_primary_frame())
        .map(|a| {
            let b = a.rendered_bounds_dp;
            [
                (b[0] * scale) as u32,
                (b[1] * scale) as u32,
                ((b[0] + b[2]) * scale) as u32,
                ((b[1] + b[3]) * scale) as u32,
            ]
        })
        .collect();
    let gradients = surfaces::detect_gradients(rgba, inv, &asset_px);
    // Solid stripes and thin "dividers" inside a gradient are artifacts of the gradient.
    surfaces.retain(|s| !gradients.iter().any(|g| inside(s.px, g.px)));
    surfaces::assemble_outlined_boxes(rgba, &mut surfaces, inv);
    // A surface nested inside a larger one with the same fill is the same surface split by
    // its content (e.g. a pill whose label interrupts the fill); keep the outer one.
    let snapshot = surfaces.clone();
    surfaces.retain(|s| {
        !snapshot.iter().any(|o| {
            o.px != s.px
                && inside(s.px, o.px)
                && o.kind != "divider"
                && util::max_channel_delta_rgb(o.fill_rgb, s.fill_rgb) <= 6
        })
    });
    surfaces::enrich_surfaces(rgba, &mut surfaces, inv);
    surfaces.extend(gradients);
    let backdrop = content::backdrop_map(rgba, canvas_bg, &surfaces);
    let content =
        content::detect_content(rgba, &backdrop, scale, &asset_matches, &surfaces, metrics);
    // Uniform patches inside photos are image content, not surfaces.
    surfaces.retain(|s| !content.images.iter().any(|m| inside(s.px, m.px) && s.px != m.px));
    surfaces.sort_by(|a, b| {
        a.bounds_dp[1]
            .total_cmp(&b.bounds_dp[1])
            .then_with(|| a.bounds_dp[0].total_cmp(&b.bounds_dp[0]))
            .then_with(|| a.fill_hex.cmp(&b.fill_hex))
    });
    let foreground_colors =
        pixel::detect_foreground_colors(rgba, canvas_bg, inv, &surfaces, &asset_matches);
    let frame_bounds = [
        0.0,
        0.0,
        util::round_dp(rgba.width() as f32 * inv),
        util::round_dp(rgba.height() as f32 * inv),
    ];
    let root =
        layout::build_tree(frame_bounds, &util::format_hex_rgb(canvas_bg), &surfaces, &content);
    FrameAnalysis {
        canvas_bg,
        surfaces,
        content,
        foreground_colors,
        layout_bands,
        asset_matches,
        root,
    }
}

/// Attaches type-style ids and design tokens to tree nodes.
fn annotate_tree(root: &mut Node, styles: &[TypeStyle], tokens: Option<&Tokens>, dark: bool) {
    root.walk_mut(&mut |n| {
        if let Some(t) = n.text.as_mut() {
            t.style = semantics::style_for(styles, t.font_size_dp, t.font_weight);
            if let (Some(tk), Some(rgb)) = (tokens, util::parse_hex_rgb(&t.color_hex)) {
                t.color_token = tk.snap_color(rgb, dark).map(|s| s.0);
            }
        }
        let Some(tk) = tokens else { return };
        if let Some(f) = n.fill.as_mut() {
            if f.kind == "solid" {
                if let Some(rgb) = util::parse_hex_rgb(&f.hex) {
                    f.token = tk.snap_color(rgb, dark).map(|s| s.0);
                }
            }
        }
        if let Some(i) = n.icon.as_mut() {
            if let Some(rgb) = i.tint_hex.as_deref().and_then(util::parse_hex_rgb) {
                i.tint_token = tk.snap_color(rgb, dark).map(|s| s.0);
            }
        }
        if let Some(r) = n.radius_dp {
            n.radius_token = tk.snap_radius(r, n.bounds_dp[2].min(n.bounds_dp[3]));
        }
        if let Some(l) = n.layout.as_mut() {
            l.gap_token = l.gap_dp.and_then(|g| tk.snap_spacing(g));
        }
    });
}

fn load_state(name: &str, path: &PathBuf) -> Result<(String, Frame), String> {
    Ok((name.to_string(), io::load_frame(path)?))
}

/// Runs a full inspection over explicit inputs.
pub fn inspect(inputs: &InspectInputs, options: &InspectOptions) -> Result<Inspection, String> {
    let t0 = Instant::now();
    let mut warnings = Vec::new();
    let frame = io::load_frame(&inputs.frame)?;
    let scale_info = scale::detect_scale(&frame, options.scale);
    let scale = scale_info.scale;
    if scale_info.confidence == "low" {
        warnings.push(format!(
            "export scale could not be determined reliably (assumed {}x); pass --scale",
            emit_markdown::fmt_num(scale)
        ));
    }
    let metrics = content::font_metrics(&options.font_family);
    let tokens = match &inputs.tokens {
        Some(p) => Some(Tokens::load(p)?),
        None => None,
    };

    let states: Vec<(String, Frame)> =
        inputs.states.iter().map(|(n, p)| load_state(n, p)).collect::<Result<_, _>>()?;
    let state_images: Vec<StateImage> = states
        .iter()
        .map(|(n, f)| StateImage {
            name: n.clone(),
            file_name: f.file_name.clone(),
            rgba: f.rgba.clone(),
        })
        .collect();
    let asset_paths = assets::expand_asset_paths(&inputs.assets);
    let assets = io::load_assets(&asset_paths, scale, options.svg.as_deref(), &mut warnings);

    let primary = analyze_frame(&frame.rgba, scale, &assets, &state_images, metrics);
    let dark = semantics::is_dark(primary.canvas_bg);
    let type_styles = semantics::build_type_styles(&primary.content.text_lines, tokens.as_ref());
    let mut root = primary.root.clone();
    annotate_tree(&mut root, &type_styles, tokens.as_ref(), dark);
    let palette = semantics::build_palette(&root, primary.canvas_bg, tokens.as_ref(), dark);

    // Asset summaries with node ids.
    let mut asset_summaries: Vec<AssetSummary> = Vec::new();
    let mut nodes_with_assets: Vec<(String, String, [f32; 4])> = Vec::new();
    root.walk(&mut |n, _| {
        let a = n
            .icon
            .as_ref()
            .and_then(|i| i.asset.clone())
            .or_else(|| n.image.as_ref().and_then(|i| i.asset.clone()));
        if let Some(a) = a {
            nodes_with_assets.push((a, n.id.clone(), n.bounds_dp));
        }
    });
    for m in &primary.asset_matches {
        let entry = match asset_summaries.iter_mut().find(|s| s.name == m.asset_name) {
            Some(e) => e,
            None => {
                asset_summaries.push(AssetSummary {
                    name: m.asset_name.clone(),
                    native_px: m.native_px,
                    role: m.role.clone(),
                    located: m.located,
                    located_in_state: m.located_in_state.clone(),
                    placements: Vec::new(),
                });
                asset_summaries.last_mut().unwrap()
            }
        };
        if m.located {
            let node_id = nodes_with_assets
                .iter()
                .find(|(a, _, b)| *a == m.asset_name && *b == m.rendered_bounds_dp)
                .map(|(_, id, _)| id.clone());
            entry.placements.push(Placement {
                bounds_dp: m.rendered_bounds_dp,
                radius_dp: (m.estimated_corner_radius_dp >= 1.0)
                    .then_some(m.estimated_corner_radius_dp),
                tint_hex: m.tint_hex.clone(),
                node_id,
            });
        }
    }

    // States: sequential pixel deltas + element-level changes vs. the primary frame.
    let state_deltas = states::analyze_step_deltas(&frame.rgba, &state_images, 1.0 / scale);
    let primary_flat = diff::flatten(&root);
    let mut state_diffs = Vec::new();
    let mut state_views = Vec::new();
    for ((name, f), delta) in states.iter().zip(state_deltas.iter()) {
        let a = analyze_frame(&f.rgba, scale, &assets, &[], metrics);
        let (matched, changes) = diff::element_changes(&primary_flat, &diff::flatten(&a.root));
        state_diffs.push(StateDiff {
            name: name.clone(),
            file: f.file_name.clone(),
            viewport_dp: delta.viewport_dp,
            changed_bbox_dp: delta.changed_bbox_dp,
            dominant_colors_hex: delta.dominant_colors_hex.clone(),
            changes: changes.clone(),
        });
        state_views.push(StateView {
            file_name: f.file_name.clone(),
            rgba: f.rgba.clone(),
            matched,
            changes,
        });
    }

    // Responsive variants.
    let mut responsive = Vec::new();
    for (name, path) in &inputs.frames {
        let f = io::load_frame(path)?;
        let a = analyze_frame(&f.rgba, scale, &assets, &[], metrics);
        responsive.push(diff::responsive_report(name, &f.file_name, &root, &a.root));
    }

    let mut ambiguities = layout::find_ambiguities(&root);
    for a in asset_summaries.iter().filter(|a| !a.located) {
        ambiguities.push(Ambiguity {
            id: format!("A{}", ambiguities.len() + 1),
            ids: Vec::new(),
            note: format!("asset `{}` was not located; place it by inspecting the mock", a.name),
        });
    }
    if frame.transparent {
        warnings.push("frame has transparent areas (analyzed over white)".into());
    }
    let ms = t0.elapsed().as_millis() as u64;
    let mut degraded = Vec::new();
    if ms > options.time_budget_ms {
        degraded.push(format!("exceeded {}ms time budget", options.time_budget_ms));
    }
    let inv = 1.0 / scale;
    let canvas_hex = util::format_hex_rgb(primary.canvas_bg);
    let ir = MockIr {
        schema: SCHEMA.to_string(),
        frame: FrameInfo {
            name: frame.name.clone(),
            file: frame.file_name.clone(),
            width_px: frame.rgba.width(),
            height_px: frame.rgba.height(),
            width_dp: util::round_dp(frame.rgba.width() as f32 * inv),
            height_dp: util::round_dp(frame.rgba.height() as f32 * inv),
            scale,
            scale_confidence: scale_info.confidence,
            scale_source: scale_info.source,
            mode: if dark { "dark" } else { "light" }.into(),
            canvas_token: tokens
                .as_ref()
                .and_then(|t| t.snap_color(primary.canvas_bg, dark))
                .map(|s| s.0),
            canvas_hex,
            transparent_canvas: frame.transparent,
            font_family: metrics.name.to_string(),
        },
        palette,
        type_styles,
        root,
        assets: asset_summaries,
        states: state_diffs,
        responsive,
        ambiguities,
        warnings,
        perf: Perf { ms, degraded },
        detections: Detections {
            surfaces: primary.surfaces,
            foreground_colors: primary.foreground_colors,
            layout_bands: primary.layout_bands,
            text_lines: primary.content.text_lines,
            state_deltas,
        },
    };
    Ok(Inspection { ir, frame, states: state_views })
}
