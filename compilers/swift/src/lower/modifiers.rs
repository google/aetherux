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

//! Inside-out SwiftUI postfix modifier chain unwrapping (`lower_swiftui_modifiers`).
//!
//! Preserves SwiftUI's inside-out box-model semantics:
//! - `.padding(12).background(Color.blue)` -> inner `padding: 12` painted by `backgroundColor`.
//! - `.background(Color.blue).padding(12)` -> `backgroundColor` on the inner element, wrapped in an
//!   outer `<Box style={{padding: 12}}>` so the background does NOT bleed into outer inset.

use crate::ast::{CallArg, ClosureExpr, Expr, Stmt};
use crate::expr::{format_float, quote_js_string, ExprLowerContext};
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    apply_shape_expr_radius, apply_swiftui_font_expr, find_arg, lower_2d_alignment,
    lower_color_style_val, lower_dimension_style_val, lower_font_design_family,
    lower_font_weight_val, lower_text_alignment, try_lower_color_expr, try_lower_gradient_expr,
};
use crate::workspace::camel_to_kebab;

/// Single step in a postfix `.modifier(args) { trailing }` chain.
#[derive(Clone, Debug)]
pub struct ModifierStep<'a> {
    pub name: &'a str,
    pub args: &'a [CallArg],
    pub trailing_closure: Option<&'a ClosureExpr>,
    pub additional_trailing_closures: &'a [(String, ClosureExpr)],
}

/// Attributes, classes, and inline styles attached directly to a JSX element.
#[derive(Clone, Debug, Default)]
pub struct LoweredModifier {
    pub classes: Vec<String>,
    pub dynamic_classes: Vec<String>,
    pub styles: Vec<(String, String)>,
    pub attrs: Vec<(String, String)>,
    pub semantic_tag: Option<String>,
}

impl LoweredModifier {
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

#[derive(Clone, Debug)]
pub enum PresentedKind {
    Dialog,
    SheetDrawer,
}

/// Outer wrapper synthesized when SwiftUI modifiers cross a painted box boundary or attach
/// a `@ViewBuilder` overlay / sheet / alert.
#[derive(Clone, Debug)]
pub enum OuterWrapper {
    Box(LoweredModifier),
    ZStackOverlay {
        alignment: Option<(&'static str, &'static str)>,
        is_background: bool,
        overlay_closure: ClosureExpr,
    },
    Presented {
        kind: PresentedKind,
        open_js: String,
        /// The `isPresented:` binding (`$showSheet`), written back to `false` on dismissal.
        presented: Expr,
        title_js: Option<String>,
        content: ClosureExpr,
        /// `.alert` / `.confirmationDialog`: tapping any of its buttons dismisses it.
        dismiss_on_button: bool,
    },
    /// `.toolbar { ToolbarItem(placement:) { ... } }` rendered as a top action bar.
    TopBar {
        leading: Vec<Stmt>,
        trailing: Vec<Stmt>,
    },
    /// `.searchable(text: $query, prompt: "...")` rendered as a search field above the content.
    SearchField {
        binding: Expr,
        prompt: Option<Expr>,
    },
}

/// Full result of unwrapping a SwiftUI view's postfix modifier chain.
#[derive(Clone, Debug, Default)]
pub struct LoweredViewModifiers {
    pub inner: LoweredModifier,
    pub outer_wrappers: Vec<OuterWrapper>,
    pub parent_is_hstack: bool,
    pub picker_style: Option<String>,
    /// `.toggleStyle(.checkbox)` / `.switch`.
    pub toggle_style: Option<String>,
    pub button_style: Option<String>,
    pub button_style_expr: Option<Expr>,
    pub navigation_title: Option<Expr>,
    pub navigation_destinations: Vec<ClosureExpr>,
    pub tab_item: Option<ClosureExpr>,
    pub tag_expr: Option<Expr>,
}

/// Peels postfix `.modifier(...)` calls off `expr`, returning `(base_view_expr,
/// steps_inner_to_outer)`.
pub fn split_view_and_modifiers<'a>(mut expr: &'a Expr) -> (&'a Expr, Vec<ModifierStep<'a>>) {
    let mut rev_steps = Vec::new();
    while let Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } = expr
    {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if is_swiftui_view_modifier_or_shape_method(name, target) {
                rev_steps.push(ModifierStep {
                    name: name.as_str(),
                    args: args.as_slice(),
                    trailing_closure: trailing_closure.as_deref(),
                    additional_trailing_closures: additional_trailing_closures.as_slice(),
                });
                expr = target.as_ref();
                continue;
            }
        }
        break;
    }
    rev_steps.reverse();
    (expr, rev_steps)
}

