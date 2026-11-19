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

//! Statically lowers Flutter `CustomPaint` + `CustomPainter` (`void paint(Canvas canvas, Size
//! size)`) into declarative `<svg viewBox="0 0 W H">` vector elements (`<line>`, `<rect>`,
//! `<circle>`, `<ellipse>`, `<path>`), falling back to `<canvas>` when no painter AST is present.

use crate::ast::{ClassDecl, DartCode, WidgetNode};
use crate::expr::const_fold::fold_dart_color;
use crate::expr::lower_dart_expr;
use crate::lower::state_class::SetterContext;
use crate::lower::styles::{
    eval_simple_const_float, extract_until_closing_paren, split_comma_top_level,
};
use crate::lower::widgets::{
    format_element_attrs, lower_ui_expr_to_tsx, substitute_dart_identifiers,
};
use crate::lower::wrapper_fold::{
    is_percent_dimension, normalize_axis_dimension, normalize_dimension, FoldedWrapperProps,
};
use crate::syntax::{Node, SourceFile};
use crate::workspace::DartWorkspace;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub(crate) struct LoweredPaint {
    pub(crate) color_tsx: String,
    pub(crate) is_stroke: bool,
    pub(crate) stroke_width_tsx: String,
    pub(crate) stroke_cap: Option<String>,
    pub(crate) stroke_join: Option<String>,
}

impl LoweredPaint {
    fn new_default() -> Self {
        Self {
            color_tsx: "'#000000'".to_string(),
            is_stroke: false,
            stroke_width_tsx: "1".to_string(),
            stroke_cap: None,
            stroke_join: None,
        }
    }

