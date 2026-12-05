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

//! `@aether/mermaid-live`'s ahead-of-time compiler: draws a Mermaid diagram
//! with the Mermaid-Live compiler straight into an Aether `SvgElement`, with hit
//! targets for the node and edge handlers the view has.

use aether_native_view_aot::{AotDiagnostic, AotOutput, AotRequest, AotSeverity, NativeViewAot};
use layout_rust_proto::{
    LiteralValue, SvgElement, SvgElementMut, SvgElementType, SvgHitRegion, SvgStrokeLinecap,
    SvgStrokeLinejoin,
};
use mermaid_live_compiler::{
    codes, compile, mermaid_header_word, CompileOptions, HitTarget, Limits, MermaidPalette,
    Severity, SvgSink, SvgTextStyle,
};

/// The package's compiler (`native_views:aether_native_view_aot_registry`).
pub static AOT: MermaidAot = MermaidAot;

/// Draws `<MermaidLive>` diagrams at build time.
pub struct MermaidAot;

/// Aether design-token colors (`var(--color-*)`, no hardcoded backups), so a
/// diagram follows the page's light / dark scheme on every platform.
pub const AETHER_CSS_VARS_PALETTE: MermaidPalette = MermaidPalette {
    card_bg: "var(--color-surface-subtle)",
    card_border: "var(--color-border)",
    header_text: "var(--color-text-muted)",
    subgraph_bg: "var(--color-surface-container)",
    subgraph_border: "var(--color-border)",
    subgraph_text: "var(--color-text-muted)",
    node_bg: "var(--color-surface-elevated)",
    node_border: "var(--color-border-hover)",
    participant_border: "var(--color-text-disabled)",
    lifeline: "var(--color-border-hover)",
    node_text: "var(--color-text)",
    edge_stroke: "var(--color-text-muted)",
    edge_label_text: "var(--color-text-muted)",
    message_label_text: "var(--color-text-muted)",
    fallback_text: "var(--color-text-muted)",
    inner_stroke: "var(--color-border)",
    faint_text: "var(--color-text-disabled)",
    key_badge_bg: "var(--color-surface-container)",
};

impl NativeViewAot for MermaidAot {
    fn compile(&self, req: &AotRequest<'_>) -> AotOutput {
        let theme = req.str_prop("theme", "auto");
        let theme = if theme.is_empty() { "auto" } else { theme };
        let source = if req.bool_prop("rtl") {
            mirror_direction(req.source)
        } else {
            req.source.to_string()
        };
        let has_node_handler = req.has_handler("onNodeClick");
        // `onEdgeClick` opts in to edge targets: without it, edges are never reported.
        let has_edge_handler = req.has_handler("onEdgeClick");
        let palette = resolve_palette(theme, &source);
        let opts = CompileOptions {
            theme,
            palette: Some(palette),
            limits: Limits::DEFAULT,
            streaming: req.bool_prop("streaming"),
            edge_hits: has_edge_handler,
            ..CompileOptions::default()
        };

        let mut svg = SvgElement::new();
        let mut hits = Vec::new();
        let report = {
            let mut svg_mut = svg.as_mut();
            let mut sink = ProtoHitSink { svg: &mut svg_mut, hits: &mut hits };
            compile(&mut sink, &source, &opts)
        };
        // With only `onEdgeClick`, nodes are not tap targets.
        if !has_node_handler {
            hits.retain(|h: &SvgHitRegion| h.kind().to_str().unwrap_or("") == "edge");
        }

        let diagnostics = report
            .diagnostics
            .iter()
            .filter(|d| d.severity != Severity::Info)
            .map(|d| {
                let unsupported =
                    d.code == codes::UNSUPPORTED_TYPE || d.aether_code() == Some("AE3003");
                AotDiagnostic {
                    code: d.code.to_string(),
                    message: d.message.clone(),
                    severity: if !unsupported && d.is_error() {
                        AotSeverity::Error
                    } else {
                        AotSeverity::Warning
                    },
                    unsupported,
                    line: d.line,
                    column: d.column,
                    suggested_fix: d.suggested_fix.clone(),
                }
            })
            .collect();

        AotOutput {
            svg,
            hits,
            width: report.width,
            height: report.height,
            drawn: report.drawn,
            failed: false,
            label: format!("{} diagram", mermaid_header_word(&source)),
            needs_client: None,
            diagnostics,
        }
    }
}

