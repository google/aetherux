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

//! Lowers pure idiomatic Flutter `UiExpr` and `WidgetNode` AST trees into canonical
//! Aether TSX markup.

use crate::ast::{MethodDecl, UiExpr, WidgetNode};
use crate::expr::const_fold::{fold_dart_color_code, fold_dart_color_node};
use crate::expr::{
    expand_dart_string_code_to_jsx_text, expand_dart_string_to_jsx_text, lower_dart_code,
    lower_dart_expr, lower_dart_node, lower_dart_string_code, lower_dart_string_literal,
};
use crate::lower::actions::lower_dart_callback_to_tsx;
use crate::lower::state_class::SetterContext;
use crate::lower::styles::{
    eval_simple_const_float, eval_simple_const_float_code, parse_border_radius_styles_code,
    parse_border_radius_styles_node, parse_box_constraints_styles_code,
    parse_box_decoration_styles_code, parse_edge_insets_css_code, parse_edge_insets_css_node,
    parse_text_style_class_and_props_code,
};
use crate::lower::wrapper_fold::{
    apply_alignment_styles_code, apply_flutter_key_to_folded, fold_wrapper_chain,
    is_percent_dimension, normalize_axis_dimension_code, normalize_dimension_code,
    normalize_dimension_node, unwrap_flutter_key_code, FoldedWrapperProps, SINGLE_CHILD_WRAPPERS,
};
use crate::parser::{
    parse_ui_expr, parse_ui_expr_list, parse_widget, split_top_level_param_strings,
    ui_expr_contains_widget,
};
use crate::syntax::{DartCode, Edits, Kind, Node, SourceFile, StrPart};
use crate::workspace::DartWorkspace;
use std::collections::BTreeMap;

fn is_non_widget_type_name(widget_type: &str) -> bool {
    let base = widget_type.split('.').next().unwrap_or(widget_type);
    matches!(
        base,
        "Theme"
            | "Navigator"
            | "MediaQuery"
            | "AppLocalizations"
            | "Localizations"
            | "FocusScope"
            | "ScaffoldMessenger"
            | "Color"
            | "Colors"
            | "TextStyle"
            | "BoxDecoration"
            | "Border"
            | "BorderSide"
            | "BorderRadius"
            | "Radius"
            | "EdgeInsets"
            | "EdgeInsetsDirectional"
            | "BoxShadow"
            | "Shadow"
            | "LinearGradient"
            | "RadialGradient"
            | "SweepGradient"
            | "Alignment"
            | "AlignmentDirectional"
            | "FractionalOffset"
            | "Offset"
            | "Size"
            | "Rect"
            | "RRect"
            | "Matrix4"
            | "BoxConstraints"
            | "ValueKey"
            | "ObjectKey"
            | "Key"
            | "UniqueKey"
            | "GlobalKey"
            | "IconData"
            | "Duration"
            | "Curve"
            | "Curves"
            | "InputDecoration"
            | "OutlineInputBorder"
            | "UnderlineInputBorder"
            | "RoundedRectangleBorder"
            | "StadiumBorder"
            | "CircleBorder"
            | "BeveledRectangleBorder"
            | "ContinuousRectangleBorder"
            | "ButtonStyle"
            | "WidgetStateProperty"
            | "WidgetStatePropertyAll"
            | "MaterialStateProperty"
            | "VisualDensity"
            | "TapGestureRecognizer"
            | "TextEditingController"
            | "ScrollController"
            | "FocusNode"
            | "DateTime"
            | "RegExp"
            | "Uri"
            | "String"
            | "int"
            | "double"
            | "num"
            | "bool"
            | "Map"
            | "Set"
            | "List"
    )
}