    fn format_svg_paint_attrs(&self) -> String {
        let mut attrs = String::new();
        let fmt_val = |v: &str| -> String {
            let t = v.trim();
            if (t.starts_with('\'') && t.ends_with('\''))
                || (t.starts_with('"') && t.ends_with('"'))
            {
                format!("\"{}\"", &t[1..t.len() - 1])
            } else {
                format!("{{{t}}}")
            }
        };
        if self.is_stroke {
            attrs.push_str(" fill=\"none\"");
            attrs.push_str(&format!(" stroke={}", fmt_val(&self.color_tsx)));
            attrs.push_str(&format!(" strokeWidth={{{}}}", self.stroke_width_tsx));
            if let Some(cap) = &self.stroke_cap {
                attrs.push_str(&format!(" strokeLinecap=\"{cap}\""));
            }
            if let Some(join) = &self.stroke_join {
                attrs.push_str(&format!(" strokeLinejoin=\"{join}\""));
            }
        } else {
            attrs.push_str(&format!(" fill={}", fmt_val(&self.color_tsx)));
        }
        attrs
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LoweredRect {
    pub(crate) x: String,
    pub(crate) y: String,
    pub(crate) w: String,
    pub(crate) h: String,
    pub(crate) rx: Option<String>,
}

/// Lowers a `CustomPaint(size:, painter:, foregroundPainter:, child:)` widget into `<svg>`
/// (wrapped in `<ZStack>` when `child` or both painters are present).
pub fn lower_custom_paint_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    let (w_raw, h_raw) = extract_custom_paint_size(node, folded);
    let w_num = eval_simple_const_float(&w_raw);
    let h_num = eval_simple_const_float(&h_raw);
    let vb_w = w_num.clone().unwrap_or_else(|| "100".to_string());
    let vb_h = h_num.clone().unwrap_or_else(|| "100".to_string());
    // A `<canvas>` needs its pixel size: a `LayoutBuilder` constraint keeps reading as the
    // viewport's. The style box takes the parent-relative size Flutter gives it.
    let w_tsx = w_num.clone().unwrap_or_else(|| normalize_dimension(&w_raw));
    let h_tsx = h_num.clone().unwrap_or_else(|| normalize_dimension(&h_raw));
    let w_box = w_num.unwrap_or_else(|| normalize_axis_dimension(&w_raw, false));
    let h_box = h_num.unwrap_or_else(|| normalize_axis_dimension(&h_raw, true));

    if folded.get_style("width").is_none() && node.named_args.contains_key("size") {
        folded.set_style("width", w_box.clone());
    }
    if folded.get_style("height").is_none() && node.named_args.contains_key("size") {
        folded.set_style("height", h_box.clone());
    }
    // An `<svg>`'s `width` / `height` attributes are its size when no style sets one; a
    // parent-relative size lives only in its style (the `viewBox` scales the drawing).
    let svg_size_attrs = {
        let mut s = String::new();
        if !is_percent_dimension(&w_box) {
            s.push_str(&format!(" width={{{w_tsx}}}"));
        }
        if !is_percent_dimension(&h_box) {
            s.push_str(&format!(" height={{{h_tsx}}}"));
        }
        s
    };
    // A layer of a composite `CustomPaint` (absolutely positioned in its `<ZStack>`) fills the
    // stack on a parent-relative axis.
    let svg_layer_style = {
        let mut s = String::from("position: 'absolute', top: 0, left: 0");
        if is_percent_dimension(&w_box) {
            s.push_str(", width: '100%'");
        }
        if is_percent_dimension(&h_box) {
            s.push_str(", height: '100%'");
        }
        s
    };

    // A painter a repeating `AnimationController` drives: an animated `<canvas>`.
    if let Some(p_src) = node.named_args.get("painter") {
        if crate::lower::canvas_js::is_animated_painter(p_src) && node.child_ui.is_none() {
            if let Ok(anim) = crate::lower::canvas_js::compile_animated_painter(
                p_src,
                &setter_ctx.custom_painters,
            ) {
                let attrs = format_element_attrs(folded, ws, setter_ctx);
                return format!(
                    "{pad}<canvas width={{{w_tsx}}} height={{{h_tsx}}} animate={{true}} targetFps={{{}}} onDraw={{(ctx: any, frame: any) => {{ {} }}}}{attrs} />",
                    anim.target_fps, anim.body
                );
            }
        }
    }

    let bg_elements = node
        .named_args
        .get("painter")
        .and_then(|p_src| compile_painter_invocation(p_src, &vb_w, &vb_h, setter_ctx));
    let fg_elements = node
        .named_args
        .get("foregroundPainter")
        .and_then(|p_src| compile_painter_invocation(p_src, &vb_w, &vb_h, setter_ctx));

    let has_child = node.child_ui.is_some();
    if bg_elements.is_none() && fg_elements.is_none() && !has_child {
        let attrs = format_element_attrs(folded, ws, setter_ctx);
        return format!("{pad}<canvas width={{{w_tsx}}} height={{{h_tsx}}}{attrs} />");
    }

    if !has_child && fg_elements.is_none() {
        let elems = bg_elements.unwrap_or_default();
        let attrs = format_element_attrs(folded, ws, setter_ctx);
        if elems.is_empty() {
            return format!("{pad}<svg viewBox=\"0 0 {vb_w} {vb_h}\"{svg_size_attrs}{attrs} />");
        }
        let inner = elems.into_iter().map(|e| format!("{pad}  {e}")).collect::<Vec<_>>().join("\n");
        return format!(
            "{pad}<svg viewBox=\"0 0 {vb_w} {vb_h}\"{svg_size_attrs}{attrs}>\n{inner}\n{pad}</svg>"
        );
    }

    // Composite `painter` + `child` + `foregroundPainter` inside a `<ZStack>`
    let attrs = format_element_attrs(folded, ws, setter_ctx);
    let mut layers = Vec::new();
    if let Some(bg) = bg_elements {
        let inner = bg.into_iter().map(|e| format!("{pad}    {e}")).collect::<Vec<_>>().join("\n");
        if inner.is_empty() {
            layers.push(format!(
                "{pad}  <svg viewBox=\"0 0 {vb_w} {vb_h}\"{svg_size_attrs} style={{{{{svg_layer_style}}}}} />"
            ));
        } else {
            layers.push(format!(
                "{pad}  <svg viewBox=\"0 0 {vb_w} {vb_h}\"{svg_size_attrs} style={{{{{svg_layer_style}}}}}>\n{inner}\n{pad}  </svg>"
            ));
        }
    }
    if let Some(child_ui) = &node.child_ui {
        layers.push(lower_ui_expr_to_tsx(child_ui, ws, setter_ctx, indent + 1, true));
    }
    if let Some(fg) = fg_elements {
        let inner = fg.into_iter().map(|e| format!("{pad}    {e}")).collect::<Vec<_>>().join("\n");
        if !inner.is_empty() {
            layers.push(format!(
                "{pad}  <svg viewBox=\"0 0 {vb_w} {vb_h}\"{svg_size_attrs} style={{{{{svg_layer_style}}}}}>\n{inner}\n{pad}  </svg>"
            ));
        }
    }

    format!("{pad}<ZStack{attrs}>\n{}\n{pad}</ZStack>", layers.join("\n"))
}

fn extract_custom_paint_size(node: &WidgetNode, folded: &FoldedWrapperProps) -> (String, String) {
    if let Some(sz_raw) = node.named_args.get("size") {
        let expr = sz_raw.expr().without_const();
        let file = sz_raw.file();
        if let Some((callee, args)) = expr.call() {
            if callee.ident() == Some("Size") && args.len() >= 2 {
                let w = file.text(&args[0].range).trim();
                let h = file.text(&args[1].range).trim();
                let w_clean = if w == "double.infinity" { "300" } else { w };
                let h_clean = if h == "double.infinity" { "120" } else { h };
                return (w_clean.to_string(), h_clean.to_string());
            }
            match (callee.qualified(), args.first()) {
                (Some(("Size", "square")), Some(arg)) => {
                    let d = file.text(&arg.range).trim().to_string();
                    return (d.clone(), d);
                }
                (Some(("Size", "fromHeight")), Some(arg)) => {
                    let h = file.text(&arg.range).trim().to_string();
                    let w = folded
                        .get_style("width")
                        .filter(|v| *v != "'100%'")
                        .unwrap_or("300")
                        .to_string();
                    return (w, h);
                }
                (Some(("Size", "fromWidth")), Some(arg)) => {
                    let w = file.text(&arg.range).trim().to_string();
                    let h = folded
                        .get_style("height")
                        .filter(|v| *v != "'100%'")
                        .unwrap_or("120")
                        .to_string();
                    return (w, h);
                }
                _ => {}
            }
        }
    }
    let w = folded.get_style("width").filter(|v| !v.contains('%')).unwrap_or("100").to_string();
    let h = folded.get_style("height").filter(|v| !v.contains('%')).unwrap_or("100").to_string();
    (w, h)
}

fn compile_painter_invocation(
    painter: &DartCode,
    vb_w: &str,
    vb_h: &str,
    setter_ctx: &SetterContext,
) -> Option<Vec<String>> {
    if painter.is_empty() || painter == "null" {
        return None;
    }
    let node = painter.expr().without_const();
    let (callee, args) = node.call()?;
    let cls_name = callee.ident()?;
    let painter_cls = setter_ctx.custom_painters.get(cls_name)?;
    let bindings = bind_painter_constructor_args(painter_cls, args, painter.file());

    compile_painter_class_to_svg(painter_cls, &bindings, vb_w, vb_h)
}

pub(crate) fn bind_painter_constructor_args(
    cls: &ClassDecl,
    args: &[Node],
    file: &SourceFile,
) -> BTreeMap<String, String> {
    let mut bindings = BTreeMap::new();
    for f in &cls.fields {
        if f.is_static_const {
            if let Some(init) = &f.initial_value {
                bindings.insert(f.name.clone(), format!("({init})"));
            }
        }
    }
    let instance_fields: Vec<&crate::ast::FieldDecl> =
        cls.fields.iter().filter(|f| !f.is_static_const).collect();
    let mut pos_idx = 0usize;
    for arg in args {
        if let Some((k, v)) = arg.named() {
            let val = file.text(&v.range).trim();
            bindings.insert(k.to_string(), format!("({val})"));
        } else {
            let val = file.text(&arg.range).trim();
            if !val.is_empty() {
                if let Some(field) = instance_fields.get(pos_idx) {
                    bindings.insert(field.name.clone(), format!("({val})"));
                }
                pos_idx += 1;
            }
        }
    }
    for f in instance_fields {
        if !bindings.contains_key(&f.name) {
            let def =
                f.initial_value.as_ref().map(|v| v.to_string()).unwrap_or_else(|| "0".to_string());
            bindings.insert(f.name.clone(), format!("({def})"));
        }
    }
    bindings
}

fn compile_painter_class_to_svg(
    cls: &ClassDecl,
    ctor_bindings: &BTreeMap<String, String>,
    vb_w: &str,
    vb_h: &str,
) -> Option<Vec<String>> {
    let paint_method = cls.methods.iter().find(|m| m.name == "paint")?;
    let (canvas_param, size_param) = extract_paint_param_names(&paint_method.params_source);

    let raw_body = paint_method.body_source.as_str().trim();
    let inner = raw_body.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(raw_body);

    // Substitute constructor fields first
    let mut body = substitute_dart_identifiers(inner, ctor_bindings);
    // `Tween(begin: b, end: e).animate(controller)` arguments (desugared to
    // `AnimatedValue(...)` by `idioms.rs`): the shape attribute that reads one animates.
    let animated = take_animated_values(&mut body);
    // Replace `size.width`, `size.height`, `size.shortestSide`, `size.center(Offset.zero)`
    body = body
        .replace(
            &format!("{size_param}.center(Offset.zero)"),
            &format!("Offset(({vb_w}) / 2, ({vb_h}) / 2)"),
        )
        .replace(&format!("{size_param}.shortestSide"), &format!("math.min({vb_w}, {vb_h})"))
        .replace(&format!("{size_param}.width"), &format!("({vb_w})"))
        .replace(&format!("{size_param}.height"), &format!("({vb_h})"));

    let mut paints: BTreeMap<String, LoweredPaint> = BTreeMap::new();
    let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut scalar_locals: BTreeMap<String, String> = BTreeMap::new();
    let mut svg_elements: Vec<String> = Vec::new();

    lower_paint_statements(
        &body,
        &canvas_param,
        &mut paints,
        &mut paths,
        &mut scalar_locals,
        &mut svg_elements,
        None,
    );

    if !animated.is_empty() {
        svg_elements =
            svg_elements.into_iter().map(|e| attach_svg_animations(&e, &animated)).collect();
    }
    Some(svg_elements)
}

/// One `AnimatedValue(begin:, end:, durationMs:, reverse:)` read in a paint body.
#[derive(Clone, Debug, PartialEq)]
struct SvgAnimation {
    marker: String,
    begin: String,
    end: String,
    duration_ms: f64,
    reverse: bool,
}

/// Replaces each `(AnimatedValue(...)).value` in `body` with a marker
/// identifier and returns what each marker animates.
fn take_animated_values(body: &mut String) -> Vec<SvgAnimation> {
    let mut out = Vec::new();
    let needle = "(AnimatedValue(";
    while let Some(p) = body.find(needle) {
        let args_start = p + needle.len();
        let args = extract_until_closing_paren(&body[args_start..]);
        let after = args_start + args.len() + 2;
        let mut anim = SvgAnimation {
            marker: format!("__ae_anim_{}", out.len()),
            begin: "0".to_string(),
            end: "1".to_string(),
            duration_ms: 1000.0,
            reverse: false,
        };
        for part in split_comma_top_level(&args) {
            match part.split_once(':').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("begin", v)) => anim.begin = v.to_string(),
                Some(("end", v)) => anim.end = v.to_string(),
                Some(("durationMs", v)) => anim.duration_ms = v.parse().unwrap_or(1000.0),
                Some(("reverse", v)) => anim.reverse = v == "true",
                _ => {}
            }
        }
        let consumed = if body[after.min(body.len())..].starts_with(".value") { 6 } else { 0 };
        body.replace_range(p..after + consumed, &anim.marker);
        out.push(anim);
    }
    out
}

