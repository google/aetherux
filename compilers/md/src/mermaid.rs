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

//! compilers/md/src/mermaid.rs
//! Thin Aether wrapper over Mermaid-Live's standalone `mermaid_live_compiler` crate.
//!
//! Implements [`SvgSink`] directly on `SvgElementMut<'_>` so that Mermaid diagrams
//! stream into the caller's single-arena protobuf message with zero intermediate
//! allocations, and maps Mermaid diagnostics to `AetherDiagnostic` (`AE3002` / `AE3003`).

pub use mermaid_live_compiler::{
    classify_mermaid, compile_mermaid_into_sink, compile_mermaid_into_sink_with_palette,
    compile_mermaid_to_svg_document, compile_mermaid_to_svg_document_with_palette,
    compile_mermaid_to_svg_string, compile_mermaid_to_svg_string_with_palette,
    fnv1a_64_diagram_hash, mermaid_header_word, FlowchartShape, MermaidKind, MermaidPalette,
    SvgDocument, SvgNode, SvgNodeKind, SvgSink, SvgTextStyle,
};

use layout_rust_proto::{
    LiteralValue, NodeType, SemanticTag, SvgElement, SvgElementMut, SvgElementType,
    SvgStrokeLinecap, SvgStrokeLinejoin, UINode, UINodeMut,
};

use crate::doc_shell::{dp, init_node, pct};

#[inline]
fn set_svg_custom_attr(el: &mut SvgElementMut<'_>, key: &str, val: &str) {
    let mut lit = LiteralValue::new();
    lit.set_string_value(val);
    el.custom_attributes_mut().insert(key, lit);
}

#[repr(transparent)]
struct ProtoSvgSink<'a, 'b>(&'a mut SvgElementMut<'b>);

impl SvgSink for ProtoSvgSink<'_, '_> {
    #[inline]
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.0.set_id(id);
        self.0.set_type(SvgElementType::Svg);
        self.0.set_view_box(view_box);
        self.0.set_preserve_aspect_ratio(preserve_aspect_ratio);
    }

    #[inline]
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
        let mut children = self.0.children_mut();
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

    #[inline]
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
        let mut children = self.0.children_mut();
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

    #[inline]
    fn push_circle(
        &mut self,
        id: &str,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &str,
        stroke: Option<(&str, f64)>,
    ) {
        let mut children = self.0.children_mut();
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

    #[inline]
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

    #[inline]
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
        let mut children = self.0.children_mut();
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

    #[inline]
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

    #[inline]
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
        let mut children = self.0.children_mut();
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
        set_svg_custom_attr(&mut txt, "font-size", font_size);
        set_svg_custom_attr(&mut txt, "font-weight", font_weight);
        set_svg_custom_attr(&mut txt, "font-family", font_family);
        set_svg_custom_attr(&mut txt, "dominant-baseline", "middle");
        if style.italic {
            set_svg_custom_attr(&mut txt, "font-style", "italic");
        }
        if style.underline {
            set_svg_custom_attr(&mut txt, "text-decoration", "underline");
        }
        if let Some(deg) = style.rotate_deg {
            let tr = format!("rotate({deg:.0} {x:.1} {y:.1})");
            txt.transform_mut().const_expr_mut().set_string_value(&tr);
        }
    }
}

/// Aether design-token CSS variable palette (`var(--color-*)`) with zero hardcoded backup
/// colors so Mermaid diagrams automatically respond to light/dark color schemes across Web,
/// Android Compose, and iOS SwiftUI.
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