fn ui_expr_contains_real_widget(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(w) => !is_non_widget_type_name(&w.widget_type),
        UiExpr::Fragment(items) => items.iter().any(ui_expr_contains_real_widget),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_contains_real_widget(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_contains_real_widget(then_branch) || ui_expr_contains_real_widget(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

/// Attempts to parse a `build()` local variable RHS (`final thumbnail = _buildThumbnail();` or
/// `final details = [_buildTitle(), const SizedBox(height: 10)];`) as a [`UiExpr`] or
/// [`UiExpr::Fragment`] when it resolves to one or more widgets.
pub fn try_parse_ui_local_var(
    orig_code: &DartCode,
    raw_rhs: &str,
    helpers: &[&MethodDecl],
    ui_locals: &BTreeMap<String, UiExpr>,
) -> Option<UiExpr> {
    let trimmed = raw_rhs.trim();
    if trimmed.is_empty() {
        return None;
    }
    let code =
        DartCode::from_file(orig_code.file().rewrite_slice(orig_code.range(), trimmed.to_owned()));

    if matches!(code.expr().without_const().kind, Kind::List(_)) {
        let items = parse_ui_expr_list(&code);
        if items.is_empty() {
            return None;
        }
        let mut expanded_items = Vec::with_capacity(items.len());
        let mut any_widget = false;
        for item in &items {
            let with_locals = expand_ui_locals(item, ui_locals);
            let exp = expand_ui_helper_calls(&with_locals, helpers, 0);
            if ui_expr_contains_real_widget(&exp) {
                any_widget = true;
            }
            if let UiExpr::Fragment(sub) = exp {
                expanded_items.extend(sub);
            } else {
                expanded_items.push(exp);
            }
        }
        if any_widget {
            return Some(UiExpr::Fragment(expanded_items));
        }
        return None;
    }

    let parsed = parse_ui_expr(&code)?;
    let with_locals = expand_ui_locals(&parsed, ui_locals);
    let exp = expand_ui_helper_calls(&with_locals, helpers, 0);
    if ui_expr_contains_real_widget(&exp) && ui_expr_contains_widget(&exp) {
        Some(exp)
    } else {
        None
    }
}

/// Recursively substitutes UI-valued local variables (`thumbnail`, `detailsContent`,
/// `...detailsContent`) inside a [`UiExpr`] tree.
pub fn expand_ui_locals(ui: &UiExpr, ui_locals: &BTreeMap<String, UiExpr>) -> UiExpr {
    if ui_locals.is_empty() {
        return ui.clone();
    }
    match ui {
        UiExpr::Expr(raw) => {
            let ident = match &raw.expr().kind {
                Kind::Ident(id) => Some(id.as_str()),
                Kind::Prefix { op, operand } if op == "..." => operand.ident(),
                _ => None,
            };
            if let Some(id) = ident {
                if let Some(bound) = ui_locals.get(id) {
                    return bound.clone();
                }
            }
            UiExpr::Expr(raw.clone())
        }
        UiExpr::Widget(w) => {
            let mut cloned = w.clone();
            if let Some(c_ui) = &w.child_ui {
                let exp = expand_ui_locals(c_ui, ui_locals);
                cloned.child_ui = Some(Box::new(exp));
            }
            if !w.children_ui.is_empty() {
                let mut new_children = Vec::new();
                for item in &w.children_ui {
                    let exp = expand_ui_locals(item, ui_locals);
                    if let UiExpr::Fragment(sub) = exp {
                        new_children.extend(sub);
                    } else {
                        new_children.push(exp);
                    }
                }
                cloned.children_ui = new_children;
            }
            for val in cloned.named_ui_args.values_mut() {
                *val = expand_ui_locals(val, ui_locals);
            }
            UiExpr::Widget(cloned)
        }
        UiExpr::Fragment(items) => {
            let mut out = Vec::new();
            for item in items {
                let exp = expand_ui_locals(item, ui_locals);
                if let UiExpr::Fragment(sub) = exp {
                    out.extend(sub);
                } else {
                    out.push(exp);
                }
            }
            UiExpr::Fragment(out)
        }
        UiExpr::If { cond, then_branch } => UiExpr::If {
            cond: cond.clone(),
            then_branch: Box::new(expand_ui_locals(then_branch, ui_locals)),
        },
        UiExpr::Ternary { cond, then_branch, else_branch } => UiExpr::Ternary {
            cond: cond.clone(),
            then_branch: Box::new(expand_ui_locals(then_branch, ui_locals)),
            else_branch: Box::new(expand_ui_locals(else_branch, ui_locals)),
        },
        UiExpr::MapCall { receiver, params, local_vars, body } => UiExpr::MapCall {
            receiver: receiver.clone(),
            params: params.clone(),
            local_vars: local_vars.clone(),
            body: Box::new(expand_ui_locals(body, ui_locals)),
        },
        UiExpr::StringLit(s) => UiExpr::StringLit(s.clone()),
    }
}

/// Recursively expands calls to Dart UI helper methods (`Widget _buildCard(...)`)
/// inside a [`UiExpr`] tree before lowering to TSX.
pub fn expand_ui_helper_calls(ui: &UiExpr, helpers: &[&MethodDecl], depth: usize) -> UiExpr {
    if helpers.is_empty() || depth > 6 {
        return ui.clone();
    }
    match ui {
        UiExpr::Expr(raw) => {
            if let Some(inlined) = try_inline_helper_call(raw, helpers, depth) {
                return inlined;
            }
            UiExpr::Expr(raw.clone())
        }
        UiExpr::Widget(w) => {
            if let Some(inlined) = try_inline_widget_like_helper(w, helpers, depth) {
                return inlined;
            }
            UiExpr::Widget(expand_widget_node_helpers(w, helpers, depth))
        }
        UiExpr::Fragment(items) => {
            let mut out = Vec::new();
            for item in items {
                let expanded = expand_ui_helper_calls(item, helpers, depth);
                if let UiExpr::Fragment(sub) = expanded {
                    out.extend(sub);
                } else {
                    out.push(expanded);
                }
            }
            UiExpr::Fragment(out)
        }
        UiExpr::If { cond, then_branch } => UiExpr::If {
            cond: cond.clone(),
            then_branch: Box::new(expand_ui_helper_calls(then_branch, helpers, depth)),
        },
        UiExpr::Ternary { cond, then_branch, else_branch } => UiExpr::Ternary {
            cond: cond.clone(),
            then_branch: Box::new(expand_ui_helper_calls(then_branch, helpers, depth)),
            else_branch: Box::new(expand_ui_helper_calls(else_branch, helpers, depth)),
        },
        UiExpr::MapCall { receiver, params, local_vars, body } => UiExpr::MapCall {
            receiver: receiver.clone(),
            params: params.clone(),
            local_vars: local_vars.clone(),
            body: Box::new(expand_ui_helper_calls(body, helpers, depth)),
        },
        UiExpr::StringLit(s) => UiExpr::StringLit(s.clone()),
    }
}

fn expand_widget_node_helpers(w: &WidgetNode, helpers: &[&MethodDecl], depth: usize) -> WidgetNode {
    let mut cloned = w.clone();
    if let Some(c_ui) = &w.child_ui {
        let exp = expand_ui_helper_calls(c_ui, helpers, depth);
        cloned.child_ui = Some(Box::new(exp));
    }
    if !w.children_ui.is_empty() {
        let mut new_children_ui = Vec::new();
        let mut new_scaffold_body_index = None;
        for (i, item) in w.children_ui.iter().enumerate() {
            let start = new_children_ui.len();
            let exp = expand_ui_helper_calls(item, helpers, depth);
            if let UiExpr::Fragment(sub) = exp {
                new_children_ui.extend(sub);
            } else {
                new_children_ui.push(exp);
            }
            if w.scaffold_body_index == Some(i) {
                new_scaffold_body_index = Some(start);
            }
        }
        cloned.children_ui = new_children_ui;
        cloned.scaffold_body_index = new_scaffold_body_index;
    }
    for val in cloned.named_ui_args.values_mut() {
        *val = expand_ui_helper_calls(val, helpers, depth);
    }
    cloned
}

fn try_inline_widget_like_helper(
    w: &WidgetNode,
    helpers: &[&MethodDecl],
    depth: usize,
) -> Option<UiExpr> {
    if helpers.iter().any(|m| m.name == w.widget_type) {
        return try_inline_helper_call(&w.raw_source, helpers, depth);
    }
    None
}

fn try_inline_helper_call(
    code: &DartCode,
    helpers: &[&MethodDecl],
    depth: usize,
) -> Option<UiExpr> {
    if code.as_str().trim().is_empty() {
        return None;
    }
    let (callee, args) = code.expr().call()?;
    let callee_name = match &callee.kind {
        Kind::Ident(id) => id.as_str(),
        Kind::Member { target, name, null_safe: false } if target.ident() == Some("this") => {
            name.as_str()
        }
        _ => return None,
    };

    let helper = helpers.iter().copied().find(|m| m.name == callee_name)?;
    let ret_code = helper.return_expr_source.as_ref()?;
    let ret_src = ret_code.as_str();

    let params_meta = parse_helper_params(&helper.params_source);
    let mut bindings: BTreeMap<String, String> = BTreeMap::new();

    let mut pos_idx = 0usize;
    for arg in args {
        if let Some((arg_name, val_node)) = arg.named() {
            let val_src = code.text(&val_node.range).trim().to_string();
            bindings.insert(arg_name.to_string(), val_src);
        } else {
            let val_src = code.text(&arg.range).trim().to_string();
            if !val_src.is_empty() {
                if let Some((pname, _)) = params_meta.get(pos_idx) {
                    bindings.insert(pname.clone(), val_src);
                }
                pos_idx += 1;
            }
        }
    }

    for (pname, def_val) in &params_meta {
        if !bindings.contains_key(pname) {
            bindings.insert(pname.clone(), def_val.clone().unwrap_or_else(|| "null".to_string()));
        }
    }

    for (lname, lval) in &helper.local_vars {
        let sub_val = substitute_dart_identifiers(lval.as_str(), &bindings);
        let st = sub_val.trim();
        let bound_val = if st == "Theme.of(context)"
            || st == "AppLocalizations.of(context)"
            || st == "Navigator.of(context)"
        {
            st.to_string()
        } else {
            format!("({sub_val})")
        };
        bindings.insert(lname.clone(), bound_val);
    }

    let inlined_ret_src = substitute_dart_identifiers(ret_src, &bindings);
    let inlined_code =
        DartCode::from_file(ret_code.file().rewrite_slice(ret_code.range(), inlined_ret_src));
    let parsed_ui = parse_ui_expr(&inlined_code)?;
    Some(expand_ui_helper_calls(&parsed_ui, helpers, depth + 1))
}

fn parse_helper_params(params_source: &str) -> Vec<(String, Option<String>)> {
    let trimmed = params_source.trim();
    let inner = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')).unwrap_or(trimmed);
    let mut out = Vec::new();
    for raw_p in split_top_level_param_strings(inner) {
        let clean = raw_p
            .trim()
            .trim_start_matches('{')
            .trim_start_matches('[')
            .trim_end_matches('}')
            .trim_end_matches(']')
            .trim();
        if clean.is_empty() {
            continue;
        }
        let (decl_part, def_val) = if let Some((lhs, rhs)) = clean.split_once('=') {
            (lhs.trim(), Some(rhs.trim().to_string()))
        } else {
            (clean, None)
        };
        let decl_part = decl_part.strip_prefix("required ").unwrap_or(decl_part).trim();
        if let Some(name) = decl_part.split_whitespace().last() {
            let name =
                name.strip_prefix("this.").or_else(|| name.strip_prefix("super.")).unwrap_or(name);
            if !name.is_empty() {
                out.push((name.to_string(), def_val));
            }
        }
    }
    out
}

/// Substitutes named style constants (`kCardTitleStyle`, `AppStyles.cardTitle`, etc.)
/// across a Dart expression while preserving `.copyWith(...)` chains and nested arguments.
pub fn substitute_style_consts_in_expr(
    raw: &str,
    style_consts: &BTreeMap<String, String>,
) -> String {
    // Every substitution below needs a constant's name to occur in the code.
    if !style_consts.keys().any(|name| raw.contains(name.as_str())) {
        return raw.to_string();
    }
    let mut curr = raw.to_string();
    for _ in 0..4 {
        let prev = curr.clone();
        let trimmed = crate::lower::styles::unwrap_outer_parens(&curr);
        if let Some(exact) = style_consts.get(trimmed) {
            curr = exact.clone();
            if curr == prev {
                break;
            }
            continue;
        }
        for (k, v) in style_consts {
            if k.contains('.') && curr.contains(k.as_str()) {
                curr = replace_qualified_token(&curr, k, v);
            }
        }
        curr = substitute_dart_identifiers(&curr, style_consts);
        if curr == prev {
            break;
        }
    }
    curr
}

fn replace_qualified_token(src: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    let mut prefix_end = 0usize;
    while let Some(rel_idx) = rest.find(needle) {
        let abs_start = prefix_end + rel_idx;
        let abs_end = abs_start + needle.len();
        let before_ok = abs_start == 0
            || !src[..abs_start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        let after_ok = abs_end >= src.len()
            || !src[abs_end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if before_ok && after_ok {
            out.push_str(&rest[..rel_idx]);
            out.push_str(replacement);
        } else {
            out.push_str(&rest[..rel_idx + needle.len()]);
        }
        rest = &src[abs_end..];
        prefix_end = abs_end;
    }
    out.push_str(rest);
    out
}

fn substitute_style_consts_in_code(
    code: &DartCode,
    style_consts: &BTreeMap<String, String>,
) -> DartCode {
    if style_consts.is_empty() {
        return code.clone();
    }
    let resolved = substitute_style_consts_in_expr(code.as_str(), style_consts);
    if resolved == code.as_str() {
        code.clone()
    } else {
        DartCode::new(resolved)
    }
}

/// Recursively expands named style constants across a [`UiExpr`] tree.
pub fn expand_style_consts_in_ui(ui: &UiExpr, style_consts: &BTreeMap<String, String>) -> UiExpr {
    match ui {
        UiExpr::Widget(w) => {
            let expanded = expand_style_consts_in_widget(w, style_consts);
            if expanded.widget_type == "Visibility" {
                let cond =
                    expanded.named_args.get("visible").cloned().unwrap_or_else(|| "true".into());
                if let Some(c_ui) = expanded.child_ui {
                    if let UiExpr::Widget(mut cw) = *c_ui {
                        if cw.widget_type == "Dialog" {
                            cw.named_args.insert("open".to_string(), cond.clone());
                            cw.ordered_named_args.insert(0, ("open".to_string(), cond));
                            return UiExpr::Widget(cw);
                        }
                        return UiExpr::If { cond, then_branch: Box::new(UiExpr::Widget(cw)) };
                    }
                    return UiExpr::If { cond, then_branch: c_ui };
                }
            }
            UiExpr::Widget(expanded)
        }
        UiExpr::Fragment(items) => UiExpr::Fragment(
            items.iter().map(|it| expand_style_consts_in_ui(it, style_consts)).collect(),
        ),
        UiExpr::If { cond, then_branch } => UiExpr::If {
            cond: cond.clone(),
            then_branch: Box::new(expand_style_consts_in_ui(then_branch, style_consts)),
        },
        UiExpr::Ternary { cond, then_branch, else_branch } => UiExpr::Ternary {
            cond: cond.clone(),
            then_branch: Box::new(expand_style_consts_in_ui(then_branch, style_consts)),
            else_branch: Box::new(expand_style_consts_in_ui(else_branch, style_consts)),
        },
        UiExpr::MapCall { receiver, params, local_vars, body } => {
            let mut inner_consts = style_consts.clone();
            let mut kept_locals = Vec::new();
            for (lname, lval) in local_vars {
                let resolved_code = substitute_style_consts_in_code(lval, &inner_consts);
                if crate::lower::styles::is_flutter_style_code(&resolved_code, &inner_consts) {
                    inner_consts.insert(
                        lname.clone(),
                        crate::lower::styles::unwrap_outer_parens(resolved_code.as_str())
                            .to_string(),
                    );
                } else {
                    kept_locals.push((lname.clone(), resolved_code));
                }
            }
            UiExpr::MapCall {
                receiver: receiver.clone(),
                params: params.clone(),
                local_vars: kept_locals,
                body: Box::new(expand_style_consts_in_ui(body, &inner_consts)),
            }
        }
        UiExpr::StringLit(s) => UiExpr::StringLit(s.clone()),
        UiExpr::Expr(e) => UiExpr::Expr(substitute_style_consts_in_code(e, style_consts)),
    }
}

fn expand_style_consts_in_widget(
    w: &WidgetNode,
    style_consts: &BTreeMap<String, String>,
) -> WidgetNode {
    let mut cloned = w.clone();
    cloned.positional_args = w
        .positional_args
        .iter()
        .map(|a| substitute_style_consts_in_code(a, style_consts))
        .collect();
    cloned.named_args = w
        .named_args
        .iter()
        .map(|(k, v)| (k.clone(), substitute_style_consts_in_code(v, style_consts)))
        .collect();
    if w.widget_type == "Text" && !w.named_args.contains_key("__heading_tag") {
        if let Some(raw_style) = w.named_args.get("style") {
            if let Some(htag) = crate::lower::styles::infer_heading_tag_from_style_code(raw_style) {
                cloned.named_args.insert("__heading_tag".to_string(), htag.into());
                let has_copy_with = raw_style
                    .expr()
                    .without_const()
                    .call()
                    .and_then(|(c, _)| c.member())
                    .is_some_and(|(_, m)| m == "copyWith");
                if !has_copy_with {
                    cloned.named_args.insert("__heading_preset_only".to_string(), "true".into());
                }
            }
        }
    }
    cloned.ordered_named_args = w
        .ordered_named_args
        .iter()
        .map(|(k, v)| (k.clone(), substitute_style_consts_in_code(v, style_consts)))
        .collect();
    if let Some(c_ui) = &w.child_ui {
        cloned.child_ui = Some(Box::new(expand_style_consts_in_ui(c_ui, style_consts)));
    }
    cloned.children_ui =
        w.children_ui.iter().map(|c| expand_style_consts_in_ui(c, style_consts)).collect();
    for val in cloned.named_ui_args.values_mut() {
        *val = expand_style_consts_in_ui(val, style_consts);
    }
    cloned
}

/// Syntax-tree-aware identifier substitution across Dart expressions and string interpolations.
pub fn substitute_dart_identifiers(src: &str, bindings: &BTreeMap<String, String>) -> String {
    // Most code mentions no bound name; only code that may needs parsing.
    if src.is_empty() || !bindings.keys().any(|name| src.contains(name.as_str())) {
        return src.to_string();
    }
    let file = SourceFile::new(src);
    let mut edits = Edits::default();
    collect_ident_substitutions(file.root(), &file, bindings, &mut edits);
    edits.apply(src).unwrap_or_else(|| src.to_string())
}

fn collect_ident_substitutions(
    node: &Node,
    file: &SourceFile,
    bindings: &BTreeMap<String, String>,
    edits: &mut Edits,
) {
    match &node.kind {
        Kind::Str(_, parts) => {
            for part in parts {
                if let StrPart::Expr(expr_node) = part {
                    let is_shorthand = expr_node.range.start > 0
                        && file.as_str().as_bytes().get(expr_node.range.start - 1) == Some(&b'$');
                    if is_shorthand {
                        if let Some(ident) = expr_node.ident() {
                            if let Some(bound) = bindings.get(ident) {
                                let b_trim = bound.trim();
                                let repl = if (b_trim.starts_with('\'') && b_trim.ends_with('\''))
                                    || (b_trim.starts_with('"') && b_trim.ends_with('"'))
                                {
                                    b_trim[1..b_trim.len() - 1].to_string()
                                } else {
                                    format!("${{{b_trim}}}")
                                };
                                edits.replace(
                                    (expr_node.range.start - 1)..expr_node.range.end,
                                    repl,
                                );
                            }
                        }
                    } else {
                        let inner = file.text(&expr_node.range);
                        let sub_inner = substitute_dart_identifiers(inner, bindings);
                        if sub_inner != inner {
                            edits.replace(expr_node.range.clone(), sub_inner);
                        }
                    }
                }
            }
            return;
        }
        Kind::Ident(ident) => {
            let before = file.text(&(0..node.range.start)).trim_end();
            let after = file.text(&(node.range.end..file.as_str().len())).trim_start();
            // `a.b` is a property access; `...b` / `...?b` is a spread of `b`, which binds.
            let is_spread = before.ends_with("...") || before.ends_with("...?");
            let is_prop_access = before.ends_with('.') && !is_spread;
            let is_named_key = after.starts_with(':')
                && (before.ends_with('(') || before.ends_with(',') || before.ends_with('{'));
            if !is_prop_access && !is_named_key {
                if let Some(bound) = bindings.get(ident) {
                    let prev_is_op = before
                        .ends_with(['!', '-', '+', '*', '/', '%', '=', '<', '>', '&', '|', '?']);
                    let next_is_op = after.starts_with([
                        '.', '-', '+', '*', '/', '%', '=', '!', '<', '>', '&', '|', '?',
                    ]) || after.starts_with("~/");
                    // A closure argument that the helper calls (`onChanged(!value)`) is called
                    // in place: `((val) { ... })(!value)`, not `(val) { ... }(!value)`.
                    let is_called_closure = after.starts_with('(') && bound_is_closure(bound);
                    let needs_parens = is_called_closure
                        || ((prev_is_op || next_is_op)
                            && (bound_has_top_level_operator(bound) || bound_is_closure(bound)));
                    let repl = if needs_parens { format!("({bound})") } else { bound.clone() };
                    edits.replace(node.range.clone(), repl);
                }
            }
            return;
        }
        _ => {}
    }
    for child in node.children() {
        collect_ident_substitutions(child, file, bindings, edits);
    }
}

fn bound_is_closure(bound: &str) -> bool {
    let trimmed = bound.trim();
    !trimmed.is_empty() && matches!(DartCode::new(trimmed).expr().kind, Kind::Closure { .. })
}

fn bound_has_top_level_operator(bound: &str) -> bool {
    let trimmed = bound.trim();
    if trimmed.is_empty() {
        return false;
    }
    matches!(
        DartCode::new(trimmed).expr().kind,
        Kind::Ternary { .. } | Kind::Group { tag: "binary", .. }
    )
}

/// When a `Widget?` local variable (whose substituted value contains `Icon(...)` / `Text(...)`)
/// is tested in a null-check condition (`trailingIcon != null`), replace widget constructor
/// calls inside the condition with `true` so named widget args do not leak into JS.
fn collapse_widget_calls_in_cond(cond: &DartCode) -> DartCode {
    let s = cond.as_str();
    if !(s.contains("null") && s.contains('(')) {
        return cond.clone();
    }
    let norm = s.replace("===", "==").replace("!==", "!=");
    let file = crate::syntax::SourceFile::new(norm);
    let mut edits = crate::syntax::Edits::default();
    file.root().walk(&mut |n| {
        let call = n.without_const();
        let Some((callee, _)) = call.call() else { return };
        let base_name = callee.ident().or_else(|| callee.qualified().map(|(c, _)| c)).unwrap_or("");
        if base_name.starts_with(|c: char| c.is_ascii_uppercase())
            && !is_non_widget_type_name(base_name)
        {
            edits.replace(n.range.clone(), "true");
        }
    });
    edits.apply(file.as_str()).map(DartCode::new).unwrap_or_else(|| cond.clone())
}

/// Lowers any [`UiExpr`] node (`Widget`, `If`, `Ternary`, `MapCall`, `StringLit`, `Expr`)
/// Parent layout context passed to a direct child during widget lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildLayoutCtx {
    Default,
    /// Direct child of a `Row` whose cross-axis is not stretched.
    NonStretchRow,
    /// Sole `body:` child of a `Scaffold` (bounded to the full viewport height).
    ScaffoldSoleBody,
    /// `body:` slot of a `Scaffold` alongside `appBar` / `bottomNavigationBar` / FAB.
    ScaffoldSharedBody,
}

/// into TSX markup.
pub fn lower_ui_expr_to_tsx(
    ui: &UiExpr,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
    in_jsx_child: bool,
) -> String {
    lower_ui_expr_to_tsx_with_ctx(ui, ws, setter_ctx, indent, in_jsx_child, ChildLayoutCtx::Default)
}

fn lower_ui_expr_to_tsx_with_ctx(
    ui: &UiExpr,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
    in_jsx_child: bool,
    layout_ctx: ChildLayoutCtx,
) -> String {
    let pad = "  ".repeat(indent);
    match ui {
        UiExpr::Widget(w) => {
            lower_widget_node_to_tsx_with_ctx(w, ws, setter_ctx, indent, layout_ctx)
        }
        UiExpr::Fragment(items) => {
            if items.is_empty() {
                return format!("{pad}<></>");
            }
            if in_jsx_child {
                items
                    .iter()
                    .map(|item| {
                        lower_ui_expr_to_tsx_with_ctx(
                            item, ws, setter_ctx, indent, true, layout_ctx,
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                let inner = items
                    .iter()
                    .map(|item| {
                        lower_ui_expr_to_tsx_with_ctx(
                            item,
                            ws,
                            setter_ctx,
                            indent + 1,
                            true,
                            layout_ctx,
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                format!("{pad}<>\n{inner}\n{pad}</>")
            }
        }
        UiExpr::If { cond, then_branch } => {
            let clean_cond = collapse_widget_calls_in_cond(cond);
            let cond_tsx = wrap_compound_cond(&lower_dart_code(&clean_cond));
            let then_tsx = lower_ui_expr_to_tsx_with_ctx(
                then_branch,
                ws,
                setter_ctx,
                indent + 1,
                false,
                layout_ctx,
            );
            if in_jsx_child {
                format!("{pad}{{{cond_tsx} && (\n{then_tsx}\n{pad})}}")
            } else {
                format!("{pad}({cond_tsx} ? (\n{then_tsx}\n{pad}) : null)")
            }
        }
        UiExpr::Ternary { cond, then_branch, else_branch } => {
            let clean_cond = collapse_widget_calls_in_cond(cond);
            let cond_tsx = wrap_compound_cond(&lower_dart_code(&clean_cond));
            if matches!(else_branch.as_ref(), UiExpr::Expr(e) if e.is_null()) {
                let then_tsx = lower_ui_expr_to_tsx_with_ctx(
                    then_branch,
                    ws,
                    setter_ctx,
                    indent + 1,
                    false,
                    layout_ctx,
                );
                return if in_jsx_child {
                    format!("{pad}{{{cond_tsx} ? (\n{then_tsx}\n{pad}) : null}}")
                } else {
                    format!("{pad}({cond_tsx} ? (\n{then_tsx}\n{pad}) : null)")
                };
            }
            let is_jsx_branch = |b: &UiExpr| {
                matches!(
                    b,
                    UiExpr::Widget(_)
                        | UiExpr::Fragment(_)
                        | UiExpr::Ternary { .. }
                        | UiExpr::If { .. }
                        | UiExpr::MapCall { .. }
                )
            };
            if is_jsx_branch(then_branch) || is_jsx_branch(else_branch) {
                let then_tsx = lower_ui_expr_to_tsx_with_ctx(
                    then_branch,
                    ws,
                    setter_ctx,
                    indent + 1,
                    false,
                    layout_ctx,
                );
                let else_tsx = lower_ui_expr_to_tsx_with_ctx(
                    else_branch,
                    ws,
                    setter_ctx,
                    indent + 1,
                    false,
                    layout_ctx,
                );
                if in_jsx_child {
                    format!("{pad}{{{cond_tsx} ? (\n{then_tsx}\n{pad}) : (\n{else_tsx}\n{pad})}}")
                } else {
                    format!("{pad}({cond_tsx} ? (\n{then_tsx}\n{pad}) : (\n{else_tsx}\n{pad}))")
                }
            } else {
                let then_tsx = match then_branch.as_ref() {
                    UiExpr::StringLit(s) => lower_dart_string_code(s),
                    other => lower_ui_expr_to_tsx(other, ws, setter_ctx, 0, false),
                };
                let else_tsx = match else_branch.as_ref() {
                    UiExpr::StringLit(s) => lower_dart_string_code(s),
                    other => lower_ui_expr_to_tsx(other, ws, setter_ctx, 0, false),
                };
                if in_jsx_child {
                    format!("{pad}{{{cond_tsx} ? {then_tsx} : {else_tsx}}}")
                } else {
                    format!("{pad}{cond_tsx} ? {then_tsx} : {else_tsx}")
                }
            }
        }
        UiExpr::MapCall { receiver, params, local_vars, body } => {
            let as_map_entries_base = receiver
                .expr()
                .member()
                .filter(|(_, m)| *m == "entries")
                .and_then(|(t, _)| t.call())
                .filter(|(_, args)| args.is_empty())
                .and_then(|(c, _)| c.member())
                .filter(|(_, m)| *m == "asMap")
                .map(|(base, _)| base);
            if let Some(base_recv) = as_map_entries_base {
                let target_tsx = lower_dart_node(base_recv, receiver.source());
                let p_name = strip_dart_param_types(params);
                let entry_var = if p_name.is_empty() { "entry" } else { p_name.as_str() };
                let val_var = format!("__val_{entry_var}");
                let idx_var = format!("__idx_{entry_var}");
                let replace_entry_members = |s: String| -> String {
                    s.replace(&format!("{entry_var}.key"), &idx_var)
                        .replace(&format!("{entry_var}.value"), &val_var)
                };
                if !local_vars.is_empty() {
                    let inner_pad = "  ".repeat(indent + 1);
                    let mut lines = Vec::new();
                    for (lname, lval) in local_vars {
                        let lv_tsx = replace_entry_members(lower_dart_code(lval));
                        lines.push(format!("{inner_pad}const {lname} = {lv_tsx};"));
                    }
                    let body_tsx = replace_entry_members(lower_ui_expr_to_tsx(
                        body,
                        ws,
                        setter_ctx,
                        indent + 2,
                        false,
                    ));
                    lines.push(format!("{inner_pad}return (\n{body_tsx}\n{inner_pad});"));
                    let block_tsx = lines.join("\n");
                    if in_jsx_child {
                        return format!(
                            "{pad}{{{target_tsx}.map(({val_var}, {idx_var}) => {{\n{block_tsx}\n{pad}}})}}"
                        );
                    }
                    return format!(
                        "{pad}{target_tsx}.map(({val_var}, {idx_var}) => {{\n{block_tsx}\n{pad}}})"
                    );
                }
                let body_tsx = replace_entry_members(lower_ui_expr_to_tsx(
                    body,
                    ws,
                    setter_ctx,
                    indent + 1,
                    false,
                ));
                if in_jsx_child {
                    return format!(
                        "{pad}{{{target_tsx}.map(({val_var}, {idx_var}) => (\n{body_tsx}\n{pad}))}}"
                    );
                }
                return format!(
                    "{pad}{target_tsx}.map(({val_var}, {idx_var}) => (\n{body_tsx}\n{pad}))"
                );
            }

            // `map.entries.map((e) => ...)`: one repeater over the keys, with `e.key` the key
            // and `e.value` the map's value at it.
            if let Some((map_base, "entries")) = receiver.expr().member() {
                let map_tsx = lower_dart_node(map_base, receiver.source());
                let p_name = strip_dart_param_types(params);
                let entry_var = if p_name.is_empty() { "entry" } else { p_name.as_str() };
                let key_var = format!("__key_{entry_var}");
                let replace_entry_members = |s: String| -> String {
                    s.replace(&format!("{entry_var}.key"), &key_var)
                        .replace(&format!("{entry_var}.value"), &format!("{map_tsx}[{key_var}]"))
                };
                let inner_pad = "  ".repeat(indent + 1);
                let mut lines = Vec::new();
                for (lname, lval) in local_vars {
                    let lv_tsx = replace_entry_members(lower_dart_code(lval));
                    lines.push(format!("{inner_pad}const {lname} = {lv_tsx};"));
                }
                let body_tsx = replace_entry_members(lower_ui_expr_to_tsx(
                    body,
                    ws,
                    setter_ctx,
                    indent + 2,
                    false,
                ));
                lines.push(format!("{inner_pad}return (\n{body_tsx}\n{inner_pad});"));
                let block_tsx = lines.join("\n");
                let call =
                    format!("Object.keys({map_tsx}).map(({key_var}) => {{\n{block_tsx}\n{pad}}})");
                return if in_jsx_child {
                    format!("{pad}{{{call}}}")
                } else {
                    format!("{pad}{call}")
                };
            }

            let target_tsx = if let Some((base, "keys")) = receiver.expr().member() {
                format!("Object.keys({})", lower_dart_node(base, receiver.source()))
            } else if let Some((base, "values")) = receiver.expr().member() {
                format!("Object.values({})", lower_dart_node(base, receiver.source()))
            } else {
                lower_dart_code(receiver)
            };
            let clean_params = strip_dart_param_types(params);
            if !local_vars.is_empty() {
                let inner_pad = "  ".repeat(indent + 1);
                let mut lines = Vec::new();
                for (lname, lval) in local_vars {
                    lines.push(format!("{inner_pad}const {lname} = {};", lower_dart_code(lval)));
                }
                let body_tsx = lower_ui_expr_to_tsx(body, ws, setter_ctx, indent + 2, false);
                lines.push(format!("{inner_pad}return (\n{body_tsx}\n{inner_pad});"));
                let block_tsx = lines.join("\n");
                if in_jsx_child {
                    format!(
                        "{pad}{{{target_tsx}.map(({clean_params}) => {{\n{block_tsx}\n{pad}}})}}"
                    )
                } else {
                    format!("{pad}{target_tsx}.map(({clean_params}) => {{\n{block_tsx}\n{pad}}})")
                }
            } else {
                let body_tsx = lower_ui_expr_to_tsx(body, ws, setter_ctx, indent + 1, false);
                if in_jsx_child {
                    format!("{pad}{{{target_tsx}.map(({clean_params}) => (\n{body_tsx}\n{pad}))}}")
                } else {
                    format!("{pad}{target_tsx}.map(({clean_params}) => (\n{body_tsx}\n{pad}))")
                }
            }
        }
        UiExpr::StringLit(s) => format!("{pad}{}", expand_dart_string_code_to_jsx_text(s)),
        UiExpr::Expr(e) => {
            if e.as_str().contains('(') {
                let norm = e.as_str().replace("===", "==").replace("!==", "!=");
                let norm_code = DartCode::from_file(e.file().rewrite_slice(e.range(), norm));
                if let Some(reparsed) = crate::parser::parse_ui_expr(&norm_code) {
                    if !matches!(reparsed, UiExpr::Expr(_))
                        && ui_expr_contains_real_widget(&reparsed)
                        && ui_expr_contains_widget(&reparsed)
                    {
                        return lower_ui_expr_to_tsx(
                            &reparsed,
                            ws,
                            setter_ctx,
                            indent,
                            in_jsx_child,
                        );
                    }
                }
            }
            let e_tsx = lower_dart_code(e);
            if in_jsx_child {
                format!("{pad}{{{e_tsx}}}")
            } else {
                format!("{pad}{e_tsx}")
            }
        }
    }
}

/// A `FutureBuilder` / `StreamBuilder` whose builder handles the error case:
///
/// ```dart
/// if (snapshot.hasError) return ErrorView(...);
/// if (!snapshot.hasData) return const CircularProgressIndicator();
/// return Content(snapshot.data!);
/// ```
///
/// (in any order, as `if`/`return` chains or ternaries) -> `<ErrorBoundary
/// fallback={...}><Suspense fallback={...}>...</Suspense></ErrorBoundary>`.
/// `None` when there is no error branch (the plain Suspense lowering handles
/// that).
fn lower_async_builder_with_error(
    target: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> Option<String> {
    let mut error: Option<&UiExpr> = None;
    let mut loading: Option<&UiExpr> = None;
    let mut cur = target.child_ui.as_deref()?;
    let content = loop {
        let UiExpr::Ternary { cond, then_branch, else_branch } = cur else { break cur };
        let c = cond.as_str().replace(' ', "");
        let negated = c.starts_with('!');
        if c.contains("hasError") || c.contains("error!=null") {
            if negated {
                error = Some(else_branch);
                cur = then_branch;
            } else {
                error = Some(then_branch);
                cur = else_branch;
            }
        } else if c.contains("waiting") || c.contains("!snapshot.hasData") || c.contains("==null") {
            loading = Some(then_branch);
            cur = else_branch;
        } else if c.contains("hasData") || c.contains("done") || c.contains("!=null") {
            loading = Some(else_branch);
            cur = then_branch;
        } else {
            break cur;
        }
    };
    let error = error?;
    let pad = "  ".repeat(indent);
    // An `<ErrorBoundary>` fallback is markup: the error itself is not in scope, so a
    // `snapshot.error` read in the error branch reads as empty.
    let error_tsx = lower_ui_expr_to_tsx(error, ws, setter_ctx, indent + 2, false)
        .replace("snapshot.error", "''");
    let inner = match loading {
        Some(l) => {
            let loading_tsx = lower_ui_expr_to_tsx(l, ws, setter_ctx, indent + 3, false);
            let content_tsx = lower_ui_expr_to_tsx(content, ws, setter_ctx, indent + 2, true);
            format!(
                "{pad}  <Suspense fallback={{\n{loading_tsx}\n{pad}  }}>\n{content_tsx}\n{pad}  </Suspense>"
            )
        }
        None => lower_ui_expr_to_tsx(content, ws, setter_ctx, indent + 1, true),
    };
    Some(format!(
        "{pad}<ErrorBoundary fallback={{\n{error_tsx}\n{pad}}}>\n{inner}\n{pad}</ErrorBoundary>"
    ))
}

fn strip_dart_param_types(params: &str) -> String {
    let inner = params.trim().trim_start_matches('(').trim_end_matches(')').trim();
    split_top_level_param_strings(inner)
        .into_iter()
        .filter_map(|p| {
            let clean = p
                .trim()
                .trim_start_matches('{')
                .trim_start_matches('[')
                .trim_end_matches('}')
                .trim_end_matches(']')
                .trim();
            if clean.is_empty() {
                None
            } else {
                let before_eq = clean.split('=').next().unwrap_or(clean).trim();
                let before_eq = before_eq.strip_prefix("required ").unwrap_or(before_eq).trim();
                before_eq.split_whitespace().last().map(ToString::to_string)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn ui_expr_stretches_horizontal(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(w) => widget_stretches_horizontal(w),
        UiExpr::Fragment(items) => items.iter().any(ui_expr_stretches_horizontal),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_stretches_horizontal(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_stretches_horizontal(then_branch) || ui_expr_stretches_horizontal(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

/// Whether the `Row` child `ui` is (or, through a collection `for` / `if`, a `.map(...)` or a
/// ternary, may produce) a flex child -- `Expanded`, `Flexible` or `Spacer` -- which makes the
/// row fill its parent's width.
fn ui_expr_has_flex_child(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(w) => matches!(w.widget_type.as_str(), "Expanded" | "Flexible" | "Spacer"),
        UiExpr::Fragment(items) => items.iter().any(ui_expr_has_flex_child),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_has_flex_child(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_has_flex_child(then_branch) || ui_expr_has_flex_child(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

/// Whether `w` is an `Align` / `Center` without a `widthFactor`, which (like Flutter's
/// `RenderPositionedBox`) is as wide as its bounded parent allows.
fn is_filling_align(w: &WidgetNode) -> bool {
    matches!(w.widget_type.as_str(), "Center" | "Align" | "AnimatedAlign")
        && !w.named_args.contains_key("widthFactor")
}

/// Whether the single-child wrapper chain from `node` (`Container(child: Align(child: ...))`)
/// passes through a filling `Align` / `Center`.
fn chain_has_filling_align(node: &WidgetNode) -> bool {
    let mut cur = Some(node);
    for _ in 0..12 {
        let Some(w) = cur else { return false };
        if is_filling_align(w) {
            return true;
        }
        if !w.children_ui.is_empty() {
            return false;
        }
        cur = match w.child_ui.as_deref() {
            Some(UiExpr::Widget(c)) => Some(c),
            _ => None,
        };
    }
    false
}

/// A box with no child and no width (`Container(height: 1, color: c)`): Flutter makes it as
/// wide as a bounded parent allows (and zero-wide where the width is unbounded, in a `Row`).
fn is_childless_box(target: &WidgetNode) -> bool {
    matches!(
        target.widget_type.as_str(),
        "Container" | "AnimatedContainer" | "ColoredBox" | "DecoratedBox"
    ) && target.child_ui.is_none()
        && target.children_ui.is_empty()
        && !target.named_args.contains_key("width")
        && !target.named_args.contains_key("constraints")
}

/// Internal marker argument on a direct child of a `Row` (never emitted).
const ROW_CHILD_ARG: &str = "__aetherRowChild";

fn mark_row_child(ui: &UiExpr) -> UiExpr {
    match ui {
        // Only the widgets the mark changes (filling `Align` chains and childless boxes), so
        // it never reaches a component's props.
        UiExpr::Widget(w)
            if chain_has_filling_align(w) || is_childless_box(fold_wrapper_chain(w).0) =>
        {
            let mut w = w.clone();
            w.named_args.insert(ROW_CHILD_ARG.to_string(), DartCode::new("true"));
            UiExpr::Widget(w)
        }
        other => other.clone(),
    }
}

fn ui_expr_has_percent_width(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(w) => {
            let (target, folded) = fold_wrapper_chain(w);
            if let Some(wd) = folded.get_style("width") {
                return is_percent_dimension(wd);
            }
            if let Some(wd) = target.named_args.get("width") {
                return is_percent_dimension(&normalize_axis_dimension_code(wd, false));
            }
            false
        }
        UiExpr::Fragment(items) => items.iter().any(ui_expr_has_percent_width),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_has_percent_width(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_has_percent_width(then_branch) || ui_expr_has_percent_width(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

fn widget_stretches_horizontal(node: &WidgetNode) -> bool {
    let (target, folded) = fold_wrapper_chain(node);
    if let Some(w) = folded.get_style("width") {
        return w == "'100%'" || is_percent_dimension(w);
    }
    if let Some(w) = target.named_args.get("width") {
        let norm = normalize_axis_dimension_code(w, false);
        return norm == "'100%'" || is_percent_dimension(&norm);
    }
    if chain_has_filling_align(node) || is_childless_box(target) {
        return true;
    }
    match target.widget_type.as_str() {
        "ListView"
        | "ListView.builder"
        | "ListView.separated"
        | "ReorderableListView"
        | "ReorderableListView.builder"
        | "GridView"
        | "GridView.builder"
        | "GridView.count"
        | "Divider"
        | "LinearProgressIndicator"
        // An ExpansionTile is a ListTile, which always fills its parent's width.
        | "ExpansionTile"
        | "Details"
        | "SizedBox.expand" => true,
        "Row" => {
            if target.named_args.get("mainAxisSize").is_some_and(|v| {
                v.expr().qualified() == Some(("MainAxisSize", "min"))
                    || v.expr().ident() == Some("min")
            }) {
                return false;
            }
            let has_spread_justify = target.named_args.get("mainAxisAlignment").is_some_and(|v| {
                matches!(
                    v.expr().qualified().map(|(_, m)| m).or_else(|| v.expr().ident()),
                    Some("spaceBetween" | "spaceAround" | "spaceEvenly")
                )
            });
            let has_flex_child = target.children_ui.iter().any(ui_expr_has_flex_child);
            let has_pct_child = target.children_ui.iter().any(ui_expr_has_percent_width);
            has_spread_justify || has_flex_child || has_pct_child
        }
        "Column"
        | "VStack"
        | "SingleChildScrollView"
        | "ScrollView"
        | "Form"
        | "Container"
        | "AnimatedContainer"
        | "SizedBox"
        | "DecoratedBox"
        | "ColoredBox"
        | "ClipRRect"
        | "ClipRect"
        | "ClipOval"
        | "Card"
        | "Padding"
        | "AnimatedPadding"
        | "SafeArea"
        | "LayoutBuilder"
        | "Builder"
        | "IntrinsicHeight"
        | "RepaintBoundary"
        | "KeyedSubtree" => {
            target.child_ui.as_deref().is_some_and(ui_expr_stretches_horizontal)
                || target.children_ui.iter().any(ui_expr_stretches_horizontal)
        }
        // A `Stack` is as wide as its widest non-positioned child.
        "Stack" | "IndexedStack" => target.children_ui.iter().any(|c| {
            !matches!(c, UiExpr::Widget(w) if w.widget_type.starts_with("Positioned"))
                && ui_expr_stretches_horizontal(c)
        }),
        _ => false,
    }
}

fn ui_expr_stretches_vertical(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(w) => widget_stretches_vertical(w),
        UiExpr::Fragment(items) => items.iter().any(ui_expr_stretches_vertical),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_stretches_vertical(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_stretches_vertical(then_branch) || ui_expr_stretches_vertical(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

fn widget_stretches_vertical(node: &WidgetNode) -> bool {
    let (target, folded) = fold_wrapper_chain(node);
    if let Some(h) = folded.get_style("height") {
        return h == "'100%'";
    }
    if let Some(h) = target.named_args.get("height") {
        let norm = normalize_axis_dimension_code(h, true);
        return norm == "'100%'";
    }
    match target.widget_type.as_str() {
        "VerticalDivider" | "SizedBox.expand" => true,
        "Center" | "Align" | "AnimatedAlign" => !target.named_args.contains_key("heightFactor"),
        "Column" | "VStack" => {
            if target.named_args.get("mainAxisSize").is_some_and(|v| {
                v.expr().qualified() == Some(("MainAxisSize", "min"))
                    || v.expr().ident() == Some("min")
            }) {
                return false;
            }
            let has_spread_justify = target.named_args.get("mainAxisAlignment").is_some_and(|v| {
                matches!(
                    v.expr().qualified().map(|(_, m)| m).or_else(|| v.expr().ident()),
                    Some("spaceBetween" | "spaceAround" | "spaceEvenly")
                )
            });
            let has_flex_child = target.children_ui.iter().any(ui_expr_has_flex_child);
            has_spread_justify || has_flex_child
        }
        "Row" | "HStack" => {
            target.named_args.get("crossAxisAlignment").is_some_and(|v| {
                v.expr().qualified() == Some(("CrossAxisAlignment", "stretch"))
                    || v.expr().ident() == Some("stretch")
            }) || target.child_ui.as_deref().is_some_and(ui_expr_stretches_vertical)
                || target.children_ui.iter().any(ui_expr_stretches_vertical)
        }
        "Form" | "Container" | "AnimatedContainer" | "SizedBox" | "DecoratedBox" | "ColoredBox"
        | "ClipRRect" | "ClipRect" | "ClipOval" | "Card" | "Padding" | "AnimatedPadding"
        | "SafeArea" | "LayoutBuilder" | "Builder" | "RepaintBoundary" | "KeyedSubtree" => {
            target.child_ui.as_deref().is_some_and(ui_expr_stretches_vertical)
                || target.children_ui.iter().any(ui_expr_stretches_vertical)
        }
        _ => false,
    }
}

/// Lowers a parsed [`WidgetNode`] (after folding any enclosing wrapper chain) into TSX markup.
pub fn lower_widget_node_to_tsx(
    node: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    lower_widget_node_to_tsx_with_ctx(node, ws, setter_ctx, indent, ChildLayoutCtx::Default)
}

fn lower_widget_node_to_tsx_with_ctx(
    node: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
    layout_ctx: ChildLayoutCtx,
) -> String {
    // The outermost authored widget of a folded wrapper chain (`Container(width: ..., child:
    // Text(...))` lowers to one node): its line is where the folded size/padding/decoration live.
    let (target, _) = fold_wrapper_chain(node);
    let sp = if node.span.line > 0 { node.span } else { target.span };
    let mut out = lower_widget_node_to_tsx_inner(node, ws, setter_ctx, indent, layout_ctx);
    aether_compiler::span_table::inject_span_marks_in_str(&mut out, sp.line, sp.col, sp.offset);
    out
}

/// Whether a string literal in `text` (a `Text` widget's data argument) has a line break in its
/// decoded value (`'a\nb'`, a multi-line `'''...'''`), so the text needs `white-space: pre-line`.
/// Only literal values count: line breaks the formatter puts between tokens of the expression
/// (`locale\n    .toLanguageTag()`, an argument list split over lines) are not part of the
/// string.
fn string_literal_has_line_break(text: &DartCode) -> bool {
    let mut found = false;
    text.expr().walk(&mut |n| {
        if let Kind::Str(value, _) = &n.kind {
            found |= value.contains('\n');
        }
    });
    found
}

fn lower_widget_node_to_tsx_inner(
    node: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
    layout_ctx: ChildLayoutCtx,
) -> String {
    let (target, mut folded) = fold_wrapper_chain(node);
    let pad = "  ".repeat(indent);

    if target.widget_type == "Text.raw" || target.widget_type == "InlineText" {
        let raw_text = target.positional_args.first().map(|s| s.as_str()).unwrap_or("''");
        return format!("{pad}{}", format_jsx_text_content(raw_text));
    }

    // Specialized pure-Flutter lowerers
    match target.widget_type.as_str() {
        "Icon" | "ImageIcon" => {
            return crate::lower::icons::lower_icon_widget_to_tsx(
                target,
                &mut folded,
                ws,
                setter_ctx,
                indent,
            );
        }
        "SvgImage.asset" => {
            if let Some(custom_tsx) = crate::lower::icons::try_lower_custom_svg_asset_to_tsx(
                target,
                &mut folded,
                ws,
                setter_ctx,
                indent,
            ) {
                return custom_tsx;
            }
        }
        "CustomPaint" => {
            return crate::lower::vector_canvas::lower_custom_paint_tsx(
                target,
                &mut folded,
                ws,
                setter_ctx,
                indent,
            );
        }
        "Text.rich" | "RichText" => {
            return lower_rich_text_widget_to_tsx(target, &mut folded, ws, setter_ctx, indent);
        }
        "CircleAvatar" => {
            return lower_circle_avatar_to_tsx(target, &mut folded, ws, setter_ctx, indent);
        }
        // A sliver app bar over the scroll view's other slivers: a collapsing header (§13).
        "CustomScrollView" => {
            if let Some(tsx) = crate::lower::collapsing_header::lower_custom_scroll_view(
                target, ws, setter_ctx, indent,
            ) {
                return tsx;
            }
        }
        "ListTile" | "CheckboxListTile" | "SwitchListTile" | "RadioListTile" => {
            return lower_list_tile_to_tsx(target, &mut folded, ws, setter_ctx, indent);
        }
        "Chip" | "ActionChip" | "FilterChip" | "ChoiceChip" | "InputChip" => {
            return lower_chip_widget_to_tsx(target, &mut folded, ws, setter_ctx, indent);
        }
        "Table" if !target.children().is_empty() => {
            return crate::lower::tables::lower_table_widget_tsx(
                target, &folded, ws, setter_ctx, indent,
            );
        }
        "NativeView" | "AndroidView" | "UiKitView" | "PlatformViewLink" | "CameraView"
        | "CameraPreview" => {
            return crate::lower::native_views::lower_native_view_tsx(
                target, &folded, ws, setter_ctx, indent,
            );
        }
        name if aether_native_view_registry::by_dialect_name("flutter", name).is_some() => {
            return crate::lower::native_views::lower_native_view_tsx(
                target, &folded, ws, setter_ctx, indent,
            );
        }
        "FutureBuilder" | "StreamBuilder" => {
            if let Some(tsx) = lower_async_builder_with_error(target, ws, setter_ctx, indent) {
                return tsx;
            }
            if let Some(UiExpr::Ternary { cond, then_branch, else_branch }) =
                target.child_ui.as_deref()
            {
                let cond_str = cond.as_str();
                let is_waiting_cond = cond_str.contains("waiting")
                    || cond_str.contains("!snapshot.hasData")
                    || cond_str.contains("== null");
                let (fallback_ui, resolved_ui) = if is_waiting_cond {
                    (then_branch.as_ref(), else_branch.as_ref())
                } else {
                    (else_branch.as_ref(), then_branch.as_ref())
                };
                if let UiExpr::Widget(rw) = resolved_ui {
                    if rw.widget_type == "LazyFeedItem" {
                        return format!(
                            "{pad}<LazyView lazyTargetUrl=\"lazy_feed_item\" style={{{{minHeight: 140, width: '100%'}}}}>\n{pad}  <Box className=\"tutorial-shimmer-card\" infiniteAnimation=\"pulse:1500\" style={{{{height: 140, width: '100%', borderRadius: 12}}}} />\n{pad}</LazyView>"
                        );
                    }
                }
                let fallback_tsx =
                    lower_ui_expr_to_tsx(fallback_ui, ws, setter_ctx, indent + 2, false);
                let resolved_tsx =
                    lower_ui_expr_to_tsx(resolved_ui, ws, setter_ctx, indent + 1, true);
                return format!(
                    "{pad}<Suspense fallback={{\n{fallback_tsx}\n{pad}}}>\n{resolved_tsx}\n{pad}</Suspense>"
                );
            }
        }
        _ => {}
    }

    let tag = resolve_jsx_tag_name(target, &mut folded);
    let mut extra_attrs = String::new();
    let mut input_decoration = InputDecorationInfo::default();

    if tag == "Button" && !target.named_args.contains_key("variant") {
        match target.widget_type.as_str() {
            "ElevatedButton" | "ElevatedButton.icon" | "FilledButton" | "FilledButton.icon" => {
                let is_destructive = target.named_args.get("style").is_some_and(|s| {
                    let mut hit = false;
                    s.tree().walk(&mut |n| {
                        hit |= n.member().is_some_and(|(_, m)| m == "error")
                            || n.qualified() == Some(("Colors", "red"));
                    });
                    hit
                });
                if is_destructive {
                    extra_attrs.push_str(" variant=\"destructive\"");
                } else {
                    extra_attrs.push_str(" variant=\"primary\"");
                }
            }
            "TextButton" | "TextButton.icon" => extra_attrs.push_str(" variant=\"ghost\""),
            "OutlinedButton" | "OutlinedButton.icon" => {
                extra_attrs.push_str(" variant=\"outline\"")
            }
            "FilledButton.tonal" | "FilledButton.tonalIcon" => {
                extra_attrs.push_str(" variant=\"secondary\"")
            }
            _ => {}
        }
    }
    if tag == "Button"
        && !target.named_args.contains_key("type")
        && target.named_args.get("onPressed").is_some_and(|cb| {
            let mut hit = false;
            cb.tree().walk(&mut |n| {
                if let Some((callee, _)) = n.call() {
                    if let Some((recv, m)) = callee.member() {
                        if matches!(m, "validate" | "save")
                            && recv
                                .call()
                                .is_some_and(|(c, _)| c.qualified() == Some(("Form", "of")))
                        {
                            hit = true;
                        }
                    }
                }
            });
            hit
        })
    {
        extra_attrs.push_str(" type=\"submit\"");
    }
    if tag == "form"
        && !target.named_args.contains_key("onSubmit")
        && !target.named_args.contains_key("onSubmitted")
    {
        extra_attrs.push_str(" onSubmit={(e: any) => { e.preventDefault(); }}");
    }

    if tag == "img" && !target.named_args.contains_key("src") {
        if let Some(src_pos) = target.positional_args.first() {
            extra_attrs.push_str(&format_jsx_attr_pair("src", src_pos.as_str()));
        }
    }

    // Slider / RangeSlider defaults in Flutter are `min = 0.0`, `max = 1.0` (unlike HTML's `0..100`).
    if matches!(target.widget_type.as_str(), "Slider" | "RangeSlider") {
        if !target.named_args.contains_key("min") {
            extra_attrs.push_str(" min={0}");
        }
        if !target.named_args.contains_key("max") {
            extra_attrs.push_str(" max={1}");
        }
        if let Some(div_raw) = target.named_args.get("divisions") {
            let min_n = target
                .named_args
                .get("min")
                .and_then(eval_simple_const_float_code)
                .unwrap_or_else(|| "0".to_string())
                .parse::<f64>()
                .ok();
            let max_n = target
                .named_args
                .get("max")
                .and_then(eval_simple_const_float_code)
                .unwrap_or_else(|| "1".to_string())
                .parse::<f64>()
                .ok();
            if let (Some(min_n), Some(max_n), Some(div_n)) = (
                min_n,
                max_n,
                eval_simple_const_float_code(div_raw).and_then(|s| s.parse::<f64>().ok()),
            ) {
                if div_n > 0.0 {
                    let step = (max_n - min_n) / div_n;
                    extra_attrs.push_str(&format!(" step={{{step}}}"));
                }
            }
        }
        if target.widget_type == "RangeSlider" {
            if let Some(values_code) = target.named_args.get("values") {
                if let Some((callee, rv_args)) = values_code.expr().without_const().call() {
                    if callee.ident() == Some("RangeValues") && rv_args.len() >= 2 {
                        let start_raw = values_code
                            .source()
                            .text(&rv_args[0].range)
                            .trim()
                            .trim_end_matches(".toDouble()");
                        let end_raw = values_code
                            .source()
                            .text(&rv_args[1].range)
                            .trim()
                            .trim_end_matches(".toDouble()");
                        extra_attrs.push_str(&format_jsx_attr_pair("value", start_raw));
                        if !target.named_args.contains_key("rangeEndKey")
                            && end_raw.chars().all(|c| c.is_alphanumeric() || c == '_')
                            && !end_raw.is_empty()
                        {
                            extra_attrs.push_str(&format!(" rangeEndKey=\"{end_raw}\""));
                        }
                        if let Some(setter) = setter_ctx.setter_for(start_raw) {
                            extra_attrs.push_str(&format!(
                                " onInput={{(e: any) => {setter}(e.target.value)}}"
                            ));
                        }
                    }
                }
            }
        }
    } else if target.widget_type == "LinearProgressIndicator" {
        if !target.named_args.contains_key("max") && target.named_args.contains_key("value") {
            extra_attrs.push_str(" max={1}");
        }
        if !target.named_args.contains_key("color") {
            if let Some(vc) = target.named_args.get("valueColor") {
                if let Some((callee, args)) = vc.expr().without_const().call() {
                    if callee.ident() == Some("AlwaysStoppedAnimation") {
                        if let Some(first) = args.first() {
                            if let Some(fc) = fold_dart_color_node(first, vc.source()) {
                                folded.set_style("color", format!("'{fc}'"));
                            } else {
                                folded.set_style("color", lower_dart_node(first, vc.source()));
                            }
                        }
                    }
                }
            }
        }
    }

    if target.widget_type == "AnimatedContainer" {
        crate::lower::motion::apply_container_motion(target, &mut folded);
    }
    let named_iter: Vec<(&str, &DartCode)> = if !target.ordered_named_args.is_empty() {
        target.ordered_named_args.iter().map(|(k, v)| (k.as_str(), v)).collect()
    } else {
        target.named_args.iter().map(|(k, v)| (k.as_str(), v)).collect()
    };

    for (k, v) in named_iter {
        if target.named_ui_args.contains_key(k) {
            continue;
        }
        if SINGLE_CHILD_WRAPPERS.contains(&target.widget_type.as_str())
            && matches!(
                k,
                "onTap"
                    | "onTapDown"
                    | "onDoubleTap"
                    | "onLongPress"
                    | "onHorizontalDragDown"
                    | "onHorizontalDragUpdate"
                    | "onVerticalDragDown"
                    | "onVerticalDragUpdate"
                    | "onPanDown"
                    | "onPanUpdate"
                    | "onScaleStart"
                    | "onScaleUpdate"
                    | "onScaleEnd"
                    | "flex"
                    | "opacity"
                    | "borderRadius"
                    | "alignment"
                    | "behavior"
                    | "top"
                    | "right"
                    | "bottom"
                    | "left"
                    | "width"
                    | "height"
                    | "label"
                    | "role"
                    | "excludeSemantics"
                    | "textDirection"
                    | "offset"
                    | "scale"
                    | "draggable"
                    | "onDragStart"
                    | "onDragOver"
                    | "onDragEnd"
                    | "onDrop"
                    | "data"
                    | "feedback"
                    | "childWhenDragging"
                    | "onDragStarted"
                    | "onDraggableCanceled"
                    | "onDragCompleted"
                    | "onAccept"
                    | "onAcceptWithDetails"
                    | "onWillAccept"
                    | "onWillAcceptWithDetails"
                    | "onLeave"
            )
        {
            continue;
        }
        if k == "validator" && matches!(target.widget_type.as_str(), "TextField" | "TextFormField")
        {
            let vs = v.as_str();
            if vs.contains(".isEmpty")
                && !target.named_args.contains_key("required")
                && !extra_attrs.contains(" required")
            {
                extra_attrs.push_str(" required");
            }
            if let Some(lt_idx) = vs.find(".length <") {
                let after_lt = vs[lt_idx + ".length <".len()..].trim_start();
                let digits: String = after_lt.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() && !target.named_args.contains_key("minLength") {
                    extra_attrs.push_str(&format!(" minLength={{{digits}}}"));
                }
            }
            continue;
        }
        if k == "onPressed"
            && tag == "Button"
            && (v.as_str().contains("Form.of(context).validate")
                || v.as_str().contains("Form.of(context).save"))
        {
            continue;
        }
        if k == "controller" {
            if let Some(id) = setter_ctx.scroll_view_id(v.as_str().trim()) {
                extra_attrs.push_str(&format!(" id=\"{id}\""));
                continue;
            }
        }
        match k {
            "child"
            | "body"
            | "children"
            | "items"
            | "tag"
            | "multiline"
            | "mainAxisSize"
            | "crossAxisSize"
            | "clipBehavior"
            | "physics"
            | "shrinkWrap"
            | "softWrap"
            | "elevation"
            | "icon"
            | "divisions"
            | "activeColor"
            | "inactiveColor"
            | "thumbColor"
            | "activeTrackColor"
            | "inactiveThumbColor"
            | "inactiveTrackColor"
            | "checkColor"
            | "fillColor"
            | "splashColor"
            | "highlightColor"
            | "hoverColor"
            | "controller"
            | "textInputAction"
            | "visualDensity"
            | "validator"
            | "autovalidateMode"
            | "itemCount"
            | "itemBuilder"
            | "separatorBuilder"
            | "gridDelegate"
            | "crossAxisCount"
            | "mainAxisSpacing"
            | "crossAxisSpacing"
            | "childAspectRatio"
            | "primary"
            | "reverse"
            | "addAutomaticKeepAlives"
            | "addRepaintBoundaries"
            | "cacheExtent"
            | "duration"
            | "curve"
            | "widthFactor"
            | "heightFactor"
            | "builder"
            | "__heading_tag"
            | "__heading_preset_only"
            | "future"
            | "stream"
            | "initialData"
            | "appBar"
            | "bottomNavigationBar"
            | "floatingActionButton"
            | "floatingActionButtonLocation"
            | "drawer"
            | "endDrawer"
            | "extendBody"
            | "extendBodyBehindAppBar"
            | "resizeToAvoidBottomInset"
            | "leading"
            | "actions"
            | "centerTitle"
            | "automaticallyImplyLeading"
            | "foregroundColor"
            | "surfaceTintColor"
            | "shadowColor"
            | "toolbarHeight"
            | "titleSpacing"
            | "valueColor"
            | "semanticsLabel"
            | "semanticsValue"
            | "strokeCap"
            | "strokeAlign"
            | "borderOnForeground"
            | "animationDuration" => continue,
            "type" if target.widget_type == "Material" => continue,
            "title" if matches!(target.widget_type.as_str(), "AppBar" | "SliverAppBar") => continue,
            // Rendered as the button's content (icon + label), not as attributes.
            "label" | "icon"
                if target.widget_type.ends_with(".icon")
                    || matches!(
                        target.widget_type.as_str(),
                        "FilledButton.tonalIcon" | "FloatingActionButton.extended"
                    ) =>
            {
                continue
            }
            "onPressed" if tag == "a" && target.widget_type == "TextButton" => continue,
            "focusNode" => {
                extra_attrs.push_str(&format!(" ref={{{}}}", v.as_str().trim()));
            }
            "textDirection" => {
                let dir_val = match v.expr().qualified() {
                    Some(("TextDirection", "rtl")) => "'rtl'".to_string(),
                    Some(("TextDirection", "ltr")) => "'ltr'".to_string(),
                    Some(("TextDirection", "auto")) => "'auto'".to_string(),
                    _ => lower_dart_code(v),
                };
                folded.dir = Some(dir_val);
            }
            "locale" => {
                let lang_val = if let Some((callee, args)) = v.expr().without_const().call() {
                    if callee.ident() == Some("Locale") {
                        let pos: Vec<&Node> = args.iter().filter(|a| a.named().is_none()).collect();
                        if pos.len() >= 2 {
                            let lang_code = pos[0]
                                .unquoted_str()
                                .unwrap_or_else(|| v.text(&pos[0].range).trim());
                            let country_code = pos[1]
                                .unquoted_str()
                                .unwrap_or_else(|| v.text(&pos[1].range).trim());
                            format!("'{lang_code}-{country_code}'")
                        } else if let Some(first) = pos.first() {
                            v.text(&first.range).trim().to_string()
                        } else {
                            lower_dart_code(v)
                        }
                    } else {
                        lower_dart_code(v)
                    }
                } else {
                    lower_dart_code(v)
                };
                folded.lang = Some(lang_val);
            }
            "matchTextDirection" => {
                if v.is_true() && !folded.class_names.iter().any(|c| c == "rtl:-scale-x-100") {
                    folded.class_names.push("rtl:-scale-x-100".to_string());
                }
            }
            "key" => {
                let unwrapped = unwrap_flutter_key_code(v);
                if let Some(ref u) = unwrapped {
                    let is_str_lit = (u.starts_with('\'') && u.ends_with('\''))
                        || (u.starts_with('"') && u.ends_with('"'));
                    if (tag == "McpApp" || is_str_lit)
                        && folded.id.is_none()
                        && !target.named_args.contains_key("id")
                    {
                        folded.id = Some(u.clone());
                    }
                    if !is_str_lit || folded.key_expr.is_none() {
                        folded.key_expr = Some(u.clone());
                    }
                }
            }
            "id" => {
                folded.id = Some(v.to_string());
            }
            "style"
                if matches!(tag.as_str(), "h3" | "h4")
                    && target.named_args.contains_key("__heading_preset_only") =>
            {
                continue;
            }
            "style" => {
                let is_btn_style = v.expr().without_const().call().is_some_and(|(c, _)| {
                    c.ident() == Some("ButtonStyle")
                        || c.member().is_some_and(|(_, m)| m == "styleFrom")
                });
                if is_btn_style {
                    for (sk, sv) in parse_button_style_props_code(v) {
                        folded.set_style(sk, sv);
                    }
                } else {
                    apply_text_style_code_to_folded(v, &mut folded);
                }
            }
            "padding" if v.as_str().contains("EdgeInsets") => {
                for (sk, sv) in parse_edge_insets_css_code("padding", v) {
                    folded.set_style(sk, sv);
                }
            }
            "margin" if v.as_str().contains("EdgeInsets") => {
                for (sk, sv) in parse_edge_insets_css_code("margin", v) {
                    folded.set_style(sk, sv);
                }
            }
            "decoration"
                if matches!(target.widget_type.as_str(), "TextField" | "TextFormField") =>
            {
                let info = parse_input_decoration_attrs_code(v, &mut folded);
                extra_attrs.push_str(&info.attrs);
                input_decoration = info;
            }
            "decoration" if v.expr().without_const().call_ident() == Some("BoxDecoration") => {
                for (sk, sv) in parse_box_decoration_styles_code(v) {
                    folded.set_style(sk, sv);
                }
            }
            "obscureText"
                if matches!(target.widget_type.as_str(), "TextField" | "TextFormField") =>
            {
                if v.is_true() {
                    extra_attrs.push_str(" type=\"password\"");
                }
            }
            "keyboardType"
                if matches!(target.widget_type.as_str(), "TextField" | "TextFormField") =>
            {
                let vs = v.as_str();
                if vs.contains("emailAddress") {
                    extra_attrs.push_str(" type=\"email\"");
                } else if vs.contains("number") {
                    extra_attrs.push_str(" type=\"number\"");
                } else if vs.contains("phone") {
                    extra_attrs.push_str(" type=\"tel\"");
                } else if vs.contains("url") {
                    extra_attrs.push_str(" type=\"url\"");
                }
            }
            "maxLines" if tag == "textarea" => {
                if !v.is_null() {
                    extra_attrs.push_str(&format_jsx_attr_pair("rows", v.as_str()));
                }
            }
            "mainAxisAlignment" => {
                let jc = match v.expr().qualified() {
                    Some(("MainAxisAlignment", "center")) => "'center'",
                    Some(("MainAxisAlignment", "spaceBetween")) => "'space-between'",
                    Some(("MainAxisAlignment", "spaceAround")) => "'space-around'",
                    Some(("MainAxisAlignment", "spaceEvenly")) => "'space-evenly'",
                    Some(("MainAxisAlignment", "end")) => "'flex-end'",
                    _ => "'flex-start'",
                };
                folded.set_style("justifyContent", jc);
            }
            "crossAxisAlignment" => {
                let ai = match v.expr().qualified() {
                    Some(("CrossAxisAlignment" | "WrapCrossAlignment", "center")) => "'center'",
                    Some(("CrossAxisAlignment", "stretch")) => "'stretch'",
                    Some(("CrossAxisAlignment" | "WrapCrossAlignment", "end")) => "'flex-end'",
                    Some(("CrossAxisAlignment", "baseline")) => "'baseline'",
                    _ => "'flex-start'",
                };
                folded.set_style("alignItems", ai);
            }
            "alignment" if target.widget_type == "Wrap" => {
                let jc = match v.expr().qualified() {
                    Some(("WrapAlignment", "center")) => "'center'",
                    Some(("WrapAlignment", "spaceBetween")) => "'space-between'",
                    Some(("WrapAlignment", "spaceAround")) => "'space-around'",
                    Some(("WrapAlignment", "spaceEvenly")) => "'space-evenly'",
                    Some(("WrapAlignment", "end")) => "'flex-end'",
                    _ => "'flex-start'",
                };
                folded.set_style("justifyContent", jc);
            }
            "direction" if target.widget_type == "Wrap" => {
                // Handled in `resolve_jsx_tag_name`
                continue;
            }
            "alignment" if tag == "Box" || tag == "ZStack" => {
                apply_alignment_styles_code(v, &mut folded);
            }
            "constraints" => {
                for (sk, sv) in parse_box_constraints_styles_code(v) {
                    folded.set_style(sk, sv);
                }
            }
            "shape" if matches!(target.widget_type.as_str(), "Card" | "Material") => {
                apply_shape_border_styles_node(v.expr(), v.source(), &mut folded);
            }
            "spacing" if matches!(tag.as_str(), "VStack" | "HStack" | "ZStack") => {
                folded.set_style("gap", lower_dart_code(v));
            }
            "runSpacing" if target.widget_type == "Wrap" => {
                folded.set_style("rowGap", lower_dart_code(v));
            }
            "scrollDirection" if tag == "ScrollView" => {
                if v.as_str().contains("horizontal") {
                    extra_attrs.push_str(" direction=\"horizontal\"");
                }
            }
            "scrollDirection" => continue,
            "textAlign"
                if matches!(
                    tag.as_str(),
                    "span" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p"
                ) =>
            {
                folded.set_style("textAlign", lower_dart_code(v));
            }
            "maxLines"
                if matches!(
                    tag.as_str(),
                    "span" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p"
                ) =>
            {
                folded.set_style("maxLines", lower_dart_code(v));
            }
            "overflow"
                if matches!(
                    tag.as_str(),
                    "span" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p"
                ) =>
            {
                let vs = v.as_str();
                if vs.contains("ellipsis") || vs.contains("clip") || vs.contains("fade") {
                    folded.set_style("overflow", "'hidden'");
                }
            }
            "backgroundColor"
                if (tag == "main" && !v.as_str().contains("colorScheme.surface"))
                    || tag == "progress" =>
            {
                if let Some(fc) = fold_dart_color_code(v) {
                    folded.set_style("backgroundColor", format!("'{fc}'"));
                } else {
                    folded.set_style("backgroundColor", lower_dart_code(v));
                }
            }
            "backgroundColor" if tag == "main" => continue,
            "minHeight" if tag == "progress" => {
                folded.set_style("height", normalize_dimension_code(v));
            }
            "width" | "height"
                if (matches!(
                    target.widget_type.as_str(),
                    "Container"
                        | "AnimatedContainer"
                        | "SizedBox"
                        | "SizedBox.square"
                        | "SizedBox.expand"
                ) && tag == "Box")
                    || tag == "img" =>
            {
                folded.set_style(k, normalize_axis_dimension_code(v, k == "height"));
            }
            "dimension" if target.widget_type == "SizedBox.square" && tag == "Box" => {
                let d = normalize_dimension_code(v);
                folded.set_style("width", d.clone());
                folded.set_style("height", d);
            }
            "aspectRatio" if target.widget_type == "AspectRatio" => {
                let ar = eval_simple_const_float_code(v).unwrap_or_else(|| lower_dart_code(v));
                folded.set_style("aspectRatio", ar);
            }
            "borderRadius" => {
                for (sk, sv) in parse_border_radius_styles_code(v) {
                    folded.set_style(sk, sv);
                }
            }
            "fit" if target.widget_type == "Stack" => continue,
            "fit" if tag == "img" => {
                let fit_val = match v.expr().qualified() {
                    Some(("BoxFit", "cover")) => Some("'cover'"),
                    Some(("BoxFit", "contain" | "fitWidth" | "fitHeight")) => Some("'contain'"),
                    Some(("BoxFit", "fill")) => Some("'fill'"),
                    Some(("BoxFit", "none")) => Some("'none'"),
                    Some(("BoxFit", "scaleDown")) => Some("'scale-down'"),
                    _ => None,
                };
                if let Some(fv) = fit_val {
                    folded.set_style("objectFit", fv);
                }
            }
            "values" | "onChanged" | "labels" if target.widget_type == "RangeSlider" => {
                continue;
            }
            "alignment" | "filterQuality" | "isAntiAlias" | "gaplessPlayback" | "repeat"
                if tag == "img" =>
            {
                continue;
            }
            "color"
                if matches!(
                    target.widget_type.as_str(),
                    "Container" | "AnimatedContainer" | "DecoratedBox" | "ColoredBox" | "Card"
                ) && tag == "Box" =>
            {
                if let Some(fc) = fold_dart_color_code(v) {
                    folded.set_style("backgroundColor", format!("'{fc}'"));
                } else {
                    folded.set_style("backgroundColor", lower_dart_code(v));
                }
            }
            "color" if tag == "progress" => {
                if let Some(fc) = fold_dart_color_code(v) {
                    folded.set_style("color", format!("'{fc}'"));
                } else {
                    folded.set_style("color", lower_dart_code(v));
                }
            }
            "color" if tag == "hr" => {
                if let Some(fc) = fold_dart_color_code(v) {
                    folded.set_style("borderColor", format!("'{fc}'"));
                } else {
                    folded.set_style("borderColor", lower_dart_code(v));
                }
            }
            "thickness" if tag == "hr" => {
                folded.set_style("borderWidth", normalize_dimension_code(v));
            }
            "tooltip" if target.widget_type == "IconButton" => {
                extra_attrs.push_str(&format_jsx_attr_pair("aria-label", v.as_str()));
            }
            "value" if matches!(tag.as_str(), "Switch" | "Checkbox") => {
                extra_attrs.push_str(&format_jsx_attr_pair("checked", v.as_str()));
            }
            // `Slider(value: count.toDouble())`: the slider reads a number either way.
            "value" if tag == "Slider" && v.as_str().trim().ends_with(".toDouble()") => {
                let base = v.as_str().trim().trim_end_matches(".toDouble()");
                extra_attrs.push_str(&format_jsx_attr_pair("value", base));
            }
            "components" if tag == "Trans" => {
                let comp_map = lower_trans_components_map_code(v, ws, setter_ctx);
                extra_attrs.push_str(&format!(" components={{{comp_map}}}"));
            }
            _ if target_event_callback(&tag, k, v.as_str()).is_some() => {
                // The control's DOM-style change event, as JSX writes it (`onChange={(e) =>
                // setX(e.target.checked)}`), when the Flutter callback just stores the value.
                // Slider's `onChanged` fires continuously while dragging, so lower it to `onInput`.
                let cb = target_event_callback(&tag, k, v.as_str()).unwrap_or_default();
                let cb_tsx = lower_dart_callback_to_tsx(&cb, setter_ctx);
                let ev_attr = if tag == "Slider" { "onInput" } else { "onChange" };
                extra_attrs.push_str(&format!(" {ev_attr}={{{cb_tsx}}}"));
            }
            _ => {
                let attr_name = map_dart_prop_to_jsx_attr(&tag, k, v.as_str());
                if is_callback_prop_name(&attr_name) {
                    if v.is_null() {
                        if matches!(
                            tag.as_str(),
                            "Button" | "button" | "input" | "Switch" | "Checkbox"
                        ) || (tag == "Slider" && k == "onChanged")
                        {
                            extra_attrs.push_str(" disabled");
                        }
                    } else {
                        let cb_tsx = lower_dart_callback_to_tsx(v.as_str(), setter_ctx);
                        extra_attrs.push_str(&format!(" {attr_name}={{{cb_tsx}}}"));
                    }
                } else if (attr_name == "required" || attr_name == "open")
                    && v.is_true()
                    && matches!(
                        tag.as_str(),
                        "input"
                            | "textarea"
                            | "Checkbox"
                            | "Switch"
                            | "Slider"
                            | "Picker"
                            | "select"
                            | "details"
                    )
                {
                    extra_attrs.push_str(&format!(" {attr_name}"));
                } else {
                    extra_attrs.push_str(&format_jsx_attr_pair(&attr_name, v.as_str()));
                }
            }
        }
    }

    if tag == "input"
        && matches!(target.widget_type.as_str(), "TextField" | "TextFormField")
        && !extra_attrs.contains(" type=\"")
        && !target.named_args.contains_key("type")
    {
        extra_attrs = format!(" type=\"text\"{extra_attrs}");
    }
    if tag == "a" && target.widget_type == "TextButton" {
        if let Some(anchor_href) = extract_anchor_href_from_on_pressed(target) {
            extra_attrs = format!(" href={}{extra_attrs}", href_attr_value(&anchor_href));
        }
    }
    if tag == "Dialog" {
        if !folded.class_names.iter().any(|c| c == "tutorial-dialog") {
            folded.class_names.push("tutorial-dialog".to_string());
        }
        if !extra_attrs.contains(" aria-modal=") && !target.named_args.contains_key("ariaModal") {
            extra_attrs.push_str(" aria-modal=\"true\"");
        }
    }

    for (uk, ui_val) in &target.named_ui_args {
        let lowered_ui = lower_ui_expr_to_tsx(ui_val, ws, setter_ctx, indent + 2, false);
        extra_attrs.push_str(&format!(" {uk}={{\n{lowered_ui}\n{pad}}}"));
    }

    if tag == "ZStack" {
        let mut child_has_full_width =
            target.named_args.get("fit").is_some_and(|v| v.as_str().contains("expand"));
        let mut first_child_height: Option<String> = None;
        for c_ui in &target.children_ui {
            if let UiExpr::Widget(cw) = c_ui {
                if cw.widget_type == "Positioned" || cw.widget_type == "Positioned.fill" {
                    continue;
                }
                if cw.widget_type == "SizedBox.expand"
                    || cw.named_args.get("width").is_some_and(|w| {
                        w.as_str().contains("infinity") || w.as_str().contains("100%")
                    })
                {
                    child_has_full_width = true;
                }
                if first_child_height.is_none() {
                    if let Some(h) = cw.named_args.get("height") {
                        if !h.as_str().contains("infinity") {
                            first_child_height = Some(normalize_dimension_code(h));
                        }
                    }
                }
            }
        }
        if folded.get_style("width").is_none() && child_has_full_width {
            folded.set_style("width", "'100%'");
        }
        if folded.get_style("height").is_none() {
            if let Some(h_val) = first_child_height {
                folded.set_style("height", h_val);
            }
        }
    }

    if tag == "Box"
        && (folded.get_style("alignItems").is_some()
            || folded.get_style("justifyContent").is_some())
        && folded.get_style("display").is_none()
    {
        folded.set_style("display", "'flex'");
    }

    // In Flutter, `Row` defaults to `MainAxisSize.max` (expanding to fill available horizontal
    // width when placed inside a `Column` with `CrossAxisAlignment.start`), and `ListView`,
    // `GridView`, `Divider`, `LinearProgressIndicator`, and any `Column` wrapping a full-width
    // child also expand to fill the available horizontal width (`width: '100%'`).
    // When horizontal margin is also present on the same node, `width: '100%'` in CSS/Flexbox
    // adds the horizontal margin on top of 100% of the parent width (overflowing by L+R margin);
    // `alignSelf: 'stretch'` with `width: auto` stretches across the parent minus horizontal
    // margin.
    let has_horiz_margin = folded_has_horizontal_margin(&folded);
    if has_horiz_margin && folded.get_style("width") == Some("'100%'") {
        folded.styles.retain(|(k, _)| k != "width");
        if folded.get_style("alignSelf").is_none() {
            folded.set_style("alignSelf", "'stretch'");
        }
    }
    if tag == "ScrollView" {
        if folded.get_style("position") == Some("'absolute'") {
            if folded.get_style("width").is_none()
                && folded.get_style("left").is_some()
                && folded.get_style("right").is_some()
            {
                folded.set_style("width", "'auto'");
            }
            if folded.get_style("height").is_none()
                && folded.get_style("top").is_some()
                && folded.get_style("bottom").is_some()
            {
                folded.set_style("height", "'auto'");
            }
        }
        if folded.get_style("height").is_some() && folded.get_style("flexGrow").is_none() {
            folded.set_style("flexGrow", "0");
        }
    }
    if folded.get_style("width").is_none() {
        let is_non_zero_abs_inset = folded.get_style("position") == Some("'absolute'")
            && (folded.get_style("right").is_some_and(|r| r != "0" && r != "0.0")
                || folded.get_style("left").is_some_and(|l| l != "0" && l != "0.0"));
        let always_full_width_vertical = matches!(
            target.widget_type.as_str(),
            "ListView"
                | "ListView.builder"
                | "ListView.separated"
                | "ReorderableListView"
                | "ReorderableListView.builder"
                | "GridView"
                | "GridView.builder"
                | "GridView.count"
                | "Divider"
                | "LinearProgressIndicator"
                | "ExpansionTile"
                | "Details"
        );
        // In a `Row` the width is unbounded: an `Align` or a childless box there takes its
        // child's (or no) width rather than the row's.
        let fills_only_bounded = (layout_ctx == ChildLayoutCtx::NonStretchRow
            || node.named_args.contains_key(ROW_CHILD_ARG))
            && (chain_has_filling_align(node) || is_childless_box(target));
        if !is_non_zero_abs_inset
            && !fills_only_bounded
            && (always_full_width_vertical
                || (folded.get_style("flexGrow").is_none() && widget_stretches_horizontal(node)))
        {
            if has_horiz_margin {
                if folded.get_style("alignSelf").is_none() {
                    folded.set_style("alignSelf", "'stretch'");
                }
            } else {
                folded.set_style("width", "'100%'");
            }
        }
    }

    if matches!(target.widget_type.as_str(), "Center" | "Align" | "AnimatedAlign")
        && !target.named_args.contains_key("widthFactor")
        && !target.named_args.contains_key("heightFactor")
        && folded.get_style("width").is_none()
        && folded.get_style("height").is_none()
        && folded.get_style("flexGrow").is_none()
    {
        folded.set_style("width", "'100%'");
        folded.set_style("height", "'100%'");
        folded.set_style("flexGrow", "1");
    }

    if tag == "Box"
        && matches!(node.widget_type.as_str(), "SafeArea" | "LayoutBuilder")
        && folded.get_style("height").is_none()
        && folded.get_style("flexGrow").is_none()
        && folded.get_style("position") != Some("'absolute'")
        && widget_stretches_vertical(node)
    {
        folded.set_style("height", "'100%'");
        folded.set_style("flexGrow", "1");
    }

    // `Scaffold` imposes tight viewport-height constraints on its `body:` slot. Without an
    // explicit height on a vertically-stretching body (such as `Column(children: [header,
    // Expanded(child: SingleChildScrollView(...))])`), CSS Flexbox treats the `Column` as
    // `height: auto` and collapses its `flex: 1 1 0%; min-height: 0` scroll child to 0px.
    match layout_ctx {
        ChildLayoutCtx::ScaffoldSoleBody
            if folded.get_style("height").is_none()
                && folded.get_style("flexGrow").is_none()
                && folded.get_style("position") != Some("'absolute'")
                && widget_stretches_vertical(node) =>
        {
            folded.set_style("height", "'100%'");
        }
        ChildLayoutCtx::ScaffoldSharedBody
            if folded.get_style("height").is_none()
                && folded.get_style("flexGrow").is_none()
                && folded.get_style("position") != Some("'absolute'")
                && (widget_stretches_vertical(node)
                    || matches!(
                        target.widget_type.as_str(),
                        "SingleChildScrollView"
                            | "ScrollView"
                            | "ListView"
                            | "ListView.builder"
                            | "ListView.separated"
                            | "ReorderableListView"
                            | "ReorderableListView.builder"
                            | "GridView"
                            | "GridView.builder"
                            | "GridView.count"
                    )) =>
        {
            folded.set_style("flexGrow", "1");
            folded.set_style("flexShrink", "1");
            folded.set_style("flexBasis", "0");
            if folded.get_style("minHeight").is_none() {
                folded.set_style("minHeight", "0");
            }
        }
        ChildLayoutCtx::NonStretchRow
            if folded.get_style("height").is_none()
                && folded.get_style("alignSelf").is_none()
                && widget_stretches_vertical(node) =>
        {
            folded.set_style("alignSelf", "'stretch'");
        }
        _ => {}
    }

    if matches!(tag.as_str(), "h1" | "h2")
        && folded.get_style("color").is_none()
        && !folded.class_names.iter().any(|c| c.starts_with("ae-text-"))
    {
        folded.set_style("color", "'var(--color-text)'");
    }
    if tag == "hr" && !folded.styles.iter().any(|(k, _)| k.starts_with("margin")) {
        folded.set_style("margin", "0");
    }
    if target.widget_type == "Text"
        && target.positional_args.first().is_some_and(string_literal_has_line_break)
        && folded.get_style("whiteSpace").is_none()
    {
        folded.set_style("whiteSpace", "'pre-line'");
    }

    if matches!(
        tag.as_str(),
        "Button"
            | "button"
            | "a"
            | "Badge"
            | "summary"
            | "th"
            | "td"
            | "caption"
            | "label"
            | "option"
    ) && target.children_ui.is_empty()
    {
        if let Some(UiExpr::Widget(cw)) = target.child_ui.as_deref() {
            if cw.widget_type == "Text"
                && cw.children_ui.is_empty()
                && cw.child_ui.is_none()
                && cw.named_args.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "style" | "__heading_tag" | "__heading_preset_only" | "textAlign"
                    )
                })
            {
                if let Some(st) = cw.named_args.get("style") {
                    apply_text_style_code_to_folded_if_unset(st, &mut folded);
                }
            }
        }
    }

    if tag == "Button" && !target.named_args.contains_key("size") && !extra_attrs.contains(" size=")
    {
        if target
            .named_args
            .get("visualDensity")
            .is_some_and(|v| v.as_str().contains("minimumDensity") || v.as_str().contains("-4"))
            || target
                .named_args
                .get("style")
                .is_some_and(|s| s.as_str().contains("minimumDensity") || s.as_str().contains("-4"))
        {
            extra_attrs.push_str(" size=\"xs\"");
        } else if target.widget_type == "FloatingActionButton.small"
            || target
                .named_args
                .get("visualDensity")
                .is_some_and(|v| v.as_str().contains("compact"))
            || target
                .named_args
                .get("style")
                .is_some_and(|s| s.as_str().contains("VisualDensity.compact"))
            || folded.get_style("fontSize").is_some_and(|fs| {
                matches!(fs, "'12px'" | "12" | "'11px'" | "11" | "'var(--text-xs)'")
            })
            || folded
                .class_names
                .iter()
                .any(|c| matches!(c.as_str(), "ae-text-label-sm" | "ae-text-body-sm"))
        {
            extra_attrs.push_str(" size=\"sm\"");
        }
    }

    if tag == "SegmentedControl"
        && (target.named_args.get("visualDensity").is_some_and(|v| v.as_str().contains("compact"))
            || target
                .named_args
                .get("style")
                .is_some_and(|s| s.as_str().contains("VisualDensity.compact")))
        && !folded.class_names.iter().any(|c| c == "ae-segment-sm")
    {
        folded.class_names.push("ae-segment-sm".to_string());
    }

    let base_attrs = format_element_attrs(&folded, ws, setter_ctx);
    let all_attrs = format!("{base_attrs}{extra_attrs}");

    // Handle `ElevatedButton.icon` / `FilledButton.icon` / `FilledButton.tonalIcon` /
    // `OutlinedButton.icon` / `TextButton.icon` / `FloatingActionButton.extended`
    if (target.widget_type.ends_with(".icon")
        || target.widget_type == "FilledButton.tonalIcon"
        || target.widget_type == "FloatingActionButton.extended")
        && tag == "Button"
    {
        let mut parts = Vec::new();
        if let Some(icon_src) = target.named_args.get("icon") {
            if let Some(icon_ui) = parse_ui_expr(icon_src) {
                parts.push(lower_ui_expr_to_tsx(&icon_ui, ws, setter_ctx, indent + 2, true));
            }
        }
        if let Some(lbl_src) = target.named_args.get("label") {
            if let Some(lbl_ui) = parse_ui_expr(lbl_src) {
                parts.push(lower_ui_expr_to_tsx(&lbl_ui, ws, setter_ctx, indent + 2, true));
            }
        }
        let joined = parts.join("\n");
        return format!(
            "{pad}<Button{all_attrs}>\n{pad}  <HStack style={{{{alignItems: 'center', gap: 8}}}}>\n{joined}\n{pad}  </HStack>\n{pad}</Button>"
        );
    }

    // Render children
    if !target.children_ui.is_empty() {
        let has_inline_string =
            target.children_ui.iter().any(|c| matches!(c, UiExpr::StringLit(_)));
        if has_inline_string {
            let inline_tsx = target
                .children_ui
                .iter()
                .map(|c| lower_ui_expr_to_tsx(c, ws, setter_ctx, 0, true))
                .collect::<Vec<_>>()
                .join("");
            return format!("{pad}<{tag}{all_attrs}>{inline_tsx}</{tag}>");
        }
        let child_in_non_stretch_row = tag == "HStack"
            && (folded.get_style("alignItems").is_some_and(|ai| ai != "'stretch'")
                || (folded.get_style("height").is_some()
                    && folded.get_style("alignItems") != Some("'stretch'")));
        let children_tsx = target
            .children_ui
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                // A row's children get an unbounded width (marked for `fills_only_bounded`).
                let marked;
                let c = if tag == "HStack" {
                    marked = mark_row_child(c);
                    &marked
                } else {
                    c
                };
                let child_ctx = if child_in_non_stretch_row {
                    ChildLayoutCtx::NonStretchRow
                } else if target.widget_type == "Scaffold"
                    && target.scaffold_body_index == Some(idx)
                {
                    ChildLayoutCtx::ScaffoldSharedBody
                } else {
                    ChildLayoutCtx::Default
                };
                lower_ui_expr_to_tsx_with_ctx(c, ws, setter_ctx, indent + 1, true, child_ctx)
            })
            .collect::<Vec<_>>()
            .join("\n");
        return format!("{pad}<{tag}{all_attrs}>\n{children_tsx}\n{pad}</{tag}>");
    }

    if let Some(child_ui) = &target.child_ui {
        if let UiExpr::Widget(cw) = child_ui.as_ref() {
            if cw.widget_type == "Text"
                && cw.named_args.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "style" | "__heading_tag" | "__heading_preset_only" | "textAlign"
                    )
                })
                && cw.children_ui.is_empty()
                && cw.child_ui.is_none()
                && matches!(
                    tag.as_str(),
                    "Button"
                        | "button"
                        | "a"
                        | "Badge"
                        | "summary"
                        | "th"
                        | "td"
                        | "caption"
                        | "label"
                        | "option"
                )
            {
                let text_arg = cw.positional_args.first().map(|s| s.as_str()).unwrap_or("''");
                let content = format_jsx_text_content(text_arg);
                return format!("{pad}<{tag}{all_attrs}>{content}</{tag}>");
            }
        }
        let child_ctx = if target.widget_type == "Scaffold" {
            ChildLayoutCtx::ScaffoldSoleBody
        } else {
            ChildLayoutCtx::Default
        };
        let child_tsx =
            lower_ui_expr_to_tsx_with_ctx(child_ui, ws, setter_ctx, indent + 1, true, child_ctx);
        return format!("{pad}<{tag}{all_attrs}>\n{child_tsx}\n{pad}</{tag}>");
    }

    if target.widget_type == "IconButton" {
        if let Some(icon_src) = target.named_args.get("icon") {
            if let Some(icon_ui) = parse_ui_expr(icon_src) {
                let icon_tsx = lower_ui_expr_to_tsx(&icon_ui, ws, setter_ctx, indent + 1, true);
                return format!("{pad}<{tag}{all_attrs}>\n{icon_tsx}\n{pad}</{tag}>");
            }
        }
    }

    if !target.positional_args.is_empty()
        && !matches!(
            target.widget_type.as_str(),
            "Icon"
                | "Image"
                | "Image.network"
                | "Image.asset"
                | "SvgImage.network"
                | "SvgImage.asset"
                | "Trans"
        )
    {
        let content = format_jsx_text_content(target.positional_args[0].as_str());
        return format!("{pad}<{tag}{all_attrs}>{content}</{tag}>");
    }

    if tag == "Trans" && (!folded.styles.is_empty() || !folded.class_names.is_empty()) {
        return format!("{pad}<p{base_attrs}>\n{pad}  <Trans{extra_attrs} />\n{pad}</p>");
    }

    if input_decoration.error_text.is_some() || input_decoration.helper_text.is_some() {
        let err_span = |expr: &str| {
            format!("<span style={{{{ color: '#B3261E', fontSize: 12 }}}}>{{{expr}}}</span>")
        };
        let helper_span = |expr: &str| {
            format!("<span style={{{{ color: '#64748B', fontSize: 12 }}}}>{{{expr}}}</span>")
        };
        let support_line = match (&input_decoration.error_text, &input_decoration.helper_text) {
            (Some((err, true)), _) => err_span(err),
            (Some((err, false)), Some((helper, true))) => {
                format!("{{({err}) ? {} : {}}}", err_span(err), helper_span(helper))
            }
            (Some((err, false)), Some((helper, false))) => {
                format!(
                    "{{({err}) ? {} : ({helper}) ? {} : null}}",
                    err_span(err),
                    helper_span(helper)
                )
            }
            (Some((err, false)), None) => format!("{{({err}) && {}}}", err_span(err)),
            (None, Some((helper, true))) => helper_span(helper),
            (None, Some((helper, false))) => format!("{{({helper}) && {}}}", helper_span(helper)),
            (None, None) => unreachable!(),
        };
        return format!(
            "{pad}<div style={{{{ display: 'flex', flexDirection: 'column', gap: 4 }}}}>\n\
             {pad}  <{tag}{all_attrs} />\n\
             {pad}  {support_line}\n\
             {pad}</div>"
        );
    }

    format!("{pad}<{tag}{all_attrs} />")
}

fn apply_text_style_code_to_folded(code: &DartCode, folded: &mut FoldedWrapperProps) {
    let (cls, props) = parse_text_style_class_and_props_code(code);
    if let Some(c) = cls {
        if !folded.class_names.iter().any(|existing| existing == c) {
            folded.class_names.push(c.to_string());
        }
    }
    for (sk, sv) in props {
        folded.set_style(sk, sv);
    }
}

fn apply_text_style_code_to_folded_if_unset(code: &DartCode, folded: &mut FoldedWrapperProps) {
    let (cls, props) = parse_text_style_class_and_props_code(code);
    if let Some(c) = cls {
        if !folded.class_names.iter().any(|existing| existing == c) {
            folded.class_names.push(c.to_string());
        }
    }
    for (sk, sv) in props {
        if folded.get_style(&sk).is_none() {
            folded.set_style(sk, sv);
        }
    }
}

/// Lowers `Text.rich(TextSpan(...))` and `RichText(text: TextSpan(...))` into nested `<span>`
/// runs compatible with `aether_compiler`'s zero-allocation `StyledRun` folder.
fn lower_rich_text_widget_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    for (k, v) in &node.ordered_named_args {
        match k.as_str() {
            "style" => {
                apply_text_style_code_to_folded(v, folded);
            }
            "textAlign" => folded.set_style("textAlign", lower_dart_code(v)),
            "maxLines" => folded.set_style("maxLines", lower_dart_code(v)),
            "overflow" => {
                let vs = v.as_str();
                if vs.contains("ellipsis") || vs.contains("clip") || vs.contains("fade") {
                    folded.set_style("overflow", "'hidden'");
                }
            }
            "key" => apply_flutter_key_to_folded(v, folded),
            _ => {}
        }
    }
    let span_src = if node.widget_type == "Text.rich" {
        node.positional_args.first().or_else(|| node.named_args.get("textSpan"))
    } else {
        node.named_args.get("text").or_else(|| node.positional_args.first())
    };
    let mut inner_tsx = String::new();
    if let Some(raw_span) = span_src {
        if let Some(span_widget) = parse_widget(raw_span) {
            // Merge root TextSpan style onto outer `<span>` when no outer style overrides it.
            if let Some(root_style) = span_widget.named_args.get("style") {
                apply_text_style_code_to_folded_if_unset(root_style, folded);
            }
            inner_tsx = render_inline_span_contents(&span_widget, ws, setter_ctx, true);
        } else {
            inner_tsx = format_jsx_text_content(raw_span.as_str());
        }
    }
    let attrs = format_element_attrs(folded, ws, setter_ctx);
    format!("{pad}<span{attrs}>{inner_tsx}</span>")
}

fn render_inline_span_contents(
    span_node: &WidgetNode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    is_root_span: bool,
) -> String {
    if span_node.widget_type == "WidgetSpan" {
        if let Some(child_ui) = &span_node.child_ui {
            return lower_ui_expr_to_tsx(child_ui, ws, setter_ctx, 0, true).trim().to_string();
        }
        return String::new();
    }

    let mut body = String::new();
    if let Some(txt) =
        span_node.named_args.get("text").or_else(|| span_node.positional_args.first())
    {
        body.push_str(&format_jsx_text_content(txt.as_str()));
    }
    for child_ui in &span_node.children_ui {
        match child_ui {
            UiExpr::Widget(cw) => {
                body.push_str(&render_inline_span_contents(cw, ws, setter_ctx, false));
            }
            other => {
                body.push_str(lower_ui_expr_to_tsx(other, ws, setter_ctx, 0, true).trim());
            }
        }
    }

    if is_root_span {
        return body;
    }

    let mut span_props = FoldedWrapperProps::default();
    if let Some(st) = span_node.named_args.get("style") {
        apply_text_style_code_to_folded(st, &mut span_props);
    }
    if let Some(rec) = span_node.named_args.get("recognizer") {
        // Support `TapGestureRecognizer()..onTap = () { ... }`
        let rec_str = rec.as_str();
        if let Some(idx) = rec_str.find("..onTap") {
            let after = rec_str[idx + "..onTap".len()..].trim();
            if let Some(cb) = after.strip_prefix('=') {
                span_props.on_click = Some(cb.trim().to_string());
            }
        }
    }
    let attrs = format_element_attrs(&span_props, ws, setter_ctx);
    if attrs.is_empty() {
        body
    } else {
        format!("<span{attrs}>{body}</span>")
    }
}

fn lower_circle_avatar_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    let r_raw = node.named_args.get("radius").map(|s| s.as_str()).unwrap_or("20");
    if let Some(r_num) = eval_simple_const_float(r_raw).and_then(|s| s.parse::<f64>().ok()) {
        let diam = format!("{}", (r_num * 2.0).round() as i64);
        let rad = format!("{}", r_num.round() as i64);
        if folded.get_style("width").is_none() {
            folded.set_style("width", diam.clone());
        }
        if folded.get_style("height").is_none() {
            folded.set_style("height", diam);
        }
        folded.set_style("borderRadius", rad);
    } else {
        let r_expr = lower_dart_expr(r_raw);
        folded.set_style("width", format!("({r_expr}) * 2"));
        folded.set_style("height", format!("({r_expr}) * 2"));
        folded.set_style("borderRadius", r_expr);
    }
    folded.set_style("alignItems", "'center'");
    folded.set_style("justifyContent", "'center'");
    folded.set_style("overflow", "'hidden'");
    folded.set_style("flexShrink", "0");

    if let Some(bg) = node.named_args.get("backgroundColor") {
        if let Some(fc) = fold_dart_color_code(bg) {
            folded.set_style("backgroundColor", format!("'{fc}'"));
        } else {
            folded.set_style("backgroundColor", lower_dart_code(bg));
        }
    } else if folded.get_style("backgroundColor").is_none() {
        folded.set_style("backgroundColor", "'#e2e8f0'");
    }
    if let Some(fg) = node.named_args.get("foregroundColor") {
        if let Some(fc) = fold_dart_color_code(fg) {
            folded.set_style("color", format!("'{fc}'"));
        } else {
            folded.set_style("color", lower_dart_code(fg));
        }
    }
    if let Some(k) = node.named_args.get("key") {
        apply_flutter_key_to_folded(k, folded);
    }

    let attrs = format_element_attrs(folded, ws, setter_ctx);
    if let Some(bg_img) = node.named_args.get("backgroundImage") {
        if let Some((callee, args)) = bg_img.expr().without_const().call() {
            if matches!(callee.ident(), Some("NetworkImage" | "AssetImage")) {
                if let Some(first_arg) = args.iter().find(|a| a.named().is_none()) {
                    let url_raw = bg_img.text(&first_arg.range).trim();
                    let src_attr = format_jsx_attr_pair("src", url_raw);
                    return format!(
                        "{pad}<HStack{attrs}>\n{pad}  <img{src_attr} style={{{{width: '100%', height: '100%'}}}} />\n{pad}</HStack>"
                    );
                }
            }
        }
    }
    if let Some(child_ui) = &node.child_ui {
        let child_tsx = lower_ui_expr_to_tsx(child_ui, ws, setter_ctx, indent + 1, true);
        return format!("{pad}<HStack{attrs}>\n{child_tsx}\n{pad}</HStack>");
    }
    format!("{pad}<div{attrs} />")
}

fn lower_list_tile_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    folded.set_style("alignItems", "'center'");
    if folded.get_style("gap").is_none() {
        folded.set_style("gap", "12");
    }
    if let Some(cp) = node.named_args.get("contentPadding") {
        for (sk, sv) in parse_edge_insets_css_code("padding", cp) {
            folded.set_style(sk, sv);
        }
    } else if folded.get_style("padding").is_none() && folded.get_style("paddingLeft").is_none() {
        folded.set_style("paddingLeft", "16");
        folded.set_style("paddingRight", "16");
        folded.set_style("paddingTop", "10");
        folded.set_style("paddingBottom", "10");
    }
    if let Some(tile_color) = node.named_args.get("tileColor") {
        if let Some(fc) = fold_dart_color_code(tile_color) {
            folded.set_style("backgroundColor", format!("'{fc}'"));
        } else {
            folded.set_style("backgroundColor", lower_dart_code(tile_color));
        }
    }
    if let Some(cb) = node.named_args.get("onTap") {
        if !cb.is_null() {
            folded.on_click = Some(cb.to_string());
        }
    }
    let is_toggle_tile = matches!(
        node.widget_type.as_str(),
        "CheckboxListTile" | "SwitchListTile" | "RadioListTile"
    );
    if is_toggle_tile && folded.on_click.is_none() {
        if let Some(cb) = node.named_args.get("onChanged") {
            if !cb.is_null() {
                let val_expr = node.named_args.get("value").map(|s| s.as_str()).unwrap_or("false");
                if let Some(synth) = synthesize_tile_toggle_on_click(
                    cb.as_str(),
                    val_expr,
                    node.widget_type == "RadioListTile",
                ) {
                    folded.on_click = Some(synth);
                }
            }
        }
    }
    if let Some(k) = node.named_args.get("key") {
        apply_flutter_key_to_folded(k, folded);
    }

    let parse_slot = |slot_name: &str, slot_indent: usize| -> Option<String> {
        if let Some(ui) = node.named_ui_args.get(slot_name) {
            return Some(lower_ui_expr_to_tsx(ui, ws, setter_ctx, slot_indent, true));
        }
        let src = node.named_args.get(slot_name)?;
        let ui = parse_ui_expr(src)?;
        Some(lower_ui_expr_to_tsx(&ui, ws, setter_ctx, slot_indent, true))
    };

    let toggle_control_tsx = if is_toggle_tile {
        let ctrl_tag = if node.widget_type == "SwitchListTile" { "Switch" } else { "Checkbox" };
        let checked_attr = node
            .named_args
            .get("value")
            .map(|v| format_jsx_attr_pair("checked", v.as_str()))
            .unwrap_or_default();
        let on_change_attr = node
            .named_args
            .get("onChanged")
            .filter(|v| !v.is_null())
            .map(|v| {
                format!(" onValueChange={{{}}}", lower_dart_callback_to_tsx(v.as_str(), setter_ctx))
            })
            .unwrap_or_else(|| " disabled".to_string());
        Some(format!("{pad}  <{ctrl_tag}{checked_attr}{on_change_attr} />"))
    } else {
        None
    };
    let control_leading =
        node.named_args.get("controlAffinity").is_some_and(|v| v.as_str().contains("leading"));

    let mut children = Vec::new();
    if control_leading {
        if let Some(ref ctrl) = toggle_control_tsx {
            children.push(ctrl.clone());
        }
    }
    if let Some(leading) = parse_slot("leading", indent + 1)
        .or_else(|| (!control_leading).then(|| parse_slot("secondary", indent + 1)).flatten())
    {
        children.push(leading);
    }
    let title = parse_slot("title", indent + 2);
    let subtitle = parse_slot("subtitle", indent + 2);
    if title.is_some() || subtitle.is_some() {
        let mut col = Vec::new();
        if let Some(t) = title {
            col.push(t);
        }
        if let Some(s) = subtitle {
            col.push(s);
        }
        children.push(format!(
            "{pad}  <VStack style={{{{flexGrow: 1, flexShrink: 1, gap: 2}}}}>\n{}\n{pad}  </VStack>",
            col.join("\n")
        ));
    }
    if let Some(trailing) = parse_slot("trailing", indent + 1)
        .or_else(|| control_leading.then(|| parse_slot("secondary", indent + 1)).flatten())
    {
        children.push(trailing);
    }
    if !control_leading {
        if let Some(ctrl) = toggle_control_tsx {
            children.push(ctrl);
        }
    }

    let attrs = format_element_attrs(folded, ws, setter_ctx);
    format!("{pad}<HStack{attrs}>\n{}\n{pad}</HStack>", children.join("\n"))
}

fn synthesize_tile_toggle_on_click(raw_cb: &str, val_expr: &str, is_radio: bool) -> Option<String> {
    let trimmed = raw_cb.trim();
    let (param_name, body_part) = if trimmed.starts_with('(') {
        let mut depth = 0usize;
        let mut close_idx = None;
        for (i, ch) in trimmed.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close_p = close_idx?;
        let p_name = strip_dart_param_types(&trimmed[..=close_p]);
        (p_name, trimmed[close_p + 1..].trim())
    } else if let Some((p, _rest)) = trimmed.split_once("=>") {
        (p.trim().to_string(), &trimmed[p.len()..])
    } else {
        return None;
    };
    if param_name.is_empty() {
        return None;
    }
    let next_val = if is_radio { format!("({val_expr})") } else { format!("(!({val_expr}))") };
    let mut map = BTreeMap::new();
    map.insert(param_name, next_val);
    let sub_body = substitute_dart_identifiers(body_part, &map);
    Some(format!("() {sub_body}"))
}

fn lower_chip_widget_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    if let Some(k) = node.named_args.get("key") {
        apply_flutter_key_to_folded(k, folded);
    }
    if let Some(ls) = node.named_args.get("labelStyle") {
        apply_text_style_code_to_folded_if_unset(ls, folded);
    }
    if let Some(pad_code) =
        node.named_args.get("padding").or_else(|| node.named_args.get("labelPadding"))
    {
        for (sk, sv) in parse_edge_insets_css_code("padding", pad_code) {
            if folded.get_style(&sk).is_none() {
                folded.set_style(sk, sv);
            }
        }
    }
    if let Some(shape) = node.named_args.get("shape") {
        apply_shape_border_styles_node(shape.expr(), shape.source(), folded);
    }

    if !node.named_args.contains_key("avatar") {
        let label_content = if let Some(src) = node.named_args.get("label") {
            if let Some(ui) = parse_ui_expr(src) {
                if let UiExpr::Widget(cw) = &ui {
                    if cw.widget_type == "Text"
                        && cw.children_ui.is_empty()
                        && cw.child_ui.is_none()
                    {
                        let text_arg =
                            cw.positional_args.first().map(|s| s.as_str()).unwrap_or("''");
                        format_jsx_text_content(text_arg)
                    } else {
                        lower_ui_expr_to_tsx(&ui, ws, setter_ctx, indent + 1, true)
                    }
                } else {
                    lower_ui_expr_to_tsx(&ui, ws, setter_ctx, indent + 1, true)
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        let is_interactive = matches!(
            node.widget_type.as_str(),
            "ChoiceChip" | "FilterChip" | "ActionChip" | "InputChip"
        ) || node.named_args.contains_key("onPressed")
            || node.named_args.contains_key("onSelected")
            || node.named_args.contains_key("onDeleted");

        if is_interactive {
            let sel_raw = node.named_args.get("selected").map(|s| s.as_str().trim());
            let unselected_variant = if node
                .named_args
                .get("side")
                .is_some_and(|s| s.as_str().contains("BorderSide.none"))
            {
                "ghost"
            } else {
                "outline"
            };
            let variant_attr = match sel_raw {
                Some("true") => " variant=\"primary\"".to_string(),
                Some("false") => format!(" variant=\"{unselected_variant}\""),
                Some(sel) => {
                    let sel_tsx = lower_dart_expr(sel);
                    format!(" variant={{{sel_tsx} ? 'primary' : '{unselected_variant}'}}")
                }
                None => format!(" variant=\"{unselected_variant}\""),
            };
            let chip_size = if node.named_args.get("visualDensity").is_some_and(|v| {
                let vs = v.as_str();
                vs.contains("compact") || vs.contains("minimumDensity") || vs.contains("-4")
            }) {
                "xs"
            } else {
                "sm"
            };
            if let Some(cb) =
                node.named_args.get("onPressed").or_else(|| node.named_args.get("onSelected"))
            {
                if !cb.is_null() {
                    let sel_expr = sel_raw.unwrap_or("false");
                    let normalized_cb =
                        synthesize_tile_toggle_on_click(cb.as_str(), sel_expr, false)
                            .unwrap_or_else(|| cb.to_string());
                    folded.on_click = Some(normalized_cb);
                }
            }
            let base_attrs = format_element_attrs(folded, ws, setter_ctx);
            return format!(
                "{pad}<Button{base_attrs}{variant_attr} size=\"{chip_size}\">{label_content}</Button>"
            );
        } else {
            let bg = node.named_args.get("backgroundColor").map(|s| s.as_str()).unwrap_or("");
            let lbl = node.named_args.get("label").map(|s| s.as_str()).unwrap_or("");
            let variant = if bg.contains("error")
                || bg.contains("FEE2E2")
                || bg.contains("red")
                || lbl.contains("colorScheme.error")
            {
                "destructive"
            } else if bg.contains("primary") {
                "primary"
            } else if node.named_args.contains_key("side") && bg.is_empty() {
                "outline"
            } else {
                "secondary"
            };
            let base_attrs = format_element_attrs(folded, ws, setter_ctx);
            return format!(
                "{pad}<Badge{base_attrs} variant=\"{variant}\">{label_content}</Badge>"
            );
        }
    }

    folded.set_style("alignItems", "'center'");
    folded.set_style("gap", "6");
    if folded.get_style("paddingLeft").is_none() && folded.get_style("padding").is_none() {
        folded.set_style("paddingLeft", "12");
        folded.set_style("paddingRight", "12");
        folded.set_style("paddingTop", "6");
        folded.set_style("paddingBottom", "6");
    }
    if folded.get_style("borderRadius").is_none() {
        folded.set_style("borderRadius", "9999");
    }
    if let Some(bg) = node.named_args.get("backgroundColor") {
        if let Some(fc) = fold_dart_color_code(bg) {
            folded.set_style("backgroundColor", format!("'{fc}'"));
        } else {
            folded.set_style("backgroundColor", lower_dart_code(bg));
        }
    } else if folded.get_style("backgroundColor").is_none() {
        folded.set_style("backgroundColor", "'#f1f5f9'");
    }
    if let Some(cb) = node.named_args.get("onPressed").or_else(|| node.named_args.get("onSelected"))
    {
        if !cb.is_null() {
            folded.on_click = Some(cb.to_string());
        }
    }

    let mut parts = Vec::new();
    for slot in ["avatar", "label"] {
        if let Some(src) = node.named_args.get(slot) {
            if let Some(ui) = parse_ui_expr(src) {
                parts.push(lower_ui_expr_to_tsx(&ui, ws, setter_ctx, indent + 1, true));
            }
        }
    }
    let attrs = format_element_attrs(folded, ws, setter_ctx);
    format!("{pad}<HStack{attrs}>\n{}\n{pad}</HStack>", parts.join("\n"))
}

fn unwrap_widget_state_property_node<'a>(node: &'a Node) -> &'a Node {
    let n = node.without_const();
    if let Some((callee, args)) = n.call() {
        let is_wsp = callee.ident() == Some("WidgetStatePropertyAll")
            || matches!(
                callee.qualified(),
                Some(("WidgetStateProperty" | "MaterialStateProperty", "all"))
            );
        if is_wsp {
            if let Some(first) = args.iter().find(|a| a.named().is_none()) {
                return first;
            }
        }
    }
    n
}

fn parse_button_style_props_code(code: &DartCode) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let file = code.source();
    let Some((_, args)) = code.expr().without_const().call() else {
        return out;
    };
    for arg in args {
        let Some((k, raw_v)) = arg.named() else { continue };
        let v = unwrap_widget_state_property_node(raw_v);
        match k {
            "backgroundColor" => {
                if let Some(fc) = fold_dart_color_node(v, file) {
                    out.push(("backgroundColor".to_string(), format!("'{fc}'")));
                } else {
                    out.push(("backgroundColor".to_string(), lower_dart_node(v, file)));
                }
            }
            "foregroundColor" => {
                if let Some(fc) = fold_dart_color_node(v, file) {
                    out.push(("color".to_string(), format!("'{fc}'")));
                } else {
                    out.push(("color".to_string(), lower_dart_node(v, file)));
                }
            }
            "padding" => {
                out.extend(parse_edge_insets_css_node("padding", v, file));
            }
            "shape" => {
                let mut tmp = FoldedWrapperProps::default();
                apply_shape_border_styles_node(v, file, &mut tmp);
                out.extend(tmp.styles);
            }
            "side" => {
                if let Some((callee, side_args)) = v.without_const().call() {
                    if callee.ident() == Some("BorderSide") {
                        out.push(("borderStyle".to_string(), "'solid'".to_string()));
                        out.push(("borderWidth".to_string(), "1".to_string()));
                        for sa in side_args {
                            if let Some((sk, sv)) = sa.named() {
                                match sk {
                                    "color" => {
                                        if let Some(fc) = fold_dart_color_node(sv, file) {
                                            out.push((
                                                "borderColor".to_string(),
                                                format!("'{fc}'"),
                                            ));
                                        } else {
                                            out.push((
                                                "borderColor".to_string(),
                                                lower_dart_node(sv, file),
                                            ));
                                        }
                                    }
                                    "width" => {
                                        out.push((
                                            "borderWidth".to_string(),
                                            normalize_dimension_node(sv, file),
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            "minimumSize" => {
                if let Some((callee, sz_args)) = v.without_const().call() {
                    if callee.ident() == Some("Size") {
                        let pos: Vec<&Node> =
                            sz_args.iter().filter(|a| a.named().is_none()).collect();
                        if pos.len() >= 2 {
                            let w = normalize_dimension_node(pos[0], file);
                            let h = normalize_dimension_node(pos[1], file);
                            if w != "'auto'" && !file.text(&pos[0].range).contains("zero") {
                                out.push(("minWidth".to_string(), w));
                            }
                            if h != "'auto'" && !file.text(&pos[1].range).contains("zero") {
                                out.push(("minHeight".to_string(), h));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn apply_shape_border_styles_node(node: &Node, file: &SourceFile, folded: &mut FoldedWrapperProps) {
    let n = node.without_const();
    let Some((callee, args)) = n.call() else { return };
    if matches!(callee.ident(), Some("StadiumBorder" | "CircleBorder")) {
        folded.set_style("borderRadius", "9999");
        return;
    }
    if callee.qualified() == Some(("RoundedRectangleBorder", "circular")) {
        if let Some(first) = args.first() {
            let r = eval_simple_const_float(file.text(&first.range))
                .unwrap_or_else(|| lower_dart_node(first, file));
            folded.set_style("borderRadius", r);
        }
        return;
    }
    for arg in args {
        if let Some(("borderRadius", br)) = arg.named() {
            for (sk, sv) in parse_border_radius_styles_node(br, file) {
                folded.set_style(sk, sv);
            }
        }
    }
}

#[derive(Default)]
struct InputDecorationInfo {
    attrs: String,
    /// `(jsx_expr, is_static_literal)` for `errorText`.
    error_text: Option<(String, bool)>,
    /// `(jsx_expr, is_static_literal)` for `helperText`.
    helper_text: Option<(String, bool)>,
}

fn parse_input_decoration_attrs_code(
    code: &DartCode,
    folded: &mut FoldedWrapperProps,
) -> InputDecorationInfo {
    let mut info = InputDecorationInfo::default();
    let file = code.source();
    let Some((callee, args)) = code.expr().without_const().call() else {
        return info;
    };
    if callee.ident() != Some("InputDecoration") {
        return info;
    }
    let mut label_text: Option<String> = None;
    let mut hint_text: Option<String> = None;
    for arg in args {
        let Some((k, v)) = arg.named() else { continue };
        match k {
            "labelText" => {
                let raw = file.text(&v.range).trim();
                if raw != "null" {
                    label_text = Some(raw.to_string());
                }
            }
            "hintText" => {
                let raw = file.text(&v.range).trim();
                if raw != "null" {
                    hint_text = Some(raw.to_string());
                }
            }
            "errorText" => {
                let raw = file.text(&v.range).trim();
                if raw != "null" {
                    let is_lit = v.unquoted_str().is_some();
                    let expr = lower_dart_node(v, file);
                    if is_lit {
                        folded.set_style("borderColor", "'#B3261E'");
                    } else {
                        folded.set_style("borderColor", format!("({expr}) ? '#B3261E' : undefined"));
                    }
                    info.error_text = Some((expr, is_lit));
                }
            }
            "helperText" => {
                let raw = file.text(&v.range).trim();
                if raw != "null" {
                    let is_lit = v.unquoted_str().is_some();
                    let expr = lower_dart_node(v, file);
                    info.helper_text = Some((expr, is_lit));
                }
            }
            "contentPadding" => {
                for (sk, sv) in parse_edge_insets_css_node("padding", v, file) {
                    folded.set_style(sk, sv);
                }
            }
            "fillColor" => {
                if let Some(hex) = fold_dart_color_node(v, file) {
                    folded.set_style("backgroundColor", format!("'{hex}'"));
                } else {
                    folded.set_style("backgroundColor", lower_dart_node(v, file));
                }
            }
            _ => {}
        }
    }
    // In Flutter's Material TextField, an empty unfocused field displays `labelText`
    // and only reveals `hintText` once focused (or when `labelText` is absent).
    if let Some(ph) = label_text.or(hint_text) {
        info.attrs.push_str(&format_jsx_attr_pair("placeholder", &ph));
    }
    info
}

fn resolve_jsx_tag_name(target: &WidgetNode, folded: &mut FoldedWrapperProps) -> String {
    if let Some(explicit) = target.named_args.get("tag") {
        return explicit
            .expr()
            .unquoted_str()
            .unwrap_or_else(|| explicit.as_str().trim())
            .to_string();
    }
    match target.widget_type.as_str() {
        "Scaffold" => "main".to_string(),
        "SingleChildScrollView" | "ScrollView" => "ScrollView".to_string(),
        "ListView"
        | "ListView.builder"
        | "ListView.separated"
        | "ReorderableListView"
        | "ReorderableListView.builder" => {
            let is_horiz = target
                .named_args
                .get("scrollDirection")
                .is_some_and(|v| v.as_str().contains("horizontal"));
            if target.named_args.get("shrinkWrap").is_some_and(DartCode::is_true) {
                if is_horiz { "HStack".to_string() } else { "VStack".to_string() }
            } else {
                "ScrollView".to_string()
            }
        }
        "Column" | "VStack" => "VStack".to_string(),
        "Row" | "HStack" | "AppBar" | "SliverAppBar" => "HStack".to_string(),
        "GridView" | "GridView.builder" | "GridView.count" => {
            folded.set_style("display", "'grid'");
            let find_grid_delegate_arg = |gd: &DartCode, key: &str| -> Option<DartCode> {
                let (_, args) = gd.expr().without_const().call()?;
                args.iter()
                    .find_map(|a| a.named().filter(|(k, _)| *k == key).map(|(_, v)| gd.slice(v)))
            };
            let cols = target
                .named_args
                .get("crossAxisCount")
                .cloned()
                .or_else(|| {
                    target
                        .named_args
                        .get("gridDelegate")
                        .and_then(|gd| find_grid_delegate_arg(gd, "crossAxisCount"))
                })
                .map(|s| s.as_str().trim().to_string())
                .unwrap_or_else(|| "2".to_string());
            folded.set_style("gridTemplateColumns", format!("'repeat({cols}, minmax(0, 1fr))'"));
            if let Some(gap) = target
                .named_args
                .get("mainAxisSpacing")
                .or_else(|| target.named_args.get("crossAxisSpacing"))
            {
                folded.set_style("gap", normalize_dimension_code(gap));
            } else if let Some(gd) = target.named_args.get("gridDelegate") {
                if let Some(gap_code) = find_grid_delegate_arg(gd, "mainAxisSpacing")
                    .or_else(|| find_grid_delegate_arg(gd, "crossAxisSpacing"))
                {
                    folded.set_style("gap", normalize_dimension_code(&gap_code));
                }
            }
            "div".to_string()
        }
        "Stack" => {
            if target.named_args.contains_key("direction") || target.named_args.contains_key("gap")
            {
                "Stack".to_string()
            } else {
                "ZStack".to_string()
            }
        }
        "ZStack" => "ZStack".to_string(),
        "Wrap" => {
            folded.set_style("flexWrap", "'wrap'");
            if target
                .named_args
                .get("direction")
                .is_some_and(|d| d.expr().qualified() == Some(("Axis", "vertical")))
            {
                "VStack".to_string()
            } else {
                "HStack".to_string()
            }
        }
        "Flex" => {
            if target
                .named_args
                .get("direction")
                .is_some_and(|d| d.expr().qualified() == Some(("Axis", "vertical")))
            {
                "VStack".to_string()
            } else {
                "HStack".to_string()
            }
        }
        "Spacer" => {
            let flex = target
                .named_args
                .get("flex")
                .map(lower_dart_code)
                .unwrap_or_else(|| "1".to_string());
            folded.set_style("flexGrow", flex);
            "div".to_string()
        }
        "Container"
        | "AnimatedContainer"
        | "SizedBox"
        | "SizedBox.expand"
        | "SizedBox.shrink"
        | "SizedBox.square"
        | "Padding"
        | "AnimatedPadding"
        | "Center"
        | "Align"
        | "AnimatedAlign"
        | "DecoratedBox"
        | "ColoredBox"
        | "Expanded"
        | "Flexible"
        | "GestureDetector"
        | "InkWell"
        | "Positioned"
        | "Positioned.fill"
        | "Opacity"
        | "AnimatedOpacity"
        | "AnimatedScale"
        | "AnimatedRotation"
        | "AnimatedSwitcher"
        | "ClipRRect"
        | "ClipRect"
        | "ClipOval"
        | "Ink"
        | "Ink.image"
        | "AspectRatio"
        | "FractionallySizedBox"
        | "AnimatedFractionallySizedBox"
        | "IntrinsicHeight"
        | "IntrinsicWidth"
        | "RepaintBoundary"
        | "IgnorePointer"
        | "AbsorbPointer"
        | "MouseRegion"
        | "FittedBox"
        | "Material"
        | "SliderTheme"
        | "Theme"
        | "DefaultTextStyle"
        | "AnimatedDefaultTextStyle"
        | "Builder"
        | "LayoutBuilder"
        | "Hero"
        | "Tooltip"
        | "Scrollbar"
        | "RefreshIndicator"
        | "Semantics"
        | "SafeArea"
        | "ConstrainedBox"
        | "Directionality"
        | "Transform"
        | "Transform.translate"
        | "Transform.scale"
        | "Transform.rotate"
        | "Transform.flip"
        | "KeyedSubtree"
        | "DropdownButtonHideUnderline"
        | "FadeTransition"
        | "ScaleTransition"
        | "SlideTransition"
        // Single-child wrappers position their child over their own box (Flutter `alignment`),
        // which is `<Box>`; a plain `<div>` lays out as a block.
        | "Card" => "Box".to_string(),
        "Divider" | "VerticalDivider" => "hr".to_string(),
        "InputLabel" => "label".to_string(),
        "Text" => {
            if let Some(ht) = target.named_args.get("__heading_tag") {
                ht.to_string()
            } else if let Some(ht) = target
                .named_args
                .get("style")
                .and_then(crate::lower::styles::infer_heading_tag_from_style_code)
            {
                ht.to_string()
            } else if folded.a11y_role.as_deref().is_some_and(|r| r.contains("heading")) {
                "h2".to_string()
            } else {
                "span".to_string()
            }
        }
        "TextButton" if extract_anchor_href_from_on_pressed(target).is_some() => "a".to_string(),
        "ElevatedButton"
        | "ElevatedButton.icon"
        | "FilledButton"
        | "FilledButton.icon"
        | "FilledButton.tonal"
        | "FilledButton.tonalIcon"
        | "OutlinedButton"
        | "OutlinedButton.icon"
        | "TextButton"
        | "TextButton.icon"
        | "FloatingActionButton"
        | "FloatingActionButton.small"
        | "FloatingActionButton.large"
        | "FloatingActionButton.extended"
        | "IconButton"
        | "Button" => "Button".to_string(),
        "Form" => "form".to_string(),
        "SegmentedButton" | "SegmentedControl" => "SegmentedControl".to_string(),
        "DropdownButton" | "Picker" => "Picker".to_string(),
        "DropdownMenuItem" => "option".to_string(),
        "Slider" | "RangeSlider" => "Slider".to_string(),
        "Switch" | "Switch.adaptive" => "Switch".to_string(),
        "Checkbox" => "Checkbox".to_string(),
        "LinearProgressIndicator" | "ProgressBar" => "progress".to_string(),
        "CircularProgressIndicator" | "ActivityIndicator" => "ActivityIndicator".to_string(),
        "GaugeIndicator" | "Meter" => "meter".to_string(),
        "ExpansionTile" | "Details" => "details".to_string(),
        "Summary" => "summary".to_string(),
        "Link" => "a".to_string(),
        "Image" | "Image.network" | "Image.asset" | "SvgImage.network" | "SvgImage.asset" => {
            "img".to_string()
        }
        "VideoPlayer" | "Video" => "video".to_string(),
        "AudioPlayer" | "Audio" => "audio".to_string(),
        "HtmlElementView" | "Iframe" => "iframe".to_string(),
        "TextField" | "TextFormField" => {
            let is_multiline =
                target.named_args.get("multiline").is_some_and(DartCode::is_true)
                    || target
                        .named_args
                        .get("keyboardType")
                        .is_some_and(|v| v.as_str().contains("multiline"))
                    || target.named_args.get("maxLines").is_some_and(|v| {
                        v.is_null()
                            || v.as_str().trim().parse::<usize>().is_ok_and(|n| n > 1)
                    });
            if is_multiline {
                "textarea".to_string()
            } else {
                "input".to_string()
            }
        }
        "Canvas" => "canvas".to_string(),
        "DataTable" | "Table" => "table".to_string(),
        "TableCaption" => "caption".to_string(),
        "TableColGroup" => "colgroup".to_string(),
        "TableCol" => "col".to_string(),
        "TableHead" => "thead".to_string(),
        "TableBody" => "tbody".to_string(),
        "TableFoot" => "tfoot".to_string(),
        "TableRow" => "tr".to_string(),
        "TableHeaderCell" => "th".to_string(),
        "TableCell" => "td".to_string(),
        other => other.to_string(),
    }
}

/// A route or anchor path as a JSX attribute value: a plain path is a string attribute, and a
/// Dart-interpolated one (`'#sec-$s'`, `'/item/${id}'`) is the matching template literal.
fn href_attr_value(path: &str) -> String {
    // An interpolation cut short by a nested quote (`'#a-${m['k']}'`) has unbalanced braces;
    // it stays the plain string it used to be rather than becoming invalid TSX.
    let balanced = path.matches('{').count() == path.matches('}').count();
    if path.contains('$') && balanced {
        format!("{{{}}}", crate::expr::lower_dart_expr(&format!("'{path}'")))
    } else {
        format!("\"{path}\"")
    }
}

fn extract_anchor_href_from_on_pressed(target: &WidgetNode) -> Option<String> {
    let cb = target.named_args.get("onPressed")?.as_str();
    for quote in ['\'', '"'] {
        let needle = format!("{quote}#");
        if let Some(start) = cb.find(&needle) {
            let rest = &cb[start + 1..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn extract_route_href_from_on_pressed(target: &WidgetNode) -> Option<String> {
    let cb = target.named_args.get("onPressed")?.as_str();
    for quote in ['\'', '"'] {
        let needle = format!("{quote}/");
        if let Some(start) = cb.find(&needle) {
            let rest = &cb[start + 1..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    extract_anchor_href_from_on_pressed(target)
}

/// `onChanged: (v) => setState(() => x = v)` on a control whose new value is the event
/// target's (`v!`, `v ?? fallback`, `v.round()`, `v.toInt()`, `v.first`, and a date's
/// `v.toIso8601String().substring(0, 10)` all store that same value) -> `(e) =>
/// setState(() => x = e.target.checked)` for a checkbox or switch and `e.target.value`
/// otherwise: the event JSX handles for the same control.
fn target_event_callback(tag: &str, prop: &str, raw: &str) -> Option<String> {
    let field = match (tag, prop) {
        ("Checkbox" | "Switch", "onChanged") => "checked",
        ("Slider" | "Picker" | "select" | "DatePicker", "onChanged") => "value",
        ("SegmentedControl", "onChanged" | "onSelectionChanged") => "value",
        _ => return None,
    };
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = compact.trim_end_matches(',');
    let rest = compact.strip_prefix('(')?;
    let (param, rest) = rest.split_once(')')?;
    if param.is_empty() || !param.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let body = rest.strip_prefix("=>setState(()=>")?.strip_suffix(')')?;
    let body = body.trim_end_matches(',');
    let (target_var, rhs) = body.split_once('=')?;
    if rhs.starts_with('=') || !target_var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let tail = rhs.strip_prefix(param)?;
    let stores_value = matches!(
        tail,
        "" | "!" | ".round()" | ".toInt()" | ".first" | ".toIso8601String().substring(0,10)"
    ) || (tail.starts_with("??") && !tail[2..].contains(param));
    stores_value.then(|| format!("(e) => setState(() => {target_var} = e.target.{field})"))
}

fn map_dart_prop_to_jsx_attr(tag: &str, prop: &str, raw_val: &str) -> String {
    match prop {
        "onPressed" | "onTap" => {
            if tag == "TouchableOpacity" {
                "onPress".to_string()
            } else {
                "onClick".to_string()
            }
        }
        "selected" if tag == "SegmentedControl" => "value".to_string(),
        "onSelectionChanged" if tag == "SegmentedControl" => "onValueChange".to_string(),
        "onChanged" => {
            if raw_val.contains(".target") {
                "onChange".to_string()
            } else if tag == "Slider" {
                // Flutter `Slider.onChanged` fires continuously while dragging (STATE_SEMANTICS.md §10).
                "onInput".to_string()
            } else if matches!(
                tag,
                "input"
                    | "textarea"
                    | "Switch"
                    | "Checkbox"
                    | "Picker"
                    | "select"
                    | "SegmentedControl"
                    | "DatePicker"
            ) {
                "onValueChange".to_string()
            } else {
                "onChange".to_string()
            }
        }
        "onChangeEnd" if tag == "Slider" => "onChange".to_string(),
        "onSubmitted" | "onFieldSubmitted" => "onSubmit".to_string(),
        "initialValue" => "value".to_string(),
        "ariaLabel" | "semanticLabel" => {
            if tag == "img" {
                "alt".to_string()
            } else {
                "aria-label".to_string()
            }
        }
        "ariaHidden" => "aria-hidden".to_string(),
        "ariaLive" => "aria-live".to_string(),
        "ariaModal" => "aria-modal".to_string(),
        "ariaExpanded" => "aria-expanded".to_string(),
        "ariaControls" => "aria-controls".to_string(),
        "ariaInvalid" => "aria-invalid".to_string(),
        "ariaDescribedBy" => "aria-describedby".to_string(),
        "dataZoomable" => "data-zoomable".to_string(),
        "dataGallery" => "data-gallery".to_string(),
        other => other.to_string(),
    }
}

pub(crate) fn is_callback_prop_name(attr_name: &str) -> bool {
    matches!(
        attr_name,
        "onClick"
            | "onPress"
            | "onChange"
            | "onInput"
            | "onChangeText"
            | "onValueChange"
            | "onKeyDown"
            | "onSubmit"
            | "onDoubleTap"
            | "onLongPress"
            | "onDrag"
            | "onDragStart"
            | "onDragOver"
            | "onDragEnd"
            | "onDrop"
            | "onBarcodeScanned"
            | "onDraw"
            | "onToolCall"
            | "onMessage"
            | "onContextUpdate"
            | "onOpenLink"
            | "onLoad"
            | "onError"
    )
}

fn format_jsx_attr_pair(attr_name: &str, raw_val: &str) -> String {
    let trimmed = raw_val.trim();
    if (trimmed.starts_with('\'') && trimmed.ends_with('\''))
        || (trimmed.starts_with('"') && trimmed.ends_with('"'))
    {
        let lowered_lit = lower_dart_string_literal(trimmed);
        if lowered_lit.starts_with('`') {
            return format!(" {attr_name}={{{lowered_lit}}}");
        }
        let inner = &lowered_lit[1..lowered_lit.len() - 1];
        if !inner.contains('"') {
            return format!(" {attr_name}=\"{inner}\"");
        }
    }
    let expr = lower_dart_expr(trimmed);
    format!(" {attr_name}={{{expr}}}")
}

fn lower_trans_components_map_code(
    code: &DartCode,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
) -> String {
    let mut entries = Vec::new();
    let mut pairs: Vec<(&str, &Node)> = Vec::new();
    if let Kind::Group { tag: "map", children } = &code.expr().without_const().kind {
        let mut i = 0;
        while i < children.len() {
            if let Some((k, v)) = children[i].named() {
                pairs.push((k, v));
                i += 1;
            } else if i + 1 < children.len() {
                let key_node = &children[i];
                let k = key_node.unquoted_str().unwrap_or_else(|| {
                    code.text(&key_node.range).trim().trim_matches('\'').trim_matches('"')
                });
                pairs.push((k, &children[i + 1]));
                i += 2;
            } else {
                break;
            }
        }
    }
    for (k, value) in pairs {
        let val_code = code.sub(value);
        if let Some(UiExpr::Widget(w)) = parse_ui_expr(&val_code) {
            if w.widget_type == "Text" {
                let inline_tag = match k {
                    "b" | "strong" | "i" | "em" | "code" | "u" | "s" | "mark" => k,
                    _ => "span",
                };
                entries.push(format!("{k}: <{inline_tag} />"));
            } else if w.widget_type == "Link" {
                let href_attr = w
                    .named_args
                    .get("href")
                    .map(|h| format_jsx_attr_pair("href", h.as_str()))
                    .unwrap_or_default();
                entries.push(format!("{k}: <a{href_attr} />"));
            } else if w.widget_type == "TextButton" {
                if let Some(href) = extract_route_href_from_on_pressed(&w) {
                    entries.push(format!("{k}: <a href={} />", href_attr_value(&href)));
                } else {
                    let elem_tsx = lower_widget_node_to_tsx(&w, ws, setter_ctx, 0);
                    entries.push(format!("{k}: {}", elem_tsx.trim()));
                }
            } else {
                let elem_tsx = lower_widget_node_to_tsx(&w, ws, setter_ctx, 0);
                entries.push(format!("{k}: {}", elem_tsx.trim()));
            }
        }
    }
    format!("{{{}}}", entries.join(", "))
}

pub fn format_element_attrs(
    folded: &FoldedWrapperProps,
    _ws: &DartWorkspace,
    setter_ctx: &SetterContext,
) -> String {
    let mut attrs = String::new();
    if let Some(k) = &folded.key_expr {
        let k_tsx = lower_dart_expr(k);
        attrs.push_str(&format!(" key={{{k_tsx}}}"));
    }
    if let Some(id_raw) = &folded.id {
        attrs.push_str(&format_jsx_attr_pair("id", id_raw));
    }
    if let Some(e) = &folded.enter_from {
        attrs.push_str(&format!(" enterFrom={e}"));
    }
    if let Some(e) = &folded.exit_to {
        attrs.push_str(&format!(" exitTo={e}"));
    }
    if !folded.class_names.is_empty() {
        attrs.push_str(&format!(" className=\"{}\"", folded.class_names.join(" ")));
    }
    if let Some(dir) = &folded.dir {
        attrs.push_str(&format_jsx_attr_pair("dir", dir));
    }
    if let Some(lang) = &folded.lang {
        attrs.push_str(&format_jsx_attr_pair("lang", lang));
    }
    if let Some(lbl) = &folded.a11y_label {
        attrs.push_str(&format_jsx_attr_pair("aria-label", lbl));
    }
    if let Some(role) = &folded.a11y_role {
        attrs.push_str(&format_jsx_attr_pair("role", role));
    }
    if let Some(hidden) = &folded.a11y_hidden {
        attrs.push_str(&format_jsx_attr_pair("aria-hidden", hidden));
    }
    if let Some(live) = &folded.a11y_live {
        attrs.push_str(&format_jsx_attr_pair("aria-live", live));
    }
    if let Some(expanded) = &folded.a11y_expanded {
        attrs.push_str(&format_jsx_attr_pair("aria-expanded", expanded));
    }
    if let Some(controls) = &folded.a11y_controls {
        attrs.push_str(&format_jsx_attr_pair("aria-controls", controls));
    }
    if let Some(invalid) = &folded.a11y_invalid {
        attrs.push_str(&format_jsx_attr_pair("aria-invalid", invalid));
    }
    if let Some(desc_by) = &folded.a11y_described_by {
        attrs.push_str(&format_jsx_attr_pair("aria-describedby", desc_by));
    }
    if let Some(dr) = &folded.draggable {
        attrs.push_str(&format_jsx_attr_pair("draggable", dr));
    }
    if let Some(cb) = &folded.on_click {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onClick={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_double_click {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onDoubleTap={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_long_press {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onLongPress={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_drag {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        if cb.contains(".clamp(") || cb.contains('/') || !handler.contains("set") {
            // Wrap in a block starting with `const __d = ...` so `aether_compiler` emits a real
            // `Action { trigger: "onDrag" }` for scrubber/math callbacks.
            attrs.push_str(&format!(
                " onDrag={{(__ae_drag_ev: any) => {{ const __d = __ae_drag_ev; ({handler})(__d); }}}}"
            ));
        } else {
            attrs.push_str(&format!(" onDrag={{{handler}}}"));
        }
    }
    for (name, value) in &folded.drag_physics {
        attrs.push_str(&format!(" {name}={value}"));
    }
    if let Some(state) = &folded.pinch_state {
        // `_scale = ...d.scale...` -> `onPinch={(s) => setScale(s)}` (§31.4).
        let handler =
            lower_dart_callback_to_tsx(&format!("(s) => setState(() => {state} = s)"), setter_ctx);
        attrs.push_str(&format!(" onPinch={{{handler}}}"));
        let num = |v: f64| {
            let t = format!("{v}");
            t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
        };
        if let Some(lo) = folded.min_scale {
            attrs.push_str(&format!(" minScale={{{}}}", num(lo)));
        }
        if let Some(hi) = folded.max_scale {
            attrs.push_str(&format!(" maxScale={{{}}}", num(hi)));
        }
    }
    if let Some((state, radians)) = &folded.rotate_state {
        // `_angle = d.rotation` (radians) writes the degrees key it derives from; `deg =
        // d.rotation * 180 / pi` is the key itself (§31.4).
        let key = if *radians { crate::lower::gestures::degrees_key(state) } else { state.clone() };
        let setter = setter_ctx
            .setter_for(&key)
            .map(str::to_string)
            .unwrap_or_else(|| crate::lower::gestures::degrees_setter(&key));
        attrs.push_str(&format!(" onRotate={{(deg: number) => {setter}(deg)}}"));
        let num = |v: f64| {
            let t = format!("{}", (v * 1e4).round() / 1e4);
            t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
        };
        if let Some(lo) = folded.min_rotation {
            attrs.push_str(&format!(" minRotation={{{}}}", num(lo)));
        }
        if let Some(hi) = folded.max_rotation {
            attrs.push_str(&format!(" maxRotation={{{}}}", num(hi)));
        }
    }
    if let Some(cb) = &folded.on_scale_end {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onPinchEnd={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_drag_start {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onDragStart={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_drag_over {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onDragOver={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_drag_end {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onDragEnd={{{handler}}}"));
    }
    if let Some(cb) = &folded.on_drop {
        let handler = lower_dart_callback_to_tsx(cb, setter_ctx);
        attrs.push_str(&format!(" onDrop={{{handler}}}"));
    }
    if !folded.styles.is_empty() {
        let entries =
            folded.styles.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ");
        attrs.push_str(&format!(" style={{{{{entries}}}}}"));
    }
    attrs
}

fn wrap_compound_cond(cond_tsx: &str) -> String {
    let trimmed = cond_tsx.trim();
    if trimmed.contains("||") || trimmed.contains("&&") || trimmed.contains('?') {
        if !(trimmed.starts_with('(') && trimmed.ends_with(')')) {
            return format!("({trimmed})");
        }
    }
    trimmed.to_string()
}

fn format_jsx_text_content(raw_arg: &str) -> String {
    let trimmed = raw_arg.trim();
    if (trimmed.starts_with('\'') && trimmed.ends_with('\''))
        || (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with("r'") && trimmed.ends_with('\'') && trimmed.len() >= 3)
        || (trimmed.starts_with("r\"") && trimmed.ends_with('"') && trimmed.len() >= 3)
    {
        return expand_dart_string_to_jsx_text(trimmed);
    }
    let expr = lower_dart_expr(trimmed);
    format!("{{{expr}}}")
}

fn is_zero_css_dim(val: &str) -> bool {
    let t = val.trim().trim_matches('\'').trim_matches('"').trim();
    matches!(t, "0" | "0.0" | "0px" | "0.0px")
}

fn folded_has_horizontal_margin(folded: &FoldedWrapperProps) -> bool {
    for key in ["marginLeft", "marginRight", "marginInline", "marginInlineStart", "marginInlineEnd"]
    {
        if folded.get_style(key).is_some_and(|v| !is_zero_css_dim(v)) {
            return true;
        }
    }
    if let Some(m) = folded.get_style("margin") {
        let inner = m.trim().trim_matches('\'').trim_matches('"').trim();
        let tokens: Vec<&str> = inner.split_whitespace().collect();
        return match tokens.as_slice() {
            [all] => !is_zero_css_dim(all),
            [_, h] | [_, h, _] => !is_zero_css_dim(h),
            [_, r, _, l] => !is_zero_css_dim(r) || !is_zero_css_dim(l),
            _ => !is_zero_css_dim(m),
        };
    }
    false
}