/// `<circle ... r={__ae_anim_0} ... />` -> `<circle ... r={8} ...><animate
/// attributeName="r" values="8;22;8" dur="1.5s" repeatCount="indefinite" /></circle>`:
/// the attribute starts at `begin` and runs to `end` (and back, for a reversing
/// controller) once per cycle, forever. A marker inside a larger expression has no
/// `values` list to animate and keeps its `begin`.
fn attach_svg_animations(elem: &str, anims: &[SvgAnimation]) -> String {
    let mut out = elem.to_string();
    let mut children = Vec::new();
    for a in anims {
        for pattern in [format!("={{{}}}", a.marker), format!("={{({})}}", a.marker)] {
            if let Some(p) = out.find(&pattern) {
                let attr_start = out[..p].rfind(' ').map_or(0, |s| s + 1);
                let attr = out[attr_start..p].to_string();
                out.replace_range(p..p + pattern.len(), &format!("={{{}}}", a.begin));
                let values = if a.reverse {
                    format!("{};{};{}", a.begin, a.end, a.begin)
                } else {
                    format!("{};{}", a.begin, a.end)
                };
                let cycle_ms = if a.reverse { a.duration_ms * 2.0 } else { a.duration_ms };
                let dur = if (cycle_ms / 100.0).fract() == 0.0 {
                    format!("{}s", cycle_ms / 1000.0)
                } else {
                    format!("{cycle_ms}ms")
                };
                children.push(format!(
                    "<animate attributeName=\"{attr}\" values=\"{values}\" dur=\"{dur}\" repeatCount=\"indefinite\" />"
                ));
            }
        }
        out = out.replace(&a.marker, &a.begin);
    }
    if children.is_empty() {
        return out;
    }
    let Some(tag_end) = out.find(' ') else { return out };
    let tag = out[1..tag_end].to_string();
    match out.strip_suffix(" />") {
        Some(open) => format!("{open}>{}</{tag}>", children.join("")),
        None => out,
    }
}

pub(crate) fn extract_paint_param_names(params_src: &str) -> (String, String) {
    let inner = params_src.trim().trim_start_matches('(').trim_end_matches(')');
    let parts = split_comma_top_level(inner);
    let canvas_name =
        parts.first().and_then(|p| p.split_whitespace().last()).unwrap_or("canvas").to_string();
    let size_name =
        parts.get(1).and_then(|p| p.split_whitespace().last()).unwrap_or("size").to_string();
    (canvas_name, size_name)
}

fn lower_paint_statements(
    block: &str,
    canvas_param: &str,
    paints: &mut BTreeMap<String, LoweredPaint>,
    paths: &mut BTreeMap<String, Vec<String>>,
    locals: &mut BTreeMap<String, String>,
    svg_out: &mut Vec<String>,
    cond_guard: Option<&str>,
) {
    for raw_stmt in split_paint_top_statements(block) {
        let stmt = raw_stmt.trim();
        if stmt.is_empty() {
            continue;
        }

        // 1. Handle `for (...) { ... }` loops
        if stmt.starts_with("for") && stmt[3..].trim_start().starts_with('(') {
            if try_unroll_or_lower_for_loop(
                stmt,
                canvas_param,
                paints,
                paths,
                locals,
                svg_out,
                cond_guard,
            ) {
                continue;
            }
        }

        // 2. Handle `if (cond) { ... } [else { ... }]`
        if stmt.starts_with("if") && stmt[2..].trim_start().starts_with('(') {
            if try_lower_paint_if_else(
                stmt,
                canvas_param,
                paints,
                paths,
                locals,
                svg_out,
                cond_guard,
            ) {
                continue;
            }
        }

        let sub_stmt = substitute_dart_identifiers(stmt, locals);
        let clean = sub_stmt.trim().trim_end_matches(';').trim();

        // 3. Local `Paint` or `Path` or scalar variable declaration
        if let Some((var_name, rhs)) = try_split_local_decl(clean) {
            let rhs_trim = rhs.trim();
            if rhs_trim.starts_with("Paint(") {
                paints.insert(var_name, parse_paint_expr(rhs_trim));
                continue;
            }
            if rhs_trim.starts_with("Path(") {
                let mut segs = Vec::new();
                apply_path_cascades(rhs_trim, &mut segs);
                paths.insert(var_name, segs);
                continue;
            }
            locals.insert(var_name, format!("({rhs_trim})"));
            continue;
        }

        // 4. Property mutation on an existing `Paint` variable (`paint.color = ...`)
        if let Some((recv, prop, rhs)) = try_split_prop_assignment(clean) {
            if let Some(p_entry) = paints.get_mut(&recv) {
                apply_paint_prop(p_entry, &prop, &rhs);
                continue;
            }
        }
        // Cascade mutation on existing `Paint` or `Path` (`paint..color = ...`)
        if let Some(cascade_pos) = clean.find("..") {
            let recv = clean[..cascade_pos].trim();
            if let Some(p_entry) = paints.get_mut(recv) {
                apply_paint_cascades(&clean[cascade_pos..], p_entry);
                continue;
            }
            if let Some(path_segs) = paths.get_mut(recv) {
                apply_path_cascades(&clean[cascade_pos..], path_segs);
                continue;
            }
        }

        // 5. Method call on a `Path` variable (`path.moveTo(...)`, `path.lineTo(...)`,
        //    `path.close()`)
        if let Some((recv, method, args_str)) = try_split_method_call(clean) {
            if let Some(path_segs) = paths.get_mut(&recv) {
                apply_path_method(path_segs, &method, &args_str);
                continue;
            }
            if recv == canvas_param {
                if let Some(mut elem) = lower_canvas_draw_call(&method, &args_str, paints, paths) {
                    if let Some(cond) = cond_guard {
                        elem = inject_cond_opacity(&elem, cond);
                    }
                    svg_out.push(elem);
                }
            }
        }
    }
}