/// Resolves the Mermaid palette for Aether Markdown compilation.
///
/// Defaults to [`AETHER_CSS_VARS_PALETTE`] (`var(--color-*)` with no hardcoded backup colors)
/// unless `theme` or an inline `%%{init: {'theme': 'dark' | 'light'}}%%` directive explicitly
/// requests static `"dark"` or `"light"` colors.
pub fn resolve_aether_mermaid_palette(theme: &str, diagram_code: &str) -> MermaidPalette {
    let lower_theme = theme.trim().to_ascii_lowercase();
    if lower_theme == "css-vars" || lower_theme == "css_vars" || lower_theme == "auto" {
        return AETHER_CSS_VARS_PALETTE;
    }
    if lower_theme.contains("dark") {
        return MermaidPalette::DARK;
    }
    if lower_theme == "light" {
        return MermaidPalette::LIGHT;
    }
    for line in diagram_code.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("%%") {
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("theme") {
                if lower.contains("dark") {
                    return MermaidPalette::DARK;
                }
                if lower.contains("light") {
                    return MermaidPalette::LIGHT;
                }
            }
            continue;
        }
        break;
    }
    AETHER_CSS_VARS_PALETTE
}

/// Compiles a Mermaid diagram string in-place into `root_svg` and returns `(width, height)`.
#[inline]
pub fn compile_mermaid_into_svg_element(
    root_svg: &mut SvgElementMut<'_>,
    diagram_code: &str,
    theme: &str,
) -> (f32, f32) {
    let palette = resolve_aether_mermaid_palette(theme, diagram_code);
    compile_mermaid_into_sink_with_palette(
        &mut ProtoSvgSink(root_svg),
        diagram_code,
        &palette,
        theme,
    )
}

/// Compiles a Mermaid diagram string into a pure cross-platform `(SvgElement, width, height)`.
pub fn compile_mermaid_to_svg_element(diagram_code: &str, theme: &str) -> (SvgElement, f32, f32) {
    let mut root_svg = SvgElement::new();
    let (width, height) =
        compile_mermaid_into_svg_element(&mut root_svg.as_mut(), diagram_code, theme);
    (root_svg, width, height)
}

fn init_mermaid_source_fallback_node(pre: &mut UINodeMut<'_>, node_id: &str, diagram_code: &str) {
    init_node(pre, node_id, NodeType::Text, &["ae-mermaid-source"]);
    pre.set_semantic_tag(SemanticTag::Pre);
    pre.set_text_value(diagram_code.trim());
    pre.layout_style_mut().set_layout_direction(layout_rust_proto::LayoutDirection::Ltr);
    pre.layout_style_mut().text_style_mut().set_font_family("monospace");
    pre.layout_style_mut().set_max_width(pct(100.0));
    pre.set_a11y_label("Mermaid diagram source");
}

