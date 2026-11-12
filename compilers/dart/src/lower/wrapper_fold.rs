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

//! Coalesces single-child Flutter wrapper widget chains (`Padding`, `SizedBox`,
//! `Expanded`, `Flexible`, `Align`, `Center`, `Opacity`, `ClipRRect`, `ClipOval`,
//! `ColoredBox`, `AspectRatio`, `ConstrainedBox`, `Positioned`, `Positioned.fill`,
//! `DecoratedBox`, `Container`, `GestureDetector`, `InkWell`, `Semantics`)
//! onto the inner semantic `WidgetNode`.

use crate::ast::{DartCode, WidgetNode};
use crate::lower::styles::{
    eval_simple_const_float_code, parse_border_radius_styles_code,
    parse_box_constraints_styles_code, parse_box_decoration_styles_code,
    parse_edge_insets_css_code,
};
use crate::syntax::{Kind, Node};

/// Accumulated style, gesture, and accessibility properties folded from an
/// enclosing chain of single-child Flutter wrapper widgets.
#[derive(Clone, Debug, Default)]
pub struct FoldedWrapperProps {
    pub styles: Vec<(String, String)>,
    pub class_names: Vec<String>,
    pub dir: Option<String>,
    pub lang: Option<String>,
    pub on_click: Option<String>,
    pub on_double_click: Option<String>,
    pub on_long_press: Option<String>,
    pub on_drag: Option<String>,
    pub draggable: Option<String>,
    pub on_drag_start: Option<String>,
    pub on_drag_over: Option<String>,
    pub on_drag_end: Option<String>,
    pub on_drop: Option<String>,
    pub a11y_label: Option<String>,
    pub a11y_role: Option<String>,
    pub a11y_hidden: Option<String>,
    pub a11y_live: Option<String>,
    pub a11y_expanded: Option<String>,
    pub a11y_controls: Option<String>,
    pub a11y_invalid: Option<String>,
    pub a11y_described_by: Option<String>,
    pub id: Option<String>,
    pub key_expr: Option<String>,
}

impl FoldedWrapperProps {
    pub fn set_style(&mut self, key: impl Into<String>, val: impl Into<String>) {
        let k = key.into();
        let v = val.into();
        if let Some(slot) = self.styles.iter_mut().find(|(existing_k, _)| *existing_k == k) {
            slot.1 = v;
        } else {
            self.styles.push((k, v));
        }
    }