fn try_unroll_or_lower_for_loop(
    stmt: &str,
    canvas_param: &str,
    paints: &mut BTreeMap<String, LoweredPaint>,
    paths: &mut BTreeMap<String, Vec<String>>,
    locals: &mut BTreeMap<String, String>,
    svg_out: &mut Vec<String>,
    cond_guard: Option<&str>,
) -> bool {
    let after_for = stmt[3..].trim_start();
    let header_inner = extract_until_closing_paren(&after_for[1..]);
    let after_paren_idx = stmt.find('(').unwrap() + 1 + header_inner.len() + 1;
    let body_part = stmt[after_paren_idx..].trim();
    let body_inner =
        body_part.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(body_part);

    let semi_parts: Vec<&str> = header_inner.split(';').collect();
    if semi_parts.len() != 3 {
        return false;
    }
    let init = semi_parts[0].trim();
    let cond = semi_parts[1].trim();
    let Some((lhs_decl, start_str)) = init.split_once('=') else {
        return false;
    };
    let loop_var = lhs_decl.split_whitespace().last().unwrap_or("i").trim();
    let sub_start = substitute_dart_identifiers(start_str.trim(), locals);
    let Ok(start_val) = eval_simple_const_float(&sub_start).unwrap_or(sub_start).parse::<i64>()
    else {
        return false;
    };

    let (bound_raw, inclusive) = if let Some((_, rhs)) = cond.split_once("<=") {
        (rhs.trim(), true)
    } else if let Some((_, rhs)) = cond.split_once('<') {
        (rhs.trim(), false)
    } else {
        return false;
    };
    let sub_bound = substitute_dart_identifiers(bound_raw, locals);

    let static_list_elems = bound_raw
        .trim()
        .strip_suffix(".length")
        .and_then(|v| locals.get(v.trim()))
        .and_then(|val| try_extract_static_list_elements(val))
        .or_else(|| {
            sub_bound.trim().strip_suffix(".length").and_then(try_extract_static_list_elements)
        });
    let list_var_name = bound_raw.trim().strip_suffix(".length").map(str::trim);

    let resolved_bound_val = eval_simple_const_float(&sub_bound)
        .unwrap_or_else(|| sub_bound.clone())
        .parse::<i64>()
        .ok()
        .or_else(|| static_list_elems.as_ref().map(|elems| elems.len() as i64));

    if let Some(bound_val) = resolved_bound_val {
        let end_excl = if inclusive { bound_val + 1 } else { bound_val };
        let count = (end_excl - start_val).clamp(0, 128);
        for k in 0..count {
            let iter_val = start_val + k;
            let mut iter_locals = locals.clone();
            if let Some(lv) = list_var_name {
                iter_locals.remove(lv);
            }
            iter_locals.insert(loop_var.to_string(), iter_val.to_string());
            let mut iter_body = body_inner.to_string();
            if let (Some(lv), Some(elems)) = (list_var_name, &static_list_elems) {
                if let Some(elem_k) = elems.get(iter_val as usize) {
                    if let Some((dx, dy)) = parse_offset_expr(elem_k) {
                        iter_body = iter_body
                            .replace(&format!("{lv}[{loop_var}].dx"), &format!("({dx})"))
                            .replace(&format!("{lv}[{iter_val}].dx"), &format!("({dx})"))
                            .replace(&format!("{lv}[{loop_var}].dy"), &format!("({dy})"))
                            .replace(&format!("{lv}[{iter_val}].dy"), &format!("({dy})"));
                    }
                    iter_body = iter_body
                        .replace(&format!("{lv}[{loop_var}]"), &format!("({elem_k})"))
                        .replace(&format!("{lv}[{iter_val}]"), &format!("({elem_k})"));
                }
            }
            lower_paint_statements(
                &iter_body,
                canvas_param,
                paints,
                paths,
                &mut iter_locals,
                svg_out,
                cond_guard,
            );
        }
        return true;
    }

    // Dynamic `for (int i = 0; i < list.length; i++)` building `Path` variables (e.g. sparkline)
    let bound_clean = strip_balanced_outer_parens(&sub_bound);
    if let Some(raw_list_expr) = bound_clean.strip_suffix(".length") {
        let list_expr = strip_balanced_outer_parens(raw_list_expr);
        let mut iter_locals = locals.clone();
        iter_locals.remove(loop_var);
        for raw_stmt in split_paint_top_statements(body_inner) {
            let sub_stmt = substitute_dart_identifiers(raw_stmt.trim(), &iter_locals);
            let clean = sub_stmt.trim().trim_end_matches(';').trim();
            if let Some((var_name, rhs)) = try_split_local_decl(clean) {
                let rhs_trim = rhs.trim();
                if !rhs_trim.starts_with("Paint(") && !rhs_trim.starts_with("Path(") {
                    iter_locals.insert(var_name, format!("({rhs_trim})"));
                }
            }
        }
        let list_tsx = lower_dart_expr(list_expr);
        let mut matched_any = false;
        for (path_name, path_segs) in paths.iter_mut() {
            if body_inner.contains(&format!("{path_name}.lineTo("))
                || body_inner.contains(&format!("{path_name}.moveTo("))
            {
                if let Some(lt_idx) = body_inner.find(&format!("{path_name}.lineTo(")) {
                    let after_lt = &body_inner[lt_idx + path_name.len() + ".lineTo(".len()..];
                    let args_inner = extract_until_closing_paren(after_lt);
                    let xy = split_comma_top_level(&args_inner);
                    if xy.len() >= 2 {
                        let x_sub = substitute_dart_identifiers(xy[0].trim(), &iter_locals);
                        let y_sub = substitute_dart_identifiers(xy[1].trim(), &iter_locals);
                        let x_tsx = lower_dart_expr(&x_sub);
                        let y_tsx = lower_dart_expr(&y_sub);
                        let dyn_d = format!(
                            "DYNAMIC_MAP:{list_tsx}@@@({loop_var}) => `${{{loop_var} === 0 ? 'M' : 'L'}} ${{{x_tsx}}} ${{{y_tsx}}}`"
                        );
                        path_segs.push(dyn_d);
                        matched_any = true;
                    }
                }
            }
        }
        if matched_any {
            return true;
        }
    }

    false
}

fn try_extract_static_list_elements(raw: &str) -> Option<Vec<String>> {
    let trimmed = strip_balanced_outer_parens(raw).trim_start_matches("const ").trim();
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let elems: Vec<String> = split_comma_top_level(inner)
        .into_iter()
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .collect();
    Some(elems)
}