/// Validates Mermaid diagram syntax and populates `svg_node` in-place with a
/// cross-platform `NodeType::Svg` (`SvgElement` tree, zero `html_source`) or a
/// `SemanticTag::Pre` fallback listing.
pub fn validate_and_compile_mermaid_into_node(
    svg_node: &mut UINodeMut<'_>,
    node_id: &str,
    diagram_code: &str,
    theme: &str,
    file_path: &str,
    sink: &mut aether_common::DiagnosticSink,
) {
    let trimmed = diagram_code.trim();
    let header_word = mermaid_header_word(trimmed);
    if trimmed.is_empty() || header_word.is_empty() {
        sink.push(
            aether_common::AetherDiagnostic::error(
                "AE3002",
                "Empty Mermaid Diagram",
                "Mermaid code block is empty.",
                file_path,
            )
            .with_explanation("Mermaid diagram blocks must contain valid diagram syntax.")
            .with_suggested_fix(
                "Add diagram syntax (e.g. 'graph TD; A-->B;') inside ```mermaid block.",
            )
            .with_doc_url("https://aether.dev/docs/transcoders/md/mermaid"),
        );
        init_mermaid_source_fallback_node(svg_node, node_id, trimmed);
        return;
    }

    // Refuse input too large to lay out (Mermaid-Live's `ML2xx` limits) before layout.
    if let Some(limit) =
        mermaid_live_compiler::check_limits(trimmed, &mermaid_live_compiler::Limits::DEFAULT)
            .into_iter()
            .next()
    {
        sink.push(
            aether_common::AetherDiagnostic::error(
                limit.aether_code().unwrap_or("AE3002"),
                "Mermaid Diagram Too Large",
                limit.message.as_str(),
                file_path,
            )
            .with_explanation(&format!(
                "Diagrams are limited so a page never stalls laying one out ({}); \
                 the source is shown instead.",
                limit.code
            ))
            .with_suggested_fix(limit.suggested_fix.as_deref().unwrap_or("Split the diagram."))
            .with_doc_url("https://aether.dev/docs/transcoders/md/mermaid"),
        );
        init_mermaid_source_fallback_node(svg_node, node_id, trimmed);
        return;
    }

    match classify_mermaid(header_word) {
        MermaidKind::Flowchart
        | MermaidKind::Sequence
        | MermaidKind::Pie
        | MermaidKind::State
        | MermaidKind::Class
        | MermaidKind::Er
        | MermaidKind::XyChart => {
            init_node(svg_node, node_id, NodeType::Svg, &["ae-mermaid-svg"]);
            let (width, height) =
                compile_mermaid_into_svg_element(&mut svg_node.svg_element_mut(), trimmed, theme);
            svg_node.layout_style_mut().set_width(dp(width));
            svg_node.layout_style_mut().set_height(dp(height));
            svg_node.layout_style_mut().set_max_width(pct(100.0));
            svg_node.set_a11y_role("img");
            svg_node.set_a11y_label(&format!("{header_word} diagram"));
        }
        MermaidKind::Unsupported => {
            sink.push(
                aether_common::AetherDiagnostic::warning(
                    "AE3003",
                    "Unsupported Mermaid Diagram Type",
                    &format!(
                        "Mermaid diagram type '{header_word}' has no Aether lowering yet; \
                         rendering the source instead."
                    ),
                    file_path,
                )
                .with_explanation(
                    "This compiler lowers 'graph'/'flowchart', 'sequenceDiagram', 'stateDiagram', \
                     'classDiagram', 'erDiagram', 'pie', and 'xychart-beta' into typed SvgElement \
                     trees. Other diagram types are shown as their source text so the content is \
                     still readable on web, Android and iOS.",
                )
                .with_suggested_fix(
                    "Express the diagram as a 'flowchart', 'sequenceDiagram', 'stateDiagram-v2', \
                     'classDiagram', 'erDiagram', 'pie', or 'xychart-beta', or keep the source \
                     listing.",
                )
                .with_doc_url("https://aether.dev/docs/transcoders/md/mermaid"),
            );
            init_mermaid_source_fallback_node(svg_node, node_id, trimmed);
        }
        MermaidKind::Unrecognized => {
            sink.push(
                aether_common::AetherDiagnostic::error(
                    "AE3002",
                    "Invalid Mermaid Diagram Header",
                    &format!("Unrecognized Mermaid diagram type '{header_word}'."),
                    file_path,
                )
                .with_explanation(
                    "Mermaid diagrams must start with a recognized diagram type (e.g. 'graph TD', 'sequenceDiagram').",
                )
                .with_suggested_fix(
                    "Declare a valid diagram type such as 'graph TD' or 'sequenceDiagram'.",
                )
                .with_doc_url("https://aether.dev/docs/transcoders/md/mermaid"),
            );
            init_mermaid_source_fallback_node(svg_node, node_id, trimmed);
        }
    }
}