fn is_swiftui_view_modifier_or_shape_method(name: &str, target: &Expr) -> bool {
    // `self.helperMethod(...)` or `Aether.router.push(...)` or `Color.blue.opacity(...)` is NOT a
    // View modifier
    if matches!(target, Expr::SelfRef(_)) {
        return false;
    }
    if let Expr::Ident(base_id, _) = target {
        if matches!(
            base_id.as_str(),
            "Color" | "Font" | "AetherTheme" | "Aether" | "String" | "Array" | "ListFormatter"
        ) {
            return false;
        }
    }
    if try_lower_color_expr(target).is_some() && name == "opacity" {
        return false;
    }
    !name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// Lowers `steps` in SwiftUI inner-to-outer application order.
pub fn lower_swiftui_modifiers(
    steps: &[ModifierStep<'_>],
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> LoweredViewModifiers {
    let mut out = LoweredViewModifiers { parent_is_hstack, ..Default::default() };
    let mut has_painted_boundary = false;

    for step in steps {
        apply_single_modifier_step(
            step,
            parent_is_hstack,
            &mut has_painted_boundary,
            ctx,
            hooks,
            &mut out,
        );
    }

    out
}

/// Adjusts `.position(x:y:)` `left`/`top` when the base view (`Button`, `VStack`, `HStack`, `Text`)
/// has an inferable intrinsic size from its children or font/padding, so the view is centered at
/// `(x, y)` without relying on `translate(-50%, -50%)`.
pub fn adjust_position_with_intrinsic_size(
    base_expr: &Expr,
    mod_steps: &[ModifierStep<'_>],
    view_mods: &mut LoweredViewModifiers,
    ctx: &ExprLowerContext,
) {
    if !mod_steps.iter().any(|s| s.name == "position") {
        return;
    }
    if !view_mods
        .inner
        .styles
        .iter()
        .any(|(k, v)| k == "transform" && v.contains("translate(-50%, -50%)"))
    {
        return;
    }
    let (inf_w, inf_h) = infer_intrinsic_view_size(base_expr, mod_steps, ctx);
    let has_explicit_w = extract_numeric_style(&view_mods.inner.styles, "width").is_some();
    let has_explicit_h = extract_numeric_style(&view_mods.inner.styles, "height").is_some();
    let known_w = extract_numeric_style(&view_mods.inner.styles, "width").or(inf_w);
    let known_h = extract_numeric_style(&view_mods.inner.styles, "height").or(inf_h);
    if known_w.is_none() && known_h.is_none() {
        return;
    }
    if matches!(base_expr, Expr::Call { callee, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Button"))
    {
        if !has_explicit_w {
            if let Some(w) = known_w {
                view_mods.inner.styles.push(("width".to_string(), crate::expr::format_float(w)));
            }
        }
        if !has_explicit_h {
            if let Some(h) = known_h {
                view_mods.inner.styles.push(("height".to_string(), crate::expr::format_float(h)));
            }
        }
    }
    for (k, v) in view_mods.inner.styles.iter_mut() {
        if k == "left" {
            if let Some(w) = known_w {
                let hw = crate::expr::format_float(w / 2.0);
                *v = match v.parse::<f64>() {
                    Ok(xv) => crate::expr::format_float(xv - w / 2.0),
                    Err(_) => format!("({v}) - {hw}"),
                };
            }
        } else if k == "top" {
            if let Some(h) = known_h {
                let hh = crate::expr::format_float(h / 2.0);
                *v = match v.parse::<f64>() {
                    Ok(yv) => crate::expr::format_float(yv - h / 2.0),
                    Err(_) => format!("({v}) - {hh}"),
                };
            }
        }
    }
    let replacement_translate = match (known_w.is_some(), known_h.is_some()) {
        (true, true) => "",
        (true, false) => "translateY(-50%)",
        (false, true) => "translateX(-50%)",
        (false, false) => "translate(-50%, -50%)",
    };
    view_mods.inner.styles.retain_mut(|(k, v)| {
        if k == "transform" {
            let cleaned = v
                .trim_matches('\'')
                .replace("translate(-50%, -50%)", replacement_translate)
                .trim()
                .to_string();
            if cleaned.is_empty() {
                return false;
            }
            *v = quote_js_string(&cleaned);
        }
        true
    });
}

fn infer_intrinsic_view_size(
    base_expr: &Expr,
    mod_steps: &[ModifierStep<'_>],
    ctx: &ExprLowerContext,
) -> (Option<f64>, Option<f64>) {
    let mut frame_w: Option<f64> = None;
    let mut frame_h: Option<f64> = None;
    let mut pad_h = 0.0_f64;
    let mut pad_v = 0.0_f64;
    let mut font_size = 14.0_f64;

    for step in mod_steps {
        match step.name {
            "frame" => {
                if let Some(w) = find_arg(step.args, "width", None)
                    .or_else(|| find_arg(step.args, "idealWidth", None))
                    .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                {
                    frame_w = Some(w);
                }
                if let Some(h) = find_arg(step.args, "height", None)
                    .or_else(|| find_arg(step.args, "idealHeight", None))
                    .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                {
                    frame_h = Some(h);
                }
            }
            "padding" => {
                if step.args.is_empty() {
                    if frame_w.is_none() {
                        pad_h += 32.0;
                    }
                    if frame_h.is_none() {
                        pad_v += 32.0;
                    }
                } else if step.args.len() == 1 && step.args[0].label.is_none() {
                    if let Some(p) =
                        crate::expr::const_fold::eval_const_float_with_ctx(&step.args[0].value, ctx)
                    {
                        if frame_w.is_none() {
                            pad_h += p * 2.0;
                        }
                        if frame_h.is_none() {
                            pad_v += p * 2.0;
                        }
                    }
                } else if step.args.len() == 2 {
                    let edge_str = match &step.args[0].value {
                        Expr::LeadingDot { name, .. } => name.as_str(),
                        _ => "",
                    };
                    if let Some(p) =
                        crate::expr::const_fold::eval_const_float_with_ctx(&step.args[1].value, ctx)
                    {
                        match edge_str {
                            "horizontal" => {
                                if frame_w.is_none() {
                                    pad_h += p * 2.0;
                                }
                            }
                            "vertical" => {
                                if frame_h.is_none() {
                                    pad_v += p * 2.0;
                                }
                            }
                            "leading" | "trailing" => {
                                if frame_w.is_none() {
                                    pad_h += p;
                                }
                            }
                            "top" | "bottom" => {
                                if frame_h.is_none() {
                                    pad_v += p;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "font" => {
                if let Some(f_arg) = step.args.first().map(|a| &a.value) {
                    if let Expr::Call { args: fa, .. } = f_arg {
                        if let Some(sz) = find_arg(fa, "size", Some(0)).and_then(|e| {
                            crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                        }) {
                            font_size = sz;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if frame_w.is_some() && frame_h.is_some() {
        return (frame_w, frame_h);
    }

    let helper_prop_name = match base_expr {
        Expr::Ident(n, _) => Some(n.as_str()),
        Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
            Some(name.as_str())
        }
        _ => None,
    };
    if let Some(pname) = helper_prop_name {
        if let Some(crate::expr::ViewHelperDecl::ComputedProp(prop)) = ctx.view_helpers.get(pname) {
            if !ctx.inline_stack.iter().any(|s| s == pname) {
                if let Some(getter) = &prop.getter {
                    if let Some(Stmt::Expr(ge) | Stmt::Return { value: Some(ge), .. }) = getter
                        .iter()
                        .find(|s| matches!(s, Stmt::Expr(_) | Stmt::Return { value: Some(_), .. }))
                    {
                        let mut sub_ctx = ctx.clone();
                        sub_ctx.inline_stack.push(pname.to_string());
                        let (gb, gs) = split_view_and_modifiers(ge);
                        let (gw, gh) = infer_intrinsic_view_size(gb, &gs, &sub_ctx);
                        return (
                            frame_w.or(gw.map(|w| w + pad_h)),
                            frame_h.or(gh.map(|h| h + pad_v)),
                        );
                    }
                }
            }
        }
    }

    if let Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } =
        base_expr
    {
        let fn_name_opt = match callee.as_ref() {
            Expr::Ident(n, _) => Some(n.as_str()),
            Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
                Some(name.as_str())
            }
            _ => None,
        };
        if let Some(fn_name) = fn_name_opt {
            if let Some(crate::expr::ViewHelperDecl::Func(helper_fn)) =
                ctx.view_helpers.get(fn_name)
            {
                if !ctx.inline_stack.contains(&helper_fn.name) {
                    let mut sub_ctx = ctx.clone();
                    sub_ctx.inline_stack.push(helper_fn.name.clone());
                    let matched = crate::ast::match_call_args(&helper_fn.params, args);
                    for (idx, param) in helper_fn.params.iter().enumerate() {
                        if let Some(arg) = matched[idx] {
                            let val_js = ctx.lower_expr(&arg.value);
                            sub_ctx.local_vars.remove(&param.name);
                            sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
                            sub_ctx.expr_aliases.insert(param.name.clone(), arg.value.clone());
                        } else if let Some(def) = &param.default_value {
                            let val_js = ctx.lower_expr(def);
                            sub_ctx.local_vars.remove(&param.name);
                            sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
                            sub_ctx.expr_aliases.insert(param.name.clone(), def.clone());
                        }
                    }
                    if let Some(Stmt::Expr(he) | Stmt::Return { value: Some(he), .. }) = helper_fn
                        .body
                        .iter()
                        .find(|s| matches!(s, Stmt::Expr(_) | Stmt::Return { value: Some(_), .. }))
                    {
                        let (hb, hs) = split_view_and_modifiers(he);
                        let (hw, hh) = infer_intrinsic_view_size(hb, &hs, &sub_ctx);
                        return (
                            frame_w.or(hw.map(|w| w + pad_h)),
                            frame_h.or(hh.map(|h| h + pad_v)),
                        );
                    }
                }
            }
            match fn_name {
                "Button" => {
                    let lbl_cl = additional_trailing_closures
                        .iter()
                        .find(|(l, _)| l == "label")
                        .map(|(_, c)| c)
                        .or(trailing_closure.as_deref());
                    if let Some(cl) = lbl_cl {
                        if let Some(Stmt::Expr(lbl_e)) = cl.body.first() {
                            let (lb, ls) = split_view_and_modifiers(lbl_e);
                            let (lw, lh) = infer_intrinsic_view_size(lb, &ls, ctx);
                            return (
                                frame_w.or(lw.map(|w| w + pad_h)),
                                frame_h.or(lh.map(|h| h + pad_v)),
                            );
                        }
                    }
                }
                "VStack" | "HStack" | "ZStack" => {
                    if let Some(tc) = trailing_closure {
                        let mut child_sizes: Vec<(f64, f64)> = Vec::new();
                        for stmt in &tc.body {
                            if let Stmt::Expr(ce) = stmt {
                                let (c_base, c_steps) = split_view_and_modifiers(ce);
                                if let Expr::Call {
                                    callee: fe_c,
                                    args: fe_args,
                                    trailing_closure: Some(fe_tc),
                                    ..
                                } = c_base
                                {
                                    if matches!(fe_c.as_ref(), Expr::Ident(n, _) if n == "ForEach")
                                    {
                                        let count = fe_args
                                            .first()
                                            .and_then(|a| {
                                                crate::expr::const_fold::eval_static_int_range_with_ctx(
                                                    &a.value, ctx,
                                                )
                                                .map(|v| v.len())
                                                .or_else(|| {
                                                    if let Expr::ArrayLit(items, _) =
                                                        ctx.resolve_expr(&a.value)
                                                    {
                                                        Some(items.len())
                                                    } else {
                                                        None
                                                    }
                                                })
                                            })
                                            .unwrap_or(0);
                                        if count > 0 {
                                            for fe_s in &fe_tc.body {
                                                if let Stmt::Expr(item_e) = fe_s {
                                                    let (ib, ist) =
                                                        split_view_and_modifiers(item_e);
                                                    if let (Some(iw), Some(ih)) =
                                                        infer_intrinsic_view_size(ib, &ist, ctx)
                                                    {
                                                        for _ in 0..count {
                                                            child_sizes.push((iw, ih));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        continue;
                                    }
                                }
                                if let (Some(cw), Some(ch)) =
                                    infer_intrinsic_view_size(c_base, &c_steps, ctx)
                                {
                                    child_sizes.push((cw, ch));
                                }
                            }
                        }
                        if !child_sizes.is_empty() {
                            let spacing = find_arg(args, "spacing", None)
                                .and_then(|e| {
                                    crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                                })
                                .unwrap_or(8.0);
                            let (w, h) = match fn_name {
                                "VStack" => (
                                    child_sizes.iter().map(|(cw, _)| *cw).fold(0.0_f64, f64::max)
                                        + pad_h,
                                    child_sizes.iter().map(|(_, ch)| *ch).sum::<f64>()
                                        + spacing * ((child_sizes.len() - 1) as f64)
                                        + pad_v,
                                ),
                                "HStack" => (
                                    child_sizes.iter().map(|(cw, _)| *cw).sum::<f64>()
                                        + spacing * ((child_sizes.len() - 1) as f64)
                                        + pad_h,
                                    child_sizes.iter().map(|(_, ch)| *ch).fold(0.0_f64, f64::max)
                                        + pad_v,
                                ),
                                _ => (
                                    child_sizes.iter().map(|(cw, _)| *cw).fold(0.0_f64, f64::max)
                                        + pad_h,
                                    child_sizes.iter().map(|(_, ch)| *ch).fold(0.0_f64, f64::max)
                                        + pad_v,
                                ),
                            };
                            return (frame_w.or(Some(w)), frame_h.or(Some(h)));
                        }
                    }
                }
                "Slider" => {
                    return (
                        Some(frame_w.unwrap_or(200.0) + pad_h),
                        Some(frame_h.unwrap_or(28.0) + pad_v),
                    );
                }
                "Spacer" | "Divider" => {
                    return (
                        Some(frame_w.unwrap_or(0.0) + pad_h),
                        Some(frame_h.unwrap_or(0.0) + pad_v),
                    );
                }
                "Text" => {
                    let char_len = match args.first().map(|a| &a.value) {
                        Some(Expr::StringLit(s, _)) => s.chars().count().max(1) as f64,
                        Some(Expr::StringTemplate(parts, _)) => parts
                            .iter()
                            .map(|p| match p {
                                crate::ast::StringPart::Literal(s) => s.chars().count() as f64,
                                crate::ast::StringPart::Interpolation(_) => 3.0,
                            })
                            .sum::<f64>()
                            .max(1.0),
                        _ => 8.0,
                    };
                    let w = char_len * font_size * 0.58 + pad_h;
                    let h = font_size * 1.3 + pad_v;
                    return (frame_w.or(Some(w)), frame_h.or(Some(h)));
                }
                _ => {}
            }
        }
    }

    (frame_w, frame_h)
}

fn target_styles<'a>(
    out: &'a mut LoweredViewModifiers,
    use_outer_box: bool,
) -> &'a mut Vec<(String, String)> {
    if use_outer_box {
        if !matches!(out.outer_wrappers.last(), Some(OuterWrapper::Box(_))) {
            out.outer_wrappers.push(OuterWrapper::Box(LoweredModifier::default()));
        }
        if let Some(OuterWrapper::Box(m)) = out.outer_wrappers.last_mut() {
            return &mut m.styles;
        }
    }
    &mut out.inner.styles
}

fn apply_single_modifier_step(
    step: &ModifierStep<'_>,
    parent_is_hstack: bool,
    has_painted_boundary: &mut bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredViewModifiers,
) {
    let args = step.args;

    // Check `extension View` custom modifier functions first!
    if let Some(ext_fn) = ctx.view_extensions.get(step.name) {
        let mut ext_ctx = ctx.clone();
        let matched = crate::ast::match_call_args(&ext_fn.params, args);
        for (idx, param) in ext_fn.params.iter().enumerate() {
            let provided = matched[idx];
            if let Some(arg) = provided {
                let val_js = ctx.lower_expr(&arg.value);
                ext_ctx.local_vars.remove(&param.name);
                ext_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
                ext_ctx.expr_aliases.insert(param.name.clone(), arg.value.clone());
            } else if let Some(def) = &param.default_value {
                let val_js = ctx.lower_expr(def);
                ext_ctx.local_vars.remove(&param.name);
                ext_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
                ext_ctx.expr_aliases.insert(param.name.clone(), def.clone());
            }
        }
        if let Some(
            crate::ast::Stmt::Expr(body_expr)
            | crate::ast::Stmt::Return { value: Some(body_expr), .. },
        ) = ext_fn.body.last()
        {
            let (_, ext_steps) = split_view_and_modifiers(body_expr);
            for sub_step in &ext_steps {
                apply_single_modifier_step(
                    sub_step,
                    parent_is_hstack,
                    has_painted_boundary,
                    &ext_ctx,
                    hooks,
                    out,
                );
            }
            return;
        }
    }

    // Check CSS classes from `global.css`!
    if let Some(css_cls) = ctx.css_modifier_classes.get(step.name) {
        if !out.inner.classes.contains(css_cls) {
            out.inner.classes.push(css_cls.clone());
        }
        return;
    }

    match step.name {
        // Lifecycle hooks are already hoisted by `state_hooks.rs`
        "onAppear" | "onDisappear" | "onChange" | "task" | "sensoryFeedback" => {}

        // Typography & text modifiers (always attach to `inner.styles` for environment inheritance)
        "font" => {
            if let Some(f_expr) = args.first().map(|a| &a.value) {
                apply_swiftui_font_expr(f_expr, ctx, &mut out.inner.styles);
            }
        }
        "fontWeight" => {
            if let Some(w_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("fontWeight".to_string(), lower_font_weight_val(w_expr, ctx)));
            }
        }
        "fontDesign" => {
            if let Some(d_expr) = args.first().map(|a| &a.value) {
                if let Some(fam) = lower_font_design_family(d_expr) {
                    out.inner.styles.push(("fontFamily".to_string(), fam));
                }
            }
        }
        "bold" => {
            let active =
                args.first().map(|a| !matches!(a.value, Expr::BoolLit(false, _))).unwrap_or(true);
            if active {
                out.inner.styles.push(("fontWeight".to_string(), "'700'".to_string()));
            }
        }
        "italic" => {
            out.inner.styles.push(("fontStyle".to_string(), "'italic'".to_string()));
        }
        "monospaced" | "monospacedDigit" => {
            out.inner.styles.push(("fontFamily".to_string(), "'monospace'".to_string()));
        }
        "underline" => {
            out.inner.styles.push(("textDecoration".to_string(), "'underline'".to_string()));
        }
        "strikethrough" => {
            let active = args.first().map(|a| &a.value);
            match active {
                None | Some(Expr::BoolLit(true, _)) => {
                    out.inner
                        .styles
                        .push(("textDecoration".to_string(), "'line-through'".to_string()));
                }
                Some(Expr::BoolLit(false, _)) => {}
                Some(cond) => {
                    let c_js = ctx.lower_expr(cond);
                    out.inner.styles.push((
                        "textDecoration".to_string(),
                        format!("({c_js} ? 'line-through' : '')"),
                    ));
                }
            }
        }
        "foregroundStyle" | "foregroundColor" | "tint" | "accentColor" => {
            if let Some(c_expr) = args.first().map(|a| &a.value) {
                out.inner.styles.push(("color".to_string(), lower_color_style_val(c_expr, ctx)));
            }
        }
        "multilineTextAlignment" => {
            if let Some(al_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("textAlign".to_string(), lower_text_alignment(al_expr, ctx)));
            }
        }
        "lineLimit" => {
            if let Some(lim_expr) = args.first().map(|a| &a.value) {
                if !matches!(lim_expr, Expr::NilLit(_)) {
                    let v = ctx.lower_expr(lim_expr);
                    out.inner.styles.push(("maxLines".to_string(), v.clone()));
                    if v == "1" {
                        out.inner.styles.push(("whiteSpace".to_string(), "'nowrap'".to_string()));
                        out.inner
                            .styles
                            .push(("textOverflow".to_string(), "'ellipsis'".to_string()));
                        out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
                    }
                }
            }
        }
        "truncationMode" => {
            out.inner.styles.push(("textOverflow".to_string(), "'ellipsis'".to_string()));
            out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
        }
        "fixedSize" => {
            let horiz = find_arg(args, "horizontal", Some(0));
            if matches!(horiz, None | Some(Expr::BoolLit(true, _))) {
                out.inner.styles.push(("flexShrink".to_string(), "0".to_string()));
            }
        }
        "kerning" | "tracking" => {
            if let Some(v_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("letterSpacing".to_string(), lower_dimension_style_val(v_expr, ctx)));
            }
        }
        "lineSpacing" => {
            // `.lineSpacing(AetherTheme.leading.relaxed)`: the theme's leading token as the line
            // height, so paragraph spacing comes from `tokens.json` in every dialect.
            if let Some(token) = args
                .first()
                .and_then(|a| crate::lower::styles::try_lower_theme_expr(&a.value))
                .filter(|t| t.starts_with("var(--leading-"))
            {
                out.inner.styles.push(("lineHeight".to_string(), quote_js_string(&token)));
            } else if let Some(v_expr) = args.first().map(|a| &a.value) {
                if let Some(extra) = crate::expr::const_fold::eval_const_float_with_ctx(v_expr, ctx)
                {
                    let fz = extract_numeric_style(&out.inner.styles, "fontSize").unwrap_or(16.0);
                    out.inner
                        .styles
                        .push(("lineHeight".to_string(), format_float(fz * 1.2 + extra)));
                }
            }
        }
        "textCase" => {
            if let Some(tc_expr) = args.first().map(|a| &a.value) {
                let case_name = match tc_expr {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                match case_name {
                    "uppercase" => out
                        .inner
                        .styles
                        .push(("textTransform".to_string(), "'uppercase'".to_string())),
                    "lowercase" => out
                        .inner
                        .styles
                        .push(("textTransform".to_string(), "'lowercase'".to_string())),
                    _ => {}
                }
            }
        }

        // Inside-out `.padding(...)`!
        "padding" => {
            let styles = target_styles(out, *has_painted_boundary);
            apply_swiftui_padding_args(args, ctx, styles);
        }

        // `.frame(width:height:minWidth:maxWidth:minHeight:maxHeight:alignment:)`
        "frame" => {
            let use_outer = *has_painted_boundary && !out.outer_wrappers.is_empty();
            let styles = target_styles(out, use_outer);
            for arg in args {
                let Some(lbl) = arg.label.as_deref() else {
                    continue;
                };
                match lbl {
                    "width" | "idealWidth" => {
                        styles.push((
                            "width".to_string(),
                            lower_dimension_style_val(&arg.value, ctx),
                        ));
                    }
                    "height" | "idealHeight" => {
                        styles.push((
                            "height".to_string(),
                            lower_dimension_style_val(&arg.value, ctx),
                        ));
                    }
                    "minWidth" => {
                        styles.push((
                            "minWidth".to_string(),
                            lower_dimension_style_val(&arg.value, ctx),
                        ));
                    }
                    "maxWidth" => {
                        let v = lower_dimension_style_val(&arg.value, ctx);
                        if v == "'100%'" {
                            if parent_is_hstack {
                                styles.push(("flex".to_string(), "1".to_string()));
                                styles.push(("minWidth".to_string(), "0".to_string()));
                            } else {
                                styles.push(("width".to_string(), "'100%'".to_string()));
                            }
                        } else {
                            styles.push(("maxWidth".to_string(), v));
                        }
                    }
                    "minHeight" => {
                        styles.push((
                            "minHeight".to_string(),
                            lower_dimension_style_val(&arg.value, ctx),
                        ));
                    }
                    "maxHeight" => {
                        let v = lower_dimension_style_val(&arg.value, ctx);
                        if v == "'100%'" {
                            styles.push(("flex".to_string(), "1".to_string()));
                        } else {
                            styles.push(("maxHeight".to_string(), v));
                        }
                    }
                    "alignment" => {
                        if let Some((h_align, v_align)) = lower_2d_alignment(&arg.value) {
                            if !styles.iter().any(|(k, _)| k == "display") {
                                styles.push(("display".to_string(), "'flex'".to_string()));
                            }
                            styles.push(("justifyContent".to_string(), h_align.to_string()));
                            styles.push(("alignItems".to_string(), v_align.to_string()));
                        }
                    }
                    _ => {}
                }
            }
        }
        "layoutPriority" => {
            if let Some(p_expr) = args.first().map(|a| &a.value) {
                if crate::expr::const_fold::eval_const_float_with_ctx(p_expr, ctx)
                    .is_some_and(|v| v > 0.0)
                {
                    out.inner.styles.push(("flex".to_string(), "1".to_string()));
                }
            }
        }

        // Shape `.fill(...)` & `.stroke(...)` + View `.background(...)` & `.overlay(...)`
        "fill" => {
            *has_painted_boundary = true;
            if let Some(style_expr) = args.first().map(|a| &a.value) {
                apply_background_fill_expr(style_expr, ctx, &mut out.inner.styles);
            }
        }
        "stroke" | "strokeBorder" => {
            *has_painted_boundary = true;
            apply_stroke_args(args, ctx, &mut out.inner.styles);
        }
        "background" => {
            *has_painted_boundary = true;
            if let Some(tc) = step.trailing_closure {
                // Check if trailing closure is just a single Color/Gradient/Shape `.fill(...)`!
                if tc.body.len() == 1 {
                    if let crate::ast::Stmt::Expr(bg_expr) = &tc.body[0] {
                        if try_apply_background_or_shape_fill(bg_expr, ctx, &mut out.inner.styles) {
                            return;
                        }
                    }
                }
                let align = find_arg(args, "alignment", None).and_then(lower_2d_alignment);
                out.outer_wrappers.push(OuterWrapper::ZStackOverlay {
                    alignment: align,
                    is_background: true,
                    overlay_closure: tc.clone(),
                });
            } else if let Some(bg_expr) =
                find_arg(args, "content", Some(0)).or_else(|| args.first().map(|a| &a.value))
            {
                let _ = try_apply_background_or_shape_fill(bg_expr, ctx, &mut out.inner.styles);
                if let Some(in_shape) = find_arg(args, "in", Some(1)) {
                    if apply_shape_expr_radius(in_shape, ctx, &mut out.inner.styles)
                        && !out.inner.styles.iter().any(|(k, _)| k == "overflow")
                    {
                        out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
                    }
                }
            }
        }
        "overlay" => {
            *has_painted_boundary = true;
            if let Some(tc) = step.trailing_closure {
                // Check if trailing closure is `RoundedRectangle(cornerRadius: r).stroke(color,
                // lineWidth: w)`!
                if tc.body.len() == 1 {
                    if let crate::ast::Stmt::Expr(ov_expr) = &tc.body[0] {
                        if try_apply_shape_stroke_overlay(ov_expr, ctx, &mut out.inner.styles) {
                            return;
                        }
                    }
                }
                let align = find_arg(args, "alignment", None).and_then(lower_2d_alignment);
                out.outer_wrappers.push(OuterWrapper::ZStackOverlay {
                    alignment: align,
                    is_background: false,
                    overlay_closure: tc.clone(),
                });
            } else if let Some(ov_expr) = args.first().map(|a| &a.value) {
                let _ = try_apply_shape_stroke_overlay(ov_expr, ctx, &mut out.inner.styles);
            }
        }
        "border" => {
            *has_painted_boundary = true;
            if let Some(col_expr) = args.first().map(|a| &a.value) {
                let w = find_arg(args, "width", Some(1))
                    .map(|e| lower_dimension_style_val(e, ctx))
                    .unwrap_or_else(|| "1".to_string());
                out.inner.styles.push(("borderWidth".to_string(), w));
                out.inner.styles.push(("borderStyle".to_string(), "'solid'".to_string()));
                out.inner
                    .styles
                    .push(("borderColor".to_string(), lower_color_style_val(col_expr, ctx)));
            }
        }
        "cornerRadius" => {
            *has_painted_boundary = true;
            if let Some(r_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("borderRadius".to_string(), lower_dimension_style_val(r_expr, ctx)));
                if !out.inner.styles.iter().any(|(k, _)| k == "overflow") {
                    out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
                }
            }
        }
        "clipShape" => {
            *has_painted_boundary = true;
            if let Some(sh_expr) = args.first().map(|a| &a.value) {
                apply_shape_expr_radius(sh_expr, ctx, &mut out.inner.styles);
                if !out.inner.styles.iter().any(|(k, _)| k == "overflow") {
                    out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
                }
            }
        }
        "clipped" => {
            *has_painted_boundary = true;
            out.inner.styles.push(("overflow".to_string(), "'hidden'".to_string()));
        }
        "shadow"
            if args.len() == 1
                && args[0].label.is_none()
                && crate::lower::styles::try_lower_theme_expr(&args[0].value)
                    .is_some_and(|t| t.starts_with("var(--shadow-")) =>
        {
            // `.shadow(AetherTheme.elevation.level1)`: the theme's elevation token.
            *has_painted_boundary = true;
            let token =
                crate::lower::styles::try_lower_theme_expr(&args[0].value).unwrap_or_default();
            out.inner.styles.push(("boxShadow".to_string(), quote_js_string(&token)));
        }
        "shadow" => {
            *has_painted_boundary = true;
            let col = find_arg(args, "color", None)
                .and_then(try_lower_color_expr)
                .unwrap_or_else(|| "rgba(0, 0, 0, 0.25)".to_string());
            let rad = find_arg(args, "radius", Some(0))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(4.0);
            let x = find_arg(args, "x", None)
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(0.0);
            let y = find_arg(args, "y", None)
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(2.0);
            out.inner.styles.push((
                "boxShadow".to_string(),
                quote_js_string(&format!(
                    "{}px {}px {}px {col}",
                    format_float(x),
                    format_float(y),
                    format_float(rad * 2.0)
                )),
            ));
        }
        "opacity" => {
            if let Some(op_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("opacity".to_string(), lower_dimension_style_val(op_expr, ctx)));
            }
        }
        "offset" => {
            let x = find_arg(args, "x", Some(0))
                .map(|e| lower_dimension_style_val(e, ctx))
                .unwrap_or_else(|| "0".to_string());
            let y = find_arg(args, "y", Some(1))
                .map(|e| lower_dimension_style_val(e, ctx))
                .unwrap_or_else(|| "0".to_string());
            push_transform(
                &mut out.inner.styles,
                format!("translate({}px, {}px)", tf_arg(&x), tf_arg(&y)),
            );
        }
        "position" => {
            let (x_opt, y_opt) = if args.len() == 1 && args[0].label.is_none() {
                if let Expr::Call { callee, args: pt_args, .. } = ctx.resolve_expr(&args[0].value) {
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CGPoint") {
                        (
                            find_arg(pt_args, "x", Some(0))
                                .map(|e| lower_dimension_style_val(e, ctx)),
                            find_arg(pt_args, "y", Some(1))
                                .map(|e| lower_dimension_style_val(e, ctx)),
                        )
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                }
            } else {
                (
                    find_arg(args, "x", Some(0)).map(|e| lower_dimension_style_val(e, ctx)),
                    find_arg(args, "y", Some(1)).map(|e| lower_dimension_style_val(e, ctx)),
                )
            };
            let x = x_opt.unwrap_or_else(|| "0".to_string());
            let y = y_opt.unwrap_or_else(|| "0".to_string());
            out.inner.styles.push(("position".to_string(), "'absolute'".to_string()));
            let known_w = extract_numeric_style(&out.inner.styles, "width");
            let known_h = extract_numeric_style(&out.inner.styles, "height");
            if let (Some(w), Some(h)) = (known_w, known_h) {
                let hw = crate::expr::format_float(w / 2.0);
                let hh = crate::expr::format_float(h / 2.0);
                let left_v = match x.parse::<f64>() {
                    Ok(xv) => crate::expr::format_float(xv - w / 2.0),
                    Err(_) => format!("({x}) - {hw}"),
                };
                let top_v = match y.parse::<f64>() {
                    Ok(yv) => crate::expr::format_float(yv - h / 2.0),
                    Err(_) => format!("({y}) - {hh}"),
                };
                out.inner.styles.push(("left".to_string(), left_v));
                out.inner.styles.push(("top".to_string(), top_v));
            } else {
                out.inner.styles.push(("left".to_string(), x));
                out.inner.styles.push(("top".to_string(), y));
                push_transform(&mut out.inner.styles, "translate(-50%, -50%)".to_string());
            }
        }
        "scaleEffect" => {
            if let Some(s_expr) = args.first().map(|a| &a.value) {
                let s = lower_dimension_style_val(s_expr, ctx);
                push_transform(&mut out.inner.styles, format!("scale({})", tf_arg(&s)));
            }
        }
        "rotationEffect" => {
            if let Some(ang_expr) = args.first().map(|a| &a.value) {
                if let Expr::Call { callee, args: a_args, .. } = ang_expr {
                    let kind = match callee.as_ref() {
                        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                        _ => "degrees",
                    };
                    if let Some(v_e) = a_args.first().map(|a| &a.value) {
                        let v = lower_dimension_style_val(v_e, ctx);
                        let unit = if kind == "radians" { "rad" } else { "deg" };
                        push_transform(
                            &mut out.inner.styles,
                            format!("rotate({}{unit})", tf_arg(&v)),
                        );
                    }
                }
            }
        }
        "zIndex" => {
            if let Some(z_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .styles
                    .push(("zIndex".to_string(), lower_dimension_style_val(z_expr, ctx)));
            }
        }
        "aspectRatio" => {
            if let Some(r_expr) = args.iter().find(|a| a.label.is_none()).map(|a| &a.value) {
                if !matches!(r_expr, Expr::LeadingDot { .. }) {
                    out.inner
                        .styles
                        .push(("aspectRatio".to_string(), lower_dimension_style_val(r_expr, ctx)));
                }
            }
            let mode = find_arg(args, "contentMode", None)
                .or_else(|| args.first().map(|a| &a.value))
                .and_then(extract_style_enum_name);
            match mode.as_deref() {
                Some("fill") => {
                    out.inner.styles.push(("objectFit".to_string(), "'cover'".to_string()))
                }
                Some("fit") => {
                    out.inner.styles.push(("objectFit".to_string(), "'contain'".to_string()))
                }
                _ => {}
            }
        }
        // An image scaled to fill its frame is `object-fit: cover`; to fit, `contain`.
        "scaledToFill" => out.inner.styles.push(("objectFit".to_string(), "'cover'".to_string())),
        "scaledToFit" => out.inner.styles.push(("objectFit".to_string(), "'contain'".to_string())),
        "hidden" => {
            out.inner.styles.push(("display".to_string(), "'none'".to_string()));
        }
        "disabled" => {
            if let Some(d_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(d_expr))));
            } else {
                out.inner.attrs.push(("disabled".to_string(), "{true}".to_string()));
            }
        }

        // Identity, semantics & accessibility
        "id" | "accessibilityIdentifier" => {
            if let Some(id_expr) = args.first().map(|a| &a.value) {
                if let Some(existing) = out.inner.attrs.iter_mut().find(|(k, _)| k == "id") {
                    existing.1 = format_jsx_attr_val(id_expr, ctx);
                } else {
                    out.inner.attrs.push(("id".to_string(), format_jsx_attr_val(id_expr, ctx)));
                }
            }
        }
        "focused" => {
            if let Some(arg) = args.first() {
                let target = match &arg.value {
                    Expr::Binding { target, .. } => target.as_ref(),
                    other => other,
                };
                if let Expr::Ident(fvar, _) = target {
                    let eq_opt = args
                        .get(1)
                        .and_then(|a| crate::lower::state_hooks::focus_equals_key(&a.value));
                    let dom_id = if let Some(eq_key) = eq_opt {
                        hooks
                            .focus_value_vars
                            .get(&(fvar.clone(), eq_key.clone()))
                            .cloned()
                            .unwrap_or_else(|| format!("focus_{fvar}_{eq_key}"))
                    } else {
                        hooks
                            .focus_vars
                            .get(fvar)
                            .cloned()
                            .unwrap_or_else(|| format!("focus_{fvar}"))
                    };
                    if !out.inner.attrs.iter().any(|(k, _)| k == "id") {
                        out.inner.attrs.push(("id".to_string(), format!("\"{dom_id}\"")));
                    }
                }
            }
        }
        "gridCellColumns" => {
            if let Some(col_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push(("colSpan".to_string(), format!("{{{}}}", ctx.lower_expr(col_expr))));
            }
        }
        "tag" => {
            if let Some(tag_expr) = args.first().map(|a| &a.value) {
                out.tag_expr = Some(tag_expr.clone());
                out.inner.attrs.push(("value".to_string(), format_jsx_attr_val(tag_expr, ctx)));
            }
        }
        "tabItem" => {
            if let Some(tc) = step.trailing_closure {
                out.tab_item = Some(tc.clone());
            }
        }
        "accessibilityLabel" => {
            if let Some(lbl_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push(("aria-label".to_string(), format_jsx_attr_val(lbl_expr, ctx)));
            }
        }
        "accessibilityHint" => {
            if let Some(h_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push(("aria-description".to_string(), format_jsx_attr_val(h_expr, ctx)));
            }
        }
        "accessibilityValue" => {
            if let Some(v_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push(("aria-valuetext".to_string(), format_jsx_attr_val(v_expr, ctx)));
            }
        }
        // `.environment(\.locale, Locale(identifier: "ja-JP"))` (or a tag string) scopes the
        // subtree's language: formatter defaults and the `lang` tag.
        "environment" => {
            let key = args.first().and_then(|a| match &a.value {
                Expr::KeyPath { path, .. } => path.last().map(String::as_str),
                _ => None,
            });
            if key == Some("locale") {
                let tag = args.get(1).map(|a| match &a.value {
                    Expr::Call { callee, args: l_args, .. }
                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Locale") =>
                    {
                        find_arg(l_args, "identifier", Some(0)).unwrap_or(&a.value)
                    }
                    other => other,
                });
                if let Some(tag) = tag {
                    out.inner.attrs.push(("lang".to_string(), format_jsx_attr_val(tag, ctx)));
                }
            }
        }
        // Mirrors the view horizontally in right-to-left layouts (directional glyphs).
        "flipsForRightToLeftLayoutDirection" => {
            let on = args.first().map_or(true, |a| !matches!(a.value, Expr::BoolLit(false, _)));
            if on {
                out.inner.attrs.push(("mirrorInRtl".to_string(), "{true}".to_string()));
            }
        }
        "accessibilityHidden" => {
            if let Some(h_expr) = args.first().map(|a| &a.value) {
                if matches!(h_expr, Expr::BoolLit(true, _)) {
                    out.inner.attrs.push(("aria-hidden".to_string(), "\"true\"".to_string()));
                } else {
                    out.inner.attrs.push((
                        "aria-hidden".to_string(),
                        format!("{{{}}}", ctx.lower_expr(h_expr)),
                    ));
                }
            }
        }
        "accessibilityHeading" => {
            if let Some(h_expr) = args.first().map(|a| &a.value) {
                let tag = match h_expr {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => {
                        match name.as_str() {
                            "h1" => Some("h1"),
                            "h2" => Some("h2"),
                            "h3" => Some("h3"),
                            "h4" => Some("h4"),
                            "h5" => Some("h5"),
                            "h6" => Some("h6"),
                            _ => Some("h2"),
                        }
                    }
                    _ => Some("h2"),
                };
                if let Some(t) = tag {
                    out.inner.semantic_tag = Some(t.to_string());
                }
            }
        }
        "accessibilityAddTraits" => {
            if let Some(tr_expr) = args.first().map(|a| &a.value) {
                let tr = match tr_expr {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                match tr {
                    "isHeader" => out.inner.semantic_tag = Some("h2".to_string()),
                    "isButton" => {
                        out.inner.attrs.push(("role".to_string(), "\"button\"".to_string()))
                    }
                    // A frequently updating element is announced politely as it changes.
                    "updatesFrequently" => {
                        out.inner.attrs.push(("aria-live".to_string(), "\"polite\"".to_string()))
                    }
                    _ => {}
                }
            }
        }
        "accessibilityLabeledPair" => {
            let is_label = find_arg(args, "role", Some(0)).is_some_and(|e| {
                matches!(
                    e,
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "label"
                )
            });
            if is_label {
                out.inner.semantic_tag = Some("label".to_string());
                if let Some(id_expr) = find_arg(args, "id", Some(1)) {
                    out.inner
                        .attrs
                        .push(("htmlFor".to_string(), format_jsx_attr_val(id_expr, ctx)));
                }
            } else if let Some(id_expr) = find_arg(args, "id", Some(1)) {
                out.inner.attrs.push(("id".to_string(), format_jsx_attr_val(id_expr, ctx)));
            }
        }
        "required" => {
            if args.first().is_none_or(|a| !matches!(a.value, Expr::BoolLit(false, _))) {
                out.inner.attrs.push(("required".to_string(), "{true}".to_string()));
            }
        }
        "minLength" | "maxLength" => {
            if let Some(v_expr) = args.first().map(|a| &a.value) {
                out.inner
                    .attrs
                    .push((step.name.to_string(), format!("{{{}}}", ctx.lower_expr(v_expr))));
            }
        }
        "pattern" => {
            if let Some(p_expr) = args.first().map(|a| &a.value) {
                out.inner.attrs.push(("pattern".to_string(), format_jsx_attr_val(p_expr, ctx)));
            }
        }

        // Gestures & input submission
        "onTapGesture" => {
            let count = find_arg(args, "count", Some(0))
                .and_then(crate::expr::const_fold::eval_static_int)
                .unwrap_or(1);
            let attr_name = if count == 2 { "onDoubleTap" } else { "onClick" };
            if let Some(tc) = step.trailing_closure {
                let handler =
                    crate::lower::actions::lower_closure_action(tc, attr_name, ctx, hooks);
                out.inner.attrs.push((attr_name.to_string(), format!("{{{handler}}}")));
            } else if let Some(act_arg) = find_arg(args, "perform", None) {
                let handler = lower_action_handler(act_arg, attr_name, ctx, hooks);
                out.inner.attrs.push((attr_name.to_string(), format!("{{{handler}}}")));
            }
        }
        // `.onDrag { draggedIdx = idx; return NSItemProvider() }` and
        // `.onDrop(of: [.text], isTargeted: nil) { _ in handleDrop(idx); return true }`: the
        // closures' side effects run on drag start and on drop (the item providers, which carry
        // no payload here, are not lowered).
        "onDrag" | "onDrop" if step.trailing_closure.is_some() => {
            if let Some(tc) = step.trailing_closure {
                let mut tc = tc.clone();
                tc.body.retain(|st| !matches!(st, Stmt::Return { .. }));
                tc.params.clear();
                let attr = if step.name == "onDrag" { "onDragStart" } else { "onDrop" };
                let handler = crate::lower::actions::lower_closure_action(&tc, attr, ctx, hooks);
                if attr == "onDragStart" {
                    out.inner.attrs.push(("draggable".to_string(), "{true}".to_string()));
                } else {
                    out.inner.attrs.push((
                        "onDragOver".to_string(),
                        "{(e: any) => e.preventDefault?.()}".to_string(),
                    ));
                }
                out.inner.attrs.push((attr.to_string(), format!("{{{handler}}}")));
                if attr == "onDragStart" && !out.inner.attrs.iter().any(|(k, _)| k == "onDragEnd") {
                    if let [Stmt::Assign { target: Expr::Ident(var_name, _), .. }] = &tc.body[..] {
                        if let Some(init_val) = hooks.state_inits.get(var_name) {
                            let setter = hooks.setter_for(var_name);
                            out.inner.attrs.push((
                                "onDragEnd".to_string(),
                                format!("{{() => {setter}({init_val})}}"),
                            ));
                        }
                    }
                }
            }
        }
        "onLongPressGesture" => {
            if let Some(tc) = step.trailing_closure {
                let handler =
                    crate::lower::actions::lower_closure_action(tc, "onLongPress", ctx, hooks);
                out.inner.attrs.push(("onLongPress".to_string(), format!("{{{handler}}}")));
            }
        }
        "gesture" | "highPriorityGesture" | "simultaneousGesture" => {
            if let Some(g_expr) = args.first().map(|a| &a.value) {
                lower_swiftui_gesture_expr(g_expr, ctx, hooks, &mut out.inner.attrs);
            }
        }
        "onSubmit" => {
            if let Some(tc) = step.trailing_closure {
                let stmts_js = crate::lower::actions::lower_action_stmt_block_with_mode(
                    &tc.body, ctx, hooks, false,
                );
                let body = stmts_js.join("; ");
                out.inner.attrs.push((
                    "onKeyDown".to_string(),
                    format!("{{(e: any) => {{ if (e.key === 'Enter') {{ {body}; }} }}}}"),
                ));
            }
        }

        // Control styles & navigation metadata
        "toggleStyle" => {
            if let Some(name) = args.first().and_then(|a| extract_style_enum_name(&a.value)) {
                out.toggle_style = Some(name);
            }
        }
        "pickerStyle" => {
            if let Some(s_expr) = args.first().map(|a| &a.value) {
                if let Some(name) = extract_style_enum_name(s_expr) {
                    out.picker_style = Some(name);
                }
            }
        }
        "buttonStyle" => {
            if let Some(s_expr) = args.first().map(|a| &a.value) {
                if let Some(name) = extract_style_enum_name(s_expr) {
                    out.button_style = Some(name);
                } else {
                    out.button_style_expr = Some(s_expr.clone());
                }
            }
        }
        "help" => {
            // `.help("...")` is the control's tooltip: the HTML `title`.
            if let Some(h_expr) = args.first().map(|a| &a.value) {
                out.inner.attrs.push(("title".to_string(), format_jsx_attr_val(h_expr, ctx)));
            }
        }
        "controlSize" => {
            // `.controlSize(.small)` sizes a control the way the `size` prop does.
            let size =
                args.first().and_then(|a| extract_style_enum_name(&a.value)).and_then(|name| {
                    match name.as_str() {
                        "mini" => Some("xs"),
                        "small" => Some("sm"),
                        "regular" => Some("md"),
                        "large" | "extraLarge" => Some("lg"),
                        _ => None,
                    }
                });
            if let Some(size) = size {
                out.inner.attrs.push(("size".to_string(), format!("\"{size}\"")));
            }
        }
        "navigationTitle" => {
            if let Some(t_expr) = args.first().map(|a| &a.value) {
                out.navigation_title = Some(t_expr.clone());
            }
        }
        "navigationDestination" => {
            if let Some(tc) = step.trailing_closure.or_else(|| {
                find_arg(args, "destination", None).and_then(|e| match e {
                    Expr::Closure(c) => Some(c),
                    _ => None,
                })
            }) {
                out.navigation_destinations.push(tc.clone());
            }
        }
        // `.hoverEffect(.lift)` / `.hoverEffect(.highlight)` / `.hoverEffect()`: pointer hover
        // feedback (iPadOS / visionOS), lowered to the backend's `hoverStyle` / `activeStyle`.
        "hoverEffect" => {
            let effect = match args.first().map(|a| &a.value) {
                Some(Expr::LeadingDot { name, .. }) | Some(Expr::Member { name, .. }) => {
                    name.as_str()
                }
                _ => "automatic",
            };
            let styles = &mut out.inner.styles;
            match effect {
                "highlight" => {
                    styles.push((
                        "transition".to_string(),
                        "'background-color 150ms ease'".to_string(),
                    ));
                    styles.push((
                        "hoverStyle".to_string(),
                        "{backgroundColor: 'var(--color-surface-subtle)'}".to_string(),
                    ));
                }
                // `.lift` and `.automatic` (the system picks lift for cards).
                _ => {
                    styles.push((
                        "transition".to_string(),
                        "'transform 150ms ease, box-shadow 150ms ease, border-color 150ms ease'"
                            .to_string(),
                    ));
                    styles.push((
                        "hoverStyle".to_string(),
                        "{transform: 'translateY(-2px)', boxShadow: 'var(--shadow-2)', borderColor: 'var(--color-primary)'}"
                            .to_string(),
                    ));
                    styles.push((
                        "activeStyle".to_string(),
                        "{transform: 'translateY(0)', boxShadow: 'var(--shadow-0)'}".to_string(),
                    ));
                }
            }
        }

        "toolbar" => {
            if let Some(tc) = step.trailing_closure.or_else(|| {
                find_arg(args, "content", Some(0)).and_then(|e| match e {
                    Expr::Closure(c) => Some(c),
                    _ => None,
                })
            }) {
                let (leading, trailing) = split_toolbar_items(&tc.body);
                if !leading.is_empty() || !trailing.is_empty() {
                    out.outer_wrappers.push(OuterWrapper::TopBar { leading, trailing });
                }
            }
        }
        "searchable" => {
            if let Some(b) = find_arg(args, "text", Some(0)) {
                out.outer_wrappers.push(OuterWrapper::SearchField {
                    binding: b.clone(),
                    prompt: find_arg(args, "prompt", None).cloned(),
                });
            }
        }

        // Declarative presentations (`.sheet`, `.fullScreenCover`, `.popover`, `.alert`)
        "sheet" | "fullScreenCover" | "popover" => {
            if let (Some(pres_expr), Some(tc)) =
                (find_arg(args, "isPresented", Some(0)), step.trailing_closure)
            {
                let open_js = ctx.lower_expr(pres_expr);
                let kind = if step.name == "sheet" {
                    PresentedKind::SheetDrawer
                } else {
                    PresentedKind::Dialog
                };
                out.outer_wrappers.push(OuterWrapper::Presented {
                    kind,
                    open_js,
                    presented: pres_expr.clone(),
                    title_js: None,
                    content: tc.clone(),
                    dismiss_on_button: false,
                });
            }
        }
        "alert" | "confirmationDialog" => {
            if let (Some(pres_expr), Some(tc)) =
                (find_arg(args, "isPresented", Some(1)), step.trailing_closure)
            {
                let open_js = ctx.lower_expr(pres_expr);
                let title_js = args.first().map(|a| ctx.lower_expr(&a.value));
                out.outer_wrappers.push(OuterWrapper::Presented {
                    kind: PresentedKind::Dialog,
                    open_js,
                    presented: pres_expr.clone(),
                    title_js,
                    content: tc.clone(),
                    dismiss_on_button: true,
                });
            }
        }

        // Custom className / CSS escape hatches (`className("hero-card")`)
        "className" => {
            if let Some(c_expr) = args.first().map(|a| &a.value) {
                match c_expr {
                    Expr::StringLit(s, _) => {
                        for part in s.split_whitespace() {
                            out.inner.classes.push(part.to_string());
                        }
                    }
                    other => out.inner.dynamic_classes.push(ctx.lower_expr(other)),
                }
            }
        }

        // Ignore cosmetic-only SwiftUI hints that are automatic in Aether (`ignoresSafeArea`,
        // `animation`, `contentShape`, `buttonBorderShape`, `scrollIndicators`, `listStyle`,
        // `textFieldStyle`)
        _ => {
            // Check kebab-case fallback in `css_modifier_classes`
            let kebab = camel_to_kebab(step.name);
            if ctx.css_modifier_classes.values().any(|v| v == &kebab)
                && !out.inner.classes.contains(&kebab)
            {
                out.inner.classes.push(kebab);
            }
        }
    }
}

/// Flattens `ToolbarItem(placement:) { ... }` / `ToolbarItemGroup { ... }` wrappers into
/// `(leading, trailing)` view statements; bare views in the toolbar closure go trailing.
fn split_toolbar_items(body: &[Stmt]) -> (Vec<Stmt>, Vec<Stmt>) {
    let mut leading = Vec::new();
    let mut trailing = Vec::new();
    for stmt in body {
        if let Stmt::Expr(Expr::Call { callee, args, trailing_closure, .. }) = stmt {
            if let Expr::Ident(n, _) = callee.as_ref() {
                if n == "ToolbarItem" || n == "ToolbarItemGroup" {
                    let is_leading = find_arg(args, "placement", Some(0)).is_some_and(|p| {
                        let name = match p {
                            Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => {
                                name.as_str()
                            }
                            _ => "",
                        };
                        name.contains("Leading") || name == "cancellationAction"
                    });
                    let content = trailing_closure.as_deref().or_else(|| {
                        find_arg(args, "content", None).and_then(|e| match e {
                            Expr::Closure(c) => Some(c),
                            _ => None,
                        })
                    });
                    if let Some(c) = content {
                        let dst = if is_leading { &mut leading } else { &mut trailing };
                        dst.extend(c.body.iter().cloned());
                    }
                    continue;
                }
            }
        }
        trailing.push(stmt.clone());
    }
    (leading, trailing)
}

/// Returns `content` with `presented = false` appended to every top-level `Button` action, so
/// tapping any button of an `.alert` or `.confirmationDialog` dismisses it (SwiftUI dismisses
/// these presentations automatically after running the button's action).
fn with_dismissing_buttons(content: &ClosureExpr, presented: &Expr) -> ClosureExpr {
    let target = match presented {
        Expr::Binding { target, .. } => target.as_ref().clone(),
        _ => return content.clone(),
    };
    let span = presented.span();
    let dismiss = Stmt::Assign {
        target,
        op: crate::ast::AssignOp::Assign,
        value: Expr::BoolLit(false, span),
        span,
    };
    let mut out = content.clone();
    for stmt in &mut out.body {
        let Stmt::Expr(Expr::Call { callee, args, trailing_closure, .. }) = stmt else {
            continue;
        };
        if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Button") {
            continue;
        }
        if let Some(tc) = trailing_closure.as_mut() {
            tc.body.push(dismiss.clone());
        } else if let Some(action) = args.iter_mut().find(|a| a.label.as_deref() == Some("action"))
        {
            match &mut action.value {
                Expr::Closure(cl) => cl.body.push(dismiss.clone()),
                other => {
                    let call = Expr::Call {
                        callee: Box::new(other.clone()),
                        type_args: Vec::new(),
                        args: Vec::new(),
                        trailing_closure: None,
                        additional_trailing_closures: Vec::new(),
                        span,
                    };
                    *other = Expr::Closure(ClosureExpr {
                        captures: Vec::new(),
                        params: Vec::new(),
                        return_type: None,
                        body: vec![Stmt::Expr(call), dismiss.clone()],
                        span,
                    });
                }
            }
        } else {
            *trailing_closure = Some(Box::new(ClosureExpr {
                captures: Vec::new(),
                params: Vec::new(),
                return_type: None,
                body: vec![dismiss.clone()],
                span,
            }));
        }
    }
    out
}

/// Formats a lowered numeric style value for a CSS transform function: constants are written
/// inline (`10`), anything else is interpolated into a template literal (`${offsetX}`).
fn tf_arg(v: &str) -> String {
    if v.parse::<f64>().is_ok() {
        v.to_string()
    } else {
        format!("${{{v}}}")
    }
}

/// Adds one CSS transform function (`rotate(5deg)`, `scale(${s})`) to `styles`, composing it
/// with any transform an earlier modifier set instead of overwriting it.
///
/// SwiftUI applies modifiers inside-out, so `.rotationEffect(...).scaleEffect(...)` scales the
/// rotated view. CSS applies a transform list right to left, so the outer (later) modifier goes
/// first: `transform: 'scale(1.1) rotate(5deg)'`.
fn push_transform(styles: &mut Vec<(String, String)>, part: String) {
    let combined = match styles.iter().position(|(k, _)| k == "transform") {
        Some(pos) => {
            let existing = styles.remove(pos).1;
            let inner = existing
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .or_else(|| existing.strip_prefix('`').and_then(|s| s.strip_suffix('`')))
                .map(str::to_string)
                .unwrap_or_else(|| format!("${{{existing}}}"));
            format!("{part} {inner}")
        }
        None => part,
    };
    let value =
        if combined.contains("${") { format!("`{combined}`") } else { quote_js_string(&combined) };
    styles.push(("transform".to_string(), value));
}

fn extract_style_enum_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(name.clone()),
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(n, _) | Expr::LeadingDot { name: n, .. } => Some(n.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn apply_swiftui_padding_args(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    if args.is_empty() {
        // SwiftUI `.padding()` default is `16`pt on all edges
        styles.push(("padding".to_string(), "16".to_string()));
        return;
    }
    if args.len() == 1 && args[0].label.is_none() {
        // Either `.padding(12)`, `.padding(.horizontal)`, or `.padding(EdgeInsets(...))`!
        let first = &args[0].value;
        if let Some(edges) = extract_edge_set_names(first) {
            apply_edge_list(&edges, "16", styles);
            return;
        }
        if let Expr::Call { callee, args: ei_args, .. } = first {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "EdgeInsets") {
                for (lbl, css_k) in [
                    ("top", "paddingTop"),
                    ("leading", "paddingInlineStart"),
                    ("bottom", "paddingBottom"),
                    ("trailing", "paddingInlineEnd"),
                ] {
                    if let Some(v) = find_arg(ei_args, lbl, None) {
                        styles.push((css_k.to_string(), lower_dimension_style_val(v, ctx)));
                    }
                }
                return;
            }
        }
        styles.push(("padding".to_string(), lower_dimension_style_val(first, ctx)));
        return;
    }

    if args.len() == 2 {
        if let Some(edges) = extract_edge_set_names(&args[0].value) {
            let val = lower_dimension_style_val(&args[1].value, ctx);
            apply_edge_list(&edges, &val, styles);
            return;
        }
    }
}

fn extract_edge_set_names(expr: &Expr) -> Option<Vec<String>> {
    match expr {
        Expr::LeadingDot { name, .. } => Some(vec![name.clone()]),
        Expr::Member { target, name, .. } => {
            if matches!(target.as_ref(), Expr::Ident(t, _) if t == "Edge" || t == "Edge.Set") {
                Some(vec![name.clone()])
            } else {
                None
            }
        }
        Expr::ArrayLit(items, _) => {
            let mut out = Vec::new();
            for it in items {
                out.extend(extract_edge_set_names(it)?);
            }
            Some(out)
        }
        _ => None,
    }
}

fn apply_edge_list(edges: &[String], val: &str, styles: &mut Vec<(String, String)>) {
    for edge in edges {
        match edge.as_str() {
            "all" => styles.push(("padding".to_string(), val.to_string())),
            "horizontal" => {
                styles.push(("paddingLeft".to_string(), val.to_string()));
                styles.push(("paddingRight".to_string(), val.to_string()));
            }
            "vertical" => {
                styles.push(("paddingTop".to_string(), val.to_string()));
                styles.push(("paddingBottom".to_string(), val.to_string()));
            }
            "top" => styles.push(("paddingTop".to_string(), val.to_string())),
            "bottom" => styles.push(("paddingBottom".to_string(), val.to_string())),
            "leading" | "left" => {
                styles.push(("paddingInlineStart".to_string(), val.to_string()));
            }
            "trailing" | "right" => {
                styles.push(("paddingInlineEnd".to_string(), val.to_string()));
            }
            _ => {}
        }
    }
}

fn apply_background_fill_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    if let Some(grad) = try_lower_gradient_expr(expr, ctx) {
        styles.push(("backgroundImage".to_string(), quote_js_string(&grad)));
        return;
    }
    // Material backgrounds (`.ultraThinMaterial`, `.regularMaterial`)
    if let Expr::LeadingDot { name, .. } = expr {
        if name.ends_with("Material") {
            styles.push(("backgroundColor".to_string(), "'rgba(30, 41, 59, 0.72)'".to_string()));
            styles.push(("backdropFilter".to_string(), "'blur(12px)'".to_string()));
            return;
        }
    }
    if crate::lower::styles::try_lower_color_expr_with_ctx(expr, ctx).is_none() {
        if let Expr::Call { callee, args, .. } = expr {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "opacity" && !args.is_empty() {
                    styles
                        .push(("backgroundColor".to_string(), lower_color_style_val(target, ctx)));
                    if !styles.iter().any(|(k, _)| k == "opacity") {
                        styles.push((
                            "opacity".to_string(),
                            lower_dimension_style_val(&args[0].value, ctx),
                        ));
                    }
                    return;
                }
            }
        }
    }
    styles.push(("backgroundColor".to_string(), lower_color_style_val(expr, ctx)));
}

fn try_apply_background_or_shape_fill(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) -> bool {
    if let Some(grad) = try_lower_gradient_expr(expr, ctx) {
        styles.push(("backgroundImage".to_string(), quote_js_string(&grad)));
        return true;
    }
    if try_lower_color_expr(ctx.resolve_expr(expr)).is_some()
        || crate::lower::styles::try_lower_color_expr_with_ctx(expr, ctx).is_some()
        || matches!(ctx.resolve_expr(expr), Expr::Ternary { .. })
    {
        styles.push(("backgroundColor".to_string(), lower_color_style_val(expr, ctx)));
        return true;
    }
    if let Expr::LeadingDot { name, .. } = expr {
        if name.ends_with("Material") {
            styles.push(("backgroundColor".to_string(), "'rgba(30, 41, 59, 0.72)'".to_string()));
            styles.push(("backdropFilter".to_string(), "'blur(12px)'".to_string()));
            return true;
        }
    }
    // `RoundedRectangle(cornerRadius: 12).fill(Color.blue)` inside `.background(...)`!
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "fill" {
                apply_shape_expr_radius(target, ctx, styles);
                if let Some(fill_arg) = args.first() {
                    apply_background_fill_expr(&fill_arg.value, ctx, styles);
                }
                return true;
            }
        }
    }
    // A color held in a value: a prop or local (`var backgroundColor: String = ...`,
    // `.background(tint)`), a model field (`.background(item.color)`), or a CSS color string.
    // Same-struct `some View` helpers (`.background(header)`) are views, not colors.
    let is_view_name = |n: &str| {
        ctx.view_helpers.contains_key(n)
            || ctx.slot_closures.contains_key(n)
            || ctx.component_params.contains_key(n)
    };
    let is_color_value = match ctx.resolve_expr(expr) {
        Expr::StringLit(..) | Expr::StringTemplate(..) | Expr::Subscript { .. } => true,
        Expr::Ident(n, _) => !is_view_name(n),
        Expr::Member { target, name, .. } => {
            !is_view_name(name) && !matches!(target.as_ref(), Expr::Ident(t, _) if t == "Color")
        }
        Expr::Call { callee, .. } => {
            matches!(callee.as_ref(), Expr::Ident(n, _) if ctx.helper_funcs.contains_key(n))
        }
        _ => false,
    };
    if is_color_value {
        styles.push(("backgroundColor".to_string(), lower_color_style_val(expr, ctx)));
        return true;
    }
    false
}

fn apply_stroke_args(args: &[CallArg], ctx: &ExprLowerContext, styles: &mut Vec<(String, String)>) {
    let Some(col_expr) = args.first().map(|a| &a.value) else {
        return;
    };
    let line_w = find_arg(args, "lineWidth", Some(1))
        .or_else(|| {
            find_arg(args, "style", None).and_then(|st| {
                if let Expr::Call { args: st_args, .. } = st {
                    find_arg(st_args, "lineWidth", Some(0))
                } else {
                    None
                }
            })
        })
        .map(|e| lower_dimension_style_val(e, ctx))
        .unwrap_or_else(|| "1".to_string());
    // `StrokeStyle(lineWidth:dash:)` with a dash pattern draws a dashed border.
    let dashed = find_arg(args, "style", None).is_some_and(|st| {
        matches!(st, Expr::Call { args: st_args, .. } if find_arg(st_args, "dash", None).is_some())
    });
    styles.push(("borderWidth".to_string(), line_w));
    styles
        .push(("borderStyle".to_string(), if dashed { "'dashed'" } else { "'solid'" }.to_string()));
    styles.push(("borderColor".to_string(), lower_color_style_val(col_expr, ctx)));
}

fn try_apply_shape_stroke_overlay(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) -> bool {
    let Expr::Call { callee, args, .. } = expr else {
        return false;
    };
    let Expr::Member { target, name, .. } = callee.as_ref() else {
        return false;
    };
    if matches!(name.as_str(), "stroke" | "strokeBorder") {
        if apply_shape_expr_radius(target, ctx, styles) {
            apply_stroke_args(args, ctx, styles);
            return true;
        }
    }
    false
}

/// Propagates `width: '100%'` or `flex: 1` from an inner root element onto a wrapping `<Box>` or
/// `<ZStack>` when the wrapper has no explicit width/flex/position of its own.
pub fn propagate_child_sizing_to_wrapper_box(lines: &[String], modi: &mut LoweredModifier) {
    if modi
        .styles
        .iter()
        .any(|(k, _)| matches!(k.as_str(), "width" | "flex" | "position" | "alignSelf"))
    {
        return;
    }
    let Some(first) = lines.first().map(|s| s.trim()) else {
        return;
    };
    if first.contains("position: 'absolute'") {
        return;
    }
    let open_tag_end = first.find('>').unwrap_or(first.len());
    let open_tag = &first[..open_tag_end];
    if open_tag.contains("width: '100%'") || open_tag.contains("width=\"100%\"") {
        modi.styles.push(("width".to_string(), "'100%'".to_string()));
    } else if open_tag.contains("flex: 1") {
        modi.styles.push(("flex".to_string(), "1".to_string()));
        if !modi.styles.iter().any(|(k, _)| k == "minWidth") {
            modi.styles.push(("minWidth".to_string(), "0".to_string()));
        }
    }
}

/// Wraps lowered inner JSX lines in any outer `<Box>`, `<ZStack>` overlay, or `<Dialog>`/`<Drawer>`
/// presentation layers accumulated by `lower_swiftui_modifiers`.
pub fn wrap_with_outer_layers(
    mut lines: Vec<String>,
    outer_wrappers: &[OuterWrapper],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if outer_wrappers.is_empty() {
        return lines;
    }
    let pad = " ".repeat(indent);
    for wrapper in outer_wrappers {
        match wrapper {
            OuterWrapper::Box(modi) => {
                let mut modi = modi.clone();
                propagate_child_sizing_to_wrapper_box(&lines, &mut modi);
                let open = format_opening_tag("Box", &modi, false);
                let mut wrapped = Vec::with_capacity(lines.len() + 2);
                wrapped.push(format!("{pad}{open}"));
                for l in lines {
                    wrapped.push(format!("  {l}"));
                }
                wrapped.push(format!("{pad}</Box>"));
                lines = wrapped;
            }
            OuterWrapper::ZStackOverlay { alignment, is_background, overlay_closure } => {
                let mut z_modi = LoweredModifier::default();
                if let Some((h_al, v_al)) = alignment {
                    z_modi.styles.push(("justifyContent".to_string(), h_al.to_string()));
                    z_modi.styles.push(("alignItems".to_string(), v_al.to_string()));
                }
                propagate_child_sizing_to_wrapper_box(&lines, &mut z_modi);
                let open = format_opening_tag("ZStack", &z_modi, false);
                let ov_lines =
                    lower_stmt_list_to_jsx(&overlay_closure.body, ctx, hooks, indent + 2);
                let mut wrapped = Vec::new();
                wrapped.push(format!("{pad}{open}"));
                if *is_background {
                    wrapped.extend(ov_lines);
                    for l in lines {
                        wrapped.push(format!("  {l}"));
                    }
                } else {
                    for l in lines {
                        wrapped.push(format!("  {l}"));
                    }
                    wrapped.extend(ov_lines);
                }
                wrapped.push(format!("{pad}</ZStack>"));
                lines = wrapped;
            }
            OuterWrapper::Presented {
                kind,
                open_js,
                presented,
                title_js,
                content,
                dismiss_on_button,
            } => {
                let tag = match kind {
                    PresentedKind::Dialog => "Dialog",
                    PresentedKind::SheetDrawer => "BottomSheet",
                };
                let mut p_modi = LoweredModifier::default();
                p_modi.attrs.push(("open".to_string(), format!("{{{open_js}}}")));
                if matches!(kind, PresentedKind::SheetDrawer) {
                    if let Some(f) = sheet_detent_fraction(content) {
                        p_modi.attrs.push(("peekFraction".to_string(), format!("{{{f}}}")));
                    }
                }
                // Swiping a sheet away or tapping a dialog's backdrop writes `false` back
                // through the `isPresented:` binding, as SwiftUI does.
                let (_, write_opt) =
                    crate::lower::views::extract_binding_read_and_write(presented, ctx, hooks);
                if let Some(write_fn) = &write_opt {
                    p_modi
                        .attrs
                        .push(("onClose".to_string(), format!("{{() => {}}}", write_fn("false"))));
                }
                let content = if *dismiss_on_button {
                    with_dismissing_buttons(content, presented)
                } else {
                    content.clone()
                };
                let modal_open = format_opening_tag(tag, &p_modi, false);
                let mut modal_children = Vec::new();
                if let Some(t_js) = title_js {
                    modal_children.push(format!(
                        "{pad}    <span style={{{{fontWeight: '700', fontSize: 17}}}}>{{{t_js}}}</span>"
                    ));
                }
                modal_children.extend(lower_stmt_list_to_jsx(
                    &content.body,
                    ctx,
                    hooks,
                    indent + 4,
                ));

                let mut wrapped = Vec::new();
                wrapped.push(format!("{pad}<VStack>"));
                for l in lines {
                    wrapped.push(format!("  {l}"));
                }
                wrapped.push(format!("{pad}  {modal_open}"));
                wrapped.extend(modal_children);
                wrapped.push(format!("{pad}  </{tag}>"));
                wrapped.push(format!("{pad}</VStack>"));
                lines = wrapped;
            }
            OuterWrapper::TopBar { leading, trailing } => {
                let mut wrapped = Vec::new();
                wrapped.push(format!("{pad}<VStack style={{{{width: '100%', gap: 8}}}}>"));
                wrapped.push(format!(
                    "{pad}  <HStack style={{{{width: '100%', alignItems: 'center', gap: 8}}}}>"
                ));
                wrapped.extend(lower_stmt_list_to_jsx(leading, ctx, hooks, indent + 4));
                wrapped.push(format!("{pad}    <Box style={{{{flex: 1}}}} />"));
                wrapped.extend(lower_stmt_list_to_jsx(trailing, ctx, hooks, indent + 4));
                wrapped.push(format!("{pad}  </HStack>"));
                for l in lines {
                    wrapped.push(format!("  {l}"));
                }
                wrapped.push(format!("{pad}</VStack>"));
                lines = wrapped;
            }
            OuterWrapper::SearchField { binding, prompt } => {
                let (read_js, write_opt) =
                    crate::lower::views::extract_binding_read_and_write(binding, ctx, hooks);
                let mut in_modi = LoweredModifier::default();
                let ph = prompt
                    .as_ref()
                    .map(|p| format_jsx_attr_val(p, ctx))
                    .unwrap_or_else(|| "\"Search\"".to_string());
                in_modi.attrs.push(("type".to_string(), "\"search\"".to_string()));
                in_modi.attrs.push(("placeholder".to_string(), ph));
                in_modi.attrs.push(("value".to_string(), format!("{{{read_js}}}")));
                if let Some(write_fn) = write_opt {
                    in_modi.attrs.push((
                        "onChange".to_string(),
                        format!("{{(e: any) => {}}}", write_fn("e.target.value")),
                    ));
                }
                in_modi.styles.push(("width".to_string(), "'100%'".to_string()));
                let input = format_opening_tag("Input", &in_modi, true);
                let mut wrapped = Vec::new();
                wrapped.push(format!("{pad}<VStack style={{{{width: '100%', gap: 8}}}}>"));
                wrapped.push(format!("{pad}  {input}"));
                for l in lines {
                    wrapped.push(format!("  {l}"));
                }
                wrapped.push(format!("{pad}</VStack>"));
                lines = wrapped;
            }
        }
    }
    lines
}

pub fn extract_numeric_style(styles: &[(String, String)], key: &str) -> Option<f64> {
    styles
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.trim_matches('\'').parse::<f64>().ok())
}

pub fn escape_jsx_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '{' => out.push_str("&#123;"),
            '}' => out.push_str("&#125;"),
            other => out.push(other),
        }
    }
    out
}

pub fn format_jsx_attr_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        // A literal the JSX attribute syntax cannot hold verbatim (`&`, quotes, braces) is
        // passed as a JS string expression: entities are not decoded in attribute values, so
        // `&amp;` would reach the screen as written.
        Expr::StringLit(s, _) if s.contains(['&', '"', '<', '>', '{', '}']) => {
            format!("{{{}}}", quote_js_string(s))
        }
        Expr::StringLit(s, _) => format!("\"{s}\""),
        other => format!("{{{}}}", ctx.lower_expr(other)),
    }
}

fn lower_swiftui_gesture_expr(
    g_expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    attrs: &mut Vec<(String, String)>,
) {
    let (base, steps) = split_view_and_modifiers(g_expr);
    let gesture_kind = match base {
        Expr::Call { callee, args, .. } => match callee.as_ref() {
            Expr::Ident(n, _) => Some((n.as_str(), args.as_slice())),
            _ => None,
        },
        _ => None,
    };
    let Some((g_name, g_args)) = gesture_kind else {
        return;
    };

    for step in &steps {
        let Some(tc) = step.trailing_closure else {
            continue;
        };
        match (g_name, step.name) {
            ("DragGesture", "onChanged") => {
                let mut g_ctx = ctx.clone();
                let p_name = tc
                    .params
                    .first()
                    .and_then(|p| match p {
                        crate::ast::ClosureParam::Single { name, .. } => Some(name.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "__p0".to_string());
                g_ctx.aliases.insert(format!("{p_name}.translation.width"), "__dx".to_string());
                g_ctx.aliases.insert(format!("{p_name}.translation.height"), "__dy".to_string());
                g_ctx.aliases.insert(format!("{p_name}.location.x"), "__dx".to_string());
                g_ctx.aliases.insert(format!("{p_name}.location.y"), "__dy".to_string());
                let stmts_js = crate::lower::actions::lower_action_stmt_block_with_mode(
                    &tc.body, &g_ctx, hooks, false,
                );
                let body = stmts_js.join("; ");
                attrs.push((
                    "onDrag".to_string(),
                    format!("{{(__dx: number, __dy: number) => {{ {body}; }}}}"),
                ));
            }
            ("DragGesture", "onEnded") => {
                let mut g_ctx = ctx.clone();
                let p_name = tc
                    .params
                    .first()
                    .and_then(|p| match p {
                        crate::ast::ClosureParam::Single { name, .. } => Some(name.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "__p0".to_string());
                g_ctx.aliases.insert(format!("{p_name}.translation.width"), "0".to_string());
                g_ctx.aliases.insert(format!("{p_name}.translation.height"), "0".to_string());
                g_ctx.aliases.insert(format!("{p_name}.location.x"), "0".to_string());
                g_ctx.aliases.insert(format!("{p_name}.location.y"), "0".to_string());
                let stmts_js = crate::lower::actions::lower_action_stmt_block_with_mode(
                    &tc.body, &g_ctx, hooks, false,
                );
                let body = stmts_js.join("; ");
                attrs.push(("onDragEnd".to_string(), format!("{{() => {{ {body}; }}}}")));
            }
            ("TapGesture", "onEnded") => {
                let count = find_arg(g_args, "count", Some(0))
                    .and_then(crate::expr::const_fold::eval_static_int)
                    .unwrap_or(1);
                let attr_name = if count == 2 { "onDoubleTap" } else { "onClick" };
                let handler =
                    crate::lower::actions::lower_closure_action(tc, attr_name, ctx, hooks);
                attrs.push((attr_name.to_string(), format!("{{{handler}}}")));
            }
            ("LongPressGesture", "onEnded") => {
                let handler =
                    crate::lower::actions::lower_closure_action(tc, "onLongPress", ctx, hooks);
                attrs.push(("onLongPress".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }
}

/// The initial height a sheet's `.presentationDetents([...])` asks for, as
/// a fraction of the window: the first detent, `.medium` half, `.large`
/// all of it, `.fraction(f)` as written. `None` without the modifier (the
/// sheet fits its content).
fn sheet_detent_fraction(content: &ClosureExpr) -> Option<f64> {
    fn detent(expr: &Expr) -> Option<f64> {
        match expr {
            Expr::LeadingDot { name, .. } => match name.as_str() {
                "medium" => Some(0.5),
                "large" => Some(1.0),
                _ => None,
            },
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::LeadingDot { name, .. } if name == "fraction" => {
                    match args.first().map(|a| &a.value) {
                        Some(Expr::FloatLit(n, _)) => Some(n.clamp(0.0, 1.0)),
                        Some(Expr::IntLit(n, _)) => Some((*n as f64).clamp(0.0, 1.0)),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }
    for stmt in &content.body {
        let Stmt::Expr(expr) = stmt else { continue };
        let (_, steps) = split_view_and_modifiers(expr);
        for step in steps.iter().rev() {
            if step.name != "presentationDetents" {
                continue;
            }
            if let Some(Expr::ArrayLit(items, _)) = step.args.first().map(|a| &a.value) {
                if let Some(f) = items.iter().find_map(detent) {
                    return Some(f);
                }
            }
        }
    }
    None
}