/// The palette for `theme`, or the one an `%%{init: {'theme': ...}}%%` line at
/// the top of `source` asks for; Aether's design tokens otherwise.
pub fn resolve_palette(theme: &str, source: &str) -> &'static MermaidPalette {
    let lower = theme.trim().to_ascii_lowercase();
    if lower == "css-vars" || lower == "css_vars" || lower == "auto" {
        return &AETHER_CSS_VARS_PALETTE;
    }
    if lower.contains("dark") {
        return &MermaidPalette::DARK;
    }
    if lower == "light" {
        return &MermaidPalette::LIGHT;
    }
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("%%") {
            let l = trimmed.to_ascii_lowercase();
            if l.contains("theme") {
                if l.contains("dark") {
                    return &MermaidPalette::DARK;
                }
                if l.contains("light") {
                    return &MermaidPalette::LIGHT;
                }
            }
            continue;
        }
        break;
    }
    &AETHER_CSS_VARS_PALETTE
}

/// `source` with a flowchart's `LR` / `RL` direction swapped, for right-to-left
/// layouts.
pub fn mirror_direction(source: &str) -> String {
    let mut seen_header = false;
    let mut out = String::with_capacity(source.len());
    for (idx, line) in source.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let body = line.strip_suffix('\r').unwrap_or(line);
        let cr = if body.len() < line.len() { "\r" } else { "" };
        let trimmed = body.trim_start_matches([' ', '\t']);
        let indent_len = body.len() - trimmed.len();
        let mut words = trimmed.split_whitespace();
        let first = words.next().unwrap_or("");
        let second = words.next().unwrap_or("");
        let is_header = !seen_header
            && !trimmed.is_empty()
            && !trimmed.starts_with("%%")
            && matches!(first, "flowchart" | "graph" | "flowchart-elk");
        let is_direction = first == "direction";
        if !trimmed.is_empty() && !trimmed.starts_with("%%") {
            seen_header = true;
        }
        if is_header || is_direction {
            let clean = second.trim_end_matches(';');
            let upper = clean.to_ascii_uppercase();
            if upper == "LR" || upper == "RL" {
                let replacement = if upper == "LR" { "RL" } else { "LR" };
                let after_first = indent_len + first.len();
                if let Some(rel_pos) = body[after_first..].find(second) {
                    let pos = after_first + rel_pos;
                    out.push_str(&body[..pos]);
                    out.push_str(replacement);
                    out.push_str(&body[pos + clean.len()..]);
                    out.push_str(cr);
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    out
}

#[inline]
fn set_custom_attr(el: &mut SvgElementMut<'_>, key: &str, val: &str) {
    let mut lit = LiteralValue::new();
    lit.set_string_value(val);
    el.custom_attributes_mut().insert(key, lit);
}

/// Streams the diagram into an `SvgElement` and collects its hit targets.
struct ProtoHitSink<'a, 'b> {
    svg: &'a mut SvgElementMut<'b>,
    hits: &'a mut Vec<SvgHitRegion>,
}

impl SvgSink for ProtoHitSink<'_, '_> {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.svg.set_id(id);
        self.svg.set_type(SvgElementType::Svg);
        self.svg.set_view_box(view_box);
        self.svg.set_preserve_aspect_ratio(preserve_aspect_ratio);
    }

    fn push_rect(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
    ) {
        let mut children = self.svg.children_mut();
        let mut rect = children.push_default();
        if !id.is_empty() {
            rect.set_id(id);
        }
        rect.set_type(SvgElementType::Rect);
        rect.x_mut().const_expr_mut().set_double_value(x);
        rect.y_mut().const_expr_mut().set_double_value(y);
        rect.width_mut().const_expr_mut().set_double_value(w);
        rect.height_mut().const_expr_mut().set_double_value(h);
        if rx > 0.0 {
            rect.rx_mut().const_expr_mut().set_double_value(rx);
            rect.ry_mut().const_expr_mut().set_double_value(rx);
        }
        if !fill.is_empty() {
            rect.fill_mut().const_expr_mut().set_string_value(fill);
        }
        if !stroke.is_empty() && !stroke.eq_ignore_ascii_case("none") && stroke_width > 0.0 {
            rect.stroke_mut().const_expr_mut().set_string_value(stroke);
            rect.stroke_width_mut().const_expr_mut().set_double_value(stroke_width);
        }
    }

    fn push_line(
        &mut self,
        id: &str,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: &str,
        stroke_width: f64,
        dasharray: Option<&str>,
    ) {
        let mut children = self.svg.children_mut();
        let mut line = children.push_default();
        if !id.is_empty() {
            line.set_id(id);
        }
        line.set_type(SvgElementType::Line);
        line.x1_mut().const_expr_mut().set_double_value(x1);
        line.y1_mut().const_expr_mut().set_double_value(y1);
        line.x2_mut().const_expr_mut().set_double_value(x2);
        line.y2_mut().const_expr_mut().set_double_value(y2);
        line.stroke_mut().const_expr_mut().set_string_value(stroke);
        line.stroke_width_mut().const_expr_mut().set_double_value(stroke_width);
        line.set_stroke_linecap(SvgStrokeLinecap::Round);
        if let Some(da) = dasharray {
            line.stroke_dasharray_mut().const_expr_mut().set_string_value(da);
        }
    }

    fn push_circle(
        &mut self,
        id: &str,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &str,
        stroke: Option<(&str, f64)>,
    ) {
        let mut children = self.svg.children_mut();
        let mut circle = children.push_default();
        if !id.is_empty() {
            circle.set_id(id);
        }
        circle.set_type(SvgElementType::Circle);
        circle.cx_mut().const_expr_mut().set_double_value(cx);
        circle.cy_mut().const_expr_mut().set_double_value(cy);
        circle.r_mut().const_expr_mut().set_double_value(r);
        circle.fill_mut().const_expr_mut().set_string_value(fill);
        if let Some((s, sw)) = stroke {
            if !s.is_empty() && !s.eq_ignore_ascii_case("none") && sw > 0.0 {
                circle.stroke_mut().const_expr_mut().set_string_value(s);
                circle.stroke_width_mut().const_expr_mut().set_double_value(sw);
            }
        }
    }

    fn push_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        self.push_dashed_path(id, d, fill, stroke, None, round_linecap, round_linejoin);
    }

    fn push_dashed_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        dasharray: Option<&str>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        let mut children = self.svg.children_mut();
        let mut path = children.push_default();
        if !id.is_empty() {
            path.set_id(id);
        }
        path.set_type(SvgElementType::Path);
        path.d_mut().const_expr_mut().set_string_value(d);
        path.fill_mut().const_expr_mut().set_string_value(fill);
        if let Some((s, sw)) = stroke {
            if !s.is_empty() && !s.eq_ignore_ascii_case("none") && sw > 0.0 {
                path.stroke_mut().const_expr_mut().set_string_value(s);
                path.stroke_width_mut().const_expr_mut().set_double_value(sw);
            }
        }
        if let Some(da) = dasharray {
            path.stroke_dasharray_mut().const_expr_mut().set_string_value(da);
        }
        if round_linecap {
            path.set_stroke_linecap(SvgStrokeLinecap::Round);
        }
        if round_linejoin {
            path.set_stroke_linejoin(SvgStrokeLinejoin::Round);
        }
    }

    fn push_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
    ) {
        self.push_styled_text(
            id,
            x,
            y,
            text,
            anchor,
            fill,
            font_size,
            font_weight,
            font_family,
            SvgTextStyle::default(),
        );
    }

    fn push_styled_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
        style: SvgTextStyle,
    ) {
        let mut children = self.svg.children_mut();
        let mut txt = children.push_default();
        if !id.is_empty() {
            txt.set_id(id);
        }
        txt.set_type(SvgElementType::Text);
        txt.x_mut().const_expr_mut().set_double_value(x);
        txt.y_mut().const_expr_mut().set_double_value(y);
        if !anchor.is_empty() {
            txt.set_text_anchor(anchor);
        }
        txt.fill_mut().const_expr_mut().set_string_value(fill);
        txt.text_content_mut().const_expr_mut().set_string_value(text);
        set_custom_attr(&mut txt, "font-size", font_size);
        set_custom_attr(&mut txt, "font-weight", font_weight);
        set_custom_attr(&mut txt, "font-family", font_family);
        set_custom_attr(&mut txt, "dominant-baseline", "middle");
        if style.italic {
            set_custom_attr(&mut txt, "font-style", "italic");
        }
        if style.underline {
            set_custom_attr(&mut txt, "text-decoration", "underline");
        }
        if let Some(deg) = style.rotate_deg {
            let tr = format!("rotate({deg:.0} {x:.1} {y:.1})");
            txt.transform_mut().const_expr_mut().set_string_value(&tr);
        }
    }

    fn record_hit_target(&mut self, hit: &HitTarget<'_>) {
        let mut reg = SvgHitRegion::new();
        reg.set_id(hit.id);
        reg.set_kind(hit.kind.as_str());
        reg.set_label(hit.label);
        reg.set_x(hit.x as f32);
        reg.set_y(hit.y as f32);
        reg.set_width(hit.width as f32);
        reg.set_height(hit.height as f32);
        if let Some(cb) = hit.callback.filter(|c| !c.is_empty()) {
            reg.set_callback(cb);
        }
        if let Some(tip) = hit.tooltip.filter(|t| !t.is_empty()) {
            reg.set_tooltip(tip);
        }
        // Outlines (pie slices, diamonds): STATE_SEMANTICS §16.1.
        let outline = &hit.polygon[..hit.polygon.len() & !1];
        if !outline.is_empty() {
            {
                let mut polygon = reg.polygon_mut();
                for &v in outline {
                    polygon.push(v as f32);
                }
            }
            if hit.stroke_slop > 0.0 && hit.stroke_slop.is_finite() {
                reg.set_stroke_slop(hit.stroke_slop as f32);
            }
        }
        if let Some(from) = hit.from.filter(|f| !f.is_empty()) {
            reg.set_from_id(from);
        }
        if let Some(to) = hit.to.filter(|t| !t.is_empty()) {
            reg.set_to_id(to);
        }
        self.hits.push(reg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value};

    fn run(source: &str, props: &[(&str, Value)], handlers: &[&str]) -> AotOutput {
        let props: Map<String, Value> =
            props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        AOT.compile(&AotRequest { source, props: &props, handlers })
    }

    #[test]
    fn draws_a_flowchart_with_node_targets_only_for_node_handlers() {
        let out = run("flowchart LR\n  A --> B\n", &[], &["onNodeClick"]);
        assert!(out.drawn && !out.failed);
        assert_eq!(out.label, "flowchart diagram");
        assert!(out.width > 0.0 && out.height > 0.0);
        assert!(out.hits.iter().all(|h| h.kind().to_str().unwrap() != "edge"));
        assert!(out.hits.iter().any(|h| h.id().to_str().unwrap() == "A"));

        let edges_only = run("flowchart LR\n  A --> B\n", &[], &["onEdgeClick"]);
        assert!(!edges_only.hits.is_empty());
        assert!(edges_only.hits.iter().all(|h| h.kind().to_str().unwrap() == "edge"));

        assert!(run("flowchart LR\n  A --> B\n", &[], &[]).hits.is_empty());
    }

    #[test]
    fn unsupported_diagrams_warn_and_mirror_swaps_direction() {
        let out = run("gantt\n  title X\n", &[], &[]);
        assert!(!out.drawn);
        assert!(out
            .diagnostics
            .iter()
            .any(|d| d.unsupported && d.severity == AotSeverity::Warning));
        assert_eq!(mirror_direction("graph LR;\n  A --> B"), "graph RL;\n  A --> B");
        assert_eq!(mirror_direction("%% c\nflowchart RL\n"), "%% c\nflowchart LR\n");
        let nested =
            mirror_direction("flowchart LR\n  subgraph s\n    direction RL\n    a --> b\n  end\n");
        assert!(nested.contains("flowchart RL\n"), "{nested}");
        assert!(nested.contains("    direction LR\n"), "{nested}");
        // Vertical diagrams and other diagram kinds are untouched.
        assert_eq!(mirror_direction("graph TD\n a-->b\n"), "graph TD\n a-->b\n");
        assert_eq!(
            mirror_direction("sequenceDiagram\n A->>B: LR\n"),
            "sequenceDiagram\n A->>B: LR\n"
        );
        // By value: a `const` has no fixed address, so `ptr::eq` would depend on
        // whether the optimizer merged the copies.
        assert_eq!(resolve_palette("dark", ""), &MermaidPalette::DARK);
        assert_eq!(
            resolve_palette("default", "%%{init: {'theme': 'light'}}%%\ngraph TD"),
            &MermaidPalette::LIGHT
        );
    }
}