/// Validates Mermaid diagram syntax and builds a cross-platform `NodeType::Svg` `UINode`
/// populated with a typed `SvgElement` tree (and zero `html_source`).
pub fn validate_and_compile_mermaid_to_svg_node(
    node_id: &str,
    diagram_code: &str,
    theme: &str,
    file_path: &str,
    sink: &mut aether_common::DiagnosticSink,
) -> UINode {
    let mut svg_node = UINode::new();
    validate_and_compile_mermaid_into_node(
        &mut svg_node.as_mut(),
        node_id,
        diagram_code,
        theme,
        file_path,
        sink,
    );
    svg_node
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compile_mermaid_to_svg_element_flowchart_and_subgraph() {
        let code = r#"flowchart TD
  subgraph Compiler["1. Build-Time Compiler"]
    A["JSX / Markdown<br/>Source Files"] -->|Parse| B("Typed UINode")
  end
  B -.-> C["Compose & SwiftUI Runtimes"]
"#;
        let mut sink = aether_common::DiagnosticSink::new();
        let node = validate_and_compile_mermaid_to_svg_node(
            "test_mm_1",
            code,
            "default",
            "architecture.md",
            &mut sink,
        );
        assert!(sink.diagnostics.is_empty());
        assert_eq!(node.r#type(), NodeType::Svg);
        assert!(node.html_source().is_empty());
        assert!(node.has_svg_element());
        let svg = node.svg_element();
        assert_eq!(svg.r#type(), SvgElementType::Svg);
        let shape_count = svg
            .children()
            .iter()
            .filter(|el| el.id().to_str().unwrap_or("").contains("_node_shape_"))
            .count();
        assert_eq!(shape_count, 3);
        let bg = svg.children().get(0).unwrap();
        assert_eq!(
            bg.fill().const_expr().string_value().to_str().unwrap(),
            "var(--color-surface-subtle)"
        );
        assert!(
            !bg.has_stroke() && !bg.has_stroke_width(),
            "Zero-width _bg rect must not emit stroke (prevents Skia hairline border on Android/iOS)"
        );
        for el in svg.children().iter() {
            let fill = el.fill().const_expr().string_value().to_str().unwrap_or("");
            let stroke = el.stroke().const_expr().string_value().to_str().unwrap_or("");
            if fill.starts_with("var(") {
                assert!(!fill.contains('#'), "Unexpected hardcoded backup color in fill: {fill}");
            }
            if stroke.starts_with("var(") {
                assert!(
                    !stroke.contains('#'),
                    "Unexpected hardcoded backup color in stroke: {stroke}"
                );
            }
        }
    }

    #[test]
    fn test_unsupported_and_unrecognized_mermaid_diagnostics() {
        let code =
            "gantt\n  title Release Schedule\n  section Phase 1\n  Compile :a1, 2026-01-01, 7d\n";
        let mut sink = aether_common::DiagnosticSink::new();
        let node = validate_and_compile_mermaid_to_svg_node(
            "test_mm_unsupported",
            code,
            "default",
            "architecture.md",
            &mut sink,
        );
        assert_eq!(node.r#type(), NodeType::Text);
        assert_eq!(node.semantic_tag(), SemanticTag::Pre);
        assert!(!node.has_svg_element());
        assert_eq!(sink.diagnostics.len(), 1);
        assert_eq!(sink.diagnostics[0].code, "AE3003");

        let bogus = "notADiagramType\n  A --> B\n";
        let mut sink2 = aether_common::DiagnosticSink::new();
        let node2 = validate_and_compile_mermaid_to_svg_node(
            "test_mm_bogus",
            bogus,
            "default",
            "architecture.md",
            &mut sink2,
        );
        assert_eq!(node2.semantic_tag(), SemanticTag::Pre);
        assert_eq!(sink2.diagnostics.len(), 1);
        assert_eq!(sink2.diagnostics[0].code, "AE3002");
    }

    #[test]
    fn test_a_diagram_over_the_limits_shows_its_source_with_ae3002() {
        let mut code = String::from("flowchart TD\n");
        for i in 0..1_001 {
            code.push_str(&format!("  N{i} --> N{}\n", i + 1));
        }
        let mut sink = aether_common::DiagnosticSink::new();
        let node = validate_and_compile_mermaid_to_svg_node(
            "test_mm_too_large",
            &code,
            "default",
            "big.md",
            &mut sink,
        );
        assert_eq!(node.semantic_tag(), SemanticTag::Pre);
        assert!(!node.has_svg_element());
        assert_eq!(sink.diagnostics.len(), 1);
        assert_eq!(sink.diagnostics[0].code, "AE3002");
        assert!(sink.diagnostics[0].message.contains("limit"), "{:?}", sink.diagnostics[0]);
    }

    #[test]
    fn test_all_supported_chart_types_preserve_css_vars_and_styled_text_hook() {
        let samples = [
            "flowchart LR\n  A((Start)) --> B[(End)]\n",
            "stateDiagram-v2\n  [*] --> Ready\n  Ready --> [*]\n",
            "sequenceDiagram\n  autonumber\n  actor U\n  U->>S: ping\n",
            "classDiagram\n  class Widget {\n    <<interface>>\n    +render()* void\n    +create()$ Widget\n  }\n",
            "erDiagram\n  USER ||--o{ SESSION : owns\n  USER {\n    uuid id PK\n  }\n",
            "pie showData\n  title Shares\n  \"A\" : 70\n  \"B\" : 30\n",
            "xychart-beta\n  title \"Perf\"\n  x-axis \"Build\" [B1, B2, B3]\n  y-axis \"Latency\" 0 --> 100\n  bar [20, 40, 60]\n  line [15, 35, 55]\n",
        ];

        for (idx, sample) in samples.iter().enumerate() {
            let mut sink = aether_common::DiagnosticSink::new();
            let node = validate_and_compile_mermaid_to_svg_node(
                &format!("mm_all_{idx}"),
                sample,
                "default",
                "test.md",
                &mut sink,
            );
            assert!(sink.diagnostics.is_empty(), "Unexpected diagnostics for sample {idx}");
            let svg = node.svg_element();
            let bg = svg.children().get(0).expect("expected _bg child");
            assert_eq!(
                bg.fill().const_expr().string_value().to_str().unwrap(),
                "var(--color-surface-subtle)"
            );
            assert!(
                !bg.has_stroke() && !bg.has_stroke_width(),
                "Sample {idx} _bg rect must omit stroke so Skia/Canvas renderers draw no hairline border"
            );
            for el in svg.children().iter() {
                let fill = el.fill().const_expr().string_value().to_str().unwrap_or("");
                let stroke = el.stroke().const_expr().string_value().to_str().unwrap_or("");
                if fill.starts_with("var(") {
                    assert!(
                        !fill.contains('#'),
                        "Sample {idx} emitted '#' inside var() fill: {fill}"
                    );
                }
                if stroke.starts_with("var(") {
                    assert!(
                        !stroke.contains('#'),
                        "Sample {idx} emitted '#' inside var() stroke: {stroke}"
                    );
                }
            }
        }

        // Verify ProtoSvgSink::push_styled_text maps italic/underline to custom_attributes and
        // rotation to SvgElement.transform (without duplicating `transform` in custom_attributes).
        let mut sink = aether_common::DiagnosticSink::new();
        let cls_node = validate_and_compile_mermaid_to_svg_node(
            "mm_cls_style",
            samples[3],
            "default",
            "test.md",
            &mut sink,
        );
        let has_italic = cls_node.svg_element().children().iter().any(|el| {
            el.custom_attributes().get("font-style").and_then(|v| v.string_value().to_str().ok())
                == Some("italic")
        });
        let has_underline = cls_node.svg_element().children().iter().any(|el| {
            el.custom_attributes()
                .get("text-decoration")
                .and_then(|v| v.string_value().to_str().ok())
                == Some("underline")
        });
        assert!(has_italic, "Expected italic custom attribute on <<interface>> / abstract method");
        assert!(has_underline, "Expected underline custom attribute on static method");

        let xy_node = validate_and_compile_mermaid_to_svg_node(
            "mm_xy_rot",
            samples[6],
            "default",
            "test.md",
            &mut sink,
        );
        let rotated_el = xy_node
            .svg_element()
            .children()
            .iter()
            .find(|el| {
                el.transform()
                    .const_expr()
                    .string_value()
                    .to_str()
                    .unwrap_or("")
                    .starts_with("rotate(-90 ")
            })
            .expect("Expected rotated Y-axis title SvgElement");
        assert!(
            rotated_el.custom_attributes().get("transform").is_none(),
            "Rotation must use SvgElement.transform rather than duplicate custom_attributes['transform']"
        );

        let bar_el = xy_node
            .svg_element()
            .children()
            .iter()
            .find(|el| el.id().to_str().unwrap_or("").ends_with("_xy_bar_0_0"))
            .expect("Expected bar rect in xychart");
        let bar_fill = bar_el.fill().const_expr().string_value().to_str().unwrap();
        assert_eq!(
            bar_fill, "#2563eb40",
            "Dynamic CSS-var theme must use 8-digit translucent hex for bars rather than white-baked tint"
        );
    }
}
