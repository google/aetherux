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

//! Lowers Jetpack Compose `Modifier` chains into canonical TSX `className`,
//! `style={{ ... }}`, semantic tag overrides, and DOM/accessibility/gesture
//! attributes.

use crate::ast::{CallArg, Expr, LambdaExpr, LambdaParam};
use crate::expr::const_fold::{eval_static_float, eval_static_int};
use crate::expr::{format_float, quote_js_string, ExprLowerContext};
use crate::lower::actions::lower_action_handler;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    apply_shape_radius, apply_text_style_expr, find_arg, lower_alignment_2d_self,
    lower_alignment_single, lower_color_style_val, lower_dimension_style_val, lower_font_style_val,
    lower_font_weight_style_val, lower_text_align_val, lower_text_decoration_val,
    try_lower_brush_gradient, try_lower_color_expr,
};

/// Result of lowering a Compose `Modifier` chain.
#[derive(Clone, Debug, Default)]
pub struct LoweredModifier {
    pub classes: Vec<String>,
    pub dynamic_classes: Vec<String>,
    pub styles: Vec<(String, String)>,
    pub attrs: Vec<(String, String)>,
    pub semantic_tag: Option<String>,
    pub focus_requester_var: Option<String>,
}

impl LoweredModifier {
    /// Formats the combined `className` attribute (`className="..."` or `className={...}`), if any.
    pub fn format_class_name_attr(&self) -> Option<String> {
        if self.classes.is_empty() && self.dynamic_classes.is_empty() {
            return None;
        }
        if self.dynamic_classes.is_empty() {
            return Some(format!("className=\"{}\"", self.classes.join(" ")));
        }
        if self.classes.is_empty() && self.dynamic_classes.len() == 1 {
            return Some(format!("className={{{}}}", self.dynamic_classes[0]));
        }
        let mut parts = Vec::new();
        if !self.classes.is_empty() {
            parts.push(quote_js_string(&format!("{} ", self.classes.join(" "))));
        }
        for dc in &self.dynamic_classes {
            parts.push(format!("({dc})"));
        }
        Some(format!("className={{{}}}", parts.join(" + ")))
    }
}

/// Returns `true` if `expr` is a `Modifier` chain or conditional `Modifier` expression.
pub fn is_modifier_expr(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Ident(name, _) => name == "Modifier",
        Expr::Member { target, .. } => is_modifier_expr(target, ctx),
        Expr::Call { callee, .. } => is_modifier_expr(callee, ctx),
        Expr::IfExpr { then_branch, else_branch, .. } => {
            extract_branch_last_expr(then_branch).is_some_and(|e| is_modifier_expr(e, ctx))
                || extract_branch_last_expr(else_branch).is_some_and(|e| is_modifier_expr(e, ctx))
        }
        Expr::WhenExpr { branches, .. } => branches
            .iter()
            .any(|b| extract_branch_last_expr(&b.body).is_some_and(|e| is_modifier_expr(e, ctx))),
        _ => false,
    }
}

fn extract_branch_last_expr(stmts: &[crate::ast::Stmt]) -> Option<&Expr> {
    match stmts.last()? {
        crate::ast::Stmt::Expr(e) | crate::ast::Stmt::Return { value: Some(e), .. } => Some(e),
        _ => None,
    }
}

/// The declarative transitions a modifier step implies (STATE_SEMANTICS.md §17, §30): a modifier
/// reading an `animate*AsState` value animates its property with that value's spec, and
/// `animateContentSize()` animates the node's width and height.
fn note_modifier_motion(
    name: &str,
    args: &[crate::ast::CallArg],
    trailing: Option<&crate::ast::LambdaExpr>,
    ctx: &ExprLowerContext,
    out: &mut LoweredModifier,
) {
    use crate::lower::motion;
    if name == "animateContentSize" {
        let spec = find_arg(args, "animationSpec", Some(0))
            .and_then(|s| motion::motion_of_spec(s, ctx))
            .unwrap_or_else(|| crate::expr::AnimatedValueSpec::spring("spring"));
        motion::push_transition(&mut out.styles, &spec.css_entry("width,height"));
        return;
    }
    let Some(property) = motion::modifier_property(name) else { return };
    let specs = motion::animated_values_in(args, trailing, ctx);
    if let Some(spec) = specs.first() {
        motion::push_transition(&mut out.styles, &spec.css_entry(property));
    }
}

/// Lowers a `Modifier` chain expression in left-to-right source order.
pub fn lower_modifier_chain(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> LoweredModifier {
    let mut out = LoweredModifier::default();
    apply_modifier_expr(expr, ctx, hooks, &mut out);
    if out.styles.iter().any(|(k, v)| k == "position" && v == "'relative'")
        && out.styles.iter().any(|(k, v)| k == "width" && v == "'100%'")
        && !out.styles.iter().any(|(k, _)| k == "right")
    {
        if let Some(left_val) =
            out.styles.iter().rev().find(|(k, _)| k == "left").map(|(_, v)| v.clone())
        {
            if left_val != "0" && left_val != "0.0" {
                for (k, v) in &mut out.styles {
                    if k == "position" && v == "'relative'" {
                        *v = "'absolute'".to_string();
                    }
                }
                out.styles.retain(|(k, v)| !(k == "width" && v == "'100%'"));
                out.styles.push(("right".to_string(), left_val));
            }
        }
    }
    if let Some(fr_var) = &out.focus_requester_var {
        if !out.attrs.iter().any(|(k, _)| k == "id") {
            out.attrs.push(("id".to_string(), format!("\"focus_{fr_var}\"")));
        }
    }
    out
}

fn apply_modifier_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Call { callee, args, trailing_lambda, .. } => match callee.as_ref() {
            Expr::Member { target, name, .. } => {
                apply_modifier_expr(target, ctx, hooks, out);
                if name == "then" {
                    if let Some(first) = args.first() {
                        apply_modifier_expr(&first.value, ctx, hooks, out);
                    }
                } else {
                    apply_modifier_step(
                        name,
                        args.as_slice(),
                        trailing_lambda.as_deref(),
                        ctx,
                        hooks,
                        out,
                    );
                    note_modifier_motion(name, args, trailing_lambda.as_deref(), ctx, out);
                }
            }
            Expr::Ident(name, _) => {
                apply_modifier_step(
                    name,
                    args.as_slice(),
                    trailing_lambda.as_deref(),
                    ctx,
                    hooks,
                    out,
                );
                note_modifier_motion(name, args, trailing_lambda.as_deref(), ctx, out);
            }
            _ => {}
        },
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let cond_js = ctx.lower_expr(cond);
            let then_mod = extract_branch_last_expr(then_branch)
                .map(|e| lower_modifier_chain(e, ctx, hooks))
                .unwrap_or_default();
            let else_mod = extract_branch_last_expr(else_branch)
                .map(|e| lower_modifier_chain(e, ctx, hooks))
                .unwrap_or_default();
            merge_conditional_modifiers(&cond_js, then_mod, else_mod, out);
        }
        Expr::WhenExpr { subject, branches, .. } => {
            let subj_js = subject.as_ref().map(|s| ctx.lower_expr(s));
            let mut acc = LoweredModifier::default();
            for branch in branches.iter().rev() {
                let b_mod = extract_branch_last_expr(&branch.body)
                    .map(|e| lower_modifier_chain(e, ctx, hooks))
                    .unwrap_or_default();
                if branch.is_else || branch.conditions.is_empty() {
                    acc = b_mod;
                    continue;
                }
                let conds: Vec<String> = branch
                    .conditions
                    .iter()
                    .map(|c| match c {
                        crate::ast::WhenCond::Expr(e) => {
                            let rhs = ctx.lower_expr(e);
                            if let Some(s) = &subj_js {
                                format!("({s} === {rhs})")
                            } else {
                                rhs
                            }
                        }
                        crate::ast::WhenCond::In { negated, expr } => {
                            let coll = ctx.lower_expr(expr);
                            let s = subj_js.as_deref().unwrap_or("undefined");
                            if *negated {
                                format!("!{coll}.includes({s})")
                            } else {
                                format!("{coll}.includes({s})")
                            }
                        }
                        crate::ast::WhenCond::Is { .. } => "true".to_string(),
                    })
                    .collect();
                let cond_str = if conds.len() == 1 {
                    conds[0].clone()
                } else {
                    format!("({})", conds.join(" || "))
                };
                let mut next = LoweredModifier::default();
                merge_conditional_modifiers(&cond_str, b_mod, acc, &mut next);
                acc = next;
            }
            for cls in acc.classes {
                push_unique_class(&mut out.classes, &cls);
            }
            out.dynamic_classes.extend(acc.dynamic_classes);
            out.styles.extend(acc.styles);
            out.attrs.extend(acc.attrs);
            if acc.semantic_tag.is_some() {
                out.semantic_tag = acc.semantic_tag;
            }
        }
        _ => {}
    }
}

fn expand_border_shorthand_for_branch(styles: &mut Vec<(String, String)>) {
    let mut expanded = Vec::with_capacity(styles.len() + 2);
    for (k, v) in styles.drain(..) {
        if k == "border" {
            let trimmed = v.trim();
            if trimmed.len() >= 2
                && ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
                    || (trimmed.starts_with('"') && trimmed.ends_with('"')))
            {
                let inner = &trimmed[1..trimmed.len() - 1];
                let parts: Vec<&str> = inner.splitn(3, ' ').collect();
                if parts.len() == 3 {
                    expanded.push(("borderWidth".to_string(), quote_js_string(parts[0])));
                    expanded.push(("borderStyle".to_string(), quote_js_string(parts[1])));
                    expanded.push(("borderColor".to_string(), quote_js_string(parts[2])));
                    continue;
                }
            }
        }
        expanded.push((k, v));
    }
    *styles = expanded;
}