fn eval_static_paint_bool(cond_sub: &str) -> Option<bool> {
    let trimmed = strip_balanced_outer_parens(cond_sub);
    for (op, is_eq) in [("==", true), ("!=", false)] {
        if let Some((lhs, rhs)) = trimmed.split_once(op) {
            if !lhs.contains(['=', '<', '>', '&', '|']) && !rhs.contains(['=', '<', '>', '&', '|'])
            {
                let l_val = eval_simple_const_float(lhs.trim())
                    .unwrap_or_else(|| lhs.trim().to_string())
                    .parse::<f64>()
                    .ok()?;
                let r_val = eval_simple_const_float(rhs.trim())
                    .unwrap_or_else(|| rhs.trim().to_string())
                    .parse::<f64>()
                    .ok()?;
                let eq = (l_val - r_val).abs() < 1e-9;
                return Some(if is_eq { eq } else { !eq });
            }
        }
    }
    None
}

fn try_lower_paint_if_else(
    stmt: &str,
    canvas_param: &str,
    paints: &mut BTreeMap<String, LoweredPaint>,
    paths: &mut BTreeMap<String, Vec<String>>,
    locals: &mut BTreeMap<String, String>,
    svg_out: &mut Vec<String>,
    outer_guard: Option<&str>,
) -> bool {
    let after_if = stmt[2..].trim_start();
    let cond_raw = extract_until_closing_paren(&after_if[1..]);
    let cond_sub = substitute_dart_identifiers(&cond_raw, locals);
    let cond_tsx = lower_dart_expr(&cond_sub);
    let after_cond_idx = stmt.find('(').unwrap() + 1 + cond_raw.len() + 1;
    let rest = stmt[after_cond_idx..].trim();
    if !rest.starts_with('{') {
        return false;
    }
    let then_inner = extract_until_closing_brace(&rest[1..]);
    let after_then = rest[1 + then_inner.len() + 1..].trim();

    if let Some(static_cond) = eval_static_paint_bool(&cond_sub) {
        if static_cond {
            lower_paint_statements(
                &then_inner,
                canvas_param,
                paints,
                paths,
                locals,
                svg_out,
                outer_guard,
            );
        } else if let Some(after_else) = after_then.strip_prefix("else") {
            let else_rest = after_else.trim();
            if else_rest.starts_with('{') {
                let else_inner = extract_until_closing_brace(&else_rest[1..]);
                lower_paint_statements(
                    &else_inner,
                    canvas_param,
                    paints,
                    paths,
                    locals,
                    svg_out,
                    outer_guard,
                );
            } else if else_rest.starts_with("if") {
                let _ = try_lower_paint_if_else(
                    else_rest,
                    canvas_param,
                    paints,
                    paths,
                    locals,
                    svg_out,
                    outer_guard,
                );
            }
        }
        return true;
    }

    let combined_then = match outer_guard {
        Some(g) => format!("({g}) && ({cond_tsx})"),
        None => cond_tsx.clone(),
    };
    let mut then_locals = locals.clone();
    lower_paint_statements(
        &then_inner,
        canvas_param,
        paints,
        paths,
        &mut then_locals,
        svg_out,
        Some(&combined_then),
    );

    if let Some(after_else) = after_then.strip_prefix("else") {
        let else_rest = after_else.trim();
        let combined_else = match outer_guard {
            Some(g) => format!("({g}) && !({cond_tsx})"),
            None => format!("!({cond_tsx})"),
        };
        if else_rest.starts_with('{') {
            let else_inner = extract_until_closing_brace(&else_rest[1..]);
            let mut else_locals = locals.clone();
            lower_paint_statements(
                &else_inner,
                canvas_param,
                paints,
                paths,
                &mut else_locals,
                svg_out,
                Some(&combined_else),
            );
        } else if else_rest.starts_with("if") {
            let _ = try_lower_paint_if_else(
                else_rest,
                canvas_param,
                paints,
                paths,
                locals,
                svg_out,
                Some(&combined_else),
            );
        }
    }
    true
}

fn inject_cond_opacity(elem: &str, cond_tsx: &str) -> String {
    if let Some(close_pos) = elem.rfind("/>") {
        format!("{} opacity={{({cond_tsx}) ? 1 : 0}} />", elem[..close_pos].trim_end())
    } else {
        elem.to_string()
    }
}