    pub fn get_style(&self, key: &str) -> Option<&str> {
        self.styles.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

pub const SINGLE_CHILD_WRAPPERS: &[&str] = &[
    "Padding",
    "SizedBox",
    "SizedBox.expand",
    "SizedBox.shrink",
    "SizedBox.square",
    "Expanded",
    "Flexible",
    "Align",
    "Center",
    "Opacity",
    "ClipRRect",
    "ClipOval",
    "ColoredBox",
    "AspectRatio",
    "ConstrainedBox",
    "DecoratedBox",
    "GestureDetector",
    "InkWell",
    "Semantics",
    "SafeArea",
    "Positioned",
    "Positioned.fill",
    "IntrinsicHeight",
    "IntrinsicWidth",
    "RepaintBoundary",
    "IgnorePointer",
    "AbsorbPointer",
    "MouseRegion",
    "AnimatedOpacity",
    "AnimatedScale",
    "AnimatedSwitcher",
    "AnimatedPadding",
    "AnimatedAlign",
    "FractionallySizedBox",
    "AnimatedFractionallySizedBox",
    "FittedBox",
    "Material",
    "SliderTheme",
    "Draggable",
    "DragTarget",
    "Theme",
    "DefaultTextStyle",
    "Builder",
    "LayoutBuilder",
    "Hero",
    "Tooltip",
    "Scrollbar",
    "RefreshIndicator",
    "Directionality",
    "Transform",
    "Transform.translate",
    "Transform.scale",
    "Transform.rotate",
];

fn is_foldable_wrapper(node: &WidgetNode) -> bool {
    if SINGLE_CHILD_WRAPPERS.contains(&node.widget_type.as_str()) {
        return node.child().is_some();
    }
    if node.widget_type == "Container" || node.widget_type == "AnimatedContainer" {
        return node.child().is_some()
            && node.children().is_empty()
            && !node.named_args.contains_key("id");
    }
    false
}

/// Folds a chain of single-child wrapper widgets (`Padding -> SizedBox -> Container -> Child`)
/// into `(inner_target_widget, FoldedWrapperProps)`.
pub fn fold_wrapper_chain(node: &WidgetNode) -> (&WidgetNode, FoldedWrapperProps) {
    let mut folded = FoldedWrapperProps::default();
    let mut curr = node;
    let mut applied_curr = false;

    while is_foldable_wrapper(curr) {
        let Some(child) = curr.child() else {
            break;
        };
        apply_wrapper_props(curr, &mut folded);
        if would_clobber_or_conflict_with_child(&folded, child) {
            applied_curr = true;
            break;
        }
        curr = child;
    }

    if !applied_curr
        && SINGLE_CHILD_WRAPPERS.contains(&curr.widget_type.as_str())
        && curr.child().is_none()
    {
        apply_wrapper_props(curr, &mut folded);
    }

    (curr, folded)
}

fn child_has_static_id(child: &WidgetNode) -> bool {
    if child.named_args.contains_key("id") {
        return true;
    }
    if let Some(raw_key) = child.named_args.get("key") {
        if let Some(u) = unwrap_flutter_key_code(raw_key) {
            return (u.starts_with('\'') && u.ends_with('\''))
                || (u.starts_with('"') && u.ends_with('"'));
        }
    }
    false
}

fn decoration_has_named_arg(dec: &DartCode, names: &[&str]) -> bool {
    let mut found = false;
    dec.tree().walk(&mut |n| {
        if let Kind::Named { name, .. } = &n.kind {
            if names.contains(&name.as_str()) {
                found = true;
            }
        }
    });
    found
}

fn would_clobber_or_conflict_with_child(folded: &FoldedWrapperProps, child: &WidgetNode) -> bool {
    if folded.id.is_some() && child_has_static_id(child) {
        return true;
    }
    if (folded.a11y_label.is_some() || folded.a11y_role.is_some() || folded.a11y_hidden.is_some())
        && child.widget_type == "Semantics"
    {
        return true;
    }
    if matches!(child.widget_type.as_str(), "FractionallySizedBox" | "AnimatedFractionallySizedBox")
        && (folded.get_style("width").is_some() || folded.get_style("height").is_some())
    {
        return true;
    }
    let folded_has_padding = folded.styles.iter().any(|(k, _)| k.starts_with("padding"));
    if matches!(child.widget_type.as_str(), "Text" | "RichText" | "Text.rich" | "SelectableText")
        && (folded.get_style("height").is_some()
            || folded.get_style("width").is_some()
            || folded.get_style("flexGrow").is_some())
        && (folded.get_style("alignItems").is_some()
            || folded.get_style("justifyContent").is_some())
    {
        return true;
    }
    if matches!(child.widget_type.as_str(), "TextField" | "TextFormField") && folded_has_padding {
        return true;
    }
    if matches!(
        child.widget_type.as_str(),
        "Image" | "Image.network" | "Image.asset" | "SvgImage.network" | "SvgImage.asset" | "Icon"
    ) && (folded_has_padding
        || folded.on_click.is_some()
        || folded.a11y_label.is_some()
        || folded.a11y_role.is_some()
        || (folded.get_style("width").is_some() && child.named_args.contains_key("width"))
        || (folded.get_style("height").is_some() && child.named_args.contains_key("height")))
    {
        return true;
    }
    if matches!(
        child.widget_type.as_str(),
        "GestureDetector"
            | "InkWell"
            | "Transform"
            | "Transform.translate"
            | "Transform.scale"
            | "Transform.rotate"
            | "Draggable"
            | "DragTarget"
            | "Opacity"
            | "AnimatedOpacity"
    ) {
        if let Some(grandchild) = child.child() {
            if would_clobber_or_conflict_with_child(folded, grandchild) {
                return true;
            }
        }
    }
    if !matches!(
        child.widget_type.as_str(),
        "Container"
            | "AnimatedContainer"
            | "SizedBox"
            | "SizedBox.square"
            | "DecoratedBox"
            | "ColoredBox"
    ) {
        return false;
    }
    let child_has_w =
        child.named_args.contains_key("width") || child.named_args.contains_key("dimension");
    let child_has_h =
        child.named_args.contains_key("height") || child.named_args.contains_key("dimension");
    let child_has_bg = child.named_args.contains_key("color")
        || child
            .named_args
            .get("decoration")
            .is_some_and(|d| decoration_has_named_arg(d, &["color", "gradient"]));
    let child_has_border_or_radius = child
        .named_args
        .get("decoration")
        .is_some_and(|d| decoration_has_named_arg(d, &["border", "borderRadius", "shape"]));

    if folded.get_style("width").is_some() && child_has_w {
        return true;
    }
    if folded.get_style("height").is_some() && child_has_h {
        return true;
    }
    if folded.get_style("backgroundColor").is_some() && child_has_bg {
        return true;
    }
    if (folded.get_style("border").is_some()
        || folded.get_style("borderWidth").is_some()
        || folded.get_style("borderRadius").is_some())
        && child_has_border_or_radius
    {
        return true;
    }
    let folded_has_alignment =
        folded.get_style("alignItems").is_some() || folded.get_style("justifyContent").is_some();
    let folded_has_box_context = folded.get_style("width").is_some()
        || folded.get_style("height").is_some()
        || folded.get_style("flexGrow").is_some()
        || folded.get_style("backgroundColor").is_some()
        || folded.get_style("border").is_some()
        || folded.get_style("borderWidth").is_some();
    if folded_has_alignment
        && folded_has_box_context
        && (child_has_w || child_has_h || child_has_bg || child_has_border_or_radius)
    {
        return true;
    }
    false
}

/// Unwraps Flutter `ValueKey(x)` / `ObjectKey(x)` / `Key(x)` on a [`DartCode`] into `x`
/// and omits non-deterministic `UniqueKey()` / `GlobalKey()`.
pub fn unwrap_flutter_key_code(code: &DartCode) -> Option<String> {
    let n = code.expr().without_const();
    if n.range.is_empty() || code.text(&n.range).trim().is_empty() {
        return None;
    }
    if let Some((callee, args)) = n.call() {
        if matches!(callee.ident(), Some("UniqueKey" | "GlobalKey"))
            || callee.qualified().is_some_and(|(t, _)| t == "GlobalKey")
        {
            return None;
        }
        if matches!(callee.ident(), Some("ValueKey" | "ObjectKey" | "Key")) {
            let first = args.first()?;
            let inner = code.text(&first.range).trim();
            if !inner.is_empty() {
                return Some(inner.to_string());
            }
            return None;
        }
    }
    let text = code.text(&n.range).trim();
    if text.starts_with("GlobalKey") {
        return None;
    }
    Some(text.to_string())
}

/// Unwraps Flutter `ValueKey(x)` / `ObjectKey(x)` / `Key(x)` into `x` and omits
/// non-deterministic `UniqueKey()` / `GlobalKey()`.
pub fn unwrap_flutter_key_expr(raw: &str) -> Option<String> {
    let code = DartCode::new(raw);
    unwrap_flutter_key_code(&code)
}

pub fn apply_flutter_key_to_folded(raw_key: &DartCode, out: &mut FoldedWrapperProps) {
    if let Some(unwrapped) = unwrap_flutter_key_code(raw_key) {
        let is_str_lit = (unwrapped.starts_with('\'') && unwrapped.ends_with('\''))
            || (unwrapped.starts_with('"') && unwrapped.ends_with('"'));
        if is_str_lit && out.id.is_none() {
            out.id = Some(unwrapped.clone());
        }
        if !is_str_lit || out.key_expr.is_none() {
            out.key_expr = Some(unwrapped);
        }
    }
}

pub fn apply_wrapper_props(wrapper: &WidgetNode, out: &mut FoldedWrapperProps) {
    if let Some(id) = wrapper.named_args.get("id") {
        out.id = Some(id.as_str().trim_matches('\'').trim_matches('"').to_string());
    }
    if let Some(k) = wrapper.named_args.get("key") {
        apply_flutter_key_to_folded(k, out);
    }
    match wrapper.widget_type.as_str() {
        "Padding" | "AnimatedPadding" => {
            if let Some(pad) = wrapper.named_args.get("padding") {
                for (k, v) in parse_edge_insets_css_code("padding", pad) {
                    out.set_style(k, v);
                }
            }
        }
        "FractionallySizedBox" | "AnimatedFractionallySizedBox" => {
            let child_has_explicit_size = wrapper.child().is_some_and(|c| {
                c.named_args.contains_key("width")
                    || c.named_args.contains_key("height")
                    || c.named_args.contains_key("dimension")
            });
            if child_has_explicit_size {
                if let Some(alignment) = wrapper.named_args.get("alignment") {
                    apply_alignment_styles_code(alignment, out);
                }
            }
            let has_wf = wrapper.named_args.contains_key("widthFactor");
            let has_hf = wrapper.named_args.contains_key("heightFactor");
            if let Some(wf) = wrapper.named_args.get("widthFactor") {
                if let Some(f) =
                    eval_simple_const_float_code(wf).and_then(|s| s.parse::<f64>().ok())
                {
                    out.set_style("width", format!("'{}%'", (f * 100.0).round()));
                } else {
                    out.set_style(
                        "width",
                        format!("`${{({}) * 100}}%`", crate::expr::lower_dart_code(wf)),
                    );
                }
            } else if has_hf && !out.styles.iter().any(|(k, _)| k == "width") {
                out.set_style("width", "'100%'");
            }
            if let Some(hf) = wrapper.named_args.get("heightFactor") {
                if let Some(f) =
                    eval_simple_const_float_code(hf).and_then(|s| s.parse::<f64>().ok())
                {
                    out.set_style("height", format!("'{}%'", (f * 100.0).round()));
                } else {
                    out.set_style(
                        "height",
                        format!("`${{({}) * 100}}%`", crate::expr::lower_dart_code(hf)),
                    );
                }
            } else if has_wf
                && !out.styles.iter().any(|(k, _)| k == "height")
                && !wrapper.child().is_some_and(|c| c.widget_type == "TableCol")
            {
                out.set_style("height", "'100%'");
            }
        }
        "SizedBox" => {
            if let Some(w) = wrapper.named_args.get("width") {
                out.set_style("width", normalize_dimension_code(w));
            }
            if let Some(h) = wrapper.named_args.get("height") {
                out.set_style("height", normalize_dimension_code(h));
            }
        }
        "SizedBox.expand" => {
            out.set_style("width", "'100%'");
            out.set_style("height", "'100%'");
        }
        "SizedBox.shrink" => {
            out.set_style("width", "0");
            out.set_style("height", "0");
        }
        "SizedBox.square" => {
            if let Some(dim) = wrapper.named_args.get("dimension") {
                let norm = normalize_dimension_code(dim);
                out.set_style("width", norm.clone());
                out.set_style("height", norm);
            }
        }
        "Expanded" | "Flexible" => {
            let flex = wrapper
                .named_args
                .get("flex")
                .map(crate::expr::lower_dart_code)
                .unwrap_or_else(|| "1".to_string());
            out.set_style("flexGrow", flex);
            if wrapper.widget_type == "Expanded" {
                out.set_style("flexBasis", "0");
                if wrapper.child().is_some_and(|c| c.widget_type == "Slider") {
                    out.set_style("flexShrink", "1");
                    out.set_style("minHeight", "0");
                }
            }
        }
        "Center" => {
            out.set_style("alignItems", "'center'");
            out.set_style("justifyContent", "'center'");
        }
        "Align" | "AnimatedAlign" => {
            if let Some(alignment) = wrapper.named_args.get("alignment") {
                apply_alignment_styles_code(alignment, out);
            }
        }
        "Positioned" => {
            out.set_style("position", "'absolute'");
            for edge in ["top", "right", "bottom", "left", "width", "height"] {
                if let Some(val) = wrapper.named_args.get(edge) {
                    out.set_style(edge, normalize_dimension_code(val));
                }
            }
        }
        "Positioned.fill" => {
            out.set_style("position", "'absolute'");
            for edge in ["top", "right", "bottom", "left"] {
                let val = wrapper
                    .named_args
                    .get(edge)
                    .map(normalize_dimension_code)
                    .unwrap_or_else(|| "0".to_string());
                out.set_style(edge, val);
            }
        }
        "Opacity" | "AnimatedOpacity" => {
            if let Some(op) = wrapper.named_args.get("opacity") {
                out.set_style("opacity", crate::expr::lower_dart_code(op));
            }
        }
        "ClipRRect" => {
            out.set_style("overflow", "'hidden'");
            if let Some(br) = wrapper.named_args.get("borderRadius") {
                for (k, v) in parse_border_radius_styles_code(br) {
                    out.set_style(k, v);
                }
            }
        }
        "ClipOval" => {
            out.set_style("overflow", "'hidden'");
            out.set_style("borderRadius", "9999");
        }
        "ColoredBox" | "Material" => {
            if let Some(color) = wrapper.named_args.get("color") {
                if let Some(c) = crate::expr::const_fold::fold_dart_color_code(color) {
                    out.set_style("backgroundColor", format!("'{c}'"));
                } else {
                    out.set_style("backgroundColor", crate::expr::lower_dart_code(color));
                }
            }
        }
        "AspectRatio" => {
            if let Some(ar) = wrapper.named_args.get("aspectRatio") {
                let folded = eval_simple_const_float_code(ar)
                    .unwrap_or_else(|| crate::expr::lower_dart_code(ar));
                out.set_style("aspectRatio", folded);
            }
        }
        "ConstrainedBox" => {
            if let Some(cons) = wrapper.named_args.get("constraints") {
                for (k, v) in parse_box_constraints_styles_code(cons) {
                    out.set_style(k, v);
                }
            }
        }
        "Container" | "AnimatedContainer" | "DecoratedBox" => {
            if let Some(w) = wrapper.named_args.get("width") {
                out.set_style("width", normalize_dimension_code(w));
            }
            if let Some(h) = wrapper.named_args.get("height") {
                out.set_style("height", normalize_dimension_code(h));
            }
            if let Some(pad) = wrapper.named_args.get("padding") {
                for (k, v) in parse_edge_insets_css_code("padding", pad) {
                    out.set_style(k, v);
                }
            }
            if let Some(margin) = wrapper.named_args.get("margin") {
                for (k, v) in parse_edge_insets_css_code("margin", margin) {
                    out.set_style(k, v);
                }
            }
            if let Some(color) = wrapper.named_args.get("color") {
                if let Some(c) = crate::expr::const_fold::fold_dart_color_code(color) {
                    out.set_style("backgroundColor", format!("'{c}'"));
                } else {
                    out.set_style("backgroundColor", crate::expr::lower_dart_code(color));
                }
            }
            if let Some(dec) = wrapper.named_args.get("decoration") {
                for (k, v) in parse_box_decoration_styles_code(dec) {
                    out.set_style(k, v);
                }
            }
            if let Some(cons) = wrapper.named_args.get("constraints") {
                for (k, v) in parse_box_constraints_styles_code(cons) {
                    out.set_style(k, v);
                }
            }
            if let Some(alignment) = wrapper.named_args.get("alignment") {
                apply_alignment_styles_code(alignment, out);
            }
        }
        "GestureDetector" | "InkWell" => {
            if let Some(tap) =
                wrapper.named_args.get("onTap").or_else(|| wrapper.named_args.get("onTapDown"))
            {
                out.on_click = Some(tap.to_string());
            }
            if let Some(dtap) = wrapper.named_args.get("onDoubleTap") {
                out.on_double_click = Some(dtap.to_string());
            }
            if let Some(lp) = wrapper.named_args.get("onLongPress") {
                out.on_long_press = Some(lp.to_string());
            }
            let drag_update = wrapper
                .named_args
                .get("onHorizontalDragUpdate")
                .or_else(|| wrapper.named_args.get("onPanUpdate"))
                .or_else(|| wrapper.named_args.get("onVerticalDragUpdate"));
            let drag_down = wrapper
                .named_args
                .get("onHorizontalDragDown")
                .or_else(|| wrapper.named_args.get("onPanDown"))
                .or_else(|| wrapper.named_args.get("onVerticalDragDown"));
            if let Some(upd) = drag_update.or(drag_down) {
                out.on_drag = Some(upd.to_string());
            }
            if let Some(down_cb) = drag_down {
                if out.on_click.is_none() {
                    out.on_click = Some(down_cb.to_string());
                }
            }
            if let Some(dr) = wrapper.named_args.get("draggable") {
                out.draggable = Some(dr.to_string());
            }
            if let Some(ds) = wrapper.named_args.get("onDragStart") {
                out.on_drag_start = Some(ds.to_string());
            }
            if let Some(dov) = wrapper.named_args.get("onDragOver") {
                out.on_drag_over = Some(dov.to_string());
            }
            if let Some(de) = wrapper.named_args.get("onDragEnd") {
                out.on_drag_end = Some(de.to_string());
            }
            if let Some(dd) = wrapper.named_args.get("onDrop") {
                out.on_drop = Some(dd.to_string());
            }
        }
        "Draggable" => {
            out.draggable = Some("true".to_string());
            out.set_style("cursor", "'grab'");
            if let Some(ds) = wrapper.named_args.get("onDragStarted") {
                out.on_drag_start = Some(ds.to_string());
            }
            if let Some(de) = wrapper
                .named_args
                .get("onDragEnd")
                .or_else(|| wrapper.named_args.get("onDraggableCanceled"))
            {
                out.on_drag_end = Some(de.to_string());
            }
        }
        "DragTarget" => {
            out.on_drag_over = Some("(e) => e.preventDefault()".to_string());
            if let Some(da) = wrapper
                .named_args
                .get("onAcceptWithDetails")
                .or_else(|| wrapper.named_args.get("onAccept"))
            {
                out.on_drop = Some(da.to_string());
            }
        }
        "Semantics" => {
            if let Some(lbl) = wrapper.named_args.get("label") {
                out.a11y_label = Some(lbl.to_string());
            }
            if let Some(role) = wrapper.named_args.get("role") {
                out.a11y_role = Some(role.to_string());
            } else if wrapper.named_args.get("button").is_some_and(DartCode::is_true) {
                out.a11y_role = Some("'button'".to_string());
            } else if wrapper.named_args.get("header").is_some_and(DartCode::is_true) {
                out.a11y_role = Some("'heading'".to_string());
            } else if wrapper.named_args.get("link").is_some_and(DartCode::is_true) {
                out.a11y_role = Some("'link'".to_string());
            }
            if wrapper.named_args.get("liveRegion").is_some_and(DartCode::is_true) {
                out.a11y_live = Some("'polite'".to_string());
            }
            if wrapper.named_args.get("excludeSemantics").is_some_and(DartCode::is_true) {
                out.a11y_hidden = Some("'true'".to_string());
            }
        }
        "Directionality" => {
            if let Some(td) = wrapper.named_args.get("textDirection") {
                let dir_val = match td.expr().qualified() {
                    Some(("TextDirection", "rtl")) => "'rtl'".to_string(),
                    Some(("TextDirection", "ltr")) => "'ltr'".to_string(),
                    Some(("TextDirection", "auto")) => "'auto'".to_string(),
                    _ => crate::expr::lower_dart_code(td),
                };
                out.dir = Some(dir_val);
            }
        }
        "Transform.translate" => {
            if let Some(off) = wrapper.named_args.get("offset") {
                let expr = off.expr().without_const();
                if let Some((callee, args)) = expr.call() {
                    if callee.ident() == Some("Offset") && args.len() == 2 {
                        let dx = crate::expr::lower_dart_node(&args[0], off.file());
                        let dy_raw = off.text(&args[1].range).trim();
                        if dy_raw == "0" || dy_raw == "0.0" {
                            out.set_style("transform", format!("`translate(${{{dx}}}px, 0px)`"));
                        } else {
                            let dy = crate::expr::lower_dart_node(&args[1], off.file());
                            out.set_style(
                                "transform",
                                format!("`translate(${{{dx}}}px, ${{{dy}}}px)`"),
                            );
                        }
                    }
                }
            }
        }
        "Transform.scale" | "AnimatedScale" => {
            if let Some(sc) = wrapper.named_args.get("scale") {
                let sc_tsx = crate::expr::lower_dart_code(sc);
                out.set_style("transform", format!("`scale(${{{sc_tsx}}})`"));
            }
        }
        _ => {}
    }
}

pub fn apply_alignment_styles_code(alignment: &DartCode, out: &mut FoldedWrapperProps) {
    apply_alignment_styles(alignment.as_str(), out);
}

pub fn apply_alignment_styles(alignment: &str, out: &mut FoldedWrapperProps) {
    out.set_style("display", "'flex'");
    if alignment.contains("centerRight") || alignment.contains("centerEnd") {
        out.set_style("alignItems", "'center'");
        out.set_style("justifyContent", "'flex-end'");
    } else if alignment.contains("centerLeft") || alignment.contains("centerStart") {
        out.set_style("alignItems", "'center'");
        out.set_style("justifyContent", "'flex-start'");
    } else if alignment.contains("topCenter") {
        out.set_style("alignItems", "'flex-start'");
        out.set_style("justifyContent", "'center'");
    } else if alignment.contains("topRight") || alignment.contains("topEnd") {
        out.set_style("alignItems", "'flex-start'");
        out.set_style("justifyContent", "'flex-end'");
    } else if alignment.contains("topLeft") || alignment.contains("topStart") {
        out.set_style("alignItems", "'flex-start'");
        out.set_style("justifyContent", "'flex-start'");
    } else if alignment.contains("bottomCenter") {
        out.set_style("alignItems", "'flex-end'");
        out.set_style("justifyContent", "'center'");
    } else if alignment.contains("bottomRight") || alignment.contains("bottomEnd") {
        out.set_style("alignItems", "'flex-end'");
        out.set_style("justifyContent", "'flex-end'");
    } else if alignment.contains("bottomLeft") || alignment.contains("bottomStart") {
        out.set_style("alignItems", "'flex-end'");
        out.set_style("justifyContent", "'flex-start'");
    } else if alignment.contains("center") {
        out.set_style("alignItems", "'center'");
        out.set_style("justifyContent", "'center'");
    } else if alignment.contains("Right") || alignment.contains("End") {
        out.set_style("justifyContent", "'flex-end'");
    } else if alignment.contains("Left") || alignment.contains("Start") {
        out.set_style("justifyContent", "'flex-start'");
    }
}

pub fn normalize_dimension_node(node: &Node, file: &crate::syntax::SourceFile) -> String {
    if node.qualified() == Some(("double", "infinity")) {
        "'100%'".to_string()
    } else {
        crate::expr::lower_dart_node(node, file)
    }
}

pub fn normalize_dimension_code(code: &DartCode) -> String {
    normalize_dimension_node(code.expr(), code.source())
}

pub fn normalize_dimension(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "double.infinity" {
        "'100%'".to_string()
    } else {
        crate::expr::lower_dart_expr(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::DartCode;
    use crate::parser::parse_widget;

    #[test]
    fn coalesces_nested_padding_sized_box_and_container_wrappers() {
        let src = r#"
Padding(
  padding: const EdgeInsets.all(16),
  child: SizedBox(
    width: 240,
    child: Container(
      decoration: BoxDecoration(
        color: const Color(0xFF10B981),
        borderRadius: BorderRadius.circular(12),
      ),
      child: const Text('Coalesced Leaf'),
    ),
  ),
)
"#;
        let root = parse_widget(&DartCode::authored(src)).expect("parsed widget");
        let (inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(inner.widget_type, "Text");
        assert_eq!(folded.get_style("padding"), Some("16"));
        assert_eq!(folded.get_style("width"), Some("240"));
        assert_eq!(folded.get_style("backgroundColor"), Some("'#10b981'"));
        assert_eq!(folded.get_style("borderRadius"), Some("12"));
    }

    #[test]
    fn folds_gesture_detector_drag_and_unwraps_value_keys() {
        assert_eq!(unwrap_flutter_key_expr("ValueKey('row-1')").as_deref(), Some("'row-1'"));
        assert_eq!(unwrap_flutter_key_expr("UniqueKey()"), None);

        let src = r#"
GestureDetector(
  onHorizontalDragDown: (d) => _seek(d.localPosition.dx),
  onHorizontalDragUpdate: (d) => _seek(d.localPosition.dx),
  child: Container(width: 200, height: 24, color: const Color(0xFF334155)),
)
"#;
        let root = parse_widget(&DartCode::authored(src)).expect("parsed widget");
        let (_inner, folded) = fold_wrapper_chain(&root);
        assert!(folded.on_drag.is_some());
        assert!(folded.on_click.is_some());
    }
}
