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

//! Headless multi-viewport layout, paint, render-tier, typography, contrast,
//! touch-target, and accessibility auditor (`AE6001`–`AE6204`).
//!
//! Runs against `RenderSession` and `FlatSceneSnapshot` without allocating a
//! `tiny_skia::Pixmap` or rasterizing glyph outlines, enabling sub-millisecond
//! layout verification and LLM self-correction during compilation and rendering.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use aether_client_core_shared::fast_text::INTS_PER_POSITIONED_RUN;
use aether_client_core_shared::flat_ops::{
    decode_ops, OP_DRAW_GRADIENT, OP_DRAW_RECT, OP_DRAW_RRECT, OP_PUSH_ALPHA,
};
use aether_client_core_shared::flat_scene::{
    FlatNodePaintSlot, FlatSceneSnapshot, HIT_FLAG_ACTIONS, HIT_FLAG_LONG_PRESS,
    HIT_FLAG_RUN_ACTIONS, HIT_FLAG_TAP_OR_NAV,
};
use aether_client_core_shared::upb_node_tree::{
    NodeHandle, UpbNodeTree, FLAT_COMPOSE, FLAT_HYBRID, FLAT_MAX_HYBRID_LEAVES, FLAT_PURE,
    FLAT_REASON_ANIMATION, FLAT_REASON_CLIENT_TEXT, FLAT_REASON_DOWNGRADED, FLAT_REASON_GESTURE,
    FLAT_REASON_HYBRID_TOO_MANY, FLAT_REASON_HYBRID_UNSIZED, FLAT_REASON_LIFECYCLE,
    FLAT_REASON_LOGGING, FLAT_REASON_NODE_TYPE_INPUT_CONTROL, FLAT_REASON_NODE_TYPE_SCROLL,
    FLAT_REASON_NODE_TYPE_STRUCTURAL, FLAT_REASON_OVERLAY, FLAT_REASON_TRANSFORM,
    FLAT_REASON_UNKNOWN_TYPE, FLAT_REASON_UNSOLVABLE_DISPLAY, INVALID_NODE_HANDLE,
};
use aether_common::diagnostic::{
    AetherDiagnostic, DiagnosticCode, DiagnosticSeverity, DiagnosticSink, LayoutGeometryContext,
    NodeSourceOrigin, SourceSpan,
};
use layout_rust_proto::{
    CssAlign, CssDisplay, CssJustifyContent, CssTextOverflow, LayoutStyleView, NodeType,
    OverflowMode, PositionType, SemanticTag, StackDirection, UINodeView,
};
use serde::{Deserialize, Serialize};

use crate::{parse_viewport_arg, RenderOptions, RenderSession};

/// One viewport profile in the headless audit matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditViewportProfile {
    pub name: String,
    pub width_dp: f32,
    pub height_dp: f32,
    pub density: f32,
    pub font_scale: f32,
    pub is_rtl: bool,
    pub dark: bool,
}

impl AuditViewportProfile {
    /// Standard 390x844 phone viewport in light mode (`1x` font scale, LTR).
    pub fn phone_light() -> Self {
        Self {
            name: "phone_light".to_string(),
            width_dp: 390.0,
            height_dp: 844.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        }
    }

    /// Standard 390x844 phone viewport in dark mode (`1x` font scale, LTR).
    pub fn phone_dark() -> Self {
        Self {
            name: "phone_dark".to_string(),
            width_dp: 390.0,
            height_dp: 844.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: true,
        }
    }

    /// Compact 320x568 phone viewport with `2.0x` accessibility font scale.
    pub fn phone_a11y_2x() -> Self {
        Self {
            name: "phone_a11y_2x".to_string(),
            width_dp: 320.0,
            height_dp: 568.0,
            density: 1.0,
            font_scale: 2.0,
            is_rtl: false,
            dark: false,
        }
    }

    /// Tablet 1024x768 landscape viewport in RTL layout direction.
    pub fn tablet_rtl() -> Self {
        Self {
            name: "tablet_rtl".to_string(),
            width_dp: 1024.0,
            height_dp: 768.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: true,
            dark: false,
        }
    }
}

/// Reference golden RGBA image configuration for scene-to-golden calibration (`AE6301`–`AE6304`).
#[derive(Debug, Clone)]
pub struct AuditGoldenReference {
    /// Target viewport name to match (e.g. `"golden_viewport"`), or `None` to match
    /// any viewport whose pixel dimensions equal `golden_rgba.dimensions()`.
    pub viewport_name: Option<String>,
    /// Reference golden RGBA image.
    pub golden_rgba: std::sync::Arc<image::RgbaImage>,
    /// Optional pre-rasterized actual RGBA image (avoids re-rasterizing if the caller
    /// already called `session.render_pixmap()`).
    pub actual_rgba: Option<std::sync::Arc<image::RgbaImage>>,
    /// Per-channel RGB tolerance matching the evaluation harness (default: `16`).
    pub channel_tolerance: i32,
}

/// Configuration for [`audit_pb_bytes`] and [`audit_session`].
#[derive(Debug, Clone)]
pub struct AuditOptions {
    pub viewports: Vec<AuditViewportProfile>,
    pub initial_state_json: Option<String>,
    pub assets_dir: Option<PathBuf>,
    pub max_nodes_threshold: usize,
    pub max_depth_threshold: usize,
    pub max_hybrid_islands_threshold: usize,
    pub golden_reference: Option<AuditGoldenReference>,
    /// Optional fallback file attribution when a dialect omits fine-grained spans.
    pub generated_spans_authored_path: Option<String>,
    /// Target platform style used when [`audit_pb_bytes`] instantiates a fresh [`RenderSession`].
    pub platform: crate::RenderPlatform,
    /// Icon catalog family used when [`audit_pb_bytes`] instantiates a fresh [`RenderSession`].
    pub icon_set: crate::IconSet,
    /// Standalone mode (`--standalone`): drop the findings that only concern Aether's own
    /// runtime ([`STANDALONE_SUPPRESSED_AUDIT_CODES`]: flat-canvas render tiers), and draw
    /// unbundled native icons as placeholders when [`audit_pb_bytes`] makes its own session.
    pub standalone: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self::standard_matrix()
    }
}

impl AuditOptions {
    /// Returns the default 4-viewport audit matrix (`phone_light`, `phone_dark`,
    /// `phone_a11y_2x`, `tablet_rtl`).
    pub fn standard_matrix() -> Self {
        Self {
            viewports: vec![
                AuditViewportProfile::phone_light(),
                AuditViewportProfile::phone_dark(),
                AuditViewportProfile::phone_a11y_2x(),
                AuditViewportProfile::tablet_rtl(),
            ],
            initial_state_json: None,
            assets_dir: None,
            max_nodes_threshold: 500,
            max_depth_threshold: 24,
            max_hybrid_islands_threshold: FLAT_MAX_HYBRID_LEAVES as usize,
            golden_reference: None,
            generated_spans_authored_path: None,
            platform: crate::RenderPlatform::Android,
            icon_set: crate::IconSet::Material,
            standalone: false,
        }
    }

    /// Parses a comma-separated list of viewport profile presets or custom specs
    /// (`phone_light`, `phone_dark`, `phone_a11y_2x`, `tablet_rtl`, or
    /// `WxH[@font_scale][:dark][:rtl]`).
    pub fn parse_viewport_specs(raw_list: &str) -> Result<Vec<AuditViewportProfile>, String> {
        let mut out = Vec::new();
        for token in raw_list.split(',') {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                continue;
            }
            match trimmed {
                "phone_light" => out.push(AuditViewportProfile::phone_light()),
                "phone_dark" => out.push(AuditViewportProfile::phone_dark()),
                "phone_a11y_2x" => out.push(AuditViewportProfile::phone_a11y_2x()),
                "tablet_rtl" => out.push(AuditViewportProfile::tablet_rtl()),
                custom => {
                    let mut parts = custom.split(':');
                    let base = parts.next().unwrap_or(custom);
                    let (dims_str, font_scale) = if let Some((d, fs)) = base.split_once('@') {
                        let scale: f32 = fs
                            .trim_end_matches('x')
                            .parse()
                            .map_err(|_| format!("Invalid font scale in viewport `{custom}`"))?;
                        (d, scale.max(0.1))
                    } else {
                        (base, 1.0)
                    };
                    let (w, h) = parse_viewport_arg(dims_str)?;
                    let mut dark = false;
                    let mut is_rtl = false;
                    for modifier in parts {
                        match modifier.trim().to_ascii_lowercase().as_str() {
                            "dark" => dark = true,
                            "light" => dark = false,
                            "rtl" => is_rtl = true,
                            "ltr" => is_rtl = false,
                            other => {
                                return Err(format!(
                                    "Unknown viewport modifier `{other}` in `{custom}`"
                                ));
                            }
                        }
                    }
                    out.push(AuditViewportProfile {
                        name: custom.to_string(),
                        width_dp: w,
                        height_dp: h,
                        density: 1.0,
                        font_scale,
                        is_rtl,
                        dark,
                    });
                }
            }
        }
        if out.is_empty() {
            return Err("At least one viewport profile must be specified".to_string());
        }
        Ok(out)
    }
}

/// Render-tier classification summary for a single repeater (`NodeType::Each`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatTierRepeaterSummary {
    pub node_id: String,
    pub state_key: String,
    pub item_mode: String,
    pub reasons: Vec<String>,
}

/// Screen-wide render-tier and structural complexity summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatTierSummary {
    pub root_mode: String,
    pub root_reasons: Vec<String>,
    pub hybrid_island_count: u32,
    pub max_hybrid_islands: usize,
    pub total_node_count: usize,
    pub max_tree_depth: usize,
    pub repeaters: Vec<FlatTierRepeaterSummary>,
}

impl Default for FlatTierSummary {
    fn default() -> Self {
        Self {
            root_mode: "FLAT_PURE".to_string(),
            root_reasons: Vec::new(),
            hybrid_island_count: 0,
            max_hybrid_islands: FLAT_MAX_HYBRID_LEAVES as usize,
            total_node_count: 0,
            max_tree_depth: 0,
            repeaters: Vec::new(),
        }
    }
}

/// Complete output of a headless layout, paint, render-tier, and accessibility audit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
    pub flat_tier: FlatTierSummary,
    pub diagnostics: Vec<AetherDiagnostic>,
    pub audit_duration_us: u64,
}

impl AuditReport {
    /// Formats the audit report as a structured JSON object tailored for LLM
    /// tool responses and automated verification.
    pub fn to_llm_feedback_json(&self) -> serde_json::Value {
        serde_json::json!({
            "audit_duration_us": self.audit_duration_us,
            "flat_tier": self.flat_tier,
            "finding_count": self.diagnostics.len(),
            "diagnostics": self.diagnostics,
        })
    }

    /// Formats the audit report as concise, token-efficient Markdown for
    /// LLM self-correction prompts.
    pub fn to_llm_feedback_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "### Headless Layout & Render-Tier Audit ({} finding(s), {} us)\n",
            self.diagnostics.len(),
            self.audit_duration_us
        ));
        out.push_str(&format!(
            "- **Root Render Tier**: `{}` (nodes: {}, max depth: {}, hybrid islands: {}/{})\n",
            self.flat_tier.root_mode,
            self.flat_tier.total_node_count,
            self.flat_tier.max_tree_depth,
            self.flat_tier.hybrid_island_count,
            self.flat_tier.max_hybrid_islands,
        ));
        if !self.flat_tier.root_reasons.is_empty() {
            out.push_str(&format!(
                "- **Tier Fallback Reasons**: `{}`\n",
                self.flat_tier.root_reasons.join(", ")
            ));
        }
        for d in &self.diagnostics {
            let loc = if let Some(orig) = d.source_origin.as_ref().filter(|o| o.span.line > 0) {
                match &d.component_name {
                    Some(comp) => format!(
                        "{}:{}:{} (<{}> in {comp})",
                        orig.file_path, orig.span.line, orig.span.column, orig.tag_name
                    ),
                    None => format!(
                        "{}:{}:{} (<{}>)",
                        orig.file_path, orig.span.line, orig.span.column, orig.tag_name
                    ),
                }
            } else if let Some(orig) = &d.source_origin {
                match &d.component_name {
                    Some(comp) => format!("<{}> in {comp}", orig.tag_name),
                    None => format!("<{}>", orig.tag_name),
                }
            } else if d.span.line > 0 {
                format!("line {}:{}", d.span.line, d.span.column)
            } else {
                "screen".to_string()
            };
            out.push_str(&format!(
                "\n- **[{}] {}** at `{}`: {}\n",
                d.code, d.title, loc, d.message
            ));
            if let Some(orig) = &d.source_origin {
                for cs in &orig.inline_call_stack {
                    if cs.span.line > 0 {
                        out.push_str(&format!(
                            "  - Inlined from `<{}>` at `{}:{}:{}`\n",
                            cs.component_name, cs.file_path, cs.span.line, cs.span.column
                        ));
                    } else {
                        out.push_str(&format!("  - Inlined from `<{}>`\n", cs.component_name));
                    }
                }
            }
            if let Some(geom) = &d.layout_context {
                out.push_str(&format!(
                    "  - Viewport `{}` ({}x{}dp, {}, fontScale {}x): bounds_dp `{:?}`, tier `{}`",
                    geom.viewport_name,
                    geom.viewport_width_dp,
                    geom.viewport_height_dp,
                    geom.theme_mode,
                    geom.font_scale,
                    geom.bounds_dp,
                    geom.render_tier,
                ));
                if let Some(p_rect) = geom.parent_bounds_dp {
                    out.push_str(&format!(", parent_bounds_dp `{:?}`", p_rect));
                }
                if !geom.ineligible_reasons.is_empty() {
                    out.push_str(&format!(
                        ", ineligible_reasons `{}`",
                        geom.ineligible_reasons.join(",")
                    ));
                }
                out.push('\n');
            }
            if let Some(fix) = &d.suggested_fix {
                out.push_str(&format!("  - **Fix**: {fix}\n"));
            }
        }
        out
    }
}

static HEADLESS_AUDIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs the headless multi-viewport layout and paint audit on serialized `.pb`
/// bytes (`UIScreen` or `LayoutResponse`).
pub fn audit_pb_bytes(
    pb_bytes: &[u8],
    options: &AuditOptions,
    span_resolver: Option<&dyn Fn(&str) -> Option<NodeSourceOrigin>>,
) -> Result<AuditReport, String> {
    let _guard = HEADLESS_AUDIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let first_vp =
        options.viewports.first().cloned().unwrap_or_else(AuditViewportProfile::phone_light);
    let render_opts = RenderOptions {
        width_dp: first_vp.width_dp,
        height_dp: first_vp.height_dp,
        density: first_vp.density,
        font_scale: first_vp.font_scale,
        is_rtl: first_vp.is_rtl,
        dark: first_vp.dark,
        background_argb: None,
        assets_dir: options.assets_dir.clone(),
        initial_state_json: options.initial_state_json.clone(),
        icon_set: options.icon_set,
        platform: options.platform,
        placeholder_unknown_icons: options.standalone,
        platform_style: None,
    };
    let mut session = RenderSession::from_pb_bytes(pb_bytes, render_opts)?;
    audit_session(&mut session, options, span_resolver)
}

/// Audit codes that only concern Aether's own runtime (flat-canvas render tiers, hybrid islands
/// in scroll items), dropped in standalone mode. Node-count and depth limits (`AE6004`,
/// `AE6005`), geometry (`AE61xx`), accessibility (`AE62xx`), and golden drift (`AE63xx`) stay.
pub const STANDALONE_SUPPRESSED_AUDIT_CODES: [&str; 3] = ["AE6001", "AE6002", "AE6003"];

/// Baseline score of a component with zero gated layout violations when fitting without mocks.
pub const AUDIT_CLEAN_SCORE: f64 = 100.0;

/// Layout violation codes gated by `evals/` and `aether fit --audit`.
pub const AUDIT_GATED_LAYOUT_CODES: [&str; 5] = ["AE6101", "AE6102", "AE6103", "AE6104", "AE6202"];

/// Extracts the dp severity of a layout violation from its diagnostic message (e.g. overflow
/// `by 12.0dp`, overlap `by 420.0x6.0dp`, or clip `by 6.0dp x 0.0dp`), defaulting to `10.0` dp.
pub fn audit_violation_dp(code: &str, message: &str) -> f64 {
    if code == "AE6101" {
        return 10.0;
    }
    let Some(at) = message
        .match_indices(" by ")
        .map(|(i, _)| i + 4)
        .find(|&i| message[i..].starts_with(|c: char| c.is_ascii_digit()))
    else {
        return 10.0;
    };
    let rest = &message[at..];
    let end = rest.find("dp").map_or(rest.len(), |e| e + 2);
    let end = match rest[end..].strip_prefix(" x ") {
        Some(tail) => end + 3 + tail.find("dp").map_or(tail.len(), |e| e + 2),
        None => end,
    };
    let nums: Vec<f64> = rest[..end]
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    match nums.as_slice() {
        [a] => *a,
        [a, b, ..] if *a > 0.0 && *b > 0.0 => a.min(*b),
        [a, b, ..] => a.max(*b),
        [] => 10.0,
    }
}

