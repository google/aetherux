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
    /// `enterFrom` / `exitTo` object literals (STATE_SEMANTICS.md §17.4).
    pub enter_from: Option<String>,
    pub exit_to: Option<String>,
    /// The state an `onScaleUpdate` assigns from the gesture's scale, and its `.clamp` limits
    /// (STATE_SEMANTICS.md §31.4).
    pub pinch_state: Option<String>,
    pub min_scale: Option<f64>,
    pub max_scale: Option<f64>,
    /// The state an `onScaleUpdate` assigns from the gesture's rotation, whether it holds radians,
    /// and its limits in degrees (§31.4).
    pub rotate_state: Option<(String, bool)>,
    pub min_rotation: Option<f64>,
    pub max_rotation: Option<f64>,
    /// `onScaleEnd`: once when the fingers lift (`onPinchEnd`, §31.4).
    pub on_scale_end: Option<String>,
    /// `DragPhysics` (`package:aether_flutter/gestures.dart`, §31): TSX attribute values for
    /// `dragBounds`, `snapPointsX`, `snapPointsY` and `snapIndexKey`.
    pub drag_physics: Vec<(String, String)>,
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
    "ClipRect",
    "ClipOval",
    "ColoredBox",
    "AspectRatio",
    "ConstrainedBox",
    "DecoratedBox",
    "GestureDetector",
    "DragPhysics",
    "InkWell",
    "Ink",
    "Ink.image",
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
    "AnimatedRotation",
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
    "AnimatedDefaultTextStyle",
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
    "Transform.flip",
    "KeyedSubtree",
    "DropdownButtonHideUnderline",
    "FadeTransition",
    "ScaleTransition",
    "SlideTransition",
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
    if folded_has_padding && matches!(child.widget_type.as_str(), "Padding" | "AnimatedPadding") {
        return true;
    }
    if matches!(
        child.widget_type.as_str(),
        "Image"
            | "Image.network"
            | "Image.asset"
            | "SvgImage.network"
            | "SvgImage.asset"
            | "Icon"
            | "ImageIcon"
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
            | "Transform.flip"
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
            | "ConstrainedBox"
            | "DecoratedBox"
            | "ColoredBox"
    ) {
        return false;
    }
    let child_has_w =
        child.named_args.contains_key("width") || child.named_args.contains_key("dimension");
    let child_has_h =
        child.named_args.contains_key("height") || child.named_args.contains_key("dimension");
    let child_has_constraints =
        child.widget_type == "ConstrainedBox" || child.named_args.contains_key("constraints");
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
    let folded_has_v_padding = folded.styles.iter().any(|(k, _)| {
        matches!(
            k.as_str(),
            "padding" | "paddingTop" | "paddingBottom" | "paddingVertical" | "paddingBlock"
        )
    });
    if (folded_has_padding && child.named_args.contains_key("padding"))
        || (folded_has_v_padding && child_has_h)
    {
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
    if folded_has_alignment
        && (child_has_w
            || child_has_h
            || child_has_constraints
            || child_has_bg
            || child_has_border_or_radius)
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
                out.set_style("width", normalize_axis_dimension_code(w, false));
            }
            if let Some(h) = wrapper.named_args.get("height") {
                out.set_style("height", normalize_axis_dimension_code(h, true));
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
            }
            // Flutter gives a flex child at most its share of the main axis (tightly for
            // `Expanded`, loosely for `Flexible`) whatever its content's intrinsic width, so a
            // wide child (a `LinearProgressIndicator`, a long `Text`) shrinks into its share of
            // a `Row` instead of overflowing it. In CSS that takes `min-width: 0`: a flex item's
            // `min-width: auto` is its min-content width. (A `Row` with a flex child fills its
            // parent's width, `widget_stretches_horizontal`, so the shares are bounded; in a
            // `Column` the cross axis's `auto` already resolves to 0.) `min-height` keeps its
            // `auto`: a `Column` lowers content-sized unless something sizes it, so letting its
            // `Expanded` children shrink to their zero basis would stack them on top of each
            // other. A minimum the child sets itself (`ConstrainedBox`) wins.
            for (key, val) in [("flexShrink", "1"), ("minWidth", "0")] {
                if out.get_style(key).is_none() {
                    out.set_style(key, val);
                }
            }
            if wrapper.child().is_some_and(|c| c.widget_type == "Slider")
                && out.get_style("minHeight").is_none()
            {
                out.set_style("minHeight", "0");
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
                    let dim = match edge {
                        "width" | "left" | "right" => normalize_axis_dimension_code(val, false),
                        "height" | "top" | "bottom" => normalize_axis_dimension_code(val, true),
                        _ => normalize_dimension_code(val),
                    };
                    out.set_style(edge, dim);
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
        "ClipRect" => {
            out.set_style("overflow", "'hidden'");
        }
        "ClipOval" => {
            out.set_style("overflow", "'hidden'");
            out.set_style("borderRadius", "9999");
        }
        "AnimatedRotation" => {
            if let Some(turns) = wrapper.named_args.get("turns") {
                if let Some(val) = eval_simple_const_float_code(turns) {
                    if let Ok(t) = val.parse::<f64>() {
                        let deg = t * 360.0;
                        out.set_style("transform", format!("'rotate({deg}deg)'"));
                    }
                } else {
                    let turns_tsx = crate::expr::lower_dart_code(turns);
                    out.set_style("transform", format!("`rotate(${{({turns_tsx}) * 360}}deg)`"));
                }
            }
        }
        "ColoredBox" | "Material" => {
            if let Some(color) = wrapper.named_args.get("color") {
                if color.expr().qualified() != Some(("Colors", "transparent")) {
                    if let Some(c) = crate::expr::const_fold::fold_dart_color_code(color) {
                        out.set_style("backgroundColor", format!("'{c}'"));
                    } else {
                        out.set_style("backgroundColor", crate::expr::lower_dart_code(color));
                    }
                }
            }
            if let Some(br) = wrapper.named_args.get("borderRadius") {
                for (k, v) in parse_border_radius_styles_code(br) {
                    out.set_style(k, v);
                }
            }
            if let Some(shape) = wrapper.named_args.get("shape") {
                let n = shape.expr().without_const();
                if let Some((callee, args)) = n.call() {
                    if matches!(callee.ident(), Some("StadiumBorder" | "CircleBorder")) {
                        out.set_style("borderRadius", "9999");
                    } else if callee.qualified() == Some(("RoundedRectangleBorder", "circular")) {
                        if let Some(first) = args.first() {
                            let r = crate::lower::styles::eval_simple_const_float(
                                shape.source().text(&first.range),
                            )
                            .unwrap_or_else(|| crate::expr::lower_dart_node(first, shape.source()));
                            out.set_style("borderRadius", r);
                        }
                    } else {
                        for arg in args {
                            if let Some(("borderRadius", br)) = arg.named() {
                                for (k, v) in crate::lower::styles::parse_border_radius_styles_node(
                                    br,
                                    shape.source(),
                                ) {
                                    out.set_style(k, v);
                                }
                            }
                        }
                    }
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
        "Container" | "AnimatedContainer" | "DecoratedBox" | "Ink" | "Ink.image" => {
            if let Some(w) = wrapper.named_args.get("width") {
                out.set_style("width", normalize_axis_dimension_code(w, false));
            }
            if let Some(h) = wrapper.named_args.get("height") {
                out.set_style("height", normalize_axis_dimension_code(h, true));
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
        "DragPhysics" => {
            out.drag_physics = crate::lower::gestures::drag_physics_attrs(&wrapper.named_args);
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
                out.on_drag = Some(normalize_drag_details_callback(&upd.to_string()));
            }
            if let Some(down_cb) = drag_down {
                if out.on_click.is_none() {
                    out.on_click = Some(down_cb.to_string());
                }
            }
            if let Some((state, lo, hi)) = wrapper
                .named_args
                .get("onScaleUpdate")
                .and_then(|cb| crate::lower::gestures::scale_target(&cb.to_string()))
            {
                out.pinch_state = Some(state);
                out.min_scale = lo;
                out.max_scale = hi;
            }
            if let Some((state, lo, hi, radians)) = wrapper
                .named_args
                .get("onScaleUpdate")
                .and_then(|cb| crate::lower::gestures::rotation_target(&cb.to_string()))
            {
                out.rotate_state = Some((state, radians));
                out.min_rotation = lo;
                out.max_rotation = hi;
            }
            if let Some(end) = wrapper.named_args.get("onScaleEnd") {
                out.on_scale_end = Some(end.to_string());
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
        "Transform.flip" => apply_transform_flip(wrapper, out),
        // `AnimatedDefaultTextStyle(style: TextStyle(color: c), ...)`: the color its text
        // inherits (its timing is a `color` transition, `motion.rs`).
        "AnimatedDefaultTextStyle" => {
            if let Some(style) = wrapper.named_args.get("style") {
                if let Some((_, args)) = style.expr().without_const().call() {
                    if let Some(color) = crate::syntax::named(args, "color") {
                        let folded =
                            crate::expr::const_fold::fold_dart_color_node(color, style.source())
                                .map(|c| format!("'{c}'"))
                                .unwrap_or_else(|| {
                                    crate::expr::lower_dart_node(color, style.source())
                                });
                        out.set_style("color", folded);
                    }
                }
            }
        }
        _ => {}
    }
    crate::lower::motion::apply_wrapper_motion(wrapper, out);
}

/// `Transform.flip(flipX: Directionality.of(context) == TextDirection.rtl, child: ...)` (a
/// directional glyph mirrored in right-to-left locales) -> the `rtl:-scale-x-100` class, so
/// the web mirrors it from the document direction; a constant `flipX: true` / `flipY: true`
/// -> `transform: scaleX(-1)` / `scaleY(-1)`; any other condition -> a conditional transform.
fn apply_transform_flip(wrapper: &WidgetNode, out: &mut FoldedWrapperProps) {
    // Each part is a CSS transform function (`scaleX(-1)`) or a `${...}` interpolation.
    let mut parts = Vec::new();
    let mut dynamic = false;
    for (arg, axis) in [("flipX", "X"), ("flipY", "Y")] {
        let Some(v) = wrapper.named_args.get(arg) else { continue };
        let text: String = v.as_str().chars().filter(|c| !c.is_whitespace()).collect();
        match text.as_str() {
            "false" => {}
            "true" => parts.push(format!("scale{axis}(-1)")),
            "Directionality.of(context)==TextDirection.rtl"
            | "TextDirection.rtl==Directionality.of(context)"
                if axis == "X" =>
            {
                if !out.class_names.iter().any(|c| c == "rtl:-scale-x-100") {
                    out.class_names.push("rtl:-scale-x-100".to_string());
                }
            }
            _ => {
                let cond = crate::expr::lower_dart_code(v);
                parts.push(format!("${{({cond}) ? 'scale{axis}(-1)' : 'scale{axis}(1)'}}"));
                dynamic = true;
            }
        }
    }
    if parts.is_empty() {
        return;
    }
    let joined = parts.join(" ");
    out.set_style("transform", if dynamic { format!("`{joined}`") } else { format!("'{joined}'") });
}

/// Rewrites a stock Flutter drag callback into the runtime's `onDrag` signature, which
/// passes the drag's offset from where it started as numbers (`(dx, dy)`):
/// accumulating deltas (`(d) => setState(() => x += d.delta.dx)`) become
/// `(dx) => setState(() => x = dx)`, and `d.localPosition.dx` / `.dy` reads become `dx` /
/// `dy`. Callbacks that already take the offset (`(dx) => ...`) or use the details object
/// any other way are returned unchanged.
pub fn normalize_drag_details_callback(cb: &str) -> String {
    let trimmed = cb.trim();
    let Some(rest) = trimmed.strip_prefix('(') else {
        return cb.to_string();
    };
    let Some(close) = rest.find(')') else {
        return cb.to_string();
    };
    let param = rest[..close].trim();
    if param.is_empty()
        || param == "dx"
        || !param.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || param.starts_with(|c: char| c.is_ascii_digit())
    {
        return cb.to_string();
    }
    let mut body = rest[close + 1..].to_string();
    let mut uses_x = false;
    let mut uses_y = false;
    for (axis, var, used) in [("dx", "dx", &mut uses_x), ("dy", "dy", &mut uses_y)] {
        let delta = format!("{param}.delta.{axis}");
        // `v += d.delta.dx` -> `v = dx`; a delta read any other way is not an offset.
        for start in word_matches(&body, &delta).into_iter().rev() {
            let Some(op) = body[..start].trim_end().strip_suffix("+=") else {
                return cb.to_string();
            };
            let op_at = op.len();
            body = format!(
                "{}={}{var}{}",
                &body[..op_at],
                &body[op_at + 2..start],
                &body[start + delta.len()..]
            );
            *used = true;
        }
        let local = format!("{param}.localPosition.{axis}");
        if contains_word(&body, &local) {
            body = replace_word(&body, &local, var);
            *used = true;
        }
    }
    if !uses_x && !uses_y {
        return cb.to_string();
    }
    let replaced = body;
    if contains_word(&replaced, param) {
        // The details object is used for something besides its local position.
        return cb.to_string();
    }
    let params = if uses_y { "dx, dy" } else { "dx" };
    format!("({params}){replaced}")
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Byte offsets of every occurrence of `needle` in `hay` not embedded in a longer identifier.
fn word_matches(hay: &str, needle: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(pos) = hay[from..].find(needle) {
        let start = from + pos;
        let end = start + needle.len();
        let before_ok =
            hay[..start].chars().next_back().is_none_or(|c| !is_ident_char(c) && c != '.');
        let after_ok = hay[end..].chars().next().is_none_or(|c| !is_ident_char(c));
        if before_ok && after_ok {
            out.push(start);
        }
        from = end;
    }
    out
}

fn contains_word(hay: &str, needle: &str) -> bool {
    !word_matches(hay, needle).is_empty()
}

fn replace_word(hay: &str, needle: &str, with: &str) -> String {
    let mut out = String::with_capacity(hay.len());
    let mut last = 0;
    for start in word_matches(hay, needle) {
        out.push_str(&hay[last..start]);
        out.push_str(with);
        last = start + needle.len();
    }
    out.push_str(&hay[last..]);
    out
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

/// The placeholders a `LayoutBuilder` builder's `constraints.maxWidth` / `constraints.maxHeight`
/// read as ([`crate::parser`]): the parent's size on that axis, which only a size can express (as
/// a percentage, [`normalize_axis_dimension_code`]). Anywhere else (a breakpoint such as
/// `constraints.maxWidth > 600`) they lower to the viewport's size.
pub const LB_MAX_WIDTH: &str = "__ae_lbMaxWidth";
pub const LB_MAX_HEIGHT: &str = "__ae_lbMaxHeight";

/// [`normalize_dimension_code`] for a `width` (`height` false) or `height` (`height` true): a
/// size that is a fraction of the enclosing `LayoutBuilder`'s constraint on the same axis
/// (`constraints.maxWidth`, `constraints.maxWidth * f`, `(constraints.maxWidth * f).clamp(0.0,
/// constraints.maxWidth)`, `constraints.maxWidth > 0 ? constraints.maxWidth : 300`) is that
/// percentage of the parent, as in Flutter; every other size lowers as before.
pub fn normalize_axis_dimension_code(code: &DartCode, height: bool) -> String {
    let sentinel = if height { LB_MAX_HEIGHT } else { LB_MAX_WIDTH };
    if code.as_str().contains(sentinel) {
        if let Some(pct) = layout_builder_percent(code.expr(), code.source(), sentinel) {
            return pct;
        }
    }
    normalize_dimension_code(code)
}

/// [`normalize_axis_dimension_code`] for raw Dart source.
pub fn normalize_axis_dimension(raw: &str, height: bool) -> String {
    let trimmed = raw.trim();
    let sentinel = if height { LB_MAX_HEIGHT } else { LB_MAX_WIDTH };
    if trimmed.contains(sentinel) {
        let code = DartCode::new(trimmed);
        if let Some(pct) = layout_builder_percent(code.expr(), code.source(), sentinel) {
            return pct;
        }
    }
    normalize_dimension(trimmed)
}

/// Whether `s` is a percentage size [`normalize_axis_dimension_code`] produced (`'50%'`,
/// `` `${...}%` ``).
pub fn is_percent_dimension(s: &str) -> bool {
    (s.starts_with('\'') && s.ends_with("%'")) || (s.starts_with('`') && s.ends_with("%`"))
}

/// The fraction of the parent's size a `LayoutBuilder` size expression `node` is, on the axis
/// whose constraint reads as `sentinel`.
enum LbFraction {
    /// The whole constraint.
    One,
    /// `constraint * f`, `f` a lowered expression free of the constraint.
    Times(String),
    /// [`Self::Times`] clamped to the constraint (`[0, 1]`).
    Clamped(String),
}

fn unwrap_lb_node(mut node: &Node) -> &Node {
    loop {
        match &node.kind {
            Kind::Group { tag: "paren" | "code" | "expr", children } if children.len() == 1 => {
                node = &children[0]
            }
            Kind::Prefix { op, operand } if op == "const" => node = operand,
            _ => return node,
        }
    }
}

fn lb_fraction(
    node: &Node,
    file: &crate::syntax::SourceFile,
    sentinel: &str,
) -> Option<LbFraction> {
    let node = unwrap_lb_node(node);
    let mentions = |n: &Node| file.text(&n.range).contains(sentinel);
    let is_sentinel = |n: &Node| unwrap_lb_node(n).ident() == Some(sentinel);
    match &node.kind {
        Kind::Ident(name) if name == sentinel => Some(LbFraction::One),
        Kind::Group { tag: "binary", children } if children.len() == 2 => {
            let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
            if op != "*" {
                return None;
            }
            let f = if is_sentinel(&children[0]) {
                &children[1]
            } else if is_sentinel(&children[1]) {
                &children[0]
            } else {
                return None;
            };
            if mentions(f) {
                return None;
            }
            Some(LbFraction::Times(crate::expr::lower_dart_node(unwrap_lb_node(f), file)))
        }
        // `(x).clamp(0, constraint)`: at most the whole constraint.
        Kind::Call { callee, args } => {
            let positional: Vec<&Node> = args.iter().filter(|a| a.named().is_none()).collect();
            let (inner, lo, hi) = match &unwrap_lb_node(callee).kind {
                Kind::Member { target, name, null_safe: false }
                    if name == "clamp" && positional.len() == 2 =>
                {
                    (target.as_ref(), Some(positional[0]), positional[1])
                }
                // `min(x, constraint)` / `math.min(x, constraint)` (either order).
                _ if positional.len() == 2
                    && (unwrap_lb_node(callee).ident() == Some("min")
                        || unwrap_lb_node(callee).member().map(|(_, n)| n) == Some("min")) =>
                {
                    if is_sentinel(positional[1]) {
                        (positional[0], None, positional[1])
                    } else {
                        (positional[1], None, positional[0])
                    }
                }
                _ => return None,
            };
            if !is_sentinel(hi) {
                return None;
            }
            if let Some(lo) = lo {
                let lo_text = file.text(&unwrap_lb_node(lo).range).trim();
                if !matches!(lo_text, "0" | "0.0") {
                    return None;
                }
            }
            match lb_fraction(inner, file, sentinel)? {
                LbFraction::One => Some(LbFraction::One),
                LbFraction::Times(f) | LbFraction::Clamped(f) => Some(LbFraction::Clamped(f)),
            }
        }
        // `constraint > 0 ? constraint : 300`, `constraint.isFinite ? constraint : 300`: a
        // guard on the constraint picks the branch that reads it (inside a `LayoutBuilder` the
        // constraint is the parent's bounded size).
        Kind::Ternary { cond, then, els } if mentions(cond) => {
            if mentions(then) && !mentions(els) {
                lb_fraction(then, file, sentinel)
            } else if mentions(els) && !mentions(then) {
                lb_fraction(els, file, sentinel)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn layout_builder_percent(
    node: &Node,
    file: &crate::syntax::SourceFile,
    sentinel: &str,
) -> Option<String> {
    let pct = |f: f64| {
        let v = (f * 100.0 * 1000.0).round() / 1000.0;
        format!("'{v}%'")
    };
    Some(match lb_fraction(node, file, sentinel)? {
        LbFraction::One => "'100%'".to_string(),
        LbFraction::Times(f) => match f.trim().parse::<f64>() {
            Ok(v) => pct(v),
            Err(_) => format!("`${{({f}) * 100}}%`"),
        },
        LbFraction::Clamped(f) => match f.trim().parse::<f64>() {
            Ok(v) => pct(v.clamp(0.0, 1.0)),
            Err(_) => format!("`${{Math.min(Math.max(({f}), 0), 1) * 100}}%`"),
        },
    })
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

    #[test]
    fn folds_drag_details_local_position_into_the_coordinate_callback() {
        let src = r#"
GestureDetector(
  onHorizontalDragUpdate: (details) => setState(() => dragX = details.localPosition.dx),
  child: Container(width: 52, height: 52),
)
"#;
        let root = parse_widget(&DartCode::authored(src)).expect("parsed widget");
        let (_inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(folded.on_drag.as_deref(), Some("(dx) => setState(() => dragX = dx)"));

        assert_eq!(
            normalize_drag_details_callback(
                "(d) { setState(() { p = Offset(d.localPosition.dx, d.localPosition.dy); }); }"
            ),
            "(dx, dy) { setState(() { p = Offset(dx, dy); }); }"
        );
        // Already the coordinate, or the details object used otherwise: unchanged.
        assert_eq!(normalize_drag_details_callback("(dx) => _seek(dx)"), "(dx) => _seek(dx)");
        assert_eq!(
            normalize_drag_details_callback("(d) => _move(d.delta.dx + d.localPosition.dx)"),
            "(d) => _move(d.delta.dx + d.localPosition.dx)"
        );
        assert_eq!(
            normalize_drag_details_callback("(d) => setState(() => d.velocity)"),
            "(d) => setState(() => d.velocity)"
        );
        // Accumulated deltas are the offset from the drag's start.
        assert_eq!(
            normalize_drag_details_callback(
                "(details) => setState(() => dragX += details.delta.dx)"
            ),
            "(dx) => setState(() => dragX = dx)"
        );
        assert_eq!(
            normalize_drag_details_callback(
                "(d) { setState(() { x += d.delta.dx; y += d.delta.dy; }); }"
            ),
            "(dx, dy) { setState(() { x = dx; y = dy; }); }"
        );
        // A longer identifier ending in the parameter's name is not the parameter.
        assert_eq!(
            normalize_drag_details_callback("(d) => _seek(old.localPosition.dx)"),
            "(d) => _seek(old.localPosition.dx)"
        );
    }

    #[test]
    fn folds_transform_flip() {
        let rtl = r#"
Transform.flip(
  flipX: Directionality.of(context) == TextDirection.rtl,
  child: const Text('→'),
)
"#;
        let root = parse_widget(&DartCode::authored(rtl)).expect("parsed widget");
        let (inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(inner.widget_type, "Text");
        assert_eq!(folded.class_names, vec!["rtl:-scale-x-100".to_string()]);
        assert_eq!(folded.get_style("transform"), None);

        let fixed = "Transform.flip(flipX: true, flipY: true, child: const Text('A'))";
        let root = parse_widget(&DartCode::authored(fixed)).expect("parsed widget");
        let (_inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(folded.get_style("transform"), Some("'scaleX(-1) scaleY(-1)'"));

        let dynamic = "Transform.flip(flipY: upsideDown, child: const Text('A'))";
        let root = parse_widget(&DartCode::authored(dynamic)).expect("parsed widget");
        let (_inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(
            folded.get_style("transform"),
            Some("`${(upsideDown) ? 'scaleY(-1)' : 'scaleY(1)'}`")
        );
    }

    #[test]
    fn center_does_not_fold_into_constrained_box() {
        let src = r#"
Center(
  child: ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: 640),
    child: Column(children: [Text('hi')]),
  ),
)
"#;
        let root = parse_widget(&DartCode::authored(src)).expect("parsed widget");
        let (inner, folded) = fold_wrapper_chain(&root);
        assert_eq!(inner.widget_type, "Center");
        assert_eq!(folded.get_style("alignItems"), Some("'center'"));
        assert_eq!(folded.get_style("justifyContent"), Some("'center'"));
        assert_eq!(folded.get_style("maxWidth"), None);
    }
}