fn lower_canvas_draw_call(
    method: &str,
    args_str: &str,
    paints: &BTreeMap<String, LoweredPaint>,
    paths: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let args = split_comma_top_level(args_str);
    match method {
        "drawLine" if args.len() >= 3 => {
            let (x1, y1) = parse_offset_expr(args[0].trim())?;
            let (x2, y2) = parse_offset_expr(args[1].trim())?;
            let mut paint = resolve_paint_arg(args[2].trim(), paints);
            paint.is_stroke = true;
            let p_attrs = paint.format_svg_paint_attrs();
            Some(format!("<line x1={{{x1}}} y1={{{y1}}} x2={{{x2}}} y2={{{y2}}}{p_attrs} />"))
        }
        "drawCircle" if args.len() >= 3 => {
            let (cx, cy) = parse_offset_expr(args[0].trim())?;
            let r = format_svg_num_expr(args[1].trim());
            let paint = resolve_paint_arg(args[2].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            Some(format!("<circle cx={{{cx}}} cy={{{cy}}} r={{{r}}}{p_attrs} />"))
        }
        "drawRect" if args.len() >= 2 => {
            let rect = parse_rect_expr(args[0].trim())?;
            let paint = resolve_paint_arg(args[1].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            Some(format!(
                "<rect x={{{}}} y={{{}}} width={{{}}} height={{{}}}{p_attrs} />",
                rect.x, rect.y, rect.w, rect.h
            ))
        }
        "drawRRect" if args.len() >= 2 => {
            let rect = parse_rrect_expr(args[0].trim())?;
            let paint = resolve_paint_arg(args[1].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            let rx_part =
                rect.rx.as_ref().map(|r| format!(" rx={{{r}}} ry={{{r}}}")).unwrap_or_default();
            Some(format!(
                "<rect x={{{}}} y={{{}}} width={{{}}} height={{{}}}{rx_part}{p_attrs} />",
                rect.x, rect.y, rect.w, rect.h
            ))
        }
        "drawOval" if args.len() >= 2 => {
            let rect = parse_rect_expr(args[0].trim())?;
            let paint = resolve_paint_arg(args[1].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            let rx = simplify_half(&rect.w);
            let ry = simplify_half(&rect.h);
            let cx = simplify_add(&rect.x, &rx);
            let cy = simplify_add(&rect.y, &ry);
            Some(format!("<ellipse cx={{{cx}}} cy={{{cy}}} rx={{{rx}}} ry={{{ry}}}{p_attrs} />"))
        }
        "drawArc" if args.len() >= 5 => {
            let rect = parse_rect_expr(args[0].trim())?;
            let start_ang = lower_dart_expr(args[1].trim());
            let sweep_ang = lower_dart_expr(args[2].trim());
            let use_center = args[3].trim() == "true";
            let paint = resolve_paint_arg(args[4].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            let rx = simplify_half(&rect.w);
            let ry = simplify_half(&rect.h);
            let cx = simplify_add(&rect.x, &rx);
            let cy = simplify_add(&rect.y, &ry);

            if !use_center && paint.is_stroke {
                // Stroke arc -> SVG circle with reactive `strokeDasharray` & `strokeDashoffset`!
                let circ = format!("(2 * Math.PI * ({rx}))");
                let arc_len =
                    format!("({circ} * Math.min(Math.abs({sweep_ang}) / (2 * Math.PI), 1))");
                let offset = format!("(-{circ} * (({start_ang}) / (2 * Math.PI)))");
                return Some(format!(
                    "<circle cx={{{cx}}} cy={{{cy}}} r={{{rx}}}{p_attrs} strokeDasharray={{`${{{arc_len}}} ${{{circ}}}`}} strokeDashoffset={{{offset}}} />"
                ));
            }
            let x0 = format!("(({cx}) + ({rx}) * Math.cos({start_ang}))");
            let y0 = format!("(({cy}) + ({ry}) * Math.sin({start_ang}))");
            let end_ang = format!("(({start_ang}) + ({sweep_ang}))");
            let x1 = format!("(({cx}) + ({rx}) * Math.cos({end_ang}))");
            let y1 = format!("(({cy}) + ({ry}) * Math.sin({end_ang}))");
            let large_arc = format!("(Math.abs({sweep_ang}) > Math.PI ? 1 : 0)");
            let sweep_flag = format!("(({sweep_ang}) >= 0 ? 1 : 0)");
            let d_expr = if use_center {
                format!(
                    "`M ${{{cx}}} ${{{cy}}} L ${{{x0}}} ${{{y0}}} A ${{{rx}}} ${{{ry}}} 0 ${{{large_arc}}} ${{{sweep_flag}}} ${{{x1}}} ${{{y1}}} Z`"
                )
            } else {
                format!(
                    "`M ${{{x0}}} ${{{y0}}} A ${{{rx}}} ${{{ry}}} 0 ${{{large_arc}}} ${{{sweep_flag}}} ${{{x1}}} ${{{y1}}}`"
                )
            };
            Some(format!("<path d={{{d_expr}}}{p_attrs} />"))
        }
        "drawPath" if args.len() >= 2 => {
            let path_arg = args[0].trim();
            let paint = resolve_paint_arg(args[1].trim(), paints);
            let p_attrs = paint.format_svg_paint_attrs();
            let segs = if let Some(stored) = paths.get(path_arg) {
                stored.clone()
            } else if path_arg.starts_with("Path(") {
                let mut inline_segs = Vec::new();
                apply_path_cascades(path_arg, &mut inline_segs);
                inline_segs
            } else {
                return None;
            };
            if segs.is_empty() {
                return None;
            }
            const INDEX_RANGE_64: &str = "[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63]";
            if segs.len() == 1 && segs[0].starts_with("DYNAMIC_MAP:") {
                let rest = &segs[0]["DYNAMIC_MAP:".len()..];
                if let Some((list_tsx, closure_tsx)) = rest.split_once("@@@") {
                    return Some(format!(
                        "<path d={{{INDEX_RANGE_64}.slice(0, ({list_tsx}).length).map({closure_tsx}).join(' ')}}{p_attrs} />"
                    ));
                }
            }
            let formatted_segs: Vec<String> = segs
                .iter()
                .map(|s| {
                    if let Some(rest) = s.strip_prefix("DYNAMIC_MAP:") {
                        if let Some((list_tsx, closure_tsx)) = rest.split_once("@@@") {
                            return format!(
                                "${{{INDEX_RANGE_64}.slice(0, ({list_tsx}).length).map({closure_tsx}).join(' ')}}"
                            );
                        }
                    }
                    s.clone()
                })
                .collect();
            let has_dynamic = formatted_segs.iter().any(|s| s.contains("${"));
            if has_dynamic {
                Some(format!("<path d={{`{}`}}{p_attrs} />", formatted_segs.join(" ")))
            } else {
                Some(format!("<path d=\"{}\"{p_attrs} />", formatted_segs.join(" ")))
            }
        }
        _ => None,
    }
}

pub(crate) fn resolve_paint_arg(
    raw: &str,
    paints: &BTreeMap<String, LoweredPaint>,
) -> LoweredPaint {
    let trimmed = raw.trim();
    if let Some(p) = paints.get(trimmed) {
        return p.clone();
    }
    if trimmed.starts_with("Paint(") {
        return parse_paint_expr(trimmed);
    }
    LoweredPaint::new_default()
}

pub(crate) fn parse_paint_expr(raw: &str) -> LoweredPaint {
    let mut paint = LoweredPaint::new_default();
    if let Some(idx) = raw.find("..") {
        apply_paint_cascades(&raw[idx..], &mut paint);
    }
    paint
}

pub(crate) fn apply_paint_cascades(cascades: &str, paint: &mut LoweredPaint) {
    for part in split_dart_cascades(cascades) {
        let p = part.trim();
        if let Some((prop, rhs)) = p.split_once('=') {
            apply_paint_prop(paint, prop.trim(), rhs.trim());
        }
    }
}

pub(crate) fn apply_paint_prop(paint: &mut LoweredPaint, prop: &str, rhs: &str) {
    match prop {
        "color" => {
            if let Some(fc) = fold_dart_color(rhs) {
                paint.color_tsx = format!("'{fc}'");
            } else {
                paint.color_tsx = lower_dart_expr(rhs);
            }
        }
        "shader" => {
            if let Some(colors_idx) = rhs.find("colors:") {
                let after = rhs[colors_idx + "colors:".len()..].trim();
                let after = after.strip_prefix("const").map(str::trim).unwrap_or(after);
                if let Some(list_inner) = after.strip_prefix('[') {
                    let first_color =
                        split_comma_top_level(list_inner).into_iter().next().unwrap_or_default();
                    let first_clean = first_color.trim().trim_end_matches(']').trim();
                    if !first_clean.is_empty() {
                        if let Some(fc) = fold_dart_color(first_clean) {
                            paint.color_tsx = format!("'{fc}'");
                        } else {
                            paint.color_tsx = lower_dart_expr(first_clean);
                        }
                    }
                }
            }
        }
        "style" => {
            paint.is_stroke = rhs.contains("stroke");
        }
        "strokeWidth" => {
            paint.stroke_width_tsx = format_svg_num_expr(rhs);
        }
        "strokeCap" => {
            if rhs.contains("round") {
                paint.stroke_cap = Some("round".to_string());
            } else if rhs.contains("square") {
                paint.stroke_cap = Some("square".to_string());
            } else {
                paint.stroke_cap = Some("butt".to_string());
            }
        }
        "strokeJoin" => {
            if rhs.contains("round") {
                paint.stroke_join = Some("round".to_string());
            } else if rhs.contains("bevel") {
                paint.stroke_join = Some("bevel".to_string());
            } else {
                paint.stroke_join = Some("miter".to_string());
            }
        }
        _ => {}
    }
}

fn apply_path_cascades(raw: &str, segs: &mut Vec<String>) {
    let Some(idx) = raw.find("..") else {
        return;
    };
    for part in split_dart_cascades(&raw[idx..]) {
        let p = part.trim();
        if let Some(open_p) = p.find('(') {
            let method = p[..open_p].trim();
            let args = extract_until_closing_paren(&p[open_p + 1..]);
            apply_path_method(segs, method, &args);
        }
    }
}

fn apply_path_method(segs: &mut Vec<String>, method: &str, args_str: &str) {
    let args: Vec<String> = split_comma_top_level(args_str)
        .into_iter()
        .map(|a| format_svg_path_coord(a.trim()))
        .collect();
    match method {
        "moveTo" if args.len() >= 2 => segs.push(format!("M {} {}", args[0], args[1])),
        "lineTo" if args.len() >= 2 => segs.push(format!("L {} {}", args[0], args[1])),
        "relativeMoveTo" if args.len() >= 2 => segs.push(format!("m {} {}", args[0], args[1])),
        "relativeLineTo" if args.len() >= 2 => segs.push(format!("l {} {}", args[0], args[1])),
        "quadraticBezierTo" if args.len() >= 4 => {
            segs.push(format!("Q {} {}, {} {}", args[0], args[1], args[2], args[3]));
        }
        "cubicTo" if args.len() >= 6 => {
            segs.push(format!(
                "C {} {}, {} {}, {} {}",
                args[0], args[1], args[2], args[3], args[4], args[5]
            ));
        }
        "close" => segs.push("Z".to_string()),
        _ => {}
    }
}

fn format_svg_path_coord(raw: &str) -> String {
    if let Some(c) = eval_simple_const_float(raw) {
        c
    } else {
        format!("${{{}}}", lower_dart_expr(raw))
    }
}

fn format_svg_num_expr(raw: &str) -> String {
    eval_simple_const_float(raw).unwrap_or_else(|| lower_dart_expr(raw))
}

fn strip_balanced_outer_parens(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        if !(s.starts_with('(') && s.ends_with(')')) {
            break;
        }
        let bytes = s.as_bytes();
        let mut depth = 0usize;
        let mut wraps_all = true;
        for (i, &b) in bytes.iter().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && i + 1 < bytes.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all && depth == 0 {
            s = s[1..s.len() - 1].trim();
        } else {
            break;
        }
    }
    s
}

pub(crate) fn parse_offset_expr(raw: &str) -> Option<(String, String)> {
    let trimmed = strip_balanced_outer_parens(raw).trim_start_matches("const ").trim();
    if trimmed == "Offset.zero" {
        return Some(("0".to_string(), "0".to_string()));
    }
    if let Some(rest) = trimmed.strip_prefix("Offset(") {
        let inner = extract_until_closing_paren(rest);
        let parts = split_comma_top_level(&inner);
        if parts.len() >= 2 {
            return Some((
                format_svg_num_expr(parts[0].trim()),
                format_svg_num_expr(parts[1].trim()),
            ));
        }
    }
    None
}

pub(crate) fn parse_rect_expr(raw: &str) -> Option<LoweredRect> {
    let trimmed = strip_balanced_outer_parens(raw).trim_start_matches("const ").trim();
    if let Some(rest) = trimmed.strip_prefix("Rect.fromLTWH(") {
        let parts = split_comma_top_level(&extract_until_closing_paren(rest));
        if parts.len() >= 4 {
            return Some(LoweredRect {
                x: format_svg_num_expr(parts[0].trim()),
                y: format_svg_num_expr(parts[1].trim()),
                w: format_svg_num_expr(parts[2].trim()),
                h: format_svg_num_expr(parts[3].trim()),
                rx: None,
            });
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Rect.fromLTRB(") {
        let parts = split_comma_top_level(&extract_until_closing_paren(rest));
        if parts.len() >= 4 {
            let l = format_svg_num_expr(parts[0].trim());
            let t = format_svg_num_expr(parts[1].trim());
            let r = format_svg_num_expr(parts[2].trim());
            let b = format_svg_num_expr(parts[3].trim());
            return Some(LoweredRect {
                w: simplify_sub(&r, &l),
                h: simplify_sub(&b, &t),
                x: l,
                y: t,
                rx: None,
            });
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Rect.fromCircle(") {
        let inner = extract_until_closing_paren(rest);
        let mut center = ("0".to_string(), "0".to_string());
        let mut r = "10".to_string();
        for p in split_comma_top_level(&inner) {
            let pt = p.trim();
            if let Some(c) = pt.strip_prefix("center:") {
                if let Some(off) = parse_offset_expr(c.trim()) {
                    center = off;
                }
            } else if let Some(rad) = pt.strip_prefix("radius:") {
                r = format_svg_num_expr(rad.trim());
            }
        }
        let diam = simplify_mul_two(&r);
        return Some(LoweredRect {
            x: simplify_sub(&center.0, &r),
            y: simplify_sub(&center.1, &r),
            w: diam.clone(),
            h: diam,
            rx: None,
        });
    }
    if let Some(rest) = trimmed.strip_prefix("Rect.fromCenter(") {
        let inner = extract_until_closing_paren(rest);
        let mut center = ("0".to_string(), "0".to_string());
        let mut w = "20".to_string();
        let mut h = "20".to_string();
        for p in split_comma_top_level(&inner) {
            let pt = p.trim();
            if let Some(c) = pt.strip_prefix("center:") {
                if let Some(off) = parse_offset_expr(c.trim()) {
                    center = off;
                }
            } else if let Some(wv) = pt.strip_prefix("width:") {
                w = format_svg_num_expr(wv.trim());
            } else if let Some(hv) = pt.strip_prefix("height:") {
                h = format_svg_num_expr(hv.trim());
            }
        }
        let hw = simplify_half(&w);
        let hh = simplify_half(&h);
        return Some(LoweredRect {
            x: simplify_sub(&center.0, &hw),
            y: simplify_sub(&center.1, &hh),
            w,
            h,
            rx: None,
        });
    }
    None
}

fn parse_rrect_expr(raw: &str) -> Option<LoweredRect> {
    let trimmed = strip_balanced_outer_parens(raw).trim_start_matches("const ").trim();
    if let Some(rest) = trimmed.strip_prefix("RRect.fromRectAndRadius(") {
        let parts = split_comma_top_level(&extract_until_closing_paren(rest));
        if parts.len() >= 2 {
            let mut rect = parse_rect_expr(parts[0].trim())?;
            rect.rx = Some(extract_radius_scalar(parts[1].trim()));
            return Some(rect);
        }
    }
    if let Some(rest) = trimmed.strip_prefix("RRect.fromLTRBR(") {
        let parts = split_comma_top_level(&extract_until_closing_paren(rest));
        if parts.len() >= 5 {
            let l = format_svg_num_expr(parts[0].trim());
            let t = format_svg_num_expr(parts[1].trim());
            let r = format_svg_num_expr(parts[2].trim());
            let b = format_svg_num_expr(parts[3].trim());
            return Some(LoweredRect {
                w: simplify_sub(&r, &l),
                h: simplify_sub(&b, &t),
                x: l,
                y: t,
                rx: Some(extract_radius_scalar(parts[4].trim())),
            });
        }
    }
    None
}

fn extract_radius_scalar(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("const ").trim();
    if let Some(rest) = trimmed.strip_prefix("Radius.circular(") {
        return format_svg_num_expr(extract_until_closing_paren(rest).trim());
    }
    format_svg_num_expr(trimmed)
}

fn simplify_half(a: &str) -> String {
    eval_simple_const_float(&format!("{a} / 2")).unwrap_or_else(|| format!("(({a}) / 2)"))
}

fn simplify_mul_two(a: &str) -> String {
    eval_simple_const_float(&format!("{a} * 2")).unwrap_or_else(|| format!("(({a}) * 2)"))
}

fn simplify_add(a: &str, b: &str) -> String {
    if a == "0" {
        return b.to_string();
    }
    eval_simple_const_float(&format!("{a} + {b}")).unwrap_or_else(|| format!("(({a}) + ({b}))"))
}

fn simplify_sub(a: &str, b: &str) -> String {
    if b == "0" {
        return a.to_string();
    }
    eval_simple_const_float(&format!("{a} - {b}")).unwrap_or_else(|| format!("(({a}) - ({b}))"))
}

fn split_dart_cascades(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'.' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'.' => {
                if let Some(st) = start {
                    parts.push(s[st..i].trim().to_string());
                }
                i += 2;
                start = Some(i);
            }
            _ => i += 1,
        }
    }
    if let Some(st) = start {
        if st < s.len() {
            parts.push(s[st..].trim().to_string());
        }
    }
    parts
}

fn strip_dart_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if (in_single || in_double) && b == b'\\' && i + 1 < bytes.len() {
            out.push(b as char);
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if !in_double && b == b'\'' {
            in_single = !in_single;
            out.push('\'');
            i += 1;
            continue;
        }
        if !in_single && b == b'"' {
            in_double = !in_double;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_single && !in_double && i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if !in_single && !in_double && i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            }
            out.push(' ');
            continue;
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(crate) fn split_paint_top_statements(raw: &str) -> Vec<String> {
    let stripped = strip_dart_comments(raw);
    let s = stripped.as_str();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let rest_after = s[i + 1..].trim_start();
                    if !rest_after.starts_with("else") {
                        let piece = s[start..=i].trim();
                        if !piece.is_empty() {
                            out.push(piece.to_string());
                        }
                        start = i + 1;
                    }
                }
            }
            b';' if depth == 0 => {
                let piece = s[start..i].trim();
                if !piece.is_empty() {
                    out.push(piece.to_string());
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

pub(crate) fn extract_until_closing_brace(s: &str) -> String {
    let mut depth = 1usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return s[..i].to_string();
                }
            }
            _ => {}
        }
    }
    s.to_string()
}

pub(crate) fn try_split_local_decl(stmt: &str) -> Option<(String, String)> {
    let mut depth = 0usize;
    for (idx, ch) in stmt.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '=' if depth == 0 => {
                let prev = stmt[..idx].chars().next_back();
                let next = stmt[idx + 1..].chars().next();
                if matches!(prev, Some('=' | '!' | '<' | '>')) || matches!(next, Some('=' | '>')) {
                    continue;
                }
                let lhs = stmt[..idx].trim();
                let rhs = stmt[idx + 1..].trim();
                let words: Vec<&str> = lhs.split_whitespace().collect();
                if words.len() >= 2 {
                    let name = words.last()?.trim();
                    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        return Some((name.to_string(), rhs.to_string()));
                    }
                }
                return None;
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn try_split_prop_assignment(stmt: &str) -> Option<(String, String, String)> {
    let (lhs, rhs) = stmt.split_once('=')?;
    if rhs.starts_with('=') || lhs.ends_with('!') || lhs.ends_with('<') || lhs.ends_with('>') {
        return None;
    }
    let (recv, prop) = lhs.trim().split_once('.')?;
    if recv.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && prop.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Some((recv.to_string(), prop.to_string(), rhs.trim().to_string()))
    } else {
        None
    }
}

pub(crate) fn try_split_method_call(stmt: &str) -> Option<(String, String, String)> {
    let open_p = stmt.find('(')?;
    let prefix = stmt[..open_p].trim();
    let (recv, method) = prefix.split_once('.')?;
    if !recv.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || !method.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let args = extract_until_closing_paren(&stmt[open_p + 1..]);
    Some((recv.to_string(), method.to_string(), args))
}

#[cfg(test)]
mod animation_tests {
    use super::*;

    #[test]
    fn an_animated_value_read_by_an_attribute_becomes_svg_animate() {
        let mut body = "canvas.drawCircle(Offset(150, 40), (AnimatedValue(begin: 8, end: 22, durationMs: 750, reverse: true)).value, p)".to_string();
        let anims = take_animated_values(&mut body);
        assert_eq!(body, "canvas.drawCircle(Offset(150, 40), __ae_anim_0, p)");
        let out = attach_svg_animations(
            "<circle cx={150} cy={40} r={__ae_anim_0} fill=\"#3b82f6\" />",
            &anims,
        );
        assert_eq!(
            out,
            "<circle cx={150} cy={40} r={8} fill=\"#3b82f6\"><animate attributeName=\"r\" values=\"8;22;8\" dur=\"1.5s\" repeatCount=\"indefinite\" /></circle>"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::DartDiagnosticSink;
    use crate::lower::state_class::{extract_state_class_model, SetterContext};
    use crate::parser::parse_source_file;

    #[test]
    fn lowers_custom_paint_and_custom_painter_to_svg() {
        let src = r#"
import 'package:flutter/material.dart';
class ChartDemo extends StatelessWidget {
  const ChartDemo({super.key});
  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      size: const Size(200, 80),
      painter: _SparkPainter(color: const Color(0xFF3B82F6)),
    );
  }
}
class _SparkPainter extends CustomPainter {
  final Color color;
  const _SparkPainter({required this.color});
  @override
  void paint(Canvas canvas, Size size) {
    final linePaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    final path = Path()
      ..moveTo(0, 60)
      ..lineTo(100, 20)
      ..lineTo(size.width, 40);
    canvas.drawPath(path, linePaint);
    canvas.drawCircle(const Offset(100, 20), 4, Paint()..color = color);
  }
  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => false;
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let file = parse_source_file(&SourceFile::new(src), "chart.dart", &mut sink);
        let model = extract_state_class_model(&file);
        let ctx = SetterContext::from_model(&model, Some(&file), None);
        let ws = DartWorkspace::default();
        let root_w = file.classes[0].build_method().unwrap().root_widget.as_ref().unwrap();
        let mut folded = FoldedWrapperProps::default();
        let tsx = lower_custom_paint_tsx(root_w, &mut folded, &ws, &ctx, 0);
        assert!(tsx.contains("<svg viewBox=\"0 0 200 80\""), "got: {tsx}");
        assert!(tsx.contains("<path d=\"M 0 60 L 100 20 L 200 40\""), "got: {tsx}");
        assert!(tsx.contains("<circle cx={100} cy={20} r={4}"), "got: {tsx}");
    }
}