/// Computes the composite layout violation penalty for `aether fit` coordinate descent.
pub fn audit_layout_penalty(findings: &[(String, String)], per_finding: f64, per_dp: f64) -> f64 {
    findings
        .iter()
        .filter(|(code, _)| AUDIT_GATED_LAYOUT_CODES.contains(&code.as_str()))
        .map(|(code, msg)| per_finding + per_dp * audit_violation_dp(code, msg).min(100.0))
        .sum()
}

/// Runs the headless multi-viewport layout and paint audit on serialized `.pb`
/// bytes and appends all discovered [`AetherDiagnostic`] findings into `sink`.
pub fn audit_pb_bytes_into_sink(
    pb_bytes: &[u8],
    options: &AuditOptions,
    span_resolver: Option<&dyn Fn(&str) -> Option<NodeSourceOrigin>>,
    sink: &mut DiagnosticSink,
) -> Result<AuditReport, String> {
    let report = audit_pb_bytes(pb_bytes, options, span_resolver)?;
    for diag in &report.diagnostics {
        sink.push(diag.clone());
    }
    Ok(report)
}

/// Runs the headless multi-viewport layout and paint audit against an existing
/// [`RenderSession`], restoring the session's original viewport configuration
/// before returning.
pub fn audit_session(
    session: &mut RenderSession,
    options: &AuditOptions,
    span_resolver: Option<&dyn Fn(&str) -> Option<NodeSourceOrigin>>,
) -> Result<AuditReport, String> {
    let t0 = Instant::now();
    let saved_opts = session.options.clone();

    let mut pending: Vec<PendingFinding> = Vec::new();
    // Node descriptions and components from every audited viewport: a node that only exists
    // (or only breaks) in one viewport is still named.
    let mut node_context = NodeContext::default();
    let mut flat_tier = FlatTierSummary {
        max_hybrid_islands: options.max_hybrid_islands_threshold,
        ..FlatTierSummary::default()
    };

    if let Some(tree) = session.viewport.current_render_tree() {
        run_static_tree_and_tier_pass(&tree, options, &mut flat_tier, &mut pending);
    }

    let viewports = if options.viewports.is_empty() {
        vec![AuditViewportProfile::phone_light()]
    } else {
        options.viewports.clone()
    };

    for (vp_idx, profile) in viewports.iter().enumerate() {
        if vp_idx > 0
            || (session.options.width_dp - profile.width_dp).abs() > f32::EPSILON
            || (session.options.height_dp - profile.height_dp).abs() > f32::EPSILON
            || (session.options.density - profile.density).abs() > f32::EPSILON
            || (session.options.font_scale - profile.font_scale).abs() > f32::EPSILON
            || session.options.is_rtl != profile.is_rtl
            || session.options.dark != profile.dark
        {
            session.configure_viewport(
                profile.width_dp,
                profile.height_dp,
                profile.density,
                profile.font_scale,
                profile.is_rtl,
                profile.dark,
            );
        }

        let scene = session.render_scene()?;
        let primary_w_dp = viewports.first().map_or(profile.width_dp, |vp| vp.width_dp);
        if let Some(tree) = session.viewport.current_render_tree() {
            run_viewport_scene_pass(&tree, &scene, profile, primary_w_dp, &mut pending);
            node_context.merge(describe_nodes(&tree));
            if let Some(ref golden_ref) = options.golden_reference {
                let matches_vp = match golden_ref.viewport_name.as_deref() {
                    Some(name) => name == profile.name,
                    None => {
                        let pw = (profile.width_dp * profile.density).round() as u32;
                        let ph = (profile.height_dp * profile.density).round() as u32;
                        pw == golden_ref.golden_rgba.width()
                            && ph == golden_ref.golden_rgba.height()
                    }
                };
                if matches_vp {
                    let owned_actual: Option<image::RgbaImage> = if golden_ref.actual_rgba.is_none()
                    {
                        // Rasterize the exact scene that was just audited so node rects and
                        // pixels always agree.
                        session.rasterize_scene(&scene).ok().and_then(|pm| {
                            image::RgbaImage::from_raw(pm.width(), pm.height(), pm.data().to_vec())
                        })
                    } else {
                        None
                    };
                    if let Some(actual_img) =
                        golden_ref.actual_rgba.as_deref().or(owned_actual.as_ref())
                    {
                        crate::render_golden::audit_scene_against_golden(
                            &tree,
                            &scene,
                            profile,
                            golden_ref,
                            actual_img,
                            &mut pending,
                        );
                    }
                }
            }
        }
    }

    // Restore the session's original viewport settings if they changed.
    if (session.options.width_dp - saved_opts.width_dp).abs() > f32::EPSILON
        || (session.options.height_dp - saved_opts.height_dp).abs() > f32::EPSILON
        || (session.options.density - saved_opts.density).abs() > f32::EPSILON
        || (session.options.font_scale - saved_opts.font_scale).abs() > f32::EPSILON
        || session.options.is_rtl != saved_opts.is_rtl
        || session.options.dark != saved_opts.dark
    {
        session.configure_viewport(
            saved_opts.width_dp,
            saved_opts.height_dp,
            saved_opts.density,
            saved_opts.font_scale,
            saved_opts.is_rtl,
            saved_opts.dark,
        );
    }

    if let Some(tree) = session.viewport.current_render_tree() {
        node_context.merge(describe_nodes(&tree));
    }
    let mut diagnostics = finalize_and_deduplicate_findings(pending, span_resolver, &node_context);
    if options.standalone {
        diagnostics.retain(|d| !STANDALONE_SUPPRESSED_AUDIT_CODES.contains(&d.code.as_str()));
    }
    if let Some(authored) = options.generated_spans_authored_path.as_deref() {
        for diag in &mut diagnostics {
            redact_generated_source_location(diag, authored);
        }
    }
    let audit_duration_us = t0.elapsed().as_micros() as u64;

    Ok(AuditReport { flat_tier, diagnostics, audit_duration_us })
}

/// What the audit knows about each node id (and its repeater base id), whatever the dialect.
#[derive(Debug, Default)]
struct NodeContext {
    /// A short description an author can find in their source, e.g. `` `Button` with text
    /// "Save" ``.
    descriptions: HashMap<String, String>,
    /// The component that produced the node: the nearest node at or above it that names its
    /// component (`component_props["component_name"]`, which the Compose, Flutter, and SwiftUI
    /// lowerings put on a component's root element).
    components: HashMap<String, String>,
}

impl NodeContext {
    /// Adds `other`'s entries, keeping the ones already present.
    fn merge(&mut self, other: NodeContext) {
        for (k, v) in other.descriptions {
            self.descriptions.entry(k).or_insert(v);
        }
        for (k, v) in other.components {
            self.components.entry(k).or_insert(v);
        }
    }

    fn lookup<'a>(map: &'a HashMap<String, String>, id: &str) -> Option<&'a String> {
        map.get(id).or_else(|| map.get(base_template_node_id(id)))
    }
}

fn describe_nodes(tree: &UpbNodeTree) -> NodeContext {
    let mut out = NodeContext::default();
    let root = tree.root();
    if root == INVALID_NODE_HANDLE {
        return out;
    }
    let mut stack: Vec<(NodeHandle, Option<String>)> = vec![(root, None)];
    while let Some((h, inherited)) = stack.pop() {
        let Some(node) = tree.node(h) else { continue };
        let component = own_component_name(node).or(inherited);
        for idx in 0..tree.child_count(h) {
            stack.push((tree.child(h, idx), component.clone()));
        }
        let id = node.id().to_str().unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let base = base_template_node_id(id).to_string();
        if let Some(comp) = &component {
            out.components.entry(base.clone()).or_insert_with(|| comp.clone());
            out.components.insert(id.to_string(), comp.clone());
        }
        let Some(desc) = describe_node_identity(tree, h, node) else { continue };
        out.descriptions.entry(base).or_insert_with(|| desc.clone());
        out.descriptions.insert(id.to_string(), desc);
    }
    out
}