fn merge_conditional_modifiers(
    cond_js: &str,
    mut then_mod: LoweredModifier,
    mut else_mod: LoweredModifier,
    out: &mut LoweredModifier,
) {
    let then_border =
        then_mod.styles.iter().rev().find(|(k, _)| k == "border").map(|(_, v)| v.as_str());
    let else_border =
        else_mod.styles.iter().rev().find(|(k, _)| k == "border").map(|(_, v)| v.as_str());
    if then_border != else_border
        || then_mod.styles.iter().any(|(k, _)| k == "borderWidth" || k == "borderColor")
        || else_mod.styles.iter().any(|(k, _)| k == "borderWidth" || k == "borderColor")
    {
        expand_border_shorthand_for_branch(&mut then_mod.styles);
        expand_border_shorthand_for_branch(&mut else_mod.styles);
    }

    let mut keys: Vec<String> = Vec::new();
    for (k, _) in then_mod.styles.iter().chain(else_mod.styles.iter()) {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }

    for k in keys {
        let prev_val = out.styles.iter().rev().find(|(ok, _)| ok == &k).map(|(_, ov)| ov.as_str());
        let default_unset = match k.as_str() {
            "borderWidth" => "0",
            "borderStyle" => "'solid'",
            "borderColor" => "'transparent'",
            _ => "''",
        };
        let fallback = prev_val.unwrap_or(default_unset);
        let tv = then_mod
            .styles
            .iter()
            .rev()
            .find(|(tk, _)| tk == &k)
            .map(|(_, v)| v.as_str())
            .unwrap_or(fallback);
        let ev = else_mod
            .styles
            .iter()
            .rev()
            .find(|(ek, _)| ek == &k)
            .map(|(_, v)| v.as_str())
            .unwrap_or(fallback);
        if tv == ev {
            out.styles.push((k, tv.to_string()));
        } else {
            out.styles.push((k, format!("({cond_js} ? {tv} : {ev})")));
        }
    }

    for cls in &then_mod.classes {
        if else_mod.classes.contains(cls) {
            push_unique_class(&mut out.classes, cls);
        }
    }
    let then_only: Vec<&str> = then_mod
        .classes
        .iter()
        .filter(|c| !else_mod.classes.contains(c))
        .map(String::as_str)
        .collect();
    let else_only: Vec<&str> = else_mod
        .classes
        .iter()
        .filter(|c| !then_mod.classes.contains(c))
        .map(String::as_str)
        .collect();
    if !then_only.is_empty() || !else_only.is_empty() {
        let t_str = quote_js_string(&then_only.join(" "));
        let e_str = quote_js_string(&else_only.join(" "));
        out.dynamic_classes.push(format!("({cond_js} ? {t_str} : {e_str})"));
    }
    out.dynamic_classes.extend(then_mod.dynamic_classes);
    out.dynamic_classes.extend(else_mod.dynamic_classes);

    for (k, v) in then_mod.attrs {
        if !out.attrs.iter().any(|(ak, _)| ak == &k) {
            out.attrs.push((k, v));
        }
    }
    for (k, v) in else_mod.attrs {
        if !out.attrs.iter().any(|(ak, _)| ak == &k) {
            out.attrs.push((k, v));
        }
    }
    if out.semantic_tag.is_none() {
        out.semantic_tag = then_mod.semantic_tag.or(else_mod.semantic_tag);
    }
}

