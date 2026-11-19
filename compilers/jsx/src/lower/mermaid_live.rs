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

//! Build-time Tier-1 SVG lowering and Tier-3 fallback classification for
//! `<MermaidLive>` (`@aether/mermaid-live`).

use super::*;
use aether_common::constants::{CLASS_BUTTON, CLASS_BUTTON_OUTLINE, TRIGGER_TAP};
use layout_rust_proto::{DimensionValue, LayoutDirection, StackDirection, SvgHitRegion};
use mermaid_live_compiler::{
    codes as mm_codes, compile as compile_mermaid, mermaid_header_word, CompileOptions as MmOpts,
    CompileReport, HitTarget, Limits as MmLimits, MermaidPalette, Severity as MmSeverity, SvgSink,
    SvgTextStyle,
};
use oxc_syntax::operator::BinaryOperator;

const MAX_TIER1_HIT_REGIONS: usize = 200;

const AETHER_CSS_VARS_PALETTE: MermaidPalette = MermaidPalette {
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

#[derive(Clone, Debug)]
struct OwnedHit {
    kind: &'static str,
    id: String,
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    callback: String,
    tooltip: String,
    polygon: Vec<f64>,
    stroke_slop: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClientCompilerPolicy {
    Auto,
    Enabled,
    Disabled,
}

struct MermaidSourceOrigin {
    code: String,
    diag_file: String,
    is_external_mmd: bool,
    jsx_line_offset: usize,
    attr_span: Span,
}

struct ProtoHitSvgSink<'a, 'b> {
    svg: &'a mut SvgElementMut<'b>,
    hits: Vec<OwnedHit>,
}

#[inline]
fn set_svg_attr(el: &mut SvgElementMut<'_>, key: &str, val: &str) {
    let mut lit = LiteralValue::new();
    lit.set_string_value(val);
    el.custom_attributes_mut().insert(key, lit);
}

#[inline]
fn dp_val(value: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_dp(value);
    d
}

#[inline]
fn pct_val(percent: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_percentage(percent / 100.0);
    d
}

impl SvgSink for ProtoHitSvgSink<'_, '_> {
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
        set_svg_attr(&mut txt, "font-size", font_size);
        set_svg_attr(&mut txt, "font-weight", font_weight);
        set_svg_attr(&mut txt, "font-family", font_family);
        set_svg_attr(&mut txt, "dominant-baseline", "middle");
        if style.italic {
            set_svg_attr(&mut txt, "font-style", "italic");
        }
        if style.underline {
            set_svg_attr(&mut txt, "text-decoration", "underline");
        }
        if let Some(deg) = style.rotate_deg {
            let tr = format!("rotate({deg:.0} {x:.1} {y:.1})");
            txt.transform_mut().const_expr_mut().set_string_value(&tr);
        }
    }

    fn record_hit_target(&mut self, hit: &HitTarget<'_>) {
        self.hits.push(OwnedHit {
            kind: hit.kind.as_str(),
            id: hit.id.to_string(),
            label: hit.label.to_string(),
            x: hit.x,
            y: hit.y,
            width: hit.width,
            height: hit.height,
            callback: hit.callback.unwrap_or("").to_string(),
            tooltip: hit.tooltip.unwrap_or("").to_string(),
            polygon: hit.polygon.to_vec(),
            stroke_slop: hit.stroke_slop,
        });
    }
}

fn resolve_mermaid_palette(theme: &str, diagram_code: &str) -> &'static MermaidPalette {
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
    for line in diagram_code.lines() {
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

fn mirror_mermaid_direction(source: &str) -> String {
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

fn remove_node_state_bindings_by_keys(node: &mut UINodeMut<'_>, drop_keys: &[&str]) {
    let mut kept = Vec::new();
    for b in node.state_bindings().iter() {
        let key = aether_style_kv::effective_binding_key(b);
        if !drop_keys.contains(&key) {
            kept.push(b.to_owned());
        }
    }
    if kept.len() != node.state_bindings().len() {
        node.state_bindings_mut().clear();
        for b in kept {
            node.state_bindings_mut().push(b);
        }
    }
}

fn has_state_binding_key(node: UINodeView<'_>, target: &str) -> bool {
    node.state_bindings().iter().any(|b| aether_style_kv::effective_binding_key(b) == target)
}

fn prop_bool(node: UINodeView<'_>, key: &str) -> bool {
    node.component_props()
        .get(key)
        .map_or(false, |v| super::element::literal_value_to_html_bool(&v))
}

fn prop_string(node: UINodeView<'_>, key: &str) -> String {
    node.component_props()
        .get(key)
        .map_or_else(String::new, |v| super::element::literal_value_to_str(&v))
}

fn sanitize_state_suffix(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "0".to_string()
    } else {
        out
    }
}

fn add_class_once(node: &mut UINodeMut<'_>, class_name: &str) {
    let exists = node.class_selectors().iter().any(|c| c.to_str().unwrap_or("") == class_name);
    if !exists {
        node.class_selectors_mut().push(class_name);
    }
}

fn init_fallback_pre(node: &mut UINodeMut<'_>, diagram_code: &str) {
    node.set_type(NodeType::Text);
    node.set_custom_type("");
    node.component_props_mut().clear();
    node.children_mut().clear();
    node.actions_mut().clear();
    node.set_semantic_tag(SemanticTag::Pre);
    node.set_text_value(diagram_code.trim());
    add_class_once(node, "ae-mermaid-source");
    node.layout_style_mut().set_layout_direction(LayoutDirection::Ltr);
    node.layout_style_mut().text_style_mut().set_font_family("monospace");
    if !node.layout_style().has_max_width() {
        node.layout_style_mut().set_max_width(pct_val(100.0));
    }
    if node.a11y_label().is_empty() {
        node.set_a11y_label("Mermaid diagram source");
    }
}

fn populate_hit_regions(svg_el: &mut SvgElementMut<'_>, hits: &[OwnedHit]) {
    let mut out = svg_el.hit_regions_mut();
    for h in hits {
        let mut reg = SvgHitRegion::new();
        reg.set_id(&h.id);
        reg.set_kind(h.kind);
        reg.set_label(&h.label);
        reg.set_x(h.x as f32);
        reg.set_y(h.y as f32);
        reg.set_width(h.width as f32);
        reg.set_height(h.height as f32);
        if !h.callback.is_empty() {
            reg.set_callback(&h.callback);
        }
        if !h.tooltip.is_empty() {
            reg.set_tooltip(&h.tooltip);
        }
        // Outlines (pie slices, diamonds): STATE_SEMANTICS §16.1.
        let outline = &h.polygon[..h.polygon.len() & !1];
        if !outline.is_empty() {
            {
                let mut polygon = reg.polygon_mut();
                for &v in outline {
                    polygon.push(v as f32);
                }
            }
            if h.stroke_slop > 0.0 && h.stroke_slop.is_finite() {
                reg.set_stroke_slop(h.stroke_slop as f32);
            }
        }
        out.push(reg);
    }
}

impl<'a> Lowerer<'a> {
    fn mermaid_client_compiler_policy(&self) -> ClientCompilerPolicy {
        let parsed = self.app_config().map(|(_, cfg)| (*cfg).clone()).or_else(|| {
            self.app_config_root_dirs().into_iter().find_map(|d| {
                let raw =
                    self.graph.resolver.read_to_string(&d.join("aether_app_config.json")).ok()?;
                serde_json::from_str::<serde_json::Value>(&raw).ok()
            })
        });
        let raw_mode = parsed
            .as_ref()
            .and_then(|cfg| cfg.get("native_views"))
            .and_then(|nv| nv.get("@aether/mermaid-live"))
            .and_then(|entry| entry.get("client_compiler"))
            .and_then(|v| v.as_str())
            .unwrap_or("auto");
        match raw_mode.trim().to_ascii_lowercase().as_str() {
            "enabled" => ClientCompilerPolicy::Enabled,
            "disabled" => ClientCompilerPolicy::Disabled,
            _ => ClientCompilerPolicy::Auto,
        }
    }

    fn resolve_static_mermaid_string(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<String> {
        if depth == 0 {
            return None;
        }
        match expr.without_parentheses() {
            Expression::StringLiteral(s) => Some(s.value.to_string()),
            Expression::TemplateLiteral(tpl) => {
                let mut out = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    out.push_str(
                        quasi
                            .value
                            .cooked
                            .as_ref()
                            .map_or(quasi.value.raw.as_str(), |c| c.as_str()),
                    );
                    if i < tpl.expressions.len() {
                        let sub = self.resolve_static_mermaid_string(
                            &tpl.expressions[i],
                            view,
                            depth - 1,
                        )?;
                        out.push_str(&sub);
                    }
                }
                Some(out)
            }
            Expression::BinaryExpression(bin) if bin.operator == BinaryOperator::Addition => {
                let lhs = self.resolve_static_mermaid_string(&bin.left, view, depth - 1)?;
                let rhs = self.resolve_static_mermaid_string(&bin.right, view, depth - 1)?;
                Some(format!("{lhs}{rhs}"))
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    return match bound.value {
                        BoundValue::String(s) => Some(s.to_owned()),
                        BoundValue::Number(n) => Some(n.to_string()),
                        BoundValue::Bool(b) => Some(b.to_string()),
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.resolve_static_mermaid_string(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    };
                }
                if self.is_callback_local(ident.name.as_str(), view) {
                    return None;
                }
                if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_mermaid_string(init_expr, module_view, depth - 1);
                }
                None
            }
            other => self.extract_static_expr_value_in(other, view).map(|c| c.into_owned()),
        }
    }

    fn resolve_attr_static_string(&self, attr: &'a JSXAttribute<'a>) -> Option<String> {
        match &attr.value {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                let expr = c.expression.as_expression()?;
                self.resolve_static_mermaid_string(expr, self.scope.view, 8)
            }
            _ => None,
        }
    }

    fn push_mermaid_error(
        &mut self,
        message: String,
        explanation: &str,
        fix: &str,
        raw_span: Span,
    ) {
        let span = self.resolve_source_span(
            raw_span.start as usize,
            raw_span.end.saturating_sub(raw_span.start) as usize,
        );
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::MarkdownMermaidSyntaxError,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_span(span)
            .with_explanation(explanation)
            .with_suggested_fix(fix),
        );
    }

    fn extract_mermaid_source(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) -> Result<Option<MermaidSourceOrigin>, ()> {
        let mut code_attr: Option<&'a JSXAttribute<'a>> = None;
        let mut src_attr: Option<&'a JSXAttribute<'a>> = None;
        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else { continue };
            let name = match &attr.name {
                JSXAttributeName::Identifier(id) => id.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            match name {
                "code" => code_attr = Some(attr),
                "src" => src_attr = Some(attr),
                _ => {}
            }
        }

        if let (Some(c_attr), Some(_)) = (code_attr, src_attr) {
            self.push_mermaid_error(
                "`code` and `src` on `<MermaidLive>` are mutually exclusive.".to_string(),
                "Pass inline Mermaid syntax via `code` or a checked-in `.mmd` file path via `src`, not both.",
                "Remove either `code` or `src` from `<MermaidLive>`.",
                c_attr.span,
            );
            return Err(());
        }

        if let Some(s_attr) = src_attr {
            remove_node_state_bindings_by_keys(node, &["src", "url"]);
            node.component_props_mut().remove("src");
            node.set_url("");
            let Some(src_rel) = self.resolve_attr_static_string(s_attr) else {
                self.push_mermaid_error(
                    "`<MermaidLive src={...}>` requires a static file path inside `src/`.".to_string(),
                    "`src` loads a checked-in `.mmd` file at build time. Runtime diagram strings belong in `code={...}`.",
                    "Pass a string literal such as `src=\"./architecture.mmd\"`, or bind runtime text via `code={diagram}`.",
                    s_attr.span,
                );
                return Err(());
            };
            let trimmed_rel = src_rel.trim();
            if trimmed_rel.starts_with("http://")
                || trimmed_rel.starts_with("https://")
                || trimmed_rel.starts_with("data:")
            {
                self.push_mermaid_error(
                    format!("`<MermaidLive src=\"{trimmed_rel}\">` cannot load remote or data URLs."),
                    "`src` reads checked-in `.mmd` files from the project's `src/` directory at build time.",
                    "Check the `.mmd` file into `src/` or fetch diagram text via `useQuery` and pass `code={...}`.",
                    s_attr.span,
                );
                return Err(());
            }
            let base_dir = self.walk.file_path.parent().unwrap_or(self.graph.import_root.as_path());
            let resolved = normalize_lexically(&base_dir.join(trimmed_rel));
            if !is_within(&resolved, &self.graph.import_root) {
                let span = self.resolve_source_span(
                    s_attr.span.start as usize,
                    s_attr.span.end.saturating_sub(s_attr.span.start) as usize,
                );
                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::ImportOutsideSourceRoot,
                        format!(
                            "Mermaid diagram '{}' resolves to '{}', outside the source root {}.",
                            trimmed_rel,
                            resolved.display(),
                            self.describe_import_root()
                        ),
                        self.walk.file_path.to_string_lossy().to_string(),
                    )
                    .with_span(span)
                    .with_explanation(
                        "Checked-in `.mmd` files loaded via `<MermaidLive src>` must reside inside the compiler's `src/` root.",
                    )
                    .with_suggested_fix("Move the `.mmd` file inside `src/` and reference it with a relative path."),
                );
                return Err(());
            }
            return match self.graph.resolver.read_to_string(&resolved) {
                Ok(code) => Ok(Some(MermaidSourceOrigin {
                    code,
                    diag_file: resolved.to_string_lossy().to_string(),
                    is_external_mmd: true,
                    jsx_line_offset: 1,
                    attr_span: s_attr.span,
                })),
                Err(err) => {
                    let span = self.resolve_source_span(
                        s_attr.span.start as usize,
                        s_attr.span.end.saturating_sub(s_attr.span.start) as usize,
                    );
                    self.sink.push(
                        AetherDiagnostic::error_code(
                            DiagnosticCode::ModuleNotFound,
                            format!(
                                "Mermaid diagram '{}' could not be read ('{}': {}).",
                                trimmed_rel,
                                resolved.display(),
                                err
                            ),
                            self.walk.file_path.to_string_lossy().to_string(),
                        )
                        .with_span(span)
                        .with_explanation(
                            "`<MermaidLive src>` reads checked-in `.mmd` files at compile time.",
                        )
                        .with_suggested_fix(
                            "Fix the relative `.mmd` path or create the file on disk.",
                        ),
                    );
                    Err(())
                }
            };
        }

        if let Some(c_attr) = code_attr {
            if let Some(code) = self.resolve_attr_static_string(c_attr) {
                remove_node_state_bindings_by_keys(node, &["code"]);
                let mut lit = LiteralValue::new();
                lit.set_string_value(&code);
                node.component_props_mut().insert("code", lit);
                let val_span = c_attr.value.as_ref().map_or(c_attr.span, GetSpan::span);
                let resolved_span = self.resolve_source_span(val_span.start as usize, 1);
                return Ok(Some(MermaidSourceOrigin {
                    code,
                    diag_file: self.walk.file_path.to_string_lossy().to_string(),
                    is_external_mmd: false,
                    jsx_line_offset: resolved_span.line.max(1),
                    attr_span: c_attr.span,
                }));
            }
        }

        Ok(None)
    }

    fn emit_mermaid_compiler_diagnostics(
        &mut self,
        report: &CompileReport,
        origin: &MermaidSourceOrigin,
    ) {
        for d in &report.diagnostics {
            if d.severity == MmSeverity::Info {
                continue;
            }
            let (code, is_error) =
                if d.code == mm_codes::UNSUPPORTED_TYPE || d.aether_code() == Some("AE3003") {
                    (DiagnosticCode::UnsupportedMermaidDiagramType, false)
                } else {
                    (DiagnosticCode::MarkdownMermaidSyntaxError, d.is_error())
                };
            let span = if origin.is_external_mmd {
                let line = (d.line.max(1)) as usize;
                let col = (d.column.max(1)) as usize;
                let snippet =
                    origin.code.lines().nth(line.saturating_sub(1)).unwrap_or("").to_string();
                SourceSpan { line, column: col, offset: 0, length: 1, snippet }
            } else {
                let base = self.resolve_source_span(
                    origin.attr_span.start as usize,
                    origin.attr_span.end.saturating_sub(origin.attr_span.start) as usize,
                );
                let line = if d.line > 1 {
                    origin.jsx_line_offset.saturating_add((d.line.saturating_sub(1)) as usize)
                } else {
                    base.line
                };
                SourceSpan { line, ..base }
            };
            let mut diag = if is_error {
                AetherDiagnostic::error_code(code, d.message.clone(), origin.diag_file.clone())
            } else {
                AetherDiagnostic::warning_code(code, d.message.clone(), origin.diag_file.clone())
            }
            .with_span(span)
            .with_explanation(format!(
                "Mermaid-Live compiler reported `{}` while validating `<MermaidLive>`.",
                d.code
            ));
            if let Some(ref fix) = d.suggested_fix {
                diag = diag.with_suggested_fix(fix.clone());
            }
            self.sink.push(diag);
        }
    }

    fn classify_tier3_prop(
        &self,
        node: UINodeView<'_>,
        has_static_source: bool,
    ) -> Option<&'static str> {
        if !has_static_source || has_state_binding_key(node, "code") {
            return Some("code");
        }
        if prop_bool(node, "editable") || has_state_binding_key(node, "editable") {
            return Some("editable");
        }
        if prop_bool(node, "panZoom") || has_state_binding_key(node, "panZoom") {
            return Some("panZoom");
        }
        if prop_bool(node, "streaming") || has_state_binding_key(node, "streaming") {
            return Some("streaming");
        }
        if has_state_binding_key(node, "theme") {
            return Some("theme");
        }
        if has_state_binding_key(node, "showSource") {
            return Some("showSource");
        }
        if has_state_binding_key(node, "rtl") {
            return Some("rtl");
        }
        None
    }

    pub(super) fn lower_mermaid_live_node(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        let policy = self.mermaid_client_compiler_policy();
        let origin_opt = match self.extract_mermaid_source(elem, node) {
            Ok(v) => v,
            Err(()) => {
                init_fallback_pre(node, "");
                return;
            }
        };

        let mut tier3_prop = self.classify_tier3_prop(node.as_view(), origin_opt.is_some());
        let theme = {
            let t = prop_string(node.as_view(), "theme");
            if t.is_empty() {
                "auto".to_string()
            } else {
                t
            }
        };
        let rtl = prop_bool(node.as_view(), "rtl");
        let show_source = prop_bool(node.as_view(), "showSource");
        let has_click_handler = node
            .actions()
            .iter()
            .any(|a| matches!(a.trigger().as_bytes(), b"onNodeClick" | b"onTap"));

        let mut compiled_svg = layout_rust_proto::SvgElement::new();
        let mut compiled_hits: Vec<OwnedHit> = Vec::new();
        let mut compiled_report: Option<CompileReport> = None;
        let mut effective_source = String::new();

        if let Some(ref origin) = origin_opt {
            effective_source =
                if rtl { mirror_mermaid_direction(&origin.code) } else { origin.code.clone() };
            let palette = resolve_mermaid_palette(&theme, &effective_source);
            let opts = MmOpts {
                theme: &theme,
                palette: Some(palette),
                limits: MmLimits::DEFAULT,
                streaming: prop_bool(node.as_view(), "streaming"),
            };
            let report = {
                let mut sink =
                    ProtoHitSvgSink { svg: &mut compiled_svg.as_mut(), hits: Vec::new() };
                let r = compile_mermaid(&mut sink, &effective_source, &opts);
                compiled_hits = sink.hits;
                r
            };
            self.emit_mermaid_compiler_diagnostics(&report, origin);
            if tier3_prop.is_none()
                && has_click_handler
                && compiled_hits.len() > MAX_TIER1_HIT_REGIONS
                && policy != ClientCompilerPolicy::Disabled
            {
                tier3_prop = Some("onNodeClick");
            }
            compiled_report = Some(report);
        }

        if let Some(prop_name) = tier3_prop {
            if policy == ClientCompilerPolicy::Disabled {
                self.push_mermaid_error(
                    format!(
                        "`<MermaidLive>` prop `{prop_name}` requires the Tier-3 client compiler, which is disabled (`client_compiler: \"disabled\"` in `aether_app_config.json`)."
                    ),
                    "With `client_compiler` set to `\"disabled\"`, every `<MermaidLive>` diagram must lower to static `NodeType::Svg` at build time.",
                    "Pass static `code` or `src` without `editable`, `panZoom`, or `streaming`, or set `\"client_compiler\": \"auto\"` in `aether_app_config.json`.",
                    elem.opening_element.span,
                );
                init_fallback_pre(node, &effective_source);
                return;
            }
            if let (Some(origin), Some(report)) = (&origin_opt, &compiled_report) {
                let mut lit = LiteralValue::new();
                lit.set_string_value(&origin.code);
                node.component_props_mut().insert("code", lit);
                node.component_props_mut().remove("src");
                let has_fallback_child =
                    node.children().iter().any(|c| c.r#type() == NodeType::Fallback);
                if report.drawn && !has_fallback_child {
                    let header_word = mermaid_header_word(&effective_source);
                    let label = format!("{header_word} diagram");
                    let w = report.width;
                    let h = report.height;
                    let svg_copy = compiled_svg;
                    self.emit(&mut super::tree::Parent::Node(node), |cx, fb| {
                        fb.set_type(NodeType::Fallback);
                        cx.emit(&mut super::tree::Parent::Node(fb), |cx2, svg_child| {
                            cx2.assign_next_node_id(svg_child);
                            svg_child.set_type(NodeType::Svg);
                            add_class_once(svg_child, "ae-mermaid-svg");
                            svg_child.set_svg_element(svg_copy);
                            svg_child.layout_style_mut().set_width(dp_val(w));
                            svg_child.layout_style_mut().set_height(dp_val(h));
                            svg_child.layout_style_mut().set_max_width(pct_val(100.0));
                            svg_child.set_a11y_role("img");
                            svg_child.set_a11y_label(&label);
                        });
                        cx.assign_next_node_id(fb);
                    });
                }
            }
            return;
        }

        let Some(report) = compiled_report else {
            init_fallback_pre(node, "");
            return;
        };
        if !report.drawn {
            init_fallback_pre(node, &effective_source);
            return;
        }

        self.finish_tier1_mermaid_svg(
            node,
            &effective_source,
            origin_opt.as_ref().map_or(effective_source.as_str(), |o| o.code.as_str()),
            compiled_svg,
            &compiled_hits,
            report.width,
            report.height,
            show_source,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_tier1_mermaid_svg(
        &mut self,
        node: &mut UINodeMut<'_>,
        rendered_source: &str,
        raw_source: &str,
        mut compiled_svg: layout_rust_proto::SvgElement,
        hits: &[OwnedHit],
        width: f32,
        height: f32,
        show_source: bool,
    ) {
        node.set_custom_type("");
        node.component_props_mut().clear();
        node.children_mut().clear();

        let mut rewritten_actions = Vec::new();
        for act in node.actions().iter() {
            let trig = act.trigger().to_str().unwrap_or("");
            if matches!(trig, "onRender" | "onError") {
                continue;
            }
            let mut copy = act.to_owned();
            if trig == "onNodeClick" {
                copy.set_trigger(TRIGGER_TAP);
            }
            rewritten_actions.push(copy);
        }
        node.actions_mut().clear();

        let has_tap =
            rewritten_actions.iter().any(|a| a.trigger().as_bytes() == TRIGGER_TAP.as_bytes());
        if has_tap && !hits.is_empty() {
            populate_hit_regions(&mut compiled_svg.as_mut(), hits);
        }

        let header_word = mermaid_header_word(rendered_source);
        let default_label = format!("{header_word} diagram");
        let existing_label = node.a11y_label().to_str().unwrap_or("").to_string();
        let final_label = if existing_label.is_empty() { default_label } else { existing_label };
        let final_role = if has_tap && !hits.is_empty() { "group" } else { "img" };

        if !show_source {
            node.set_type(NodeType::Svg);
            add_class_once(node, "ae-mermaid-svg");
            node.set_svg_element(compiled_svg);
            for act in rewritten_actions {
                node.actions_mut().push(act);
            }
            if !node.layout_style().has_width() {
                node.layout_style_mut().set_width(dp_val(width));
            }
            if !node.layout_style().has_height() {
                node.layout_style_mut().set_height(dp_val(height));
            }
            if !node.layout_style().has_max_width() {
                node.layout_style_mut().set_max_width(pct_val(100.0));
            }
            if node.a11y_role().is_empty() {
                node.set_a11y_role(final_role);
            }
            node.set_a11y_label(&final_label);
            return;
        }

        let base_id = node.id().to_str().unwrap_or("mm").to_string();
        let state_key = format!("__ae_mm_src_{}", sanitize_state_suffix(&base_id));
        self.state.initial.insert(state_key.clone(), serde_json::Value::Bool(false));

        node.set_type(NodeType::Stack);
        node.layout_style_mut().set_direction(StackDirection::Vertical);
        if !node.layout_style().has_gap() {
            node.layout_style_mut().set_gap(dp_val(8.0));
        }
        add_class_once(node, "ae-mermaid-live-card");

        self.emit(&mut super::tree::Parent::Node(node), |cx, bar| {
            cx.assign_next_node_id(bar);
            bar.set_type(NodeType::Stack);
            bar.layout_style_mut().set_direction(StackDirection::Horizontal);
            bar.layout_style_mut().set_gap(dp_val(8.0));
            bar.set_a11y_role("tablist");
            for (label, target_val) in [("Diagram", false), ("Source", true)] {
                cx.emit(&mut super::tree::Parent::Node(bar), |cx_btn, btn| {
                    cx_btn.assign_next_node_id(btn);
                    btn.set_type(NodeType::Button);
                    btn.set_text_value(label);
                    add_class_once(btn, CLASS_BUTTON);
                    add_class_once(btn, CLASS_BUTTON_OUTLINE);
                    let mut actions = btn.actions_mut();
                    let mut act = actions.push_default();
                    act.set_trigger(TRIGGER_TAP);
                    let mut cmds = act.commands_mut();
                    let mut cmd = cmds.push_default();
                    cmd.set_type(CommandType::SetState);
                    cmd.set_state_params_mut().set_key(&state_key);
                    cmd.set_state_params_mut().value_mut().set_bool_value(target_val);
                });
            }
        });

        self.emit(&mut super::tree::Parent::Node(node), |cx, svg_child| {
            cx.assign_next_node_id(svg_child);
            svg_child.set_type(NodeType::Svg);
            add_class_once(svg_child, "ae-mermaid-svg");
            svg_child.set_svg_element(compiled_svg);
            for act in rewritten_actions {
                svg_child.actions_mut().push(act);
            }
            svg_child.layout_style_mut().set_width(dp_val(width));
            svg_child.layout_style_mut().set_height(dp_val(height));
            svg_child.layout_style_mut().set_max_width(pct_val(100.0));
            svg_child.set_a11y_role(final_role);
            svg_child.set_a11y_label(&final_label);
            super::element::guard_node(svg_child, cel_not(ident_expr(&state_key)));
        });

        let trimmed_raw = raw_source.trim().to_string();
        self.emit(&mut super::tree::Parent::Node(node), |cx, pre_child| {
            cx.assign_next_node_id(pre_child);
            init_fallback_pre(pre_child, &trimmed_raw);
            super::element::guard_node(pre_child, ident_expr(&state_key));
        });
    }
}