/// The component name a lowering recorded on `node` (`component_props["component_name"]`).
fn own_component_name(node: UINodeView<'_>) -> Option<String> {
    let value = node.component_props().get("component_name")?;
    let name = value.string_value().to_str().unwrap_or("").trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// How far below a node the audit looks for text or a label to name it by.
const DESCRIBE_MAX_DEPTH: usize = 6;

/// Names `h` by what an author can search for: its own text, its own label (accessibility
/// label, placeholder, alt text, title), the first text or label below it, the kinds of its
/// children, or, for a leaf with none of these, the text beside it. `None` when nothing beats
/// the kind the message already shows.
fn describe_node_identity(
    tree: &UpbNodeTree,
    h: NodeHandle,
    node: UINodeView<'_>,
) -> Option<String> {
    let kind = node_type_label(node.r#type());
    let own_label = own_readable_label(node);
    match first_text_within(tree, h, DESCRIBE_MAX_DEPTH) {
        Some((text, true)) => {
            return Some(format!("`{kind}` with text \"{}\"", truncate_preview(&text, 32)));
        }
        Some((text, false)) => {
            return Some(match &own_label {
                Some((what, label)) => {
                    format!("`{kind}` with {what} \"{}\"", truncate_preview(label, 32))
                }
                None => format!("`{kind}` containing \"{}\"", truncate_preview(&text, 32)),
            });
        }
        None => {}
    }
    if let Some((what, label)) = own_label {
        return Some(format!("`{kind}` with {what} \"{}\"", truncate_preview(&label, 32)));
    }
    if let Some((what, label)) = first_label_within(tree, h, DESCRIBE_MAX_DEPTH) {
        return Some(format!(
            "`{kind}` containing a control with {what} \"{}\"",
            truncate_preview(&label, 32)
        ));
    }
    if tree.child_count(h) > 0 {
        return summarize_children(tree, h).map(|summary| format!("`{kind}` containing {summary}"));
    }
    let parent = tree.parent(h);
    if parent != INVALID_NODE_HANDLE {
        for idx in 0..tree.child_count(parent) {
            let sibling = tree.child(parent, idx);
            if sibling == h {
                continue;
            }
            if let Some((text, _)) = first_text_within(tree, sibling, 2) {
                return Some(format!("`{kind}` next to \"{}\"", truncate_preview(&text, 32)));
            }
        }
    }
    None
}

/// The node's own accessible name, with what kind of name it is.
fn own_readable_label(node: UINodeView<'_>) -> Option<(&'static str, String)> {
    let candidates = [
        ("label", node.a11y_label().to_str().unwrap_or("")),
        ("label", node.label().to_str().unwrap_or("")),
        ("placeholder", node.input_placeholder().to_str().unwrap_or("")),
        ("alt text", node.image_alt().to_str().unwrap_or("")),
        ("title", node.node_title().to_str().unwrap_or("")),
    ];
    candidates.into_iter().find_map(|(what, value)| {
        let v = value.split_whitespace().collect::<Vec<_>>().join(" ");
        (!v.is_empty()).then_some((what, v))
    })
}

/// The first own label (see [`own_readable_label`]) of a visible descendant of `h`, searched
/// breadth-first up to `max_depth` levels down.
fn first_label_within(
    tree: &UpbNodeTree,
    h: NodeHandle,
    max_depth: usize,
) -> Option<(&'static str, String)> {
    let mut level: Vec<NodeHandle> = (0..tree.child_count(h)).map(|i| tree.child(h, i)).collect();
    for _ in 0..max_depth {
        let mut next = Vec::new();
        for &n in &level {
            let Some(nd) = tree.node(n) else { continue };
            if node_self_is_intentionally_hidden(tree, n, nd) {
                continue;
            }
            if let Some(found) = own_readable_label(nd) {
                return Some(found);
            }
            next.extend((0..tree.child_count(n)).map(|i| tree.child(n, i)));
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    None
}

/// The kinds of `h`'s visible children, most common first by appearance, e.g. `` 2 `Svg` ``.
fn summarize_children(tree: &UpbNodeTree, h: NodeHandle) -> Option<String> {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for idx in 0..tree.child_count(h) {
        let c = tree.child(h, idx);
        let Some(cn) = tree.node(c) else { continue };
        if node_self_is_intentionally_hidden(tree, c, cn) {
            continue;
        }
        let k = node_type_label(cn.r#type());
        match counts.iter_mut().find(|(kind, _)| *kind == k) {
            Some((_, n)) => *n += 1,
            None => counts.push((k, 1)),
        }
    }
    if counts.is_empty() {
        return None;
    }
    let parts: Vec<String> = counts.iter().take(3).map(|(k, n)| format!("{n} `{k}`")).collect();
    Some(parts.join(", "))
}

/// The first non-blank text shown by `h` or a descendant, searched breadth-first up to
/// `max_depth` levels deep so a container is named by its label rather than by text far below
/// it. The flag says whether the text is `h`'s own.
fn first_text_within(
    tree: &UpbNodeTree,
    h: NodeHandle,
    max_depth: usize,
) -> Option<(String, bool)> {
    let mut level = vec![h];
    for _ in 0..=max_depth {
        let mut next = Vec::new();
        for &n in &level {
            if n != h
                && tree.node(n).is_some_and(|nd| node_self_is_intentionally_hidden(tree, n, nd))
            {
                continue;
            }
            if let Some(text) = tree.coalesced_text(n) {
                let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !t.is_empty() {
                    return Some((t, n == h));
                }
            } else if let Some(node) = tree.node(n) {
                let t = node.text_value().to_str().unwrap_or("").trim();
                if !t.is_empty() {
                    return Some((t.to_string(), n == h));
                }
            }
            for idx in 0..tree.child_count(n) {
                next.push(tree.child(n, idx));
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    None
}

/// The container `h` as an author would recognize it in a message: its kind, layout axis,
/// wrapping, fixed size, and laid-out size, e.g. `` `Stack` (row, fixed width 320dp, 320x48dp) ``.
fn describe_container(tree: &UpbNodeTree, h: NodeHandle, bounds_dp: Option<[f32; 4]>) -> String {
    let Some(node) = tree.node(h) else {
        return "its container".to_string();
    };
    let kind = node_type_label(node.r#type());
    let st = effective_style(tree, h, node);
    let mut parts: Vec<String> = Vec::new();
    if node.r#type() == NodeType::Button {
        // Every client lays a `BUTTON`'s children out in one centered row, whatever its
        // `flexDirection` (`place_button`, Compose's `Button` `RowScope`).
        parts.push("labels in one row".to_string());
    } else {
        match st.map(|s| s.direction()) {
            Some(StackDirection::Horizontal) => parts.push("row".to_string()),
            Some(StackDirection::Vertical) => parts.push("column".to_string()),
            _ => {}
        }
    }
    if st.is_some_and(|s| s.flex_wrap()) {
        parts.push("wraps".to_string());
    }
    if let Some(w) = fixed_width_dp(st) {
        parts.push(format!("fixed width {w:.0}dp"));
    }
    if let Some(hh) = fixed_height_dp(st) {
        parts.push(format!("fixed height {hh:.0}dp"));
    }
    if let Some(b) = bounds_dp {
        parts.push(format!("{:.0}x{:.0}dp", b[2], b[3]));
    }
    if parts.is_empty() {
        format!("`{kind}`")
    } else {
        format!("`{kind}` ({})", parts.join(", "))
    }
}

fn fixed_width_dp(st: Option<LayoutStyleView<'_>>) -> Option<f32> {
    let st = st?;
    (st.has_width() && st.width().has_dp()).then(|| st.width().dp())
}

fn fixed_height_dp(st: Option<LayoutStyleView<'_>>) -> Option<f32> {
    let st = st?;
    (st.has_height() && st.height().has_dp()).then(|| st.height().dp())
}

fn is_row(st: Option<LayoutStyleView<'_>>) -> bool {
    st.is_some_and(|s| s.direction() == StackDirection::Horizontal)
}

/// Kinds drawn without intrinsic size: they need an explicit width and height.
fn is_unsized_drawing(t: NodeType) -> bool {
    matches!(t, NodeType::Svg | NodeType::Canvas)
}

/// The nearest common ancestor of `a` and `b`, if any.
fn common_ancestor(tree: &UpbNodeTree, a: NodeHandle, b: NodeHandle) -> Option<NodeHandle> {
    let mut a_chain = HashSet::new();
    let mut cur = tree.parent(a);
    while cur != INVALID_NODE_HANDLE {
        a_chain.insert(cur);
        cur = tree.parent(cur);
    }
    let mut cur = tree.parent(b);
    while cur != INVALID_NODE_HANDLE {
        if a_chain.contains(&cur) {
            return Some(cur);
        }
        cur = tree.parent(cur);
    }
    None
}

/// A span with no location: line `0` tells every consumer there is no line to show.
fn no_location_span() -> SourceSpan {
    SourceSpan { line: 0, column: 0, offset: 0, length: 0, snippet: String::new() }
}

/// Attributes `diag` to the `authored` file and drops the line, column, and snippet its
/// origin points at in generated TSX, which would mislead an author reading Kotlin, Dart, or
/// Swift. The component names in the origin's inline call stack are kept.
fn redact_generated_source_location(diag: &mut AetherDiagnostic, authored: &str) {
    if diag.source_origin.is_none() {
        return;
    }
    diag.file_path = authored.to_string();
    diag.span = no_location_span();
    if let Some(orig) = diag.source_origin.as_mut() {
        orig.file_path = authored.to_string();
        orig.span = no_location_span();
        for frame in &mut orig.inline_call_stack {
            frame.file_path = authored.to_string();
            frame.span = no_location_span();
        }
    }
}

// ---------------------------------------------------------------------------
// Internal Finding & Deduplication Representation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct PendingFinding {
    pub(crate) code: DiagnosticCode,
    pub(crate) node_id: String,
    pub(crate) secondary_node_id: Option<String>,
    pub(crate) viewport_name: Option<String>,
    pub(crate) message: String,
    pub(crate) suggested_fix: String,
    pub(crate) geometry: Option<LayoutGeometryContext>,
}

fn base_template_node_id(node_id: &str) -> &str {
    let after_colon = node_id.rsplit(':').next().unwrap_or(node_id);
    match after_colon.rfind("__r") {
        Some(pos)
            if !after_colon[pos + 3..].is_empty()
                && after_colon[pos + 3..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            &after_colon[..pos]
        }
        _ => after_colon,
    }
}

/// Maps each `AE6xxx` layout audit [`DiagnosticCode`] to its canonical severity:
/// render-tier/complexity advisories (`AE6001`–`AE6005`), typography wrapping
/// (`AE6105`), and ergonomic touch-target sizing (`AE6201`) are emitted as
/// [`DiagnosticSeverity::Suggestion`], while concrete layout/paint breakage
/// (`AE6101`–`AE6104`) and accessibility/hit-target hazards (`AE6202`–`AE6204`)
/// are emitted as [`DiagnosticSeverity::Warning`].
fn default_severity_for_code(code: DiagnosticCode) -> DiagnosticSeverity {
    match code {
        DiagnosticCode::FlatCanvasIneligibleSubtree
        | DiagnosticCode::HybridIslandInsideScrollItem
        | DiagnosticCode::ExcessiveHybridIslands
        | DiagnosticCode::ExcessiveNodeCount
        | DiagnosticCode::ExcessiveLayoutDepth
        | DiagnosticCode::UnintendedTextTruncation
        | DiagnosticCode::TouchTargetTooSmall => DiagnosticSeverity::Suggestion,
        _ => DiagnosticSeverity::Warning,
    }
}

fn finalize_and_deduplicate_findings(
    pending: Vec<PendingFinding>,
    span_resolver: Option<&dyn Fn(&str) -> Option<NodeSourceOrigin>>,
    node_context: &NodeContext,
) -> Vec<AetherDiagnostic> {
    // Group findings by `(code, base_node_id, secondary_base_node_id)` so identical
    // issues triggered across multiple viewports or repeater rows are emitted once
    // with the primary viewport's geometry and a list of all affected viewports.
    let mut group_order: Vec<(DiagnosticCode, String, Option<String>)> = Vec::new();
    let mut groups: HashMap<(DiagnosticCode, String, Option<String>), Vec<PendingFinding>> =
        HashMap::new();

    for item in pending {
        let norm_primary = base_template_node_id(&item.node_id).to_string();
        let norm_secondary =
            item.secondary_node_id.as_deref().map(|s| base_template_node_id(s).to_string());
        let key = (item.code, norm_primary, norm_secondary);
        let entry = groups.entry(key.clone()).or_insert_with(|| {
            group_order.push(key);
            Vec::new()
        });
        entry.push(item);
    }

    let mut origin_cache: HashMap<String, Option<NodeSourceOrigin>> = HashMap::new();
    let mut resolve_origin = |node_id: &str| -> Option<NodeSourceOrigin> {
        if node_id.is_empty() {
            return None;
        }
        let resolver = span_resolver?;
        let base_id = base_template_node_id(node_id);
        if let Some(cached) = origin_cache.get(base_id) {
            return cached.clone();
        }
        let resolved = resolver(base_id).or_else(|| resolver(node_id));
        origin_cache.insert(base_id.to_string(), resolved.clone());
        resolved
    };

    type SpanDedupKey = (DiagnosticCode, String, usize, usize, Vec<(String, String, usize, usize)>);
    let mut span_dedup: HashMap<SpanDedupKey, (usize, String, Vec<String>)> = HashMap::new();

    let mut out: Vec<AetherDiagnostic> = Vec::with_capacity(group_order.len());
    for key in group_order {
        let Some(items) = groups.remove(&key) else {
            continue;
        };
        let first = &items[0];
        // Name the nodes so an author can find them: ids like `n_DN5G4q` mean nothing in source.
        let base_message = {
            let mut parts = Vec::new();
            let ids =
                std::iter::once(first.node_id.as_str()).chain(first.secondary_node_id.as_deref());
            for id in ids {
                let base = base_template_node_id(id);
                if let Some(desc) = NodeContext::lookup(&node_context.descriptions, id) {
                    parts.push(format!("`{base}` is a {desc}"));
                }
            }
            if parts.is_empty() {
                first.message.clone()
            } else {
                format!("{} ({}.)", first.message, parts.join("; "))
            }
        };
        let mut vp_names: Vec<String> = Vec::new();
        for it in &items {
            if let Some(vp) = &it.viewport_name {
                if !vp_names.contains(vp) {
                    vp_names.push(vp.clone());
                }
            }
        }

        let origin = resolve_origin(&first.node_id);

        // If compile-time unrolled static `.map(...)` items produced distinct
        // `n_xxxxxx` node IDs that resolve to the identical source span and
        // inline call stack, coalesce them into the first diagnostic.
        if let Some(ref orig) = origin {
            if orig.span.line > 0 {
                let stack_sig: Vec<(String, String, usize, usize)> = orig
                    .inline_call_stack
                    .iter()
                    .map(|cs| {
                        (
                            cs.component_name.clone(),
                            cs.file_path.clone(),
                            cs.span.line,
                            cs.span.column,
                        )
                    })
                    .collect();
                let span_key = (
                    first.code,
                    orig.file_path.clone(),
                    orig.span.line,
                    orig.span.column,
                    stack_sig,
                );
                if let Some((out_idx, base_msg, existing_vps)) = span_dedup.get_mut(&span_key) {
                    let mut changed = false;
                    for vp in vp_names {
                        if !existing_vps.contains(&vp) {
                            existing_vps.push(vp);
                            changed = true;
                        }
                    }
                    if changed {
                        let diag = &mut out[*out_idx];
                        if existing_vps.len() > 1 {
                            diag.message = format!(
                                "{} Seen in viewports: {}.",
                                base_msg,
                                existing_vps.join(", ")
                            );
                            if let Some(ref mut geom) = diag.layout_context {
                                geom.viewport_name = existing_vps.join(",");
                            }
                        }
                    }
                    continue;
                }
                span_dedup.insert(span_key, (out.len(), base_message.clone(), vp_names.clone()));
            }
        }

        let message = if vp_names.len() > 1 {
            format!("{} Seen in viewports: {}.", base_message, vp_names.join(", "))
        } else {
            base_message.clone()
        };

        let (file_path, span) = if let Some(ref orig) = origin {
            (orig.file_path.clone(), orig.span.clone())
        } else {
            (String::new(), SourceSpan::default())
        };

        let severity = default_severity_for_code(first.code);
        let mut diag = AetherDiagnostic::from_code(first.code, severity, message, file_path)
            .with_span(span)
            .with_suggested_fix(first.suggested_fix.clone());

        if !first.node_id.is_empty() {
            diag = diag.with_node_id(first.node_id.clone());
        }
        let mut component = None;
        if let Some(orig) = origin {
            component = orig.inline_call_stack.last().map(|f| f.component_name.clone());
            diag = diag.with_source_origin(orig);
        }
        if let Some(comp) = component
            .or_else(|| NodeContext::lookup(&node_context.components, &first.node_id).cloned())
        {
            diag = diag.with_component_name(comp);
        }
        if let Some(mut geom) = first.geometry.clone() {
            if vp_names.len() > 1 {
                geom.viewport_name = vp_names.join(",");
            }
            diag = diag.with_layout_context(geom);
        }
        out.push(diag);
    }

    out
}

// ---------------------------------------------------------------------------
// Pass 1: Static Tree, Complexity & Flat-Tier Pass (`AE6001`–`AE6005`)
// ---------------------------------------------------------------------------

fn flat_mode_name(mode: u8) -> &'static str {
    match mode {
        FLAT_PURE => "FLAT_PURE",
        FLAT_HYBRID => "FLAT_HYBRID",
        _ => "FLAT_COMPOSE",
    }
}

fn decode_flat_reasons(mask: u32) -> Vec<String> {
    let mut out = Vec::new();
    let table: &[(u32, &str)] = &[
        (FLAT_REASON_NODE_TYPE_INPUT_CONTROL, "UnsizedInputControl"),
        (FLAT_REASON_NODE_TYPE_SCROLL, "NestedScroll"),
        (FLAT_REASON_OVERLAY, "OverlayOrFixedPosition"),
        (FLAT_REASON_LIFECYCLE, "LifecycleOrVisibilityTrigger"),
        (FLAT_REASON_ANIMATION, "AnimationOrTransition"),
        (FLAT_REASON_GESTURE, "GestureOrDrag"),
        (FLAT_REASON_TRANSFORM, "Transform"),
        (FLAT_REASON_LOGGING, "Logging"),
        (FLAT_REASON_HYBRID_UNSIZED, "HybridUnsized"),
        (FLAT_REASON_HYBRID_TOO_MANY, "TooManyHybridLeaves"),
        (FLAT_REASON_UNKNOWN_TYPE, "UnknownNodeType"),
        (FLAT_REASON_CLIENT_TEXT, "PlatformTextRequired"),
        (FLAT_REASON_NODE_TYPE_STRUCTURAL, "StructuralNodeType"),
        (FLAT_REASON_UNSOLVABLE_DISPLAY, "UnsolvableDisplay"),
        (FLAT_REASON_DOWNGRADED, "DowngradedFromHybrid"),
    ];
    for &(bit, label) in table {
        if (mask & bit) != 0 {
            out.push(label.to_string());
        }
    }
    out
}

fn suggest_fix_for_flat_reasons(mask: u32) -> String {
    let mut tips = Vec::new();
    if (mask & FLAT_REASON_NODE_TYPE_SCROLL) != 0 {
        tips.push(
            "avoid nesting horizontal or unsized `ScrollView`s inside list items (give nested vertical scrolls explicit `width` and `height`)",
        );
    }
    if (mask & FLAT_REASON_OVERLAY) != 0 {
        tips.push("move `Dialog`, `Drawer`, or `position: 'fixed'` overlays to the screen root");
    }
    if (mask & FLAT_REASON_TRANSFORM) != 0 {
        tips.push(
            "remove CSS `transform` on repeating list items or move transforms to static headers",
        );
    }
    if (mask & FLAT_REASON_ANIMATION) != 0 {
        tips.push("avoid CSS `transition`/keyframe animations or indeterminate progress bars inside high-frequency scroll rows");
    }
    if (mask & (FLAT_REASON_NODE_TYPE_INPUT_CONTROL | FLAT_REASON_HYBRID_UNSIZED)) != 0 {
        tips.push("give inputs and other controls a fixed width and height");
    }
    if (mask & FLAT_REASON_HYBRID_TOO_MANY) != 0 {
        tips.push(
            "use at most 4 native controls such as inputs, checkboxes, switches, and sliders in this subtree",
        );
    }
    if (mask & FLAT_REASON_CLIENT_TEXT) != 0 {
        tips.push("avoid text shadows, justified text, and custom fonts in list rows");
    }
    if tips.is_empty() {
        "Build this subtree from simple boxes, stacks, text, images, buttons, and vector shapes."
            .to_string()
    } else {
        format!("To fix: {}.", tips.join("; "))
    }
}

pub(crate) fn node_id_str(tree: &UpbNodeTree, h: NodeHandle) -> String {
    tree.node(h).and_then(|n| n.id().to_str().ok()).unwrap_or("").to_string()
}

pub(crate) fn node_type_label(t: NodeType) -> &'static str {
    match t {
        NodeType::Box => "Box",
        NodeType::Stack => "Stack",
        NodeType::Text => "Text",
        NodeType::Button => "Button",
        NodeType::Image => "Image",
        NodeType::Input => "Input",
        NodeType::ScrollView => "ScrollView",
        NodeType::Each => "Each",
        NodeType::Screen => "Screen",
        NodeType::Router => "Router",
        NodeType::Route => "Route",
        NodeType::Dialog => "Dialog",
        NodeType::Drawer => "Drawer",
        NodeType::Custom => "Custom",
        NodeType::SubLayoutRef => "SubLayoutRef",
        NodeType::LazyView => "LazyView",
        NodeType::Suspense => "Suspense",
        NodeType::ErrorBoundary => "ErrorBoundary",
        NodeType::Fallback => "Fallback",
        NodeType::Video => "Video",
        NodeType::Svg => "Svg",
        NodeType::Html => "Html",
        NodeType::NativeView => "NativeView",
        NodeType::Checkbox => "Checkbox",
        NodeType::RadioButton => "RadioButton",
        NodeType::Slider => "Slider",
        NodeType::Switch => "Switch",
        NodeType::Picker => "Picker",
        NodeType::DatePicker => "DatePicker",
        NodeType::Progress => "Progress",
        NodeType::CameraView => "CameraView",
        NodeType::Canvas => "Canvas",
        NodeType::Audio => "Audio",
        NodeType::Icon => "Icon",
        NodeType::SegmentedControl => "SegmentedControl",
        NodeType::AppBar => "AppBar",
        NodeType::DialogActions => "DialogActions",
        _ => "Node",
    }
}

fn run_static_tree_and_tier_pass(
    tree: &UpbNodeTree,
    options: &AuditOptions,
    flat_tier: &mut FlatTierSummary,
    pending: &mut Vec<PendingFinding>,
) {
    let root = tree.root();
    if root == INVALID_NODE_HANDLE || tree.node(root).is_none() {
        return;
    }

    let root_mode = tree.subtree_flat_mode(root);
    let root_reasons_mask = tree.subtree_flat_reasons(root);
    let root_hybrid_leaves = tree.subtree_hybrid_leaf_count(root);

    flat_tier.root_mode = flat_mode_name(root_mode).to_string();
    flat_tier.root_reasons = decode_flat_reasons(root_reasons_mask);
    flat_tier.hybrid_island_count = root_hybrid_leaves;

    let mut total_nodes = 0usize;
    let mut max_depth = 0usize;
    let mut deepest_handle = root;
    let mut total_hybrid_leaves_unclamped = 0usize;
    let mut reported_ae6001_subtrees: HashSet<NodeHandle> = HashSet::new();

    // Iterative pre-order traversal of the live UpbNodeTree.
    // Stack holds `(handle, depth, enclosing_repeater_or_scroll_item)`.
    let mut stack: Vec<(NodeHandle, usize, Option<NodeHandle>)> = vec![(root, 1, None)];

    while let Some((h, depth, enclosing_scroll_item)) = stack.pop() {
        let Some(node) = tree.node(h) else {
            continue;
        };
        total_nodes += 1;
        if depth > max_depth {
            max_depth = depth;
            deepest_handle = h;
        }

        let local_mode = tree.node_local_flat_mode(h) & 0b11;
        if local_mode == FLAT_HYBRID {
            total_hybrid_leaves_unclamped += 1;
        }

        let node_id = node_id_str(tree, h);
        let is_repeater = node.r#type() == NodeType::Each || node.has_repeater();
        let is_expanded_repeater_descendant = node_id.contains(':') || node_id.contains("__r");
        if is_repeater {
            let state_key = if node.has_repeater() {
                node.repeater().items_state_key().to_str().unwrap_or("")
            } else {
                ""
            };
            let item_h =
                if tree.child_count(h) > 0 { tree.child(h, 0) } else { INVALID_NODE_HANDLE };
            let (item_mode, item_reasons_mask) = if item_h != INVALID_NODE_HANDLE {
                (tree.subtree_flat_mode(item_h), tree.subtree_flat_reasons(item_h))
            } else {
                (tree.subtree_flat_mode(h), tree.subtree_flat_reasons(h))
            };
            let reasons = decode_flat_reasons(item_reasons_mask);
            let rep_id = node_id_str(tree, h);
            flat_tier.repeaters.push(FlatTierRepeaterSummary {
                node_id: rep_id.clone(),
                state_key: state_key.to_string(),
                item_mode: flat_mode_name(item_mode).to_string(),
                reasons: reasons.clone(),
            });

            if item_mode == FLAT_COMPOSE {
                let culprit_h = find_compose_culprit(
                    tree,
                    if item_h != INVALID_NODE_HANDLE { item_h } else { h },
                );
                let culprit_id = node_id_str(tree, culprit_h);
                let target_id = if !culprit_id.is_empty() { culprit_id } else { rep_id };
                let reason_mask = if item_reasons_mask != 0 {
                    item_reasons_mask
                } else {
                    tree.node_local_flat_reasons(culprit_h)
                };
                let reason_list = decode_flat_reasons(reason_mask);
                reported_ae6001_subtrees.insert(h);
                reported_ae6001_subtrees.insert(culprit_h);
                pending.push(PendingFinding {
                    code: DiagnosticCode::FlatCanvasIneligibleSubtree,
                    node_id: target_id,
                    secondary_node_id: None,
                    viewport_name: None,
                    message: format!(
                        "Rows of the `{state_key}` list cannot use the fast renderer. Reasons: {}.",
                        if reason_list.is_empty() {
                            "ComposeFallback".to_string()
                        } else {
                            reason_list.join(", ")
                        }
                    ),
                    suggested_fix: suggest_fix_for_flat_reasons(reason_mask),
                    geometry: None,
                });
            }
        } else if local_mode == FLAT_COMPOSE && !reported_ae6001_subtrees.contains(&h) {
            let local_reasons = tree.node_local_flat_reasons(h);
            // Flag non-structural nodes that force `FLAT_COMPOSE` due to local layout,
            // transform, animation, gesture, overlay, or text properties.
            let actionable_reasons =
                local_reasons & !(FLAT_REASON_NODE_TYPE_STRUCTURAL | FLAT_REASON_LOGGING);
            if actionable_reasons != 0 {
                let id = node_id_str(tree, h);
                let reason_list = decode_flat_reasons(actionable_reasons);
                reported_ae6001_subtrees.insert(h);
                pending.push(PendingFinding {
                    code: DiagnosticCode::FlatCanvasIneligibleSubtree,
                    node_id: id,
                    secondary_node_id: None,
                    viewport_name: None,
                    message: format!(
                        "`{}` node `{}` cannot use the fast renderer. Reasons: {}.",
                        node_type_label(node.r#type()),
                        node.id().to_str().unwrap_or(""),
                        reason_list.join(", ")
                    ),
                    suggested_fix: suggest_fix_for_flat_reasons(actionable_reasons),
                    geometry: None,
                });
            }
        }

        // AE6002: Hybrid island inside a repeater / scroll list item.
        if local_mode == FLAT_HYBRID
            && (enclosing_scroll_item.is_some() || is_expanded_repeater_descendant)
        {
            let id = node_id.clone();
            let kind = node_type_label(node.r#type());
            pending.push(PendingFinding {
                code: DiagnosticCode::HybridIslandInsideScrollItem,
                node_id: id.clone(),
                secondary_node_id: None,
                viewport_name: None,
                message: format!(
                    "`{kind}` control `{id}` is inside a list row, so each visible row creates a native view."
                ),
                suggested_fix: format!(
                    "If the `{kind}` only shows or toggles a value, draw it with a box and text or an icon bound to row state."
                ),
                geometry: None,
            });
        }

        let next_scroll_item = if is_repeater
            || node.r#type() == NodeType::ScrollView
            || is_expanded_repeater_descendant
        {
            Some(h)
        } else {
            enclosing_scroll_item
        };

        // Push children in reverse sibling order so pre-order visits first child first.
        let child_count = tree.child_count(h);
        for idx in (0..child_count).rev() {
            let ch = tree.child(h, idx);
            if ch != INVALID_NODE_HANDLE {
                stack.push((ch, depth + 1, next_scroll_item));
            }
        }
    }

    flat_tier.total_node_count = total_nodes;
    flat_tier.max_tree_depth = max_depth;

    // AE6003: Excessive hybrid islands on screen.
    if total_hybrid_leaves_unclamped > options.max_hybrid_islands_threshold
        || (root_reasons_mask & FLAT_REASON_HYBRID_TOO_MANY) != 0
    {
        let root_id = node_id_str(tree, root);
        pending.push(PendingFinding {
            code: DiagnosticCode::ExcessiveHybridIslands,
            node_id: root_id,
            secondary_node_id: None,
            viewport_name: None,
            message: format!(
                "Screen has {} native controls such as inputs, checkboxes, switches, and sliders. The limit is {}.",
                total_hybrid_leaves_unclamped.max(root_hybrid_leaves as usize),
                options.max_hybrid_islands_threshold
            ),
            suggested_fix: "Use fewer native controls. Split long forms, or draw read-only indicators with boxes and text.".to_string(),
            geometry: None,
        });
    }

    // AE6004: Excessive UI node count.
    if total_nodes > options.max_nodes_threshold {
        let root_id = node_id_str(tree, root);
        pending.push(PendingFinding {
            code: DiagnosticCode::ExcessiveNodeCount,
            node_id: root_id,
            secondary_node_id: None,
            viewport_name: None,
            message: format!(
                "Screen has {total_nodes} UI nodes. The limit is {}.",
                options.max_nodes_threshold
            ),
            suggested_fix: "Use a lazy list for long lists, remove extra wrapper containers, and only render the visible tab.".to_string(),
            geometry: None,
        });
    }

    // AE6005: Excessive layout tree depth.
    if max_depth > options.max_depth_threshold {
        let deep_id = node_id_str(tree, deepest_handle);
        pending.push(PendingFinding {
            code: DiagnosticCode::ExcessiveLayoutDepth,
            node_id: deep_id,
            secondary_node_id: None,
            viewport_name: None,
            message: format!(
                "Layout is nested {max_depth} levels deep. The limit is {}.",
                options.max_depth_threshold
            ),
            suggested_fix: "Remove wrapper containers that only hold one child.".to_string(),
            geometry: None,
        });
    }
}

fn find_compose_culprit(tree: &UpbNodeTree, start: NodeHandle) -> NodeHandle {
    let mut stack = vec![start];
    while let Some(h) = stack.pop() {
        if (tree.node_local_flat_mode(h) & 0b11) == FLAT_COMPOSE {
            return h;
        }
        let count = tree.child_count(h);
        for idx in (0..count).rev() {
            let ch = tree.child(h, idx);
            if ch != INVALID_NODE_HANDLE {
                stack.push(ch);
            }
        }
    }
    start
}

// ---------------------------------------------------------------------------
// Pass 2: Per-Viewport Scene Geometry, Overflow, Text, Touch & Contrast Pass
// (`AE6101`–`AE6105`, `AE6201`–`AE6204`)
// ---------------------------------------------------------------------------

pub(crate) fn round_dp(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

pub(crate) fn slot_bounds_dp(slot: &FlatNodePaintSlot, inv_density: f32) -> [f32; 4] {
    let [l, t, r, b] = slot.border_box;
    [
        round_dp(l * inv_density),
        round_dp(t * inv_density),
        round_dp((r - l).max(0.0) * inv_density),
        round_dp((b - t).max(0.0) * inv_density),
    ]
}

pub(crate) fn make_geometry_context(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    profile: &AuditViewportProfile,
    bounds_dp: [f32; 4],
    parent_bounds_dp: Option<[f32; 4]>,
) -> LayoutGeometryContext {
    let (render_tier, ineligible_reasons) = if handle != INVALID_NODE_HANDLE {
        let mode = tree.subtree_flat_mode(handle);
        let reasons = decode_flat_reasons(tree.subtree_flat_reasons(handle));
        (flat_mode_name(mode).to_string(), reasons)
    } else {
        ("FLAT_PURE".to_string(), Vec::new())
    };
    LayoutGeometryContext {
        viewport_name: profile.name.clone(),
        viewport_width_dp: profile.width_dp,
        viewport_height_dp: profile.height_dp,
        theme_mode: if profile.dark { "dark".to_string() } else { "light".to_string() },
        font_scale: profile.font_scale,
        bounds_dp: [
            round_dp(bounds_dp[0]),
            round_dp(bounds_dp[1]),
            round_dp(bounds_dp[2]),
            round_dp(bounds_dp[3]),
        ],
        parent_bounds_dp: parent_bounds_dp
            .map(|p| [round_dp(p[0]), round_dp(p[1]), round_dp(p[2]), round_dp(p[3])]),
        render_tier,
        ineligible_reasons,
    }
}

pub(crate) fn effective_style<'a>(
    tree: &'a UpbNodeTree,
    h: NodeHandle,
    node: UINodeView<'a>,
) -> Option<LayoutStyleView<'a>> {
    tree.style(h).or_else(|| node.has_layout_style().then(|| node.layout_style()))
}

fn node_self_is_intentionally_hidden(
    tree: &UpbNodeTree,
    h: NodeHandle,
    node: UINodeView<'_>,
) -> bool {
    if node.hidden() {
        return true;
    }
    if let Some(st) = effective_style(tree, h, node) {
        if st.display() == CssDisplay::None {
            return true;
        }
        if st.has_opacity() && st.opacity() <= 0.001 {
            return true;
        }
        if st.has_width()
            && ((st.width().has_dp() && st.width().dp() == 0.0)
                || (st.width().has_percentage() && st.width().percentage() <= 0.001))
        {
            return true;
        }
        if st.has_height()
            && ((st.height().has_dp() && st.height().dp() == 0.0)
                || (st.height().has_percentage() && st.height().percentage() <= 0.001))
        {
            return true;
        }
        // Standard `.sr-only` / `visually-hidden` pattern: positioned 1x1dp (or smaller)
        // container with overflow clipping (`position: absolute; width: 1px; height: 1px;
        // overflow: hidden`).
        let (clip_x, clip_y) = node_clips_overflow(Some(st));
        if node_is_positioned_overlay(Some(st))
            && (clip_x || clip_y)
            && st.has_width()
            && st.width().has_dp()
            && st.width().dp() <= 1.0
            && st.has_height()
            && st.height().has_dp()
            && st.height().dp() <= 1.0
        {
            return true;
        }
    }
    false
}

pub(crate) fn node_is_intentionally_hidden(
    tree: &UpbNodeTree,
    h: NodeHandle,
    node: UINodeView<'_>,
) -> bool {
    if node_self_is_intentionally_hidden(tree, h, node) {
        return true;
    }
    let mut cur = tree.parent(h);
    while cur != INVALID_NODE_HANDLE {
        if let Some(p_node) = tree.node(cur) {
            if node_self_is_intentionally_hidden(tree, cur, p_node) {
                return true;
            }
        }
        cur = tree.parent(cur);
    }
    false
}

fn node_has_visual_content(tree: &UpbNodeTree, h: NodeHandle, node: UINodeView<'_>) -> bool {
    match node.r#type() {
        NodeType::Text => {
            !node.text_value().to_str().unwrap_or("").trim().is_empty()
                || tree.coalesced_text(h).is_some_and(|s| !s.trim().is_empty())
        }
        NodeType::Image => {
            !node.url().to_str().unwrap_or("").trim().is_empty()
                || !node.image_srcset().to_str().unwrap_or("").trim().is_empty()
        }
        NodeType::Button
        | NodeType::Input
        | NodeType::Checkbox
        | NodeType::Switch
        | NodeType::RadioButton
        | NodeType::Slider
        | NodeType::Picker
        | NodeType::DatePicker
        | NodeType::Progress
        | NodeType::Svg
        | NodeType::Canvas
        | NodeType::Video
        | NodeType::Html
        | NodeType::NativeView
        | NodeType::Icon
        | NodeType::SegmentedControl
        | NodeType::CameraView => true,
        NodeType::Box | NodeType::Stack | NodeType::ScrollView => {
            if tree.child_count(h) > 0 {
                return false;
            }
            if let Some(st) = effective_style(tree, h, node) {
                let has_bg = (st.has_background_color()
                    && (st.background_color().argb() != 0
                        || !st.background_color().token_key().is_empty()
                        || st.background_color().token_id() != 0))
                    || st.has_background_gradient();
                let has_border = st.has_border()
                    && (st.border().width() > 0.0
                        || (st.border().has_width_dim() && st.border().width_dim().dp() > 0.0));
                return has_bg || has_border;
            }
            false
        }
        _ => false,
    }
}

/// A `ScrollView` scrolls along its stack direction (`core::computed` derives the
/// scroll axis the same way): a row `ScrollView` scrolls horizontally, any other
/// `ScrollView` vertically.
fn scroll_view_is_horizontal(node: UINodeView<'_>, st: Option<LayoutStyleView<'_>>) -> bool {
    node.r#type() == NodeType::ScrollView
        && st.is_some_and(|st| {
            aether_style_kv::flex_axis(st.direction()) == Some(aether_style_kv::FlexAxis::Row)
        })
}

fn node_allows_horizontal_scroll(node: UINodeView<'_>, st: Option<LayoutStyleView<'_>>) -> bool {
    if scroll_view_is_horizontal(node, st) {
        return true;
    }
    let Some(st) = st else {
        return false;
    };
    matches!(st.overflow_x(), OverflowMode::Scroll | OverflowMode::Auto)
        || (st.overflow_x() == OverflowMode::Unspecified
            && matches!(st.overflow(), OverflowMode::Scroll | OverflowMode::Auto)
            && st.direction() == StackDirection::Horizontal)
}

fn node_allows_vertical_scroll(node: UINodeView<'_>, st: Option<LayoutStyleView<'_>>) -> bool {
    if node.r#type() == NodeType::ScrollView {
        return !scroll_view_is_horizontal(node, st);
    }
    let Some(st) = st else {
        return false;
    };
    matches!(st.overflow_y(), OverflowMode::Scroll | OverflowMode::Auto)
        || (st.overflow_y() == OverflowMode::Unspecified
            && matches!(st.overflow(), OverflowMode::Scroll | OverflowMode::Auto))
}

fn node_clips_overflow(st: Option<LayoutStyleView<'_>>) -> (bool, bool) {
    let Some(st) = st else {
        return (false, false);
    };
    let clip_x = st.overflow_x() == OverflowMode::Hidden
        || (st.overflow_x() == OverflowMode::Unspecified && st.overflow() == OverflowMode::Hidden);
    let clip_y = st.overflow_y() == OverflowMode::Hidden
        || (st.overflow_y() == OverflowMode::Unspecified && st.overflow() == OverflowMode::Hidden);
    (clip_x, clip_y)
}

fn node_is_positioned_overlay(st: Option<LayoutStyleView<'_>>) -> bool {
    let Some(st) = st else {
        return false;
    };
    if matches!(st.position(), PositionType::Absolute | PositionType::Fixed | PositionType::Sticky)
    {
        return true;
    }
    if st.has_margin() {
        let m = st.margin();
        if (m.has_left() && m.left().dp() < 0.0)
            || (m.has_top() && m.top().dp() < 0.0)
            || (m.has_right() && m.right().dp() < 0.0)
            || (m.has_bottom() && m.bottom().dp() < 0.0)
            || (m.has_start() && m.start().dp() < 0.0)
            || (m.has_end() && m.end().dp() < 0.0)
        {
            return true;
        }
    }
    if st.has_transform() {
        let tr = st.transform();
        if (tr.has_translate_x() && tr.translate_x().dp() != 0.0)
            || (tr.has_translate_y() && tr.translate_y().dp() != 0.0)
            || tr.scale_x() > 1.0
            || tr.scale_y() > 1.0
        {
            return true;
        }
    }
    false
}

fn node_opted_into_text_truncation(st: Option<LayoutStyleView<'_>>) -> bool {
    let Some(st) = st.filter(|s| s.has_text_style()) else {
        return false;
    };
    let ts = st.text_style();
    ts.max_lines() > 0 || ts.text_overflow() == CssTextOverflow::Ellipsis
}

#[allow(dead_code)]
fn describe_layout_style(st: Option<LayoutStyleView<'_>>) -> String {
    let Some(st) = st else {
        return "default".to_string();
    };
    let mut parts = Vec::new();
    match st.direction() {
        StackDirection::Horizontal => parts.push("flexDirection:row".to_string()),
        StackDirection::Vertical => parts.push("flexDirection:column".to_string()),
        _ => {}
    }
    if st.flex_wrap() {
        parts.push("flexWrap:wrap".to_string());
    }
    if st.flex_grow() > 0.0 {
        parts.push(format!("flexGrow:{}", st.flex_grow()));
    }
    if st.has_flex_shrink() {
        parts.push(format!("flexShrink:{}", st.flex_shrink()));
    }
    if st.has_width() {
        let w = st.width();
        if w.has_dp() {
            parts.push(format!("width:{}dp", w.dp()));
        } else if w.has_percentage() {
            parts.push(format!("width:{}%", w.percentage() * 100.0));
        } else if w.has_auto() {
            parts.push("width:auto".to_string());
        }
    }
    if st.has_height() {
        let h = st.height();
        if h.has_dp() {
            parts.push(format!("height:{}dp", h.dp()));
        } else if h.has_percentage() {
            parts.push(format!("height:{}%", h.percentage() * 100.0));
        } else if h.has_auto() {
            parts.push("height:auto".to_string());
        }
    }
    match st.justify_content() {
        CssJustifyContent::Center => parts.push("justifyContent:center".to_string()),
        CssJustifyContent::SpaceBetween => parts.push("justifyContent:space-between".to_string()),
        _ => {}
    }
    match st.align_items() {
        CssAlign::Center => parts.push("alignItems:center".to_string()),
        CssAlign::Stretch => parts.push("alignItems:stretch".to_string()),
        _ => {}
    }
    if parts.is_empty() {
        "flex".to_string()
    } else {
        parts.join(", ")
    }
}

/// The pure translation (`transform: translate(...)` / SwiftUI `.offset`, no scale, rotation or
/// skew) node `h` draws at, in pixels: what the headless scene paints (`NodePaint::translate`).
/// A percentage translate is a fraction of the node's border box `bb` (pixels).
fn own_translate_px(tree: &UpbNodeTree, h: NodeHandle, density: f32, bb: [f32; 4]) -> [f32; 2] {
    let Some(node) = tree.node(h) else { return [0.0, 0.0] };
    let Some(st) = effective_style(tree, h, node).filter(|s| s.has_transform()) else {
        return [0.0, 0.0];
    };
    let t = st.transform();
    let unit = |s: f32| s == 0.0 || s == 1.0;
    if !unit(t.scale_x())
        || !unit(t.scale_y())
        || t.rotate_deg() != 0.0
        || t.skew_x_deg() != 0.0
        || t.skew_y_deg() != 0.0
    {
        return [0.0, 0.0];
    }
    let px = |has: bool, d: layout_rust_proto::DimensionValueView<'_>, extent: f32| {
        if has && d.has_dp() && d.dp().is_finite() {
            d.dp() * density
        } else if has && d.has_percentage() && d.percentage().is_finite() {
            d.percentage() * extent
        } else {
            0.0
        }
    };
    [
        px(t.has_translate_x(), t.translate_x(), bb[2] - bb[0]),
        px(t.has_translate_y(), t.translate_y(), bb[3] - bb[1]),
    ]
}

/// `scene` with every geometry the audit reads -- paint slots, hit regions, accessibility,
/// visibility and native mounts -- moved by the translations the scene paints with, so the
/// checks see what is drawn and tapped: the platforms move a translated view's hit area with
/// it (SwiftUI `.offset`, a Compose `graphicsLayer`, CSS `transform`). `None` when nothing is
/// translated.
fn translated_scene_for_audit(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    density: f32,
) -> Option<FlatSceneSnapshot> {
    let meta = scene.paint_meta.as_deref()?;
    let slots = &meta.nodes;
    let mut acc: Vec<[f32; 2]> = vec![[0.0, 0.0]; slots.len()];
    let mut stack: Vec<usize> = Vec::new();
    let mut any = false;
    for i in 0..slots.len() {
        while stack.last().is_some_and(|&top| (slots[top].end as usize) <= i) {
            stack.pop();
        }
        let parent = stack.last().map(|&p| acc[p]).unwrap_or([0.0, 0.0]);
        let own = own_translate_px(tree, slots[i].handle, density, slots[i].border_box);
        any |= own != [0.0, 0.0];
        acc[i] = [parent[0] + own[0], parent[1] + own[1]];
        stack.push(i);
    }
    if !any {
        return None;
    }
    let mut by_handle: HashMap<NodeHandle, [f32; 2]> = HashMap::with_capacity(slots.len());
    for (i, s) in slots.iter().enumerate() {
        by_handle.entry(s.handle).or_insert(acc[i]);
    }
    let shift = |r: &mut [f32; 4], [dx, dy]: [f32; 2]| {
        r[0] += dx;
        r[1] += dy;
        r[2] += dx;
        r[3] += dy;
    };
    let mut out = scene.clone();
    let mut new_meta = meta.clone();
    for (i, s) in new_meta.nodes.iter_mut().enumerate() {
        let d = acc[i];
        shift(&mut s.border_box, d);
        shift(&mut s.content_box, d);
        s.rect[0] += d[0];
        s.rect[1] += d[1];
    }
    out.paint_meta = Some(std::sync::Arc::new(new_meta));
    for hr in &mut out.hit_regions {
        if let Some(&d) = by_handle.get(&hr.node_handle) {
            shift(&mut hr.rect, d);
        }
    }
    for a in &mut out.a11y_nodes {
        if let Some(&d) = by_handle.get(&a.node_handle) {
            shift(&mut a.rect, d);
        }
    }
    for v in &mut out.visibility_nodes {
        if let Some(&d) = by_handle.get(&v.node_handle) {
            shift(&mut v.rect, d);
        }
    }
    for m in &mut out.hybrid_mounts {
        if let Some(&d) = by_handle.get(&m.node_handle) {
            m.x += d[0];
            m.y += d[1];
        }
    }
    Some(out)
}

fn run_viewport_scene_pass(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    profile: &AuditViewportProfile,
    primary_w_dp: f32,
    pending: &mut Vec<PendingFinding>,
) {
    // Viewport overflow (AE6102) is a layout property: a translation (`.offset`, CSS
    // `transform`) moves what is drawn without changing layout or making the screen scroll, so
    // it is read from the untranslated layout, `layout_slots`. Every other check reads the
    // geometry as drawn.
    let layout_slots: &[FlatNodePaintSlot] =
        scene.paint_meta.as_deref().map_or(&[], |m| m.nodes.as_slice());
    let translated = translated_scene_for_audit(tree, scene, profile.density.max(0.1));
    let scene = translated.as_ref().unwrap_or(scene);
    let Some(paint_meta) = scene.paint_meta.as_deref() else {
        return;
    };
    let slots = &paint_meta.nodes;
    if slots.is_empty() {
        return;
    }

    let density = profile.density.max(0.1);
    let inv_density = 1.0 / density;
    let vp_w_dp = profile.width_dp;
    let epsilon_dp = 1.5_f32;

    // A root with a fixed width that fits the primary viewport (e.g. a 380dp or 390dp phone
    // screen) is not re-audited inside a narrower secondary viewport such as `phone_a11y_2x`
    // (320dp). A root wider than the primary viewport itself overflows it as a whole: that is
    // one finding on the root, its descendants are not reported again for the same overflow,
    // and every other check still runs so widening the root hides nothing else.
    let root_fixed_w = tree.node(slots[0].handle).and_then(|root_node| {
        effective_style(tree, slots[0].handle, root_node)
            .filter(|st| st.has_width() && st.width().has_dp())
            .map(|st| st.width().dp())
    });
    if root_fixed_w.is_some_and(|w| vp_w_dp + epsilon_dp < w.min(primary_w_dp)) {
        return;
    }
    let root_wider = root_fixed_w.is_some_and(|w| w > vp_w_dp + epsilon_dp);

    // Reconstruct parent index in `slots` using each slot's pre-order subtree `end` index,
    // and track whether each slot is inside a horizontally scrollable ancestor.
    let mut parent_slot_idx: Vec<Option<usize>> = vec![None; slots.len()];
    let mut in_horiz_scroll: Vec<bool> = vec![false; slots.len()];
    let mut anc_stack: Vec<usize> = Vec::new();

    for i in 0..slots.len() {
        while let Some(&top) = anc_stack.last() {
            if (slots[top].end as usize) <= i {
                anc_stack.pop();
            } else {
                break;
            }
        }
        parent_slot_idx[i] = anc_stack.last().copied();
        let parent_scroll_x = parent_slot_idx[i].is_some_and(|p| in_horiz_scroll[p]);
        let self_scroll_x = tree.node(slots[i].handle).is_some_and(|n| {
            node_allows_horizontal_scroll(n, effective_style(tree, slots[i].handle, n))
        });
        in_horiz_scroll[i] = parent_scroll_x || self_scroll_x;
        anc_stack.push(i);
    }

    // Track horizontal and clipped overflow reported on ancestors so we don't spam every
    // descendant.
    let mut horiz_overflow_ancestors: HashSet<usize> = HashSet::new();
    let mut clipped_overflow_ancestors: HashSet<usize> = HashSet::new();

    for (i, slot) in slots.iter().enumerate() {
        let Some(node) = tree.node(slot.handle) else {
            continue;
        };
        if node_is_intentionally_hidden(tree, slot.handle, node) {
            continue;
        }
        let st = effective_style(tree, slot.handle, node);
        let node_id = node.id().to_str().unwrap_or("").to_string();
        let parent_idx = parent_slot_idx[i];
        let bounds_dp = slot_bounds_dp(slot, inv_density);
        let parent_bounds_dp = parent_idx.map(|p| slot_bounds_dp(&slots[p], inv_density));

        let [x_dp, y_dp, w_dp, h_dp] = bounds_dp;

        // -------------------------------------------------------------------
        // AE6101: Zero-Size Visible Node
        // -------------------------------------------------------------------
        if (w_dp < 0.5 || h_dp < 0.5)
            && !node_is_intentionally_hidden(tree, slot.handle, node)
            && node_has_visual_content(tree, slot.handle, node)
        {
            let collapsed_axis = if w_dp < 0.5 && h_dp < 0.5 {
                "width and height (0x0 dp)"
            } else if w_dp < 0.5 {
                "width (0 dp)"
            } else {
                "height (0 dp)"
            };
            let parent_desc = parent_idx.map(|p| {
                describe_container(
                    tree,
                    slots[p].handle,
                    Some(slot_bounds_dp(&slots[p], inv_density)),
                )
            });
            // A sibling that takes the parent's whole main axis leaves nothing for this node.
            // A parent that is itself zero on that axis crowds no one out: it collapsed, and
            // every child with it.
            let parent_collapsed = parent_idx.is_some_and(|p| {
                let p_bounds = slot_bounds_dp(&slots[p], inv_density);
                if w_dp < 0.5 {
                    p_bounds[2] < 0.5
                } else {
                    p_bounds[3] < 0.5
                }
            });
            let crowding_sibling = parent_idx.filter(|_| !parent_collapsed).and_then(|p| {
                let p_bounds = slot_bounds_dp(&slots[p], inv_density);
                let p_row = tree
                    .node(slots[p].handle)
                    .is_some_and(|pn| is_row(effective_style(tree, slots[p].handle, pn)));
                (0..slots.len()).find(|&j| {
                    j != i && parent_slot_idx[j] == Some(p) && {
                        let b = slot_bounds_dp(&slots[j], inv_density);
                        if p_row {
                            w_dp < 0.5 && b[2] >= 0.5 && b[2] >= p_bounds[2] - epsilon_dp
                        } else {
                            h_dp < 0.5 && b[3] >= 0.5 && b[3] >= p_bounds[3] - epsilon_dp
                        }
                    }
                })
            });
            let mut context = String::new();
            if let Some(pd) = &parent_desc {
                context.push_str(&format!(" It is inside {pd}."));
            }
            if parent_collapsed {
                context.push_str(&format!(
                    " That parent has zero {} itself, so nothing inside it can show.",
                    if w_dp < 0.5 { "width" } else { "height" }
                ));
            }
            if let Some(j) = crowding_sibling {
                let sib_id = tree
                    .node(slots[j].handle)
                    .map(|n| n.id().to_str().unwrap_or("").to_string())
                    .unwrap_or_default();
                context.push_str(&format!(
                    " Its sibling `{sib_id}` takes the parent's whole {}.",
                    if w_dp < 0.5 { "width" } else { "height" }
                ));
            }
            let suggested_fix = if is_unsized_drawing(slot.node_type) {
                format!(
                    "A `{}` has no size of its own: give it an explicit width and height.",
                    node_type_label(slot.node_type)
                )
            } else if parent_collapsed {
                if w_dp < 0.5 {
                    "Give the parent a width: a fixed width, or let it fill its container (`width: '100%'`, `fillMaxWidth()`, `.frame(maxWidth: .infinity)`, `Expanded` / `double.infinity`). Check why its own parent does not stretch it.".to_string()
                } else {
                    "Give the parent a height: a fixed height, or let it fill its container (`height: '100%'` / `alignSelf: 'stretch'`, `fillMaxHeight()`, `.frame(maxHeight: .infinity)`). Check why its own parent does not stretch it.".to_string()
                }
            } else if crowding_sibling.is_some() {
                "Let the sibling shrink or share the space (weight / Expanded / flex: 1 with minWidth: 0), or give this node a minimum size.".to_string()
            } else {
                "Give the node a width and height, or let it fill its parent. Check that the parent has a size too.".to_string()
            };
            pending.push(PendingFinding {
                code: DiagnosticCode::ZeroSizeVisibleNode,
                node_id: node_id.clone(),
                secondary_node_id: None,
                viewport_name: Some(profile.name.clone()),
                message: format!(
                    "`{}` node `{node_id}` has zero {collapsed_axis} in viewport `{}`, so it is invisible.{context}",
                    node_type_label(slot.node_type),
                    profile.name
                ),
                suggested_fix,
                geometry: Some(make_geometry_context(
                    tree,
                    slot.handle,
                    profile,
                    bounds_dp,
                    parent_bounds_dp,
                )),
            });
        }

        // -------------------------------------------------------------------
        // AE6102: Unintended Horizontal Viewport Overflow
        // -------------------------------------------------------------------
        let ancestor_already_overflowed = {
            let mut cur = parent_idx;
            let mut found = false;
            while let Some(p) = cur {
                if horiz_overflow_ancestors.contains(&p) {
                    found = true;
                    break;
                }
                cur = parent_slot_idx[p];
            }
            found
        };
        let layout_bounds_dp =
            layout_slots.get(i).map_or(bounds_dp, |s| slot_bounds_dp(s, inv_density));
        let [lx_dp, ly_dp, lw_dp, lh_dp] = layout_bounds_dp;
        // An ancestor that clips horizontally (`overflow: hidden`, `.clip`, `.clipped()`,
        // `ClipRRect`) and itself fits the viewport cuts this node off at its own edge: what
        // sticks out is never drawn and the screen does not scroll (a decorative glow positioned
        // at `right: -20px`).
        let clipped_by_fitting_ancestor = {
            let mut cur = parent_idx;
            let mut found = false;
            while let Some(p) = cur {
                let p_clips_x = tree.node(slots[p].handle).is_some_and(|pn| {
                    node_clips_overflow(effective_style(tree, slots[p].handle, pn)).0
                });
                if p_clips_x {
                    let [px, _, pw, _] =
                        layout_slots.get(p).map_or(slot_bounds_dp(&slots[p], inv_density), |s| {
                            slot_bounds_dp(s, inv_density)
                        });
                    if px >= -epsilon_dp && px + pw <= vp_w_dp + epsilon_dp {
                        found = true;
                        break;
                    }
                }
                cur = parent_slot_idx[p];
            }
            found
        };
        if !in_horiz_scroll[i]
            && !ancestor_already_overflowed
            && !clipped_by_fitting_ancestor
            && (!root_wider || i == 0)
            && lw_dp > 0.5
            && (lx_dp + lw_dp > vp_w_dp + epsilon_dp || lx_dp < -epsilon_dp)
        {
            horiz_overflow_ancestors.insert(i);
            let right_over_dp = ((lx_dp + lw_dp) - vp_w_dp).max(0.0);
            let left_over_dp = (-lx_dp).max(0.0);
            let over_dp = right_over_dp.max(left_over_dp);
            let own_fixed_w = fixed_width_dp(st).filter(|w| *w > vp_w_dp + epsilon_dp);
            let self_is_row = is_row(st) && !st.is_some_and(|s| s.flex_wrap());
            let parent_is_row = parent_idx.is_some_and(|p| {
                tree.node(slots[p].handle).is_some_and(|pn| {
                    let pst = effective_style(tree, slots[p].handle, pn);
                    is_row(pst) && !pst.is_some_and(|s| s.flex_wrap())
                })
            });
            let child_count = tree.child_count(slot.handle);
            let mut context = String::new();
            if let Some(w) = own_fixed_w {
                context.push_str(&format!(" It has a fixed width of {w:.0}dp."));
            } else if self_is_row && child_count > 1 {
                context.push_str(&format!(
                    " It is a row of {child_count} children that does not wrap."
                ));
            }
            if let Some(p) = parent_idx {
                context.push_str(&format!(
                    " It is inside {}.",
                    describe_container(
                        tree,
                        slots[p].handle,
                        Some(slot_bounds_dp(&slots[p], inv_density))
                    )
                ));
            }
            let suggested_fix = if own_fixed_w.is_some() {
                "Replace the fixed width with fill-width (fillMaxWidth / double.infinity / .frame(maxWidth: .infinity) / width: '100%'), or a maximum width.".to_string()
            } else if self_is_row {
                "Let the row wrap (FlowRow / Wrap / flexWrap: 'wrap'), let its children shrink (weight / Expanded / flex: 1 with minWidth: 0), or make it scroll horizontally.".to_string()
            } else if parent_is_row {
                "Its row does not wrap: let this child shrink (weight / Expanded / flex: 1 with minWidth: 0), let the row wrap, or make the row scroll horizontally.".to_string()
            } else {
                "Replace fixed widths with fill-width, let rows wrap, or let children shrink."
                    .to_string()
            };
            pending.push(PendingFinding {
                code: DiagnosticCode::HorizontalViewportOverflow,
                node_id: node_id.clone(),
                secondary_node_id: None,
                viewport_name: Some(profile.name.clone()),
                message: format!(
                    "`{}` node `{node_id}` overflows the `{}` viewport ({:.0}dp wide) by {:.1}dp. Node rect: [{:.1}, {:.1}, {:.1}, {:.1}] dp.{context}",
                    node_type_label(slot.node_type),
                    profile.name,
                    profile.width_dp,
                    over_dp,
                    lx_dp,
                    ly_dp,
                    lw_dp,
                    lh_dp,
                ),
                suggested_fix,
                geometry: Some(make_geometry_context(
                    tree,
                    slot.handle,
                    profile,
                    layout_bounds_dp,
                    parent_bounds_dp,
                )),
            });
        }

        // -------------------------------------------------------------------
        // AE6103: Child Clipped by Fixed-Size Container (`overflow: hidden`)
        // -------------------------------------------------------------------
        let ancestor_already_clipped = {
            let mut cur = parent_idx;
            let mut found = false;
            while let Some(p) = cur {
                if clipped_overflow_ancestors.contains(&p) {
                    found = true;
                    break;
                }
                cur = parent_slot_idx[p];
            }
            found
        };
        if !ancestor_already_clipped && !node_is_positioned_overlay(st) && w_dp > 0.5 && h_dp > 0.5
        {
            let mut cur_p = parent_idx;
            let mut any_scroll_x = false;
            let mut any_scroll_y = false;
            while let Some(p_idx) = cur_p {
                let p_slot = &slots[p_idx];
                let Some(p_node) = tree.node(p_slot.handle) else {
                    break;
                };
                let p_st = effective_style(tree, p_slot.handle, p_node);
                any_scroll_x |= node_allows_horizontal_scroll(p_node, p_st);
                any_scroll_y |= node_allows_vertical_scroll(p_node, p_st);
                let (clip_x, clip_y) = node_clips_overflow(p_st);
                if clip_x || clip_y {
                    let p_rect_dp = slot_bounds_dp(p_slot, inv_density);
                    let [px, py, pw, ph] = p_rect_dp;
                    let over_x_dp = if clip_x && !any_scroll_x {
                        ((x_dp + w_dp) - (px + pw)).max(px - x_dp).max(0.0)
                    } else {
                        0.0
                    };
                    let over_y_dp = if clip_y && !any_scroll_y {
                        ((y_dp + h_dp) - (py + ph)).max(py - y_dp).max(0.0)
                    } else {
                        0.0
                    };
                    if over_x_dp > epsilon_dp || over_y_dp > epsilon_dp {
                        clipped_overflow_ancestors.insert(i);
                        let p_id = p_node.id().to_str().unwrap_or("");
                        let p_desc = describe_container(tree, p_slot.handle, Some(p_rect_dp));
                        let clipped_y = over_y_dp > epsilon_dp;
                        let clipped_x = over_x_dp > epsilon_dp;
                        let mut fixes: Vec<String> = Vec::new();
                        if clipped_y {
                            fixes.push(match fixed_height_dp(p_st) {
                                Some(fh) => format!(
                                    "The container's fixed height ({fh:.0}dp) is shorter than its content: remove it or use a minimum height, or let the container scroll vertically."
                                ),
                                None => "The container is shorter than its content: let it grow, reduce the content, or let it scroll vertically.".to_string(),
                            });
                        }
                        if clipped_x {
                            fixes.push(match fixed_width_dp(p_st) {
                                Some(fw) => format!(
                                    "The container's fixed width ({fw:.0}dp) is narrower than its content: remove it, let the content wrap or shrink (weight / Expanded / flex: 1 with minWidth: 0), or let it scroll horizontally."
                                ),
                                None => "The container is narrower than its content: let the content wrap or shrink (weight / Expanded / flex: 1 with minWidth: 0), or let it scroll horizontally.".to_string(),
                            });
                        }
                        let axis = match (clipped_x, clipped_y) {
                            (true, true) => "on both axes",
                            (true, false) => "horizontally",
                            _ => "vertically",
                        };
                        pending.push(PendingFinding {
                            code: DiagnosticCode::ClippedChildOverflow,
                            node_id: node_id.clone(),
                            secondary_node_id: Some(p_id.to_string()),
                            viewport_name: Some(profile.name.clone()),
                            message: format!(
                                "`{}` node `{node_id}` is cut off {axis} by its container `{p_id}`, a {p_desc}, by {:.1}dp x {:.1}dp in viewport `{}`.",
                                node_type_label(slot.node_type),
                                over_x_dp,
                                over_y_dp,
                                profile.name,
                            ),
                            suggested_fix: fixes.join(" "),
                            geometry: Some(make_geometry_context(
                                tree,
                                slot.handle,
                                profile,
                                bounds_dp,
                                Some(p_rect_dp),
                            )),
                        });
                    }
                    break;
                }
                if node_is_positioned_overlay(p_st) {
                    break;
                }
                cur_p = parent_slot_idx[p_idx];
            }
        }

        // -------------------------------------------------------------------
        // AE6105: Unintended Text Truncation or Single-Word Mid-Word Wrap
        // -------------------------------------------------------------------
        if slot.node_type == NodeType::Text && w_dp > 0.5 && h_dp > 0.5 {
            let raw_text_cow = tree.coalesced_text(slot.handle);
            let raw_text = raw_text_cow
                .as_deref()
                .unwrap_or_else(|| node.text_value().to_str().unwrap_or(""))
                .trim();
            let is_single_word = !raw_text.is_empty()
                && !raw_text.contains(char::is_whitespace)
                && raw_text.chars().count() <= 20;
            let unintended_ellipsis = slot.text_truncated && !node_opted_into_text_truncation(st);
            let single_word_wrapped = is_single_word && slot.text_line_count > 1;
            let a11y_clipped_ellipsis =
                slot.text_truncated && profile.font_scale > 1.0 && raw_text.chars().count() <= 24;

            if unintended_ellipsis || single_word_wrapped || a11y_clipped_ellipsis {
                let natural_w_dp = slot.text_natural_width_px as f32 * inv_density;
                let avail_w_dp = (slot.content_box[2] - slot.content_box[0]).max(0.0) * inv_density;
                let reason_desc = if single_word_wrapped {
                    format!(
                        "one-word label \"{raw_text}\" wraps onto {} lines. It needs {:.1}dp but has {:.1}dp",
                        slot.text_line_count, natural_w_dp, avail_w_dp
                    )
                } else {
                    format!(
                        "text \"{}\" is cut off after {} line(s). It needs {:.1}dp but has {:.1}dp",
                        truncate_preview(raw_text, 32),
                        slot.text_line_count.max(1),
                        natural_w_dp,
                        avail_w_dp
                    )
                };
                pending.push(PendingFinding {
                    code: DiagnosticCode::UnintendedTextTruncation,
                    node_id: node_id.clone(),
                    secondary_node_id: None,
                    viewport_name: Some(profile.name.clone()),
                    message: format!(
                        "Text `{node_id}` in viewport `{}`: {reason_desc}.",
                        profile.name
                    ),
                    suggested_fix: "Make the container wider, stop short labels from shrinking, or let the container grow taller with large fonts.".to_string(),
                    geometry: Some(make_geometry_context(
                        tree,
                        slot.handle,
                        profile,
                        bounds_dp,
                        parent_bounds_dp,
                    )),
                });
            }
        }
    }

    // -----------------------------------------------------------------------
    // AE6104: Unintended Sibling Layout Overlap
    // -----------------------------------------------------------------------
    check_sibling_overlaps(
        tree,
        slots,
        &parent_slot_idx,
        profile,
        inv_density,
        epsilon_dp,
        pending,
    );

    // -----------------------------------------------------------------------
    // AE6201 & AE6202: Touch Target Minimum Size (48x48dp) & Overlapping Hit Targets
    // -----------------------------------------------------------------------
    check_interactive_targets(tree, scene, slots, profile, inv_density, epsilon_dp, pending);

    // -----------------------------------------------------------------------
    // AE6203: Insufficient Text Color Contrast (WCAG 2.1 AA)
    // -----------------------------------------------------------------------
    check_text_color_contrast(tree, scene, slots, &parent_slot_idx, profile, inv_density, pending);

    // -----------------------------------------------------------------------
    // AE6204: Interactive Control Missing Accessible Label
    // -----------------------------------------------------------------------
    check_missing_accessible_labels(tree, scene, slots, profile, inv_density, pending);
}

pub(crate) fn truncate_preview(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

/// Computes intersection area and `[iw, ih]` of two `[x, y, w, h]` rectangles.
fn rect_intersection_area(a: [f32; 4], b: [f32; 4]) -> (f32, [f32; 2]) {
    let ix0 = a[0].max(b[0]);
    let iy0 = a[1].max(b[1]);
    let ix1 = (a[0] + a[2]).min(b[0] + b[2]);
    let iy1 = (a[1] + a[3]).min(b[1] + b[3]);
    let iw = (ix1 - ix0).max(0.0);
    let ih = (iy1 - iy0).max(0.0);
    (iw * ih, [iw, ih])
}

/// Computes the union bounding box `[x, y, w, h]` in dp of a slot and all of its
/// in-flow descendants (`i..slot.end`), so an undersized wrapper whose child
/// overflows into an adjacent sibling is detected accurately.
fn subtree_visual_bounds_dp(
    tree: &UpbNodeTree,
    slots: &[FlatNodePaintSlot],
    slot_idx: usize,
    inv_density: f32,
) -> [f32; 4] {
    let base = slot_bounds_dp(&slots[slot_idx], inv_density);
    if slots[slot_idx].node_type == NodeType::ScrollView {
        return base;
    }
    let mut clamp_x = false;
    let mut clamp_y = false;
    if let Some(node) = tree.node(slots[slot_idx].handle) {
        let st = effective_style(tree, slots[slot_idx].handle, node);
        let (clip_x, clip_y) = node_clips_overflow(st);
        let scroll_x = node_allows_horizontal_scroll(node, st);
        let scroll_y = node_allows_vertical_scroll(node, st);
        clamp_x = clip_x || scroll_x;
        clamp_y = clip_y || scroll_y;
        if clamp_x && clamp_y {
            return base;
        }
    }
    let mut min_x = base[0];
    let mut min_y = base[1];
    let mut max_x = base[0] + base[2];
    let mut max_y = base[1] + base[3];
    let end = (slots[slot_idx].end as usize).min(slots.len());
    for desc in &slots[(slot_idx + 1)..end] {
        let mut db = slot_bounds_dp(desc, inv_density);
        if db[2] <= 0.5 || db[3] <= 0.5 {
            continue;
        }
        // Native selection and range controls (`Slider`, `Switch`, `Checkbox`, `RadioButton`)
        // reserve a 24–44dp M3 touch-target layout box centered around their ~20dp visual track
        // and thumb. When centered inside a compact wrapper row (`base[3] < db[3]`), only the
        // control's visual track/thumb height extends the wrapper's visual bounds.
        if matches!(
            desc.node_type,
            NodeType::Slider | NodeType::Switch | NodeType::Checkbox | NodeType::RadioButton
        ) && db[3] > 24.0
            && base[3] < db[3]
        {
            let vis_h = 20.0_f32.min(db[3]);
            db[1] += (db[3] - vis_h) * 0.5;
            db[3] = vis_h;
        }
        min_x = min_x.min(db[0]);
        min_y = min_y.min(db[1]);
        max_x = max_x.max(db[0] + db[2]);
        max_y = max_y.max(db[1] + db[3]);
    }
    if clamp_x {
        min_x = base[0];
        max_x = base[0] + base[2];
    }
    if clamp_y {
        min_y = base[1];
        max_y = base[1] + base[3];
    }
    [min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0)]
}

fn check_sibling_overlaps(
    tree: &UpbNodeTree,
    slots: &[FlatNodePaintSlot],
    parent_slot_idx: &[Option<usize>],
    profile: &AuditViewportProfile,
    inv_density: f32,
    epsilon_dp: f32,
    pending: &mut Vec<PendingFinding>,
) {
    let mut children_by_parent: HashMap<usize, Vec<usize>> = HashMap::new();
    for (idx, p_opt) in parent_slot_idx.iter().enumerate() {
        if let Some(p) = *p_opt {
            children_by_parent.entry(p).or_default().push(idx);
        }
    }

    for (p_idx, child_indices) in children_by_parent {
        if child_indices.len() < 2 {
            continue;
        }
        let p_slot = &slots[p_idx];
        let Some(p_node) = tree.node(p_slot.handle) else {
            continue;
        };
        let p_st = effective_style(tree, p_slot.handle, p_node);
        let parent_is_in_flow = match p_node.r#type() {
            NodeType::Stack | NodeType::ScrollView | NodeType::Each => true,
            NodeType::Box => p_st.is_some_and(|s| {
                matches!(
                    s.display(),
                    CssDisplay::Flex
                        | CssDisplay::InlineFlex
                        | CssDisplay::Block
                        | CssDisplay::FlowRoot
                )
            }),
            _ => false,
        };
        if !parent_is_in_flow {
            continue;
        }
        let p_bounds_dp = slot_bounds_dp(p_slot, inv_density);
        for a_pos in 0..child_indices.len() {
            let idx_a = child_indices[a_pos];
            let slot_a = &slots[idx_a];
            let bounds_a = subtree_visual_bounds_dp(tree, slots, idx_a, inv_density);
            if bounds_a[2] <= 0.5 || bounds_a[3] <= 0.5 {
                continue;
            }
            let Some(node_a) = tree.node(slot_a.handle) else {
                continue;
            };
            if node_is_positioned_overlay(effective_style(tree, slot_a.handle, node_a)) {
                continue;
            }
            if matches!(node_a.r#type(), NodeType::Box | NodeType::Stack)
                && tree.child_count(slot_a.handle) == 0
                && !node_has_visual_content(tree, slot_a.handle, node_a)
            {
                continue;
            }
            for &idx_b in &child_indices[(a_pos + 1)..] {
                let slot_b = &slots[idx_b];
                let bounds_b = subtree_visual_bounds_dp(tree, slots, idx_b, inv_density);
                if bounds_b[2] <= 0.5 || bounds_b[3] <= 0.5 {
                    continue;
                }
                let Some(node_b) = tree.node(slot_b.handle) else {
                    continue;
                };
                if node_is_positioned_overlay(effective_style(tree, slot_b.handle, node_b)) {
                    continue;
                }
                if matches!(node_b.r#type(), NodeType::Box | NodeType::Stack)
                    && tree.child_count(slot_b.handle) == 0
                    && !node_has_visual_content(tree, slot_b.handle, node_b)
                {
                    continue;
                }
                let (area, [iw, ih]) = rect_intersection_area(bounds_a, bounds_b);
                if iw > epsilon_dp && ih > epsilon_dp && area > epsilon_dp * epsilon_dp {
                    let id_a = node_a.id().to_str().unwrap_or("").to_string();
                    let id_b = node_b.id().to_str().unwrap_or("").to_string();
                    let p_desc = describe_container(tree, p_slot.handle, Some(p_bounds_dp));
                    let layered = [node_a.r#type(), node_b.r#type()]
                        .into_iter()
                        .any(|t| is_unsized_drawing(t) || t == NodeType::Image);
                    let suggested_fix = if layered {
                        "If they are meant to sit on top of each other (a ring or chart and its center label, an image and its badge), put them in a ZStack / Stack / Box with the top layer positioned absolutely. Otherwise remove the fixed size or negative spacing that makes them collide.".to_string()
                    } else {
                        "Remove fixed sizes that are smaller than the content, or negative spacing. If the overlap is intended, layer them in a ZStack / Stack / Box with absolute positioning.".to_string()
                    };
                    pending.push(PendingFinding {
                        code: DiagnosticCode::SiblingLayoutOverlap,
                        node_id: id_b.clone(),
                        secondary_node_id: Some(id_a.clone()),
                        viewport_name: Some(profile.name.clone()),
                        message: format!(
                            "`{id_b}` overlaps the sibling before it, `{id_a}`, by {:.1}x{:.1}dp inside {p_desc} in viewport `{}`.",
                            iw,
                            ih,
                            profile.name,
                        ),
                        suggested_fix,
                        geometry: Some(make_geometry_context(
                            tree,
                            slot_b.handle,
                            profile,
                            slot_bounds_dp(slot_b, inv_density),
                            Some(p_bounds_dp),
                        )),
                    });
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct InteractiveTarget {
    handle: NodeHandle,
    node_id: String,
    rect_dp: [f32; 4],
    clipped_rect_dp: Option<[f32; 4]>,
}

fn compute_clipped_target_rect_dp(
    tree: &UpbNodeTree,
    slots: &[FlatNodePaintSlot],
    slot_by_handle: &HashMap<NodeHandle, usize>,
    handle: NodeHandle,
    rect_dp: [f32; 4],
    inv_density: f32,
) -> Option<[f32; 4]> {
    let mut min_x = rect_dp[0];
    let mut min_y = rect_dp[1];
    let mut max_x = rect_dp[0] + rect_dp[2];
    let mut max_y = rect_dp[1] + rect_dp[3];

    let mut cur = tree.parent(handle);
    while cur != INVALID_NODE_HANDLE {
        if let Some(anc_node) = tree.node(cur) {
            let st = effective_style(tree, cur, anc_node);
            let (clip_x, clip_y) = node_clips_overflow(st);
            let scroll_x = node_allows_horizontal_scroll(anc_node, st);
            let scroll_y = node_allows_vertical_scroll(anc_node, st);
            if clip_x || scroll_x || clip_y || scroll_y {
                if let Some(&slot_idx) = slot_by_handle.get(&cur) {
                    let ab = slot_bounds_dp(&slots[slot_idx], inv_density);
                    if clip_x || scroll_x {
                        min_x = min_x.max(ab[0]);
                        max_x = max_x.min(ab[0] + ab[2]);
                    }
                    if clip_y || scroll_y {
                        min_y = min_y.max(ab[1]);
                        max_y = max_y.min(ab[1] + ab[3]);
                    }
                }
            }
        }
        cur = tree.parent(cur);
    }

    let cw = max_x - min_x;
    let ch = max_y - min_y;
    if cw <= 0.5 || ch <= 0.5 {
        None
    } else {
        Some([min_x, min_y, cw, ch])
    }
}

fn is_ancestor_handle(tree: &UpbNodeTree, anc: NodeHandle, desc: NodeHandle) -> bool {
    let mut cur = tree.parent(desc);
    while cur != INVALID_NODE_HANDLE {
        if cur == anc {
            return true;
        }
        cur = tree.parent(cur);
    }
    false
}

fn is_inherently_interactive_control(nt: NodeType) -> bool {
    matches!(
        nt,
        NodeType::Button
            | NodeType::Input
            | NodeType::Checkbox
            | NodeType::RadioButton
            | NodeType::Slider
            | NodeType::Switch
            | NodeType::Picker
            | NodeType::DatePicker
            | NodeType::SegmentedControl
    )
}

fn is_lifecycle_only_trigger(trigger: &str) -> bool {
    matches!(
        trigger,
        "onAppear"
            | "onDisappear"
            | "onMount"
            | "onUnmount"
            | "onVisible"
            | "onHidden"
            | "onVisibilityChange"
            | "onDwellCancel"
            | "onActive"
            | "onInactive"
            | "onTransitionEnd"
            | "onTransitionComplete"
            | "onLoad"
            | "onError"
    )
}

fn node_has_user_interaction_action(node: UINodeView<'_>) -> bool {
    node.actions().into_iter().any(|a| {
        let trig = a.trigger().to_str().unwrap_or("");
        !trig.is_empty() && !is_lifecycle_only_trigger(trig)
    })
}

fn is_interactive_hit_region(tree: &UpbNodeTree, handle: NodeHandle, flags: i32) -> bool {
    let Some(node) = tree.node(handle) else {
        return false;
    };
    if is_inherently_interactive_control(node.r#type()) {
        return true;
    }
    if (flags & (HIT_FLAG_TAP_OR_NAV | HIT_FLAG_LONG_PRESS | HIT_FLAG_RUN_ACTIONS)) != 0 {
        return true;
    }
    if (flags & HIT_FLAG_ACTIONS) != 0 && node_has_user_interaction_action(node) {
        return true;
    }
    false
}

fn is_interactive_hybrid_mount(tree: &UpbNodeTree, handle: NodeHandle) -> bool {
    let Some(node) = tree.node(handle) else {
        return false;
    };
    if is_inherently_interactive_control(node.r#type()) {
        return true;
    }
    let is_media = matches!(node.r#type(), NodeType::Image | NodeType::Video | NodeType::Audio);
    if !is_media && !node.url().to_str().unwrap_or("").trim().is_empty() {
        return true;
    }
    node_has_user_interaction_action(node)
}

fn control_has_explicit_undersized_dimension(
    st: Option<LayoutStyleView<'_>>,
    min_touch_dp: f32,
    touch_tol_dp: f32,
) -> bool {
    let Some(st) = st else {
        return false;
    };
    let small_w =
        st.has_width() && st.width().has_dp() && st.width().dp() + touch_tol_dp < min_touch_dp;
    let small_h =
        st.has_height() && st.height().has_dp() && st.height().dp() + touch_tol_dp < min_touch_dp;
    small_w || small_h
}

fn has_adequate_enclosing_label_or_button(
    tree: &UpbNodeTree,
    slots: &[FlatNodePaintSlot],
    slot_by_handle: &HashMap<NodeHandle, usize>,
    handle: NodeHandle,
    inv_density: f32,
    min_touch_dp: f32,
    touch_tol_dp: f32,
) -> bool {
    let mut cur = tree.parent(handle);
    while cur != INVALID_NODE_HANDLE {
        if let Some(anc_node) = tree.node(cur) {
            let is_label_or_btn = anc_node.semantic_tag() == SemanticTag::Label
                || anc_node.r#type() == NodeType::Button
                || node_has_user_interaction_action(anc_node);
            if is_label_or_btn {
                if let Some(&slot_idx) = slot_by_handle.get(&cur) {
                    let b = slot_bounds_dp(&slots[slot_idx], inv_density);
                    if b[2] + touch_tol_dp >= min_touch_dp && b[3] + touch_tol_dp >= min_touch_dp {
                        return true;
                    }
                }
            }
        }
        cur = tree.parent(cur);
    }
    false
}

fn check_interactive_targets(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    slots: &[FlatNodePaintSlot],
    profile: &AuditViewportProfile,
    inv_density: f32,
    epsilon_dp: f32,
    pending: &mut Vec<PendingFinding>,
) {
    let mut slot_by_handle: HashMap<NodeHandle, usize> = HashMap::with_capacity(slots.len());
    for (idx, s) in slots.iter().enumerate() {
        slot_by_handle.entry(s.handle).or_insert(idx);
    }

    let mut targets: Vec<InteractiveTarget> = Vec::new();
    let mut seen_handles: HashSet<NodeHandle> = HashSet::new();

    for hr in &scene.hit_regions {
        if !is_interactive_hit_region(tree, hr.node_handle, hr.flags) {
            continue;
        }
        if !seen_handles.insert(hr.node_handle) {
            continue;
        }
        let [l, t, r, b] = hr.rect;
        let w = (r - l).max(0.0);
        let h = (b - t).max(0.0);
        let id = node_id_str(tree, hr.node_handle);
        let rect_dp = [l * inv_density, t * inv_density, w * inv_density, h * inv_density];
        let clipped_rect_dp = compute_clipped_target_rect_dp(
            tree,
            slots,
            &slot_by_handle,
            hr.node_handle,
            rect_dp,
            inv_density,
        );
        targets.push(InteractiveTarget {
            handle: hr.node_handle,
            node_id: id,
            rect_dp,
            clipped_rect_dp,
        });
    }

    for hm in &scene.hybrid_mounts {
        if !is_interactive_hybrid_mount(tree, hm.node_handle) {
            continue;
        }
        if !seen_handles.insert(hm.node_handle) {
            continue;
        }
        let id = node_id_str(tree, hm.node_handle);
        let rect_dp = [
            hm.x * inv_density,
            hm.y * inv_density,
            hm.w.max(0.0) * inv_density,
            hm.h.max(0.0) * inv_density,
        ];
        let clipped_rect_dp = compute_clipped_target_rect_dp(
            tree,
            slots,
            &slot_by_handle,
            hm.node_handle,
            rect_dp,
            inv_density,
        );
        targets.push(InteractiveTarget {
            handle: hm.node_handle,
            node_id: id,
            rect_dp,
            clipped_rect_dp,
        });
    }

    let min_touch_dp = 48.0_f32;
    let touch_tol_dp = 0.5_f32;

    for target in &targets {
        let w_dp = target.rect_dp[2];
        let h_dp = target.rect_dp[3];
        if w_dp <= 0.5 || h_dp <= 0.5 {
            continue;
        }
        if w_dp + touch_tol_dp < min_touch_dp || h_dp + touch_tol_dp < min_touch_dp {
            if has_adequate_enclosing_label_or_button(
                tree,
                slots,
                &slot_by_handle,
                target.handle,
                inv_density,
                min_touch_dp,
                touch_tol_dp,
            ) {
                continue;
            }
            if let Some(node) = tree.node(target.handle) {
                // Native Material 3 / HIG selection controls (`Checkbox`, `RadioButton`,
                // `Switch`, `Slider`) apply 48dp minimum touch target insets around their
                // visual glyph/track unless the author explicitly constrained their CSS
                // `width` or `height` below 48dp.
                if matches!(
                    node.r#type(),
                    NodeType::Checkbox
                        | NodeType::RadioButton
                        | NodeType::Switch
                        | NodeType::Slider
                ) && !control_has_explicit_undersized_dimension(
                    effective_style(tree, target.handle, node),
                    min_touch_dp,
                    touch_tol_dp,
                ) {
                    continue;
                }
            }
            let kind = tree
                .node(target.handle)
                .map(|n| node_type_label(n.r#type()))
                .unwrap_or("Interactive");
            pending.push(PendingFinding {
                code: DiagnosticCode::TouchTargetTooSmall,
                node_id: target.node_id.clone(),
                secondary_node_id: None,
                viewport_name: Some(profile.name.clone()),
                message: format!(
                    "`{kind}` tap target `{}` is {:.1}x{:.1}dp in viewport `{}`. The minimum is 48x48dp.",
                    target.node_id, w_dp, h_dp, profile.name
                ),
                suggested_fix: "Make the tap target at least 48x48dp, or add padding around it.".to_string(),
                geometry: Some(make_geometry_context(
                    tree,
                    target.handle,
                    profile,
                    target.rect_dp,
                    None,
                )),
            });
        }
    }

    // AE6202: Overlapping interactive hit targets.
    for i in 0..targets.len() {
        for j in (i + 1)..targets.len() {
            let a = &targets[i];
            let b = &targets[j];
            if is_ancestor_handle(tree, a.handle, b.handle)
                || is_ancestor_handle(tree, b.handle, a.handle)
            {
                continue;
            }
            let (Some(ra), Some(rb)) = (a.clipped_rect_dp, b.clipped_rect_dp) else {
                continue;
            };
            let (area, [iw, ih]) = rect_intersection_area(ra, rb);
            if iw > epsilon_dp && ih > epsilon_dp && area > epsilon_dp * epsilon_dp {
                let shared = common_ancestor(tree, a.handle, b.handle);
                let inside = shared
                    .map(|h| format!(" inside {}", describe_container(tree, h, None)))
                    .unwrap_or_default();
                let shared_row = shared.is_some_and(|h| {
                    tree.node(h).is_some_and(|n| is_row(effective_style(tree, h, n)))
                });
                pending.push(PendingFinding {
                    code: DiagnosticCode::OverlappingHitTargets,
                    node_id: b.node_id.clone(),
                    secondary_node_id: Some(a.node_id.clone()),
                    viewport_name: Some(profile.name.clone()),
                    message: format!(
                        "Tap target `{}` overlaps tap target `{}` by {:.1}x{:.1}dp{inside} in viewport `{}`.",
                        b.node_id,
                        a.node_id,
                        iw,
                        ih,
                        profile.name
                    ),
                    suggested_fix: if shared_row {
                        "Add spacing between the controls, or let the row wrap.".to_string()
                    } else {
                        "Add spacing between the controls, or move one so their tap areas do not overlap (for example, out of a stack that layers them).".to_string()
                    },
                    geometry: Some(make_geometry_context(
                        tree,
                        b.handle,
                        profile,
                        rb,
                        Some(ra),
                    )),
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// AE6203: WCAG 2.1 AA Text Color Contrast
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(crate) struct NodeVisualSurface {
    pub(crate) bg_argb: Option<u32>,
    pub(crate) alpha: f32,
}

pub(crate) fn extract_slot_visual_surface(
    scene: &FlatSceneSnapshot,
    slot: &FlatNodePaintSlot,
) -> NodeVisualSurface {
    let start = slot.before_ops.start as usize;
    let end = (slot.before_ops.end as usize).min(scene.paint_ops.len());
    let mut bg_argb: Option<u32> = None;
    let mut alpha = 1.0_f32;

    if start < end {
        if let Ok(ops) = decode_ops(&scene.paint_ops[start..end]) {
            for (op, p) in ops {
                match op {
                    OP_PUSH_ALPHA => {
                        alpha *= f32::from_bits(p[4] as u32).clamp(0.0, 1.0);
                    }
                    OP_DRAW_RECT => {
                        let c = p[4] as u32;
                        if (c >> 24) > 0 {
                            bg_argb = Some(c);
                        }
                    }
                    OP_DRAW_RRECT => {
                        let c = p[8] as u32;
                        if (c >> 24) > 0 {
                            bg_argb = Some(c);
                        }
                    }
                    OP_DRAW_GRADIENT => {
                        let n = (p[10] as usize).min((p.len().saturating_sub(11)) / 2);
                        if n > 0 {
                            let first_c = p[11] as u32;
                            let last_c = p[11 + (n - 1) * 2] as u32;
                            bg_argb = Some(average_argb(first_c, last_c));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    NodeVisualSurface { bg_argb, alpha }
}

fn average_argb(a: u32, b: u32) -> u32 {
    let aa = (((a >> 24) & 0xFF) + ((b >> 24) & 0xFF)) / 2;
    let ar = (((a >> 16) & 0xFF) + ((b >> 16) & 0xFF)) / 2;
    let ag = (((a >> 8) & 0xFF) + ((b >> 8) & 0xFF)) / 2;
    let ab = ((a & 0xFF) + (b & 0xFF)) / 2;
    (aa << 24) | (ar << 16) | (ag << 8) | ab
}

/// Alpha-composites `fg_argb` (with additional opacity multiplier `extra_alpha`)
/// over opaque `dst_rgb` (`0xFFRRGGBB`).
pub(crate) fn composite_argb_over(fg_argb: u32, extra_alpha: f32, dst_rgb: u32) -> u32 {
    let fa = (((fg_argb >> 24) & 0xFF) as f32 / 255.0) * extra_alpha.clamp(0.0, 1.0);
    if fa <= 0.0001 {
        return dst_rgb;
    }
    if fa >= 0.9999 {
        return 0xFF00_0000 | (fg_argb & 0x00FF_FFFF);
    }
    let fr = ((fg_argb >> 16) & 0xFF) as f32;
    let fg = ((fg_argb >> 8) & 0xFF) as f32;
    let fb = (fg_argb & 0xFF) as f32;

    let dr = ((dst_rgb >> 16) & 0xFF) as f32;
    let dg = ((dst_rgb >> 8) & 0xFF) as f32;
    let db = (dst_rgb & 0xFF) as f32;

    let or = (fr * fa + dr * (1.0 - fa)).round().clamp(0.0, 255.0) as u32;
    let og = (fg * fa + dg * (1.0 - fa)).round().clamp(0.0, 255.0) as u32;
    let ob = (fb * fa + db * (1.0 - fa)).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (or << 16) | (og << 8) | ob
}

fn srgb_channel_to_linear(c: u8) -> f64 {
    let v = c as f64 / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(rgb: u32) -> f64 {
    let r = srgb_channel_to_linear(((rgb >> 16) & 0xFF) as u8);
    let g = srgb_channel_to_linear(((rgb >> 8) & 0xFF) as u8);
    let b = srgb_channel_to_linear((rgb & 0xFF) as u8);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn wcag_contrast_ratio(fg_rgb: u32, bg_rgb: u32) -> f64 {
    let l1 = relative_luminance(fg_rgb);
    let l2 = relative_luminance(bg_rgb);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

pub(crate) fn format_hex_rgb(rgb: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", (rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF)
}

fn is_bold_font_weight(st: Option<LayoutStyleView<'_>>) -> bool {
    st.filter(|s| s.has_text_style()).is_some_and(|s| s.text_style().font_weight() >= 600)
}

fn is_disabled_subtree(tree: &UpbNodeTree, start: NodeHandle) -> bool {
    let mut cur = start;
    while cur != INVALID_NODE_HANDLE {
        if let Some(n) = tree.node(cur) {
            if n.disabled() || (n.has_a11y_disabled() && n.a11y_disabled()) {
                return true;
            }
        }
        cur = tree.parent(cur);
    }
    false
}

fn check_text_color_contrast(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    slots: &[FlatNodePaintSlot],
    parent_slot_idx: &[Option<usize>],
    profile: &AuditViewportProfile,
    inv_density: f32,
    pending: &mut Vec<PendingFinding>,
) {
    let surfaces: Vec<NodeVisualSurface> =
        slots.iter().map(|s| extract_slot_visual_surface(scene, s)).collect();
    let root_canvas_rgb: u32 = if profile.dark { 0xFF12_1212 } else { 0xFFFF_FFFF };

    for (i, slot) in slots.iter().enumerate() {
        if slot.node_type != NodeType::Text || slot.glyph_runs.is_empty() {
            continue;
        }
        let bounds_dp = slot_bounds_dp(slot, inv_density);
        if bounds_dp[2] <= 0.5 || bounds_dp[3] <= 0.5 {
            continue;
        }
        if is_disabled_subtree(tree, slot.handle) {
            continue;
        }
        let Some(node) = tree.node(slot.handle) else {
            continue;
        };
        let raw_text_cow = tree.coalesced_text(slot.handle);
        let raw_text = raw_text_cow
            .as_deref()
            .unwrap_or_else(|| node.text_value().to_str().unwrap_or(""))
            .trim();
        if raw_text.is_empty() {
            continue;
        }

        // Collect ancestor chain from root down to `i`.
        let mut chain: Vec<usize> = Vec::new();
        let mut cur = Some(i);
        while let Some(idx) = cur {
            chain.push(idx);
            cur = parent_slot_idx[idx];
        }
        chain.reverse();

        let mut backdrop_rgb = root_canvas_rgb;
        let mut cumulative_alpha = 1.0_f32;
        for &anc_idx in &chain {
            let surf = surfaces[anc_idx];
            cumulative_alpha *= surf.alpha;
            if let Some(bg) = surf.bg_argb {
                backdrop_rgb = composite_argb_over(bg, cumulative_alpha, backdrop_rgb);
            }
        }
        if cumulative_alpha < 0.05 {
            continue;
        }

        let st = effective_style(tree, slot.handle, node);
        let run_start = slot.glyph_runs.start as usize;
        let run_end = slot.glyph_runs.end as usize;
        let mut worst_ratio: Option<(f64, f64, u32, u32)> = None;

        for run_idx in run_start..run_end {
            let base = run_idx * INTS_PER_POSITIONED_RUN;
            if base + INTS_PER_POSITIONED_RUN > scene.glyph_runs.len() {
                break;
            }
            let r = &scene.glyph_runs[base..base + INTS_PER_POSITIONED_RUN];
            let glyph_count = r[6].max(0) as usize;
            if glyph_count == 0 {
                continue;
            }
            let size_px = f32::from_bits(r[1] as u32);
            let fg_argb = r[2] as u32;
            let inline_bg_argb = r[3] as u32;
            if (fg_argb >> 24) == 0 {
                continue;
            }
            let effective_bg = if (inline_bg_argb >> 24) > 0 {
                composite_argb_over(inline_bg_argb, cumulative_alpha, backdrop_rgb)
            } else {
                backdrop_rgb
            };
            let effective_fg = composite_argb_over(fg_argb, cumulative_alpha, effective_bg);
            let ratio = wcag_contrast_ratio(effective_fg, effective_bg);

            // WCAG 2.1 AA: large text (>= 24dp or >= 18.66dp bold) requires 3.0:1; normal text
            // 4.5:1.
            let size_dp = size_px * inv_density;
            let is_large = size_dp >= 24.0 || (size_dp >= 18.5 && is_bold_font_weight(st));
            let min_required = if is_large { 3.0 } else { 4.5 };

            if ratio + 0.05 < min_required {
                if worst_ratio.is_none_or(|(prev_r, _, _, _)| ratio < prev_r) {
                    worst_ratio = Some((ratio, min_required, effective_fg, effective_bg));
                }
            }
        }

        if let Some((ratio, min_req, fg_rgb, bg_rgb)) = worst_ratio {
            let node_id = node.id().to_str().unwrap_or("").to_string();
            let parent_bounds_dp =
                parent_slot_idx[i].map(|p| slot_bounds_dp(&slots[p], inv_density));
            pending.push(PendingFinding {
                code: DiagnosticCode::InsufficientColorContrast,
                node_id: node_id.clone(),
                secondary_node_id: None,
                viewport_name: Some(profile.name.clone()),
                message: format!(
                    "Text `{node_id}` (\"{}\") is `{}` on `{}`, a contrast ratio of {:.2}:1 in viewport `{}`. The minimum is {:.1}:1.",
                    truncate_preview(raw_text, 28),
                    format_hex_rgb(fg_rgb),
                    format_hex_rgb(bg_rgb),
                    ratio,
                    profile.name,
                    min_req,
                ),
                suggested_fix: if profile.dark {
                    "Use a lighter text color or a darker background in dark mode.".to_string()
                } else {
                    "Use a darker text color or a lighter background.".to_string()
                },
                geometry: Some(make_geometry_context(
                    tree,
                    slot.handle,
                    profile,
                    bounds_dp,
                    parent_bounds_dp,
                )),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// AE6204: Interactive Control Missing Accessible Label
// ---------------------------------------------------------------------------

fn subtree_has_readable_label(tree: &UpbNodeTree, root_h: NodeHandle) -> bool {
    let mut stack = vec![root_h];
    while let Some(h) = stack.pop() {
        let Some(node) = tree.node(h) else {
            continue;
        };
        if node.a11y_hidden() && h != root_h {
            continue;
        }
        if !node.a11y_label().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if !node.label().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if !node.text_value().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if tree.coalesced_text(h).is_some_and(|s| !s.trim().is_empty()) {
            return true;
        }
        if !node.input_placeholder().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if !node.node_title().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if !node.image_alt().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if !node.a11y_labelled_by().to_str().unwrap_or("").trim().is_empty() {
            return true;
        }
        if node.select_options().into_iter().any(|opt| {
            !opt.label().to_str().unwrap_or("").trim().is_empty()
                || !opt.value().to_str().unwrap_or("").trim().is_empty()
        }) {
            return true;
        }
        if node.state_bindings().into_iter().any(|b| {
            matches!(
                b.field(),
                layout_rust_proto::BindingField::Value
                    | layout_rust_proto::BindingField::A11YLabel
                    | layout_rust_proto::BindingField::NodeTitle
                    | layout_rust_proto::BindingField::ImageAlt
                    | layout_rust_proto::BindingField::InputPlaceholder
            ) || matches!(
                b.key().to_str().unwrap_or(""),
                "text_value"
                    | "label"
                    | "a11y_label"
                    | "node_title"
                    | "image_alt"
                    | "input_placeholder"
            )
        }) {
            return true;
        }
        let count = tree.child_count(h);
        for idx in (0..count).rev() {
            let ch = tree.child(h, idx);
            if ch != INVALID_NODE_HANDLE {
                stack.push(ch);
            }
        }
    }
    false
}

fn control_has_accessible_label(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    labeled_ids: &HashSet<String>,
) -> bool {
    if subtree_has_readable_label(tree, handle) {
        return true;
    }
    if let Some(node) = tree.node(handle) {
        let id_str = node.id().to_str().unwrap_or("").trim();
        if !id_str.is_empty()
            && (labeled_ids.contains(id_str) || labeled_ids.contains(base_template_node_id(id_str)))
        {
            return true;
        }
    }
    // Check if wrapped inside an enclosing `<label>` (`SemanticTag::Label`) that
    // contains readable text alongside the control.
    let mut cur = tree.parent(handle);
    while cur != INVALID_NODE_HANDLE {
        if let Some(anc) = tree.node(cur) {
            if anc.semantic_tag() == SemanticTag::Label && subtree_has_readable_label(tree, cur) {
                return true;
            }
        }
        cur = tree.parent(cur);
    }
    false
}

fn collect_explicit_label_targets(tree: &UpbNodeTree) -> HashSet<String> {
    let mut out = HashSet::new();
    let root = tree.root();
    if root == INVALID_NODE_HANDLE {
        return out;
    }
    let mut stack = vec![root];
    while let Some(h) = stack.pop() {
        if let Some(node) = tree.node(h) {
            let for_id = node.labels_node_id().to_str().unwrap_or("").trim();
            if !for_id.is_empty() && subtree_has_readable_label(tree, h) {
                out.insert(for_id.to_string());
                out.insert(base_template_node_id(for_id).to_string());
            }
        }
        let count = tree.child_count(h);
        for idx in 0..count {
            let ch = tree.child(h, idx);
            if ch != INVALID_NODE_HANDLE {
                stack.push(ch);
            }
        }
    }
    out
}

fn check_missing_accessible_labels(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    slots: &[FlatNodePaintSlot],
    profile: &AuditViewportProfile,
    inv_density: f32,
    pending: &mut Vec<PendingFinding>,
) {
    let mut checked: HashSet<NodeHandle> = HashSet::new();
    let labeled_ids = collect_explicit_label_targets(tree);

    let mut candidates: Vec<(NodeHandle, [f32; 4])> = Vec::new();
    for hr in &scene.hit_regions {
        if !is_interactive_hit_region(tree, hr.node_handle, hr.flags) {
            continue;
        }
        let [l, t, r, b] = hr.rect;
        candidates.push((
            hr.node_handle,
            [
                l * inv_density,
                t * inv_density,
                (r - l).max(0.0) * inv_density,
                (b - t).max(0.0) * inv_density,
            ],
        ));
    }
    for hm in &scene.hybrid_mounts {
        if !is_interactive_hybrid_mount(tree, hm.node_handle) {
            continue;
        }
        candidates.push((
            hm.node_handle,
            [
                hm.x * inv_density,
                hm.y * inv_density,
                hm.w.max(0.0) * inv_density,
                hm.h.max(0.0) * inv_density,
            ],
        ));
    }

    for (handle, rect_dp) in candidates {
        if !checked.insert(handle) {
            continue;
        }
        let Some(node) = tree.node(handle) else {
            continue;
        };
        if node.a11y_hidden() {
            continue;
        }
        if !control_has_accessible_label(tree, handle, &labeled_ids) {
            let node_id = node.id().to_str().unwrap_or("").to_string();
            let kind = node_type_label(node.r#type());
            pending.push(PendingFinding {
                code: DiagnosticCode::MissingAccessibleLabel,
                node_id: node_id.clone(),
                secondary_node_id: None,
                viewport_name: Some(profile.name.clone()),
                message: format!(
                    "`{kind}` control `{node_id}` has no text or label for screen readers."
                ),
                suggested_fix: "Add visible text or an accessibility label, such as `contentDescription` in Compose, `semanticLabel` in Flutter, or `aria-label` in JSX.".to_string(),
                geometry: Some(make_geometry_context(tree, handle, profile, rect_dp, None)),
            });
        }
    }

    let _ = slots;
}

#[cfg(test)]
mod node_description_tests {
    use super::*;

    fn finding(node_id: &str, secondary: Option<&str>) -> PendingFinding {
        PendingFinding {
            code: DiagnosticCode::OverlappingHitTargets,
            node_id: node_id.to_string(),
            secondary_node_id: secondary.map(str::to_string),
            viewport_name: Some("phone_light".to_string()),
            message: "Tap targets overlap.".to_string(),
            suggested_fix: "Add spacing.".to_string(),
            geometry: None,
        }
    }

    #[test]
    fn findings_name_both_nodes_by_kind_and_text() {
        let context = NodeContext {
            descriptions: HashMap::from([
                ("n_a".to_string(), "`Button` with text \"Save\"".to_string()),
                ("n_b".to_string(), "`Box` containing \"Cancel\"".to_string()),
            ]),
            components: HashMap::new(),
        };
        let out =
            finalize_and_deduplicate_findings(vec![finding("n_a", Some("n_b"))], None, &context);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].message,
            "Tap targets overlap. (`n_a` is a `Button` with text \"Save\"; `n_b` is a `Box` \
             containing \"Cancel\".)"
        );
    }

    #[test]
    fn repeater_instances_use_their_template_description_and_unknown_nodes_add_nothing() {
        let context = NodeContext {
            descriptions: HashMap::from([(
                "n_row".to_string(),
                "`Text` with text \"Row\"".to_string(),
            )]),
            components: HashMap::from([("n_row".to_string(), "RowCard".to_string())]),
        };
        let out = finalize_and_deduplicate_findings(
            vec![finding("n_list:k1:n_row", None), finding("n_other", None)],
            None,
            &context,
        );
        assert_eq!(out.len(), 2);
        assert!(
            out[0].message.ends_with("(`n_row` is a `Text` with text \"Row\".)"),
            "{}",
            out[0].message
        );
        assert_eq!(out[0].component_name.as_deref(), Some("RowCard"));
        assert_eq!(out[1].message, "Tap targets overlap.");
        assert_eq!(out[1].component_name, None);
    }

    #[test]
    fn redaction_drops_generated_lines_but_keeps_component_names() {
        let mut diag = AetherDiagnostic::from_code(
            DiagnosticCode::HorizontalViewportOverflow,
            DiagnosticSeverity::Warning,
            "m".to_string(),
            "/v/Screen.tsx".to_string(),
        )
        .with_span(SourceSpan {
            line: 12,
            column: 5,
            offset: 100,
            length: 8,
            snippet: "<HStack>".to_string(),
        })
        .with_component_name("WideChip".to_string())
        .with_source_origin(NodeSourceOrigin {
            node_id: "n_a".to_string(),
            tag_name: "HStack".to_string(),
            file_path: "/v/Screen.tsx".to_string(),
            span: SourceSpan { line: 12, ..SourceSpan::default() },
            inline_call_stack: vec![aether_common::diagnostic::ComponentCallSite {
                component_name: "WideChip".to_string(),
                file_path: "/v/Screen.tsx".to_string(),
                span: SourceSpan { line: 30, ..SourceSpan::default() },
            }],
        });
        redact_generated_source_location(&mut diag, "/src/Screen.kt");
        assert_eq!(diag.file_path, "/src/Screen.kt");
        assert_eq!((diag.span.line, diag.span.snippet.as_str()), (0, ""));
        let orig = diag.source_origin.as_ref().unwrap();
        assert_eq!((orig.file_path.as_str(), orig.span.line), ("/src/Screen.kt", 0));
        assert_eq!(orig.inline_call_stack[0].component_name, "WideChip");
        assert_eq!(orig.inline_call_stack[0].span.line, 0);
        assert_eq!(diag.component_name.as_deref(), Some("WideChip"));

        // A finding with no origin has no generated location to drop.
        let mut plain = AetherDiagnostic::from_code(
            DiagnosticCode::HorizontalViewportOverflow,
            DiagnosticSeverity::Warning,
            "m".to_string(),
            String::new(),
        );
        redact_generated_source_location(&mut plain, "/src/Screen.kt");
        assert_eq!(plain.file_path, "");
    }
}