fn apply_modifier_step(
    name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    match name {
        // Class presets & className
        "className" => {
            if let Some(first) = args.first() {
                if let Expr::StringLit(s, _) = &first.value {
                    for token in s.split_whitespace() {
                        if !token.is_empty() && !out.classes.iter().any(|c| c == token) {
                            out.classes.push(token.to_string());
                        }
                    }
                } else {
                    out.dynamic_classes.push(ctx.lower_expr(&first.value));
                }
            }
        }
        "skeleton" => {
            push_unique_class(&mut out.classes, "skeleton-card");
            push_unique_class(&mut out.classes, "animate-pulse");
        }
        "spinner" => {
            push_unique_class(&mut out.classes, "spinner");
            push_unique_class(&mut out.classes, "animate-spin");
        }
        "tableResponsive" => {
            push_unique_class(&mut out.classes, "table-responsive");
        }
        "mirrorInRtl" | "autoMirror" => {
            let enabled =
                args.first().map(|a| !matches!(a.value, Expr::BoolLit(false, _))).unwrap_or(true);
            if enabled {
                push_unique_class(&mut out.classes, "rtl:-scale-x-100");
            }
        }

        // Semantic tags & headings
        "a11yHeadingLevel" => {
            if let Some(first) = args.first() {
                if let Some(lvl) = eval_static_int(&first.value) {
                    if (1..=6).contains(&lvl) {
                        out.semantic_tag = Some(format!("h{lvl}"));
                    }
                }
            }
        }
        "paragraph" => out.semantic_tag = Some("p".to_string()),
        "strong" | "bold" if args.is_empty() => out.semantic_tag = Some("strong".to_string()),
        "emphasis" | "italic" if args.is_empty() => out.semantic_tag = Some("em".to_string()),
        "underline" if args.is_empty() => out.semantic_tag = Some("u".to_string()),
        "strikethrough" | "del" if args.is_empty() => out.semantic_tag = Some("s".to_string()),
        "code" if args.is_empty() => out.semantic_tag = Some("code".to_string()),
        "pre" if args.is_empty() => out.semantic_tag = Some("pre".to_string()),
        "small" if args.is_empty() => out.semantic_tag = Some("small".to_string()),
        "mark" if args.is_empty() => out.semantic_tag = Some("mark".to_string()),
        "kbd" if args.is_empty() => out.semantic_tag = Some("kbd".to_string()),
        "blockquote" if args.is_empty() => out.semantic_tag = Some("blockquote".to_string()),
        "hr" if args.is_empty() => out.semantic_tag = Some("hr".to_string()),
        "semanticTag" => {
            if let Some(first) = args.first() {
                if let Some(tag) = resolve_semantic_tag_name(&first.value) {
                    out.semantic_tag = Some(tag);
                }
            }
        }

        // Sizing & Dimensions
        "fillMaxWidth" => {
            let pct = extract_fraction_pct(args.first().map(|a| &a.value));
            out.styles.push(("width".to_string(), quote_js_string(&pct)));
        }
        "fillMaxHeight" => {
            let pct = extract_fraction_pct(args.first().map(|a| &a.value));
            out.styles.push(("height".to_string(), quote_js_string(&pct)));
        }
        "fillMaxSize" => {
            let pct = extract_fraction_pct(args.first().map(|a| &a.value));
            out.styles.push(("width".to_string(), quote_js_string(&pct)));
            out.styles.push(("height".to_string(), quote_js_string(&pct)));
        }
        "width" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("width".to_string(), lower_dimension_style_val(&first.value, ctx)));
                if !out
                    .styles
                    .iter()
                    .any(|(k, _)| k == "flexShrink" || k == "flex" || k == "flexGrow")
                {
                    out.styles.push(("flexShrink".to_string(), "0".to_string()));
                }
            }
        }
        "height" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("height".to_string(), lower_dimension_style_val(&first.value, ctx)));
                if !out
                    .styles
                    .iter()
                    .any(|(k, _)| k == "flexShrink" || k == "flex" || k == "flexGrow")
                {
                    out.styles.push(("flexShrink".to_string(), "0".to_string()));
                }
            }
        }
        "size" => {
            if args.len() == 1 && args[0].name.is_none() {
                let v = lower_dimension_style_val(&args[0].value, ctx);
                out.styles.push(("width".to_string(), v.clone()));
                out.styles.push(("height".to_string(), v));
            } else {
                if let Some(w) = find_arg(args, "width", Some(0)) {
                    out.styles.push(("width".to_string(), lower_dimension_style_val(w, ctx)));
                }
                if let Some(h) = find_arg(args, "height", Some(1)) {
                    out.styles.push(("height".to_string(), lower_dimension_style_val(h, ctx)));
                }
            }
            if !out.styles.iter().any(|(k, _)| k == "flexShrink" || k == "flex" || k == "flexGrow")
            {
                out.styles.push(("flexShrink".to_string(), "0".to_string()));
            }
        }
        "minWidth" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("minWidth".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "maxWidth" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("maxWidth".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "minHeight" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("minHeight".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "maxHeight" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("maxHeight".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "sizeIn" => {
            for (k_kt, k_css) in [
                ("minWidth", "minWidth"),
                ("minHeight", "minHeight"),
                ("maxWidth", "maxWidth"),
                ("maxHeight", "maxHeight"),
            ] {
                if let Some(e) = find_arg(args, k_kt, None) {
                    out.styles.push((k_css.to_string(), lower_dimension_style_val(e, ctx)));
                }
            }
        }
        "widthIn" => {
            if let Some(e) = find_arg(args, "min", Some(0)) {
                out.styles.push(("minWidth".to_string(), lower_dimension_style_val(e, ctx)));
            }
            if let Some(e) = find_arg(args, "max", Some(1)) {
                out.styles.push(("maxWidth".to_string(), lower_dimension_style_val(e, ctx)));
            }
        }
        "heightIn" => {
            if let Some(e) = find_arg(args, "min", Some(0)) {
                out.styles.push(("minHeight".to_string(), lower_dimension_style_val(e, ctx)));
            }
            if let Some(e) = find_arg(args, "max", Some(1)) {
                out.styles.push(("maxHeight".to_string(), lower_dimension_style_val(e, ctx)));
            }
        }
        "defaultMinSize" => {
            for (k_kt, pos, k_css) in [("minWidth", 0, "minWidth"), ("minHeight", 1, "minHeight")] {
                if let Some(e) = find_arg(args, k_kt, Some(pos)) {
                    let is_unspecified =
                        matches!(e, Expr::Member { name, .. } if name == "Unspecified");
                    if !is_unspecified && !out.styles.iter().any(|(k, _)| k == k_css) {
                        out.styles.push((k_css.to_string(), lower_dimension_style_val(e, ctx)));
                    }
                }
            }
        }
        "wrapContentSize" | "wrapContentWidth" | "wrapContentHeight" => {
            if let Some(align_arg) = find_arg(args, "align", Some(0)) {
                if let Some((ai, js)) = lower_alignment_2d_self(align_arg) {
                    out.styles.push(("alignSelf".to_string(), ai.to_string()));
                    out.styles.push(("justifySelf".to_string(), js.to_string()));
                } else if let Some(ai) = lower_alignment_single(align_arg) {
                    out.styles.push(("alignSelf".to_string(), ai));
                }
            } else {
                if !out.styles.iter().any(|(k, _)| k == "alignSelf") {
                    out.styles.push(("alignSelf".to_string(), "'flex-start'".to_string()));
                }
                if name != "wrapContentHeight"
                    && !out.styles.iter().any(|(k, _)| k == "justifySelf")
                {
                    out.styles.push(("justifySelf".to_string(), "'flex-start'".to_string()));
                }
            }
        }

        // Padding
        "padding" | "paddingAll" | "absolutePadding" => {
            if args.len() == 1 && apply_padding_values_expr(&args[0].value, ctx, &mut out.styles) {
                return;
            }
            apply_padding_args(args, ctx, &mut out.styles);
        }
        "paddingHorizontal" => {
            if let Some(first) = args.first() {
                let v = lower_dimension_style_val(&first.value, ctx);
                out.styles.push(("paddingLeft".to_string(), v.clone()));
                out.styles.push(("paddingRight".to_string(), v));
            }
        }
        "paddingVertical" => {
            if let Some(first) = args.first() {
                let v = lower_dimension_style_val(&first.value, ctx);
                out.styles.push(("paddingTop".to_string(), v.clone()));
                out.styles.push(("paddingBottom".to_string(), v));
            }
        }
        "paddingTop" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("paddingTop".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "paddingBottom" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "paddingBottom".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "paddingLeft" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "paddingLeft".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "paddingRight" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "paddingRight".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "paddingStart" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "paddingInlineStart".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "paddingEnd" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "paddingInlineEnd".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }

        // Margin
        "margin" | "marginAll" => {
            let has_named = args.iter().any(|a| a.name.is_some());
            if !has_named && args.len() == 1 {
                out.styles
                    .push(("margin".to_string(), lower_dimension_style_val(&args[0].value, ctx)));
            } else if !has_named && args.len() == 2 {
                let h = lower_dimension_style_val(&args[0].value, ctx);
                let v = lower_dimension_style_val(&args[1].value, ctx);
                out.styles.push(("marginLeft".to_string(), h.clone()));
                out.styles.push(("marginRight".to_string(), h));
                out.styles.push(("marginTop".to_string(), v.clone()));
                out.styles.push(("marginBottom".to_string(), v));
            } else {
                for arg in args {
                    let val = lower_dimension_style_val(&arg.value, ctx);
                    match arg.name.as_deref() {
                        Some("all") | None => out.styles.push(("margin".to_string(), val)),
                        Some("horizontal") => {
                            out.styles.push(("marginLeft".to_string(), val.clone()));
                            out.styles.push(("marginRight".to_string(), val));
                        }
                        Some("vertical") => {
                            out.styles.push(("marginTop".to_string(), val.clone()));
                            out.styles.push(("marginBottom".to_string(), val));
                        }
                        Some("top") => out.styles.push(("marginTop".to_string(), val)),
                        Some("bottom") => out.styles.push(("marginBottom".to_string(), val)),
                        Some("left" | "start") => out.styles.push(("marginLeft".to_string(), val)),
                        Some("right" | "end") => out.styles.push(("marginRight".to_string(), val)),
                        _ => {}
                    }
                }
            }
        }
        "marginHorizontal" => {
            if let Some(first) = args.first() {
                let v = lower_dimension_style_val(&first.value, ctx);
                out.styles.push(("marginLeft".to_string(), v.clone()));
                out.styles.push(("marginRight".to_string(), v));
            }
        }
        "marginVertical" => {
            if let Some(first) = args.first() {
                let v = lower_dimension_style_val(&first.value, ctx);
                out.styles.push(("marginTop".to_string(), v.clone()));
                out.styles.push(("marginBottom".to_string(), v));
            }
        }
        "marginTop" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("marginTop".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "marginBottom" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "marginBottom".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "marginLeft" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("marginLeft".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "marginRight" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "marginRight".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "marginStart" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "marginInlineStart".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "marginEnd" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "marginInlineEnd".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }

        // Gap & Flex
        "gap" | "spacing" => {
            if let Some(first) = args.first() {
                out.styles.push(("gap".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "rowGap" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("rowGap".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "columnGap" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("columnGap".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "weight" | "flexGrow" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("flexGrow".to_string(), lower_dimension_style_val(&first.value, ctx)));
                // Compose sizes a weighted child to its share of the space left after the
                // unweighted children, whatever its content: `flexBasis: 0`, and no content
                // minimum on the main axis (min 0 on both axes, as the parent axis is not known
                // here; the cross-axis minimum is moot). `weight(w, fill = false)` lets the child
                // be smaller than its share, so it keeps its content basis.
                let fill = !args.iter().skip(1).any(|a| {
                    matches!(a.name.as_deref(), None | Some("fill"))
                        && matches!(a.value, Expr::BoolLit(false, _))
                });
                if name == "weight" && fill && !ctx.in_flex_wrap {
                    out.styles.retain(|(k, _)| k != "flexShrink");
                    out.styles.push(("flexShrink".to_string(), "1".to_string()));
                    out.styles.push(("flexBasis".to_string(), "0".to_string()));
                    out.styles.push(("minWidth".to_string(), "0".to_string()));
                    out.styles.push(("minHeight".to_string(), "0".to_string()));
                }
            }
        }
        "flexShrink" => {
            if let Some(first) = args.first() {
                out.styles.retain(|(k, _)| k != "flexShrink");
                out.styles
                    .push(("flexShrink".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "flexBasis" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("flexBasis".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "flexWrap" => {
            let wrap = args
                .first()
                .map(|a| match &a.value {
                    Expr::BoolLit(false, _) => "'nowrap'".to_string(),
                    Expr::StringLit(s, _) => quote_js_string(s),
                    _ => "'wrap'".to_string(),
                })
                .unwrap_or_else(|| "'wrap'".to_string());
            out.styles.push(("flexWrap".to_string(), wrap));
        }
        "alignSelf" | "align" => {
            if let Some(first) = args.first() {
                if let Some((ai, js)) = lower_alignment_2d_self(&first.value) {
                    out.styles.push(("alignSelf".to_string(), ai.to_string()));
                    out.styles.push(("justifySelf".to_string(), js.to_string()));
                } else {
                    let v = lower_alignment_single(&first.value)
                        .unwrap_or_else(|| lower_string_or_expr(&first.value, ctx));
                    out.styles.push(("alignSelf".to_string(), v));
                }
            }
        }
        "justifySelf" => {
            if let Some(first) = args.first() {
                let v = lower_alignment_single(&first.value)
                    .unwrap_or_else(|| lower_string_or_expr(&first.value, ctx));
                out.styles.push(("justifySelf".to_string(), v));
            }
        }
        "justifyItems" => {
            if let Some(first) = args.first() {
                let v = lower_alignment_single(&first.value)
                    .unwrap_or_else(|| lower_string_or_expr(&first.value, ctx));
                out.styles.push(("justifyItems".to_string(), v));
            }
        }
        "alignItems" => {
            if let Some(first) = args.first() {
                let v = lower_alignment_single(&first.value)
                    .unwrap_or_else(|| lower_string_or_expr(&first.value, ctx));
                out.styles.push(("alignItems".to_string(), v));
            }
        }
        "justifyContent" => {
            if let Some(first) = args.first() {
                let v = lower_string_or_expr(&first.value, ctx);
                out.styles.push(("justifyContent".to_string(), v));
            }
        }
        "flexDirection" => {
            if let Some(first) = args.first() {
                let v = lower_string_or_expr(&first.value, ctx);
                out.styles.push(("flexDirection".to_string(), v));
            }
        }
        "aspectRatio" => {
            if let Some(first) = args.first() {
                out.styles.push(("aspectRatio".to_string(), ctx.lower_expr(&first.value)));
            }
        }

        // Background, Borders, Radii, Shadows
        "background" | "backgroundColor" => {
            if let Some(b_expr) =
                find_arg(args, "brush", None).or_else(|| find_arg(args, "color", Some(0)))
            {
                if let Some(grad) = try_lower_brush_gradient(b_expr, ctx) {
                    out.styles.push(("backgroundImage".to_string(), grad));
                } else {
                    out.styles
                        .push(("backgroundColor".to_string(), lower_color_style_val(b_expr, ctx)));
                }
            }
            if let Some(s_expr) = find_arg(args, "shape", Some(1)) {
                apply_shape_radius(s_expr, ctx, &mut out.styles);
            }
        }
        "backgroundGradient" => {
            if let Some(first) = args.first() {
                let grad = try_lower_brush_gradient(&first.value, ctx)
                    .unwrap_or_else(|| lower_string_or_expr(&first.value, ctx));
                out.styles.push(("backgroundImage".to_string(), grad));
            }
        }
        "borderRadius" | "cornerRadius" => {
            if let Some(first) = args.first() {
                apply_shape_radius(&first.value, ctx, &mut out.styles);
            }
        }
        "clip" => {
            if !out.styles.iter().any(|(k, _)| k == "overflow") {
                out.styles.push(("overflow".to_string(), "'hidden'".to_string()));
            }
            if let Some(first) = args.first() {
                apply_shape_radius(&first.value, ctx, &mut out.styles);
            }
        }
        "topLeftRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderTopLeftRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "topRightRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderTopRightRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "bottomLeftRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderBottomLeftRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "bottomRightRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderBottomRightRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "topStartRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderTopStartRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "topEndRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderTopEndRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "bottomStartRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderBottomStartRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "bottomEndRadius" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderBottomEndRadius".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "borderNone" => {
            out.styles.push(("border".to_string(), "'none'".to_string()));
        }
        "borderDashed" => {
            lower_border_modifier_with_default_style(
                "border",
                "dashed",
                args,
                ctx,
                &mut out.styles,
            );
        }
        "border" => {
            lower_border_modifier("border", args, ctx, &mut out.styles);
        }
        "borderTop" => {
            lower_border_modifier("borderTop", args, ctx, &mut out.styles);
        }
        "borderBottom" => {
            lower_border_modifier("borderBottom", args, ctx, &mut out.styles);
        }
        "borderLeft" => {
            lower_border_modifier("borderLeft", args, ctx, &mut out.styles);
        }
        "borderRight" => {
            lower_border_modifier("borderRight", args, ctx, &mut out.styles);
        }
        "borderStart" | "borderInlineStart" => {
            lower_border_modifier("borderInlineStart", args, ctx, &mut out.styles);
        }
        "borderEnd" | "borderInlineEnd" => {
            lower_border_modifier("borderInlineEnd", args, ctx, &mut out.styles);
        }
        "borderWidth" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "borderWidth".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "borderColor" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("borderColor".to_string(), lower_color_style_val(&first.value, ctx)));
            }
        }
        "borderStyle" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("borderStyle".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "boxShadow" | "shadow" => {
            if let Some(first) = args.first() {
                out.styles.push(("boxShadow".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "elevation" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("elevation".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "outline" => {
            if let Some(first) = args.first() {
                out.styles.push(("outline".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "outlineOffset" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "outlineOffset".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }

        // Typography on Modifier
        "color" | "textColor" => {
            if let Some(first) = args.first() {
                out.styles.push(("color".to_string(), lower_color_style_val(&first.value, ctx)));
            }
        }
        "fontSize" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("fontSize".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "fontWeight" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "fontWeight".to_string(),
                    lower_font_weight_style_val(&first.value, ctx),
                ));
            }
        }
        "fontStyle" => {
            if let Some(first) = args.first() {
                out.styles.push(("fontStyle".to_string(), lower_font_style_val(&first.value, ctx)));
            }
        }
        "fontFamily" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("fontFamily".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "lineHeight" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("lineHeight".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "letterSpacing" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "letterSpacing".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "textAlign" => {
            if let Some(first) = args.first() {
                out.styles.push(("textAlign".to_string(), lower_text_align_val(&first.value, ctx)));
            }
        }
        "textDecoration" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "textDecoration".to_string(),
                    lower_text_decoration_val(&first.value, ctx),
                ));
            }
        }
        "textTransform" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("textTransform".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "textOverflow" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("textOverflow".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "whiteSpace" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("whiteSpace".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "wordBreak" => {
            if let Some(first) = args.first() {
                out.styles.push(("wordBreak".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "maxLines" => {
            if let Some(first) = args.first() {
                let v = ctx.lower_expr(&first.value);
                out.styles.push(("maxLines".to_string(), v.clone()));
                if v == "1" && !out.styles.iter().any(|(k, _)| k == "whiteSpace") {
                    out.styles.push(("whiteSpace".to_string(), "'nowrap'".to_string()));
                }
            }
        }
        "userSelectable" => {
            let val = args
                .first()
                .map(|a| ctx.lower_expr(&a.value))
                .unwrap_or_else(|| "true".to_string());
            out.styles.push(("userSelectable".to_string(), val));
        }

        // Positioning, Overflow, Effects, Materials
        "position" => {
            if let Some(first) = args.first() {
                out.styles.push(("position".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "top" | "bottom" | "left" | "right" | "start" | "end" => {
            if let Some(first) = args.first() {
                out.styles.push((name.to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "offset" | "absoluteOffset" => {
            if !out.styles.iter().any(|(k, _)| k == "position") {
                out.styles.push(("position".to_string(), "'relative'".to_string()));
            }
            if !out.styles.iter().any(|(k, _)| k == "alignSelf") {
                out.styles.push(("alignSelf".to_string(), "'flex-start'".to_string()));
            }
            if !out.styles.iter().any(|(k, _)| k == "justifySelf") {
                out.styles.push(("justifySelf".to_string(), "'flex-start'".to_string()));
            }
            if let Some(x) = find_arg(args, "x", Some(0)) {
                out.styles.push(("left".to_string(), lower_dimension_style_val(x, ctx)));
            }
            if let Some(y) = find_arg(args, "y", Some(1)) {
                out.styles.push(("top".to_string(), lower_dimension_style_val(y, ctx)));
            }
        }
        "style" => {
            if let Some(first) = args.first() {
                apply_text_style_expr(&first.value, ctx, &mut out.classes, &mut out.styles);
            }
        }
        "zIndex" => {
            if let Some(first) = args.first() {
                out.styles.push(("zIndex".to_string(), ctx.lower_expr(&first.value)));
            }
        }
        "opacity" | "alpha" => {
            if let Some(first) = args.first() {
                out.styles.push(("opacity".to_string(), ctx.lower_expr(&first.value)));
            }
        }
        "cursor" => {
            if let Some(first) = args.first() {
                out.styles.push(("cursor".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "display" => {
            if let Some(first) = args.first() {
                out.styles.push(("display".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "overflow" => {
            if let Some(first) = args.first() {
                out.styles.push(("overflow".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "overflowX" => {
            if let Some(first) = args.first() {
                out.styles.push(("overflowX".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "overflowY" => {
            if let Some(first) = args.first() {
                out.styles.push(("overflowY".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "clipToBounds" | "clipBounds" => {
            out.styles.push(("overflow".to_string(), "'hidden'".to_string()));
        }
        "verticalScroll" | "horizontalScroll" => {
            let axis = if name == "verticalScroll" { "overflowY" } else { "overflowX" };
            out.styles.push((axis.to_string(), "'auto'".to_string()));
            // Scroll-linked state (§13): a remembered `ScrollState` names this scroll view, which
            // the `useScrollOffset` / `useScrollProgress` hooks of `rememberScrollState` link to.
            if let Some(Expr::Ident(state, _)) = args.first().map(|a| &a.value) {
                if hooks.handle_vars.get(state).is_some_and(|(k, _)| k == "scroll_state") {
                    out.attrs.push(("id".to_string(), format!("\"{state}\"")));
                }
            }
        }
        "transform" => {
            if let Some(first) = args.first() {
                out.styles.push(("transform".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "rotate" => {
            if let Some(first) = args.first() {
                if let Some(fv) =
                    crate::expr::const_fold::eval_const_float_with_ctx(&first.value, ctx)
                {
                    out.styles.push((
                        "transform".to_string(),
                        format!("'rotate({}deg)'", format_float(fv)),
                    ));
                } else {
                    let deg = ctx.lower_expr(&first.value);
                    out.styles
                        .push(("transform".to_string(), format!("('rotate(' + ({deg}) + 'deg)')")));
                }
            }
        }
        "scale" => {
            if let Some(first) = args.first() {
                if let Some(fv) =
                    crate::expr::const_fold::eval_const_float_with_ctx(&first.value, ctx)
                {
                    out.styles
                        .push(("transform".to_string(), format!("'scale({})'", format_float(fv))));
                } else {
                    let sc = ctx.lower_expr(&first.value);
                    out.styles
                        .push(("transform".to_string(), format!("('scale(' + ({sc}) + ')')")));
                }
            }
        }
        "surfaceMaterial" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("surfaceMaterial".to_string(), lower_string_or_expr(&first.value, ctx)));
            }
        }
        "backdropBlur" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "backdropBlur".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }
        "hitSlop" => {
            if let Some(first) = args.first() {
                out.styles
                    .push(("hitSlop".to_string(), lower_dimension_style_val(&first.value, ctx)));
            }
        }
        "ripple" | "touchFeedback" => {
            if let Some(c) = find_arg(args, "color", Some(0)) {
                out.styles.push(("touchFeedbackColor".to_string(), lower_color_style_val(c, ctx)));
            }
            if let Some(r) = find_arg(args, "radius", Some(1)) {
                out.styles
                    .push(("touchFeedbackRadius".to_string(), lower_dimension_style_val(r, ctx)));
            }
        }
        "transitionDuration" => {
            if let Some(first) = args.first() {
                out.styles.push((
                    "transitionDuration".to_string(),
                    lower_dimension_style_val(&first.value, ctx),
                ));
            }
        }

        // DOM, Accessibility & Behavior attributes
        "id" | "testTag" => {
            if let Some(first) = args.first() {
                out.attrs.push(("id".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yLabel" | "contentDescription" => {
            if let Some(first) = args.first() {
                out.attrs.push(("aria-label".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yRole" | "semanticsRole" => {
            if let Some(first) = args.first() {
                out.attrs.push(("role".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yHint" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-description".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "title" => {
            if let Some(first) = args.first() {
                out.attrs.push(("title".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yLiveRegion" | "a11yLive" => {
            if let Some(first) = args.first() {
                let v = extract_string_or_enum_lower(&first.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&first.value, ctx));
                out.attrs.push(("aria-live".to_string(), v));
            }
        }
        "a11yHidden" => {
            let v = args
                .first()
                .map(|a| format_jsx_attr_val(&a.value, ctx))
                .unwrap_or_else(|| "\"true\"".to_string());
            out.attrs.push(("aria-hidden".to_string(), v));
        }
        "a11yStateExpanded" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-expanded".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yStateSelected" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-selected".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yStateChecked" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-checked".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yStateDisabled" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-disabled".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yControls" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-controls".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yLabelledBy" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-labelledby".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yDescribedBy" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-describedby".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yValueNow" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-valuenow".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yValueMin" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-valuemin".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yValueMax" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-valuemax".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yValueText" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("aria-valuetext".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "a11yModal" => {
            let v = args
                .first()
                .map(|a| format_jsx_attr_val(&a.value, ctx))
                .unwrap_or_else(|| "{true}".to_string());
            out.attrs.push(("aria-modal".to_string(), v));
        }
        "tabIndex" => {
            if let Some(first) = args.first() {
                out.attrs.push((
                    "tabIndex".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&first.value)),
                ));
            }
        }
        "focusable" => {
            let enabled =
                args.first().map(|a| !matches!(a.value, Expr::BoolLit(false, _))).unwrap_or(true);
            if enabled {
                out.attrs.push(("tabIndex".to_string(), "{0}".to_string()));
            }
        }
        "focusRequester" => {
            if let Some(first) = args.first() {
                if let Expr::Ident(fr_var, _) = ctx.resolve_expr(&first.value) {
                    out.focus_requester_var = Some(fr_var.clone());
                }
            }
        }
        "dir" => {
            if let Some(first) = args.first() {
                out.attrs.push(("dir".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "draggable" => {
            let v = args
                .first()
                .map(|a| format!("{{{}}}", ctx.lower_expr(&a.value)))
                .unwrap_or_else(|| "{true}".to_string());
            out.attrs.push(("draggable".to_string(), v));
        }
        "infiniteAnimation" => {
            if let Some(first) = args.first() {
                out.attrs.push((
                    "infiniteAnimation".to_string(),
                    format_jsx_attr_val(&first.value, ctx),
                ));
            }
        }
        "tableScope" | "scope" => {
            if let Some(first) = args.first() {
                out.attrs.push(("scope".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "colSpan" | "colspan" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("colSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&first.value))));
            }
        }
        "rowSpan" | "rowspan" => {
            if let Some(first) = args.first() {
                out.attrs
                    .push(("rowSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&first.value))));
            }
        }
        "open" => {
            let v = args
                .first()
                .map(|a| format!("{{{}}}", ctx.lower_expr(&a.value)))
                .unwrap_or_else(|| "{true}".to_string());
            out.attrs.push(("open".to_string(), v));
        }

        // Event & Gesture Modifiers
        "clickable" | "onTap" | "onClick" => {
            if let Some(lbl) = find_arg(args, "onClickLabel", None) {
                out.attrs.push(("aria-label".to_string(), format_jsx_attr_val(lbl, ctx)));
            }
            if let Some(role_e) = find_arg(args, "role", None) {
                if let Some(r) = lower_semantics_role_val(role_e) {
                    out.attrs.push(("role".to_string(), format!("\"{r}\"")));
                }
            }
            let statically_disabled = find_arg(args, "enabled", None)
                .is_some_and(|e| matches!(ctx.resolve_expr(e), Expr::BoolLit(false, _)));
            if let Some(en) = find_arg(args, "enabled", None) {
                if statically_disabled {
                    out.attrs.push(("aria-disabled".to_string(), "{true}".to_string()));
                } else if !matches!(ctx.resolve_expr(en), Expr::BoolLit(true, _)) {
                    out.attrs.push((
                        "aria-disabled".to_string(),
                        format!("{{!({})}}", ctx.lower_expr(en)),
                    ));
                }
            }
            if !statically_disabled {
                if let Some(tl) = trailing_lambda {
                    let handler =
                        lower_action_handler(&Expr::Lambda(tl.clone()), "onClick", ctx, hooks);
                    out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                } else if let Some(act_expr) = find_arg(args, "onClick", Some(0)) {
                    let handler = lower_action_handler(act_expr, "onClick", ctx, hooks);
                    out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                } else if name == "clickable" {
                    push_unique_class(&mut out.classes, "clickable");
                }
            }
        }
        // `Modifier.toggleable(value, onValueChange = { v -> ... })`: the whole row is one control
        // that calls `onValueChange(!value)` when tapped (a labeled checkbox or switch row).
        // `Modifier.selectable(selected, onClick = { ... })` taps like `clickable`.
        "toggleable" | "triStateToggleable" | "selectable" => {
            if let Some(role_e) = find_arg(args, "role", None) {
                if let Some(r) = lower_semantics_role_val(role_e) {
                    out.attrs.push(("role".to_string(), format!("\"{r}\"")));
                }
            }
            let state = find_arg(args, "value", Some(0))
                .or_else(|| find_arg(args, "selected", Some(0)))
                .or_else(|| find_arg(args, "state", Some(0)));
            if let Some(v) = state {
                let attr = if name == "selectable" { "aria-selected" } else { "aria-checked" };
                out.attrs.push((attr.to_string(), format!("{{{}}}", ctx.lower_expr(v))));
            }
            let statically_disabled = find_arg(args, "enabled", None)
                .is_some_and(|e| matches!(ctx.resolve_expr(e), Expr::BoolLit(false, _)));
            if !statically_disabled {
                let handler = if name == "toggleable" {
                    let on_change = find_arg(args, "onValueChange", None)
                        .cloned()
                        .or_else(|| trailing_lambda.map(|tl| Expr::Lambda(tl.clone())));
                    match (on_change, state) {
                        (Some(Expr::Lambda(mut l)), Some(v)) => {
                            // The lambda's parameter (or `it`) is the new value, `!value`.
                            let param = match l.params.first() {
                                Some(LambdaParam::Single(p)) => p.clone(),
                                _ => "it".to_string(),
                            };
                            let mut toggle_ctx = ctx.clone();
                            toggle_ctx.aliases.insert(param, format!("(!({}))", ctx.lower_expr(v)));
                            l.params.clear();
                            Some(lower_action_handler(
                                &Expr::Lambda(l),
                                "onClick",
                                &toggle_ctx,
                                hooks,
                            ))
                        }
                        (Some(f), Some(v)) => {
                            Some(format!("() => {}(!({}))", ctx.lower_expr(&f), ctx.lower_expr(v)))
                        }
                        _ => None,
                    }
                } else {
                    find_arg(args, "onClick", None)
                        .cloned()
                        .or_else(|| trailing_lambda.map(|tl| Expr::Lambda(tl.clone())))
                        .map(|act| lower_action_handler(&act, "onClick", ctx, hooks))
                };
                if let Some(h) = handler {
                    out.attrs.push(("onClick".to_string(), format!("{{{h}}}")));
                }
            }
        }
        "combinedClickable" => {
            if let Some(lbl) = find_arg(args, "onClickLabel", None) {
                out.attrs.push(("aria-label".to_string(), format_jsx_attr_val(lbl, ctx)));
            }
            if let Some(role_e) = find_arg(args, "role", None) {
                if let Some(r) = lower_semantics_role_val(role_e) {
                    out.attrs.push(("role".to_string(), format!("\"{r}\"")));
                }
            }
            let statically_disabled = find_arg(args, "enabled", None)
                .is_some_and(|e| matches!(ctx.resolve_expr(e), Expr::BoolLit(false, _)));
            if let Some(en) = find_arg(args, "enabled", None) {
                if statically_disabled {
                    out.attrs.push(("aria-disabled".to_string(), "{true}".to_string()));
                } else if !matches!(ctx.resolve_expr(en), Expr::BoolLit(true, _)) {
                    out.attrs.push((
                        "aria-disabled".to_string(),
                        format!("{{!({})}}", ctx.lower_expr(en)),
                    ));
                }
            }
            if !statically_disabled {
                if let Some(act) = find_arg(args, "onDoubleClick", None)
                    .or_else(|| find_arg(args, "onDoubleTap", None))
                {
                    let handler = lower_action_handler(act, "onDoubleTap", ctx, hooks);
                    out.attrs.push(("onDoubleTap".to_string(), format!("{{{handler}}}")));
                }
                if let Some(act) = find_arg(args, "onLongClick", None)
                    .or_else(|| find_arg(args, "onLongPress", None))
                {
                    let handler = lower_action_handler(act, "onLongPress", ctx, hooks);
                    out.attrs.push(("onLongPress".to_string(), format!("{{{handler}}}")));
                }
                if let Some(tl) = trailing_lambda {
                    if !tl.body.is_empty() {
                        let handler =
                            lower_action_handler(&Expr::Lambda(tl.clone()), "onClick", ctx, hooks);
                        out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                    }
                } else if let Some(act) = find_arg(args, "onClick", None) {
                    if !matches!(act, Expr::Lambda(l) if l.body.is_empty()) {
                        let handler = lower_action_handler(act, "onClick", ctx, hooks);
                        out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                    }
                }
            }
        }
        // Gesture physics (STATE_SEMANTICS.md §31).
        "dragBounds" | "snapPoints" | "releaseSpring" | "transformBounds" => {
            crate::lower::gestures::lower_physics_modifier(name, args, ctx, out);
        }
        "transformable" => {
            crate::lower::gestures::lower_transformable(args, ctx, hooks, out);
        }
        "anchoredDraggable" => {
            crate::lower::gestures::lower_anchored_draggable(args, hooks, out);
        }
        // Once when the fingers lift, with `$event.scale` / `rotation` / `focalX` / `focalY`.
        "onPinchEnd" | "onRotateEnd" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, name, ctx, hooks);
                out.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
        }
        "pointerInput" => {
            if let Some(tl) = trailing_lambda {
                apply_pointer_input_stmts(&tl.body, ctx, hooks, out);
            }
        }
        "semantics" | "clearAndSetSemantics" => {
            if let Some(tl) = trailing_lambda {
                apply_semantics_stmts(&tl.body, ctx, hooks, out);
            }
        }
        "gestureOnDoubleTap" | "onDoubleClick" | "onDoubleTap" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onDoubleTap", ctx, hooks);
                out.attrs.push(("onDoubleTap".to_string(), format!("{{{handler}}}")));
            }
        }
        "gestureOnLongPress" | "onLongPress" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onLongPress", ctx, hooks);
                out.attrs.push(("onLongPress".to_string(), format!("{{{handler}}}")));
            }
        }
        "gestureDragXKey" => {
            if let Some(first) = args.first() {
                if let Expr::StringLit(key, _) = &first.value {
                    let setter = hooks.setter_for(key);
                    out.attrs
                        .push(("onDrag".to_string(), format!("{{(dx: number) => {setter}(dx)}}")));
                }
            }
        }
        "onKeyDown" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onKeyDown", ctx, hooks);
                out.attrs.push(("onKeyDown".to_string(), format!("{{{handler}}}")));
            }
        }
        // `Modifier.zoomable()` / `Modifier.loading("lazy")`: Aether image extensions (pinch to
        // zoom, and lazy or eager loading) as modifiers, so `AsyncImage` keeps its stock signature.
        "zoomable" => {
            let on =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "true".into());
            out.attrs.retain(|(k, _)| k != "zoomable");
            out.attrs.push(("zoomable".to_string(), format!("{{{on}}}")));
        }
        // `Modifier.loading("lazy")` and `Modifier.gallery("id")` (images sharing a lightbox).
        "loading" | "gallery" if args.first().is_some() => {
            let v = format_jsx_attr_val(&args[0].value, ctx);
            out.attrs.retain(|(k, _)| k != name);
            out.attrs.push((name.to_string(), v));
        }
        // `Modifier.formField("destination", required = true, minLength = 2)`: the control's
        // form field name and validation rules, which `rememberTool(form = ...)` and a form submit
        // read. Stock controls take no such parameters, so this is the type-checkable Compose form.
        "formField" => {
            let name_arg = find_arg(args, "name", Some(0));
            let required_arg = find_arg(args, "required", Some(1));
            if let Some(n) = name_arg {
                if !matches!(n, Expr::StringLit(s, _) if s.is_empty()) {
                    out.attrs.retain(|(k, _)| k != "name");
                    out.attrs.push(("name".to_string(), format_jsx_attr_val(n, ctx)));
                }
            }
            if let Some(r) = required_arg {
                out.attrs.retain(|(k, _)| k != "required");
                match r {
                    Expr::BoolLit(true, _) => {
                        out.attrs.push(("required".to_string(), "{true}".to_string()))
                    }
                    Expr::BoolLit(false, _) => {}
                    other => out
                        .attrs
                        .push(("required".to_string(), format!("{{{}}}", ctx.lower_expr(other)))),
                }
            }
            for len_key in ["minLength", "maxLength"] {
                if let Some(v) = find_arg(args, len_key, None) {
                    if !matches!(v, Expr::NullLit(_)) {
                        out.attrs.retain(|(k, _)| k != len_key);
                        out.attrs.push((len_key.to_string(), format!("{{{}}}", ctx.lower_expr(v))));
                    }
                }
            }
            if let Some(pat) = find_arg(args, "pattern", None) {
                if !matches!(pat, Expr::NullLit(_)) {
                    out.attrs.retain(|(k, _)| k != "pattern");
                    out.attrs.push(("pattern".to_string(), format_jsx_attr_val(pat, ctx)));
                }
            }
        }
        "formSubmit" => {
            out.attrs.retain(|(k, _)| k != "type");
            out.attrs.push(("type".to_string(), "\"submit\"".to_string()));
        }
        // `Modifier.onFocusChanged { state -> ... }` (and `onFocusEvent`): the lambda once as
        // `onFocus` with `state.isFocused` true and once as `onBlur` with it false.
        "onFocusChanged" | "onFocusEvent" => {
            if let Some(lambda) = trailing_lambda.or_else(|| match args.first().map(|a| &a.value) {
                Some(Expr::Lambda(l)) => Some(l),
                _ => None,
            }) {
                let param = first_param_name(lambda).unwrap_or("it").to_string();
                for (attr, focused) in [("onFocus", "true"), ("onBlur", "false")] {
                    let mut focus_ctx = ctx.clone();
                    for prop in ["isFocused", "hasFocus", "isCaptured"] {
                        focus_ctx.aliases.insert(format!("{param}.{prop}"), focused.to_string());
                    }
                    let mut body = lambda.clone();
                    body.params.clear();
                    let handler =
                        lower_action_handler(&Expr::Lambda(body), attr, &focus_ctx, hooks);
                    out.attrs.push((attr.to_string(), format!("{{{handler}}}")));
                }
            }
        }
        // `Modifier.onKeyEvent { event -> ... }` (and `onPreviewKeyEvent`): `onKeyDown`, with
        // `event.key == Key.Enter` read as the DOM's `e.key === 'Enter'` and `event.type ==
        // KeyEventType.KeyDown` true. The lambda's `Boolean` result (consumed) is not needed.
        "onKeyEvent" | "onPreviewKeyEvent" => {
            if let Some(lambda) = trailing_lambda.or_else(|| match args.first().map(|a| &a.value) {
                Some(Expr::Lambda(l)) => Some(l),
                _ => None,
            }) {
                let param = first_param_name(lambda).unwrap_or("it").to_string();
                let mut key_ctx = ctx.clone();
                key_ctx.aliases.insert(format!("{param}.key"), "e.key".to_string());
                key_ctx.aliases.insert(format!("{param}.type"), "'KeyDown'".to_string());
                for (prop, js) in [
                    ("isShiftPressed", "e.shiftKey"),
                    ("isCtrlPressed", "e.ctrlKey"),
                    ("isAltPressed", "e.altKey"),
                    ("isMetaPressed", "e.metaKey"),
                ] {
                    key_ctx.aliases.insert(format!("{param}.{prop}"), js.to_string());
                }
                key_ctx.aliases.insert("KeyEventType.KeyDown".to_string(), "'KeyDown'".to_string());
                key_ctx.aliases.insert("KeyEventType.KeyUp".to_string(), "'KeyUp'".to_string());
                for (key, dom) in COMPOSE_KEY_DOM_NAMES {
                    key_ctx.aliases.insert(format!("Key.{key}"), quote_js_string(dom));
                }
                let mut body = lambda.clone();
                body.params = vec![LambdaParam::Single("e".to_string())];
                let handler =
                    lower_action_handler(&Expr::Lambda(body), "onKeyDown", &key_ctx, hooks);
                out.attrs.push(("onKeyDown".to_string(), format!("{{{handler}}}")));
            }
        }
        "onFocus" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onFocus", ctx, hooks);
                out.attrs.push(("onFocus".to_string(), format!("{{{handler}}}")));
            }
        }
        "onBlur" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onBlur", ctx, hooks);
                out.attrs.push(("onBlur".to_string(), format!("{{{handler}}}")));
            }
        }
        "onMouseEnter" | "onHoverStart" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onMouseEnter", ctx, hooks);
                out.attrs.push(("onMouseEnter".to_string(), format!("{{{handler}}}")));
            }
        }
        "onMouseLeave" | "onHoverEnd" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onMouseLeave", ctx, hooks);
                out.attrs.push(("onMouseLeave".to_string(), format!("{{{handler}}}")));
            }
        }
        "onDragStart" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onDragStart", ctx, hooks);
                out.attrs.push(("onDragStart".to_string(), format!("{{{handler}}}")));
            }
        }
        "onDragOver" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onDragOver", ctx, hooks);
                out.attrs.push(("onDragOver".to_string(), format!("{{{handler}}}")));
            }
        }
        "onDragEnd" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onDragEnd", ctx, hooks);
                out.attrs.push(("onDragEnd".to_string(), format!("{{{handler}}}")));
            }
        }
        "onDrop" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, "onDrop", ctx, hooks);
                out.attrs.push(("onDrop".to_string(), format!("{{{handler}}}")));
            }
        }
        "onVisible" | "onHidden" | "onActive" | "onInactive" => {
            let act_opt = trailing_lambda
                .map(|tl| Expr::Lambda(tl.clone()))
                .or_else(|| find_arg(args, "action", None).cloned())
                .or_else(|| find_arg(args, name, None).cloned())
                .or_else(|| args.first().filter(|a| a.name.is_none()).map(|a| a.value.clone()));
            if let Some(act) = act_opt {
                let handler = lower_action_handler(&act, name, ctx, hooks);
                out.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
            if let Some(r) =
                find_arg(args, "ratio", None).or_else(|| find_arg(args, "visibleRatio", None))
            {
                out.attrs.push(("visibleRatio".to_string(), format_jsx_attr_val(r, ctx)));
            }
            if let Some(er) = find_arg(args, "exitRatio", None) {
                out.attrs.push(("exitRatio".to_string(), format_jsx_attr_val(er, ctx)));
            }
            if let Some(dm) = find_arg(args, "dwellMs", None) {
                out.attrs.push(("dwellMs".to_string(), format_jsx_attr_val(dm, ctx)));
            }
            if let Some(once_val) = find_arg(args, "once", None) {
                out.attrs.push(("once".to_string(), format_jsx_attr_val(once_val, ctx)));
            }
            if let Some(grp) =
                find_arg(args, "group", None).or_else(|| find_arg(args, "visibilityGroup", None))
            {
                out.attrs.push(("visibilityGroup".to_string(), format_jsx_attr_val(grp, ctx)));
            }
        }
        "onSwipeLeft"
        | "onSwipeRight"
        | "onSwipeUp"
        | "onSwipeDown"
        | "onSwipe"
        | "onScroll"
        | "onScrollEnd"
        | "onEndReached"
        | "onRefresh"
        | "onSubmit"
        | "onReset"
        | "onLoad"
        | "onError"
        | "onPlay"
        | "onPause"
        | "onEnded"
        | "onTimeUpdate"
        | "onVolumeChange"
        | "onRateChange"
        | "onSeeking"
        | "onSeeked"
        | "onWaiting"
        | "onCanPlay"
        | "onLoadedMetadata"
        | "onFullscreenChange"
        | "onEnterPictureInPicture"
        | "onLeavePictureInPicture"
        | "onPipChange"
        | "onNextTrack"
        | "onPreviousTrack"
        | "onClose"
        | "onCancel"
        | "onNotification"
        | "onCapture"
        | "onScan" => {
            if let Some(act) = extract_action_arg(args, trailing_lambda) {
                let handler = lower_action_handler(&act, name, ctx, hooks);
                out.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
        }
        "dragX" => {
            if let Some(first) = args.first() {
                let key = match ctx.resolve_expr(&first.value) {
                    Expr::StringLit(s, _) => s.clone(),
                    Expr::Ident(id, _) => id.clone(),
                    _ => "dragX".to_string(),
                };
                let setter = hooks.setter_for(&key);
                out.attrs.push(("onDrag".to_string(), format!("{{(dx: number) => {setter}(dx)}}")));
            }
        }
        "dragY" | "gestureDragYKey" => {
            if let Some(first) = args.first() {
                let key = match ctx.resolve_expr(&first.value) {
                    Expr::StringLit(s, _) => s.clone(),
                    Expr::Ident(id, _) => id.clone(),
                    _ => "dragY".to_string(),
                };
                let setter = hooks.setter_for(&key);
                out.attrs.push((
                    "onDrag".to_string(),
                    format!("{{(_dx: number, dy: number) => {setter}(dy)}}"),
                ));
            }
        }
        "lang" | "languageTag" | "locale" => {
            if let Some(first) = args.first() {
                out.attrs.push(("lang".to_string(), format_jsx_attr_val(&first.value, ctx)));
            }
        }
        "facing" => {
            if let Some(first) = args.first() {
                let v = extract_string_or_enum_lower(&first.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&first.value, ctx));
                out.attrs.push(("facing".to_string(), v));
            }
        }
        other => {
            if let Some(ext_fn) = ctx.modifier_extensions.get(other) {
                let mut ext_ctx = ctx.clone();
                for (idx, param) in ext_fn.params.iter().enumerate() {
                    if let Some(arg_expr) =
                        find_arg(args, &param.name, Some(idx)).or(param.default_value.as_ref())
                    {
                        let lowered = ctx.lower_expr(arg_expr);
                        ext_ctx.aliases.insert(param.name.clone(), lowered);
                        ext_ctx
                            .expr_aliases
                            .insert(param.name.clone(), ctx.resolve_expr(arg_expr).clone());
                    }
                }
                let body_expr = ext_fn.expr_body.as_ref().or_else(|| {
                    ext_fn.body.last().and_then(|s| match s {
                        crate::ast::Stmt::Return { value: Some(e), .. }
                        | crate::ast::Stmt::Expr(e) => Some(e),
                        _ => None,
                    })
                });
                if let Some(be) = body_expr {
                    apply_modifier_expr(be, &ext_ctx, hooks, out);
                    return;
                }
            }
            if args.is_empty() {
                if let Some(css_cls) = ctx.css_modifier_classes.get(other) {
                    push_unique_class(&mut out.classes, css_cls);
                }
            }
        }
    }
}

pub fn apply_padding_args(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    let has_named = args.iter().any(|a| a.name.is_some());
    if !has_named && args.len() == 1 {
        styles.push(("padding".to_string(), lower_dimension_style_val(&args[0].value, ctx)));
    } else if !has_named && args.len() == 2 {
        let h = lower_dimension_style_val(&args[0].value, ctx);
        let v = lower_dimension_style_val(&args[1].value, ctx);
        styles.push(("paddingLeft".to_string(), h.clone()));
        styles.push(("paddingRight".to_string(), h));
        styles.push(("paddingTop".to_string(), v.clone()));
        styles.push(("paddingBottom".to_string(), v));
    } else {
        for arg in args {
            let val = lower_dimension_style_val(&arg.value, ctx);
            match arg.name.as_deref() {
                Some("all") | None => styles.push(("padding".to_string(), val)),
                Some("horizontal") => {
                    styles.push(("paddingLeft".to_string(), val.clone()));
                    styles.push(("paddingRight".to_string(), val));
                }
                Some("vertical") => {
                    styles.push(("paddingTop".to_string(), val.clone()));
                    styles.push(("paddingBottom".to_string(), val));
                }
                Some("top") => styles.push(("paddingTop".to_string(), val)),
                Some("bottom") => styles.push(("paddingBottom".to_string(), val)),
                Some("left") => styles.push(("paddingLeft".to_string(), val)),
                Some("right") => styles.push(("paddingRight".to_string(), val)),
                Some("start") => styles.push(("paddingInlineStart".to_string(), val)),
                Some("end") => styles.push(("paddingInlineEnd".to_string(), val)),
                _ => {}
            }
        }
    }
}

pub fn apply_padding_values_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) -> bool {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if fn_name == "PaddingValues" {
                apply_padding_args(args, ctx, styles);
                return true;
            }
        }
    }
    false
}

pub fn apply_border_stroke_expr(
    expr: &Expr,
    shape_expr: Option<&Expr>,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) -> bool {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Call { callee, args, .. } if is_border_stroke_callee(callee) => {
            lower_border_modifier_with_default_style("border", "solid", args, ctx, styles);
            if let Some(se) = shape_expr {
                apply_shape_radius(se, ctx, styles);
            }
            true
        }
        // `if (cond) null else BorderStroke(...)` (or the reverse, or two strokes).
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let (Some(then_e), Some(else_e)) =
                (single_branch_expr(then_branch), single_branch_expr(else_branch))
            else {
                return false;
            };
            let mut then_styles = Vec::new();
            let mut else_styles = Vec::new();
            let then_ok = matches!(then_e, Expr::NullLit(_))
                || apply_border_stroke_expr(then_e, None, ctx, &mut then_styles);
            let else_ok = matches!(else_e, Expr::NullLit(_))
                || apply_border_stroke_expr(else_e, None, ctx, &mut else_styles);
            if !then_ok || !else_ok || (then_styles.is_empty() && else_styles.is_empty()) {
                return false;
            }
            let cond_js = ctx.lower_expr(cond);
            let mut keys: Vec<String> = Vec::new();
            for (k, _) in then_styles.iter().chain(else_styles.iter()) {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
            let empty_val = |k: &str| if k == "borderWidth" { "0" } else { "'none'" };
            for k in keys {
                let pick = |v: &[(String, String)]| {
                    v.iter()
                        .find(|(kk, _)| *kk == k)
                        .map(|(_, val)| val.clone())
                        .unwrap_or_else(|| empty_val(&k).to_string())
                };
                let t = pick(&then_styles);
                let e = pick(&else_styles);
                styles.push((k.clone(), format!("({cond_js}) ? ({t}) : ({e})")));
            }
            if let Some(se) = shape_expr {
                apply_shape_radius(se, ctx, styles);
            }
            true
        }
        _ => false,
    }
}

/// True for `BorderStroke` and qualified `androidx.compose.foundation.BorderStroke`.
fn is_border_stroke_callee(callee: &Expr) -> bool {
    match callee {
        Expr::Ident(n, _) => n == "BorderStroke",
        Expr::Member { name, .. } => name == "BorderStroke",
        _ => false,
    }
}

fn single_branch_expr(stmts: &[crate::ast::Stmt]) -> Option<&Expr> {
    match stmts {
        [crate::ast::Stmt::Expr(e)] => Some(e),
        _ => None,
    }
}

pub fn apply_colors_defaults_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { args, .. } = resolved {
        if let Some(bg) = find_arg(args, "containerColor", None)
            .or_else(|| find_arg(args, "backgroundColor", None))
        {
            styles.push(("backgroundColor".to_string(), lower_color_style_val(bg, ctx)));
        }
        if let Some(fg) = find_arg(args, "contentColor", None) {
            styles.push(("color".to_string(), lower_color_style_val(fg, ctx)));
        }
    }
}

fn lower_border_modifier(
    css_key: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    lower_border_modifier_with_default_style(css_key, "solid", args, ctx, styles);
}

fn lower_border_modifier_with_default_style(
    css_key: &str,
    default_style: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    if args.is_empty() {
        return;
    }
    let first_resolved = ctx.resolve_expr(&args[0].value);
    if let Expr::Call { callee, args: bs_args, .. } = first_resolved {
        if is_border_stroke_callee(callee) {
            lower_border_modifier_with_default_style(css_key, default_style, bs_args, ctx, styles);
            if let Some(shape_expr) = find_arg(args, "shape", Some(1)) {
                apply_shape_radius(shape_expr, ctx, styles);
            }
            return;
        }
    }
    if args.len() == 1 {
        let val = lower_string_or_expr(&args[0].value, ctx);
        styles.push((css_key.to_string(), val));
        return;
    }
    // 2 or 3 args: `(width, color, shape/style)`
    let width_expr = ctx.resolve_expr(find_arg(args, "width", Some(0)).unwrap_or(&args[0].value));
    let color_expr = ctx.resolve_expr(find_arg(args, "color", Some(1)).unwrap_or(&args[1].value));
    let style_str = find_arg(args, "style", None)
        .or_else(|| find_arg(args, "borderStyle", None))
        .and_then(extract_string_or_enum_lower)
        .unwrap_or_else(|| default_style.to_string());

    let static_w_px = match width_expr {
        Expr::IntLit(v, _) => Some(format!("{v}px")),
        Expr::FloatLit(v, _) => Some(format!("{}px", format_float(*v))),
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            if let Some(iv) = eval_static_int(target) {
                Some(format!("{iv}px"))
            } else {
                eval_static_float(target).map(|fv| format!("{}px", format_float(fv)))
            }
        }
        Expr::StringLit(s, _) => Some(s.clone()),
        _ => None,
    };

    if let Some(w_px) = static_w_px {
        if let Some(static_color) = try_lower_color_expr(color_expr) {
            styles.push((
                css_key.to_string(),
                quote_js_string(&format!("{w_px} {style_str} {static_color}")),
            ));
        } else if let Expr::StringLit(c_str, _) = color_expr {
            styles.push((
                css_key.to_string(),
                quote_js_string(&format!("{w_px} {style_str} {c_str}")),
            ));
        } else if let Some(distributed) =
            try_lower_dynamic_border_expr(color_expr, &w_px, &style_str, ctx)
        {
            styles.push((css_key.to_string(), distributed));
        } else {
            // Dynamic color expression (`if (cond) Color1 else Color2`)
            let c_js = lower_color_style_val(color_expr, ctx);
            styles.push((css_key.to_string(), format!("'{w_px} {style_str} ' + ({c_js})")));
        }
    } else if css_key == "border" {
        let w_js = lower_dimension_style_val(width_expr, ctx);
        let c_js = lower_color_style_val(color_expr, ctx);
        styles.push(("borderWidth".to_string(), w_js));
        styles.push(("borderStyle".to_string(), quote_js_string(&style_str)));
        styles.push(("borderColor".to_string(), c_js));
    } else {
        let w_js = lower_dimension_style_val(width_expr, ctx);
        let c_js = lower_color_style_val(color_expr, ctx);
        styles.push((css_key.to_string(), format!("({w_js}) + 'px {style_str} ' + ({c_js})")));
    }

    if let Some(shape_expr) = find_arg(args, "shape", Some(2)) {
        if find_arg(args, "style", None).is_none() {
            apply_shape_radius(shape_expr, ctx, styles);
        }
    }
}

fn try_lower_dynamic_border_expr(
    expr: &Expr,
    w_px: &str,
    style_str: &str,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr(resolved) {
        return Some(quote_js_string(&format!("{w_px} {style_str} {c}")));
    }
    if let Expr::StringLit(c_str, _) = resolved {
        return Some(quote_js_string(&format!("{w_px} {style_str} {c_str}")));
    }
    if let Expr::IfExpr { cond, then_branch, else_branch, .. } = resolved {
        let then_s = then_branch.last()?;
        let else_s = else_branch.last()?;
        let cond_js = ctx.lower_expr(cond);
        let then_js = try_lower_dynamic_border_stmt(then_s, w_px, style_str, ctx)?;
        let else_js = try_lower_dynamic_border_stmt(else_s, w_px, style_str, ctx)?;
        return Some(format!("({cond_js} ? {then_js} : {else_js})"));
    }
    None
}

fn try_lower_dynamic_border_stmt(
    stmt: &crate::ast::Stmt,
    w_px: &str,
    style_str: &str,
    ctx: &ExprLowerContext,
) -> Option<String> {
    match stmt {
        crate::ast::Stmt::Expr(e) => try_lower_dynamic_border_expr(e, w_px, style_str, ctx),
        crate::ast::Stmt::If { cond, then_branch, else_branch, .. } => {
            let then_s = then_branch.last()?;
            let else_s = else_branch.last()?;
            let cond_js = ctx.lower_expr(cond);
            let then_js = try_lower_dynamic_border_stmt(then_s, w_px, style_str, ctx)?;
            let else_js = try_lower_dynamic_border_stmt(else_s, w_px, style_str, ctx)?;
            Some(format!("({cond_js} ? {then_js} : {else_js})"))
        }
        _ => None,
    }
}

/// `androidx.compose.ui.input.key.Key` constants and the DOM `KeyboardEvent.key` each is.
const COMPOSE_KEY_DOM_NAMES: [(&str, &str); 14] = [
    ("Enter", "Enter"),
    ("NumPadEnter", "Enter"),
    ("Escape", "Escape"),
    ("Tab", "Tab"),
    ("Spacebar", " "),
    ("Backspace", "Backspace"),
    ("Delete", "Delete"),
    ("DirectionUp", "ArrowUp"),
    ("DirectionDown", "ArrowDown"),
    ("DirectionLeft", "ArrowLeft"),
    ("DirectionRight", "ArrowRight"),
    ("MoveHome", "Home"),
    ("MoveEnd", "End"),
    ("PageDown", "PageDown"),
];

fn first_param_name(lambda: &LambdaExpr) -> Option<&str> {
    match lambda.params.first()? {
        LambdaParam::Single(s) => Some(s.as_str()),
        LambdaParam::Destructured(names) => names.first().map(String::as_str),
    }
}

fn extract_action_arg(args: &[CallArg], trailing_lambda: Option<&LambdaExpr>) -> Option<Expr> {
    if let Some(tl) = trailing_lambda {
        return Some(Expr::Lambda(tl.clone()));
    }
    args.first().map(|a| a.value.clone())
}

fn push_unique_class(classes: &mut Vec<String>, cls: &str) {
    if !classes.iter().any(|c| c == cls) {
        classes.push(cls.to_string());
    }
}

fn extract_fraction_pct(expr: Option<&Expr>) -> String {
    if let Some(e) = expr {
        if let Some(f) = eval_static_float(e) {
            let pct = f * 100.0;
            return format!("{}%", format_float(pct));
        }
    }
    "100%".to_string()
}

pub fn resolve_semantic_tag_name(expr: &Expr) -> Option<String> {
    let raw = match expr {
        Expr::StringLit(s, _) => s.to_ascii_lowercase(),
        Expr::Member { name, .. } | Expr::Ident(name, _) => name.to_ascii_lowercase(),
        _ => return None,
    };
    Some(raw.strip_prefix("semantic_tag_").unwrap_or(&raw).to_string())
}

pub fn extract_string_or_enum_lower(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StringLit(s, _) => Some(s.clone()),
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(t_name, _) = target.as_ref() {
                if t_name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    return Some(name.to_ascii_lowercase());
                }
            }
            None
        }
        _ => None,
    }
}

pub fn lower_string_or_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::StringLit(s, _) => quote_js_string(s),
        _ => ctx.lower_expr(expr),
    }
}

pub fn format_jsx_attr_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::StringLit(s, _) => format!("\"{}\"", escape_jsx_double_quoted(s)),
        _ => format!("{{{}}}", ctx.lower_expr(expr)),
    }
}

pub fn escape_jsx_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("&quot;"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(ch),
        }
    }
    out
}

fn lower_semantics_role_val(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Member { name, .. } | Expr::Ident(name, _) => match name.as_str() {
            "Button" => Some("button"),
            "Checkbox" => Some("checkbox"),
            "Switch" => Some("switch"),
            "RadioButton" => Some("radio"),
            "Tab" => Some("tab"),
            "Image" => Some("img"),
            "DropdownList" => Some("combobox"),
            _ => None,
        },
        Expr::StringLit(s, _) => match s.as_str() {
            "button" => Some("button"),
            "checkbox" => Some("checkbox"),
            "switch" => Some("switch"),
            "radio" => Some("radio"),
            "tab" => Some("tab"),
            "img" | "image" => Some("img"),
            "heading" => Some("heading"),
            _ => None,
        },
        _ => None,
    }
}

fn apply_semantics_stmts(
    stmts: &[crate::ast::Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    use crate::ast::{AssignOp, Stmt};
    for stmt in stmts {
        match stmt {
            Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
                let fn_name = match callee.as_ref() {
                    Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                    _ => "",
                };
                match fn_name {
                    "heading" => {
                        if out.semantic_tag.is_none() {
                            out.semantic_tag = Some("h2".to_string());
                        }
                    }
                    "invisibleToUser" => {
                        out.attrs.push(("aria-hidden".to_string(), "\"true\"".to_string()));
                    }
                    "disabled" => {
                        out.attrs.push(("aria-disabled".to_string(), "{true}".to_string()));
                    }
                    "onClick" => {
                        let act = trailing_lambda
                            .as_deref()
                            .map(|tl| Expr::Lambda(tl.clone()))
                            .or_else(|| find_arg(args, "action", Some(1)).cloned())
                            .or_else(|| args.first().map(|a| a.value.clone()));
                        if let Some(a) = act {
                            let handler = lower_action_handler(&a, "onClick", ctx, hooks);
                            out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                        }
                        if let Some(lbl) = find_arg(args, "label", Some(0)) {
                            if !matches!(lbl, Expr::Lambda(_)) {
                                out.attrs.push((
                                    "aria-label".to_string(),
                                    format_jsx_attr_val(lbl, ctx),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Stmt::Assign { target, op: AssignOp::Assign, value, .. } => {
                let prop = match target {
                    Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                    _ => continue,
                };
                match prop {
                    "contentDescription" => {
                        out.attrs.push(("aria-label".to_string(), format_jsx_attr_val(value, ctx)));
                    }
                    "stateDescription" => {
                        out.attrs.push((
                            "aria-description".to_string(),
                            format_jsx_attr_val(value, ctx),
                        ));
                    }
                    "testTag" => {
                        out.attrs.push(("id".to_string(), format_jsx_attr_val(value, ctx)));
                    }
                    "role" => {
                        if let Some(r) = lower_semantics_role_val(value) {
                            out.attrs.push(("role".to_string(), format!("\"{r}\"")));
                        }
                    }
                    "liveRegion" => {
                        if let Some(lr) = extract_string_or_enum_lower(value) {
                            out.attrs.push(("aria-live".to_string(), format!("\"{lr}\"")));
                        } else {
                            out.attrs
                                .push(("aria-live".to_string(), format_jsx_attr_val(value, ctx)));
                        }
                    }
                    "selected" => {
                        out.attrs
                            .push(("aria-selected".to_string(), format_jsx_attr_val(value, ctx)));
                    }
                    "focused" => {
                        if matches!(ctx.resolve_expr(value), Expr::BoolLit(true, _)) {
                            out.attrs.push(("tabIndex".to_string(), "{0}".to_string()));
                        }
                    }
                    "toggleableState" => {
                        if let Some(ts) = extract_string_or_enum_lower(value) {
                            let val = match ts.as_str() {
                                "on" => "{true}".to_string(),
                                "off" => "{false}".to_string(),
                                "indeterminate" => "\"mixed\"".to_string(),
                                _ => format_jsx_attr_val(value, ctx),
                            };
                            out.attrs.push(("aria-checked".to_string(), val));
                        } else {
                            out.attrs.push((
                                "aria-checked".to_string(),
                                format_jsx_attr_val(value, ctx),
                            ));
                        }
                    }
                    "progressBarRangeInfo" => {
                        if let Expr::Call { args, .. } = ctx.resolve_expr(value) {
                            if let Some(cur) = find_arg(args, "current", Some(0)) {
                                out.attrs.push((
                                    "aria-valuenow".to_string(),
                                    format_jsx_attr_val(cur, ctx),
                                ));
                            }
                            if let Some(Expr::Binary {
                                op: crate::ast::BinOp::Range,
                                left,
                                right,
                                ..
                            }) = find_arg(args, "range", Some(1))
                            {
                                out.attrs.push((
                                    "aria-valuemin".to_string(),
                                    format_jsx_attr_val(left, ctx),
                                ));
                                out.attrs.push((
                                    "aria-valuemax".to_string(),
                                    format_jsx_attr_val(right, ctx),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                let mut then_mod = LoweredModifier::default();
                apply_semantics_stmts(then_branch, ctx, hooks, &mut then_mod);
                let mut else_mod = LoweredModifier::default();
                apply_semantics_stmts(else_branch, ctx, hooks, &mut else_mod);
                let cond_js = ctx.lower_expr(cond);
                let mut attr_keys: Vec<String> = Vec::new();
                for (k, _) in then_mod.attrs.iter().chain(else_mod.attrs.iter()) {
                    if !attr_keys.contains(k) {
                        attr_keys.push(k.clone());
                    }
                }
                for k in attr_keys {
                    let tv = then_mod
                        .attrs
                        .iter()
                        .rev()
                        .find(|(ak, _)| ak == &k)
                        .map(|(_, v)| v.trim_matches(|c| c == '{' || c == '}').to_string())
                        .unwrap_or_else(|| "undefined".to_string());
                    let ev = else_mod
                        .attrs
                        .iter()
                        .rev()
                        .find(|(ak, _)| ak == &k)
                        .map(|(_, v)| v.trim_matches(|c| c == '{' || c == '}').to_string())
                        .unwrap_or_else(|| "undefined".to_string());
                    out.attrs.push((k, format!("{{({cond_js} ? {tv} : {ev})}}")));
                }
            }
            _ => {}
        }
    }
}

fn apply_pointer_input_stmts(
    stmts: &[crate::ast::Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    use crate::ast::Stmt;
    for stmt in stmts {
        let Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) = stmt else {
            continue;
        };
        let fn_name = match callee.as_ref() {
            Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
            _ => "",
        };
        match fn_name {
            "detectTapGestures" => {
                if let Some(act) = find_arg(args, "onDoubleTap", None) {
                    let handler = lower_action_handler(act, "onDoubleTap", ctx, hooks);
                    out.attrs.push(("onDoubleTap".to_string(), format!("{{{handler}}}")));
                }
                if let Some(act) = find_arg(args, "onLongPress", None) {
                    let handler = lower_action_handler(act, "onLongPress", ctx, hooks);
                    out.attrs.push(("onLongPress".to_string(), format!("{{{handler}}}")));
                }
                if let Some(act) =
                    find_arg(args, "onTap", None).or_else(|| find_arg(args, "onPress", None))
                {
                    let handler = lower_action_handler(act, "onClick", ctx, hooks);
                    out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                } else if let Some(tl) = trailing_lambda.as_deref() {
                    let handler =
                        lower_action_handler(&Expr::Lambda(tl.clone()), "onClick", ctx, hooks);
                    out.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                }
            }
            "detectTransformGestures" => {
                let lam = find_arg(args, "onGesture", None)
                    .and_then(|e| match ctx.resolve_expr(e) {
                        Expr::Lambda(l) => Some(l.clone()),
                        _ => None,
                    })
                    .or_else(|| trailing_lambda.as_deref().cloned());
                if let Some(lam) = lam {
                    crate::lower::gestures::lower_detect_transform(&lam, ctx, hooks, out);
                }
            }
            "detectHorizontalDragGestures" | "detectDragGestures" => {
                let drag_cb = find_arg(args, "onHorizontalDrag", None)
                    .or_else(|| find_arg(args, "onDrag", None))
                    .and_then(|e| match ctx.resolve_expr(e) {
                        Expr::Lambda(l) => Some(l.clone()),
                        _ => None,
                    })
                    .or_else(|| trailing_lambda.as_deref().cloned());
                if let Some(lam) = drag_cb {
                    let mut drag_ctx = ctx.clone();
                    let delta_param = match lam.params.get(1).or_else(|| lam.params.first()) {
                        Some(LambdaParam::Single(p)) => p.clone(),
                        _ => "it".to_string(),
                    };
                    if fn_name == "detectDragGestures" {
                        drag_ctx.aliases.insert(format!("{delta_param}.x"), "dx".to_string());
                        drag_ctx.aliases.insert(format!("{delta_param}.y"), "dy".to_string());
                    }
                    drag_ctx.aliases.insert(delta_param, "dx".to_string());
                    let body_stmts =
                        crate::lower::actions::lower_action_stmt_block(&lam.body, &drag_ctx, hooks);
                    let body_js = body_stmts.join("; ");
                    out.attrs.push((
                        "onDrag".to_string(),
                        format!("{{(dx: number, dy: number) => {{ {body_js}; }}}}"),
                    ));
                }
            }
            _ => {}
        }
    }
}
