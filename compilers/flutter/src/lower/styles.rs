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

//! Lowers Flutter `EdgeInsets`, `BoxDecoration`, `Border`, `BorderRadius`,
//! `BoxConstraints`, `LinearGradient`, and `TextStyle` into CSS / `LayoutStyle`
//! key-value pairs while preserving author source order.

use crate::expr::const_fold::fold_dart_color_node;
use crate::expr::{lower_dart_expr, lower_dart_node};
use crate::syntax::{named, DartCode, Kind, Node, SourceFile};
use std::collections::BTreeMap;

/// Evaluates simple constant arithmetic expressions such as `20 / 14`, `16 / 9`,
/// `14 * 1.5`, or `24.0` on a syntax [`Node`] into a clean numeric literal string.
pub fn eval_simple_const_float_node(node: &Node, file: &SourceFile) -> Option<String> {
    let v = eval_float_value_node(node, file)?;
    v.is_finite().then(|| format_clean_float(v))
}

fn eval_float_value_node(node: &Node, file: &SourceFile) -> Option<f64> {
    let n = unwrap_style_node(node);
    match &n.kind {
        Kind::Prefix { op, operand } if op == "-" => Some(-eval_float_value_node(operand, file)?),
        Kind::Prefix { op, operand } if op == "+" => eval_float_value_node(operand, file),
        Kind::Group { tag: "binary", children } if children.len() == 2 => {
            let lhs = eval_float_value_node(&children[0], file)?;
            let rhs = eval_float_value_node(&children[1], file)?;
            let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
            match op {
                "+" => Some(lhs + rhs),
                "-" => Some(lhs - rhs),
                "*" => Some(lhs * rhs),
                "/" if rhs.abs() > 1e-12 => Some(lhs / rhs),
                _ => None,
            }
        }
        _ => file.text(&n.range).trim().parse::<f64>().ok(),
    }
}

/// Evaluates simple constant arithmetic expressions on a [`DartCode`].
pub fn eval_simple_const_float_code(code: &DartCode) -> Option<String> {
    eval_simple_const_float_node(code.expr(), code.file())
}

/// Evaluates simple constant arithmetic expressions such as `20 / 14`, `16 / 9`,
/// `14 * 1.5`, or `24.0` into a clean numeric literal string when possible.
pub fn eval_simple_const_float(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let code = DartCode::new(trimmed);
    eval_simple_const_float_code(&code)
}

fn format_clean_float(v: f64) -> String {
    let rounded = (v * 10000.0).round() / 10000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{rounded:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Strips leading `const ` and any balanced outer parentheses from a Dart style expression.
pub fn unwrap_outer_parens(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return trimmed;
    }
    let code = DartCode::new(raw);
    let inner = unwrap_style_node(code.expr());
    raw.get(inner.range.clone()).unwrap_or(trimmed).trim()
}

/// Checks whether `raw` is a Flutter style or geometry object initializer (`TextStyle`,
/// `BoxDecoration`, `EdgeInsets`, `BorderRadius`, `BoxConstraints`, `ButtonStyle`,
/// `theme.textTheme.*`, or `.copyWith(...)` on a known style constant).
pub fn is_flutter_style_code(
    code: &DartCode,
    known_style_consts: &BTreeMap<String, String>,
) -> bool {
    is_flutter_style_node(code.expr(), code.source(), known_style_consts)
}

pub fn is_flutter_style_expr(raw: &str, known_style_consts: &BTreeMap<String, String>) -> bool {
    let code = DartCode::new(raw);
    is_flutter_style_node(code.expr(), code.file(), known_style_consts)
}

pub fn is_flutter_style_node(
    node: &Node,
    file: &SourceFile,
    known_style_consts: &BTreeMap<String, String>,
) -> bool {
    let n = unwrap_style_node(node);
    let s = file.text(&n.range).trim();
    if known_style_consts.contains_key(s) {
        return true;
    }
    if resolve_text_theme_preset_node(n).is_some() {
        return true;
    }
    if let Some((recv, _)) = split_copy_with_node(n) {
        return is_flutter_style_node(recv, file, known_style_consts);
    }
    match &n.kind {
        Kind::Member { target, .. } => matches!(
            target.ident(),
            Some(
                "EdgeInsets"
                    | "EdgeInsetsDirectional"
                    | "BorderRadius"
                    | "BorderRadiusDirectional"
                    | "BoxConstraints"
            )
        ),
        Kind::Call { callee, .. } => {
            matches!(
                callee.ident(),
                Some("TextStyle" | "BoxDecoration" | "BoxConstraints" | "ButtonStyle")
            ) || matches!(
                callee.qualified(),
                Some(
                    (
                        "EdgeInsets"
                            | "EdgeInsetsDirectional"
                            | "BorderRadius"
                            | "BorderRadiusDirectional"
                            | "BoxConstraints",
                        _
                    ) | (
                        "ElevatedButton" | "FilledButton" | "OutlinedButton" | "TextButton",
                        "styleFrom"
                    )
                )
            )
        }
        _ => false,
    }
}

fn unwrap_style_node<'a>(mut node: &'a Node) -> &'a Node {
    loop {
        match &node.kind {
            Kind::Group { tag: "paren" | "assert" | "code", children } if children.len() == 1 => {
                node = &children[0];
            }
            Kind::Prefix { op, operand } if op == "const" || op == "new" => {
                node = operand;
            }
            _ => return node,
        }
    }
}

fn split_copy_with_node<'a>(node: &'a Node) -> Option<(&'a Node, &'a [Node])> {
    let n = unwrap_style_node(node);
    let Kind::Call { callee, args } = &n.kind else {
        return None;
    };
    let inner_callee = unwrap_style_node(callee);
    let Kind::Member { target, name, .. } = &inner_callee.kind else {
        return None;
    };
    if name == "copyWith" {
        Some((unwrap_style_node(target), args))
    } else {
        None
    }
}

fn is_text_theme_target(node: &Node) -> bool {
    let n = unwrap_style_node(node);
    let Kind::Member { target, name, .. } = &n.kind else {
        return false;
    };
    if name != "textTheme" {
        return false;
    }
    let recv = unwrap_style_node(target);
    if recv.ident() == Some("theme") {
        return true;
    }
    if let Kind::Call { callee, .. } = &recv.kind {
        if callee.qualified() == Some(("Theme", "of")) {
            return true;
        }
    }
    false
}

fn text_theme_role_from_node(node: &Node) -> Option<&str> {
    let n = unwrap_style_node(node);
    let Kind::Member { target, name, .. } = &n.kind else {
        return None;
    };
    is_text_theme_target(target).then_some(name.as_str())
}

/// Maps a Material 3 `theme.textTheme.<role>` or `Theme.of(context).textTheme.<role>` role name
/// to its `@layer components` CSS class in `aether-components.css`.
pub fn text_theme_role_class(role: &str) -> Option<&'static str> {
    match role.trim() {
        "displayLarge" => Some("ae-text-display-lg"),
        "displayMedium" => Some("ae-text-display-md"),
        "displaySmall" => Some("ae-text-display-sm"),
        "headlineLarge" => Some("ae-text-headline-lg"),
        "headlineMedium" => Some("ae-text-headline-md"),
        "headlineSmall" => Some("ae-text-headline-sm"),
        "titleLarge" => Some("ae-text-title-lg"),
        "titleMedium" => Some("ae-text-title-md"),
        "titleSmall" => Some("ae-text-title-sm"),
        "bodyLarge" => Some("ae-text-body-lg"),
        "bodyMedium" => Some("ae-text-body-md"),
        "bodySmall" => Some("ae-text-body-sm"),
        "labelLarge" => Some("ae-text-label-lg"),
        "labelMedium" => Some("ae-text-label-md"),
        "labelSmall" => Some("ae-text-label-sm"),
        _ => None,
    }
}

fn resolve_text_theme_preset_node(node: &Node) -> Option<&'static str> {
    let role = text_theme_role_from_node(node)?;
    match role.trim() {
        "displayLarge" => Some(
            "TextStyle(fontSize: 57, fontWeight: FontWeight.w400, color: theme.colorScheme.onSurface)",
        ),
        "displayMedium" => Some(
            "TextStyle(fontSize: 45, fontWeight: FontWeight.w400, color: theme.colorScheme.onSurface)",
        ),
        "displaySmall" => Some(
            "TextStyle(fontSize: 36, fontWeight: FontWeight.w400, color: theme.colorScheme.onSurface)",
        ),
        "headlineLarge" => Some(
            "TextStyle(fontSize: 30, fontWeight: FontWeight.w800, height: 1.25, color: theme.colorScheme.onSurface)",
        ),
        "headlineMedium" => Some(
            "TextStyle(fontSize: 24, fontWeight: FontWeight.w700, height: 1.25, color: theme.colorScheme.onSurface)",
        ),
        "headlineSmall" => Some(
            "TextStyle(fontSize: 24, fontWeight: FontWeight.w700, height: 1.25, color: theme.colorScheme.onSurface)",
        ),
        "titleLarge" => Some(
            "TextStyle(fontSize: 18, fontWeight: FontWeight.w600, height: 1.375, color: theme.colorScheme.onSurface)",
        ),
        "titleMedium" => Some(
            "TextStyle(fontSize: 16, fontWeight: FontWeight.w600, color: theme.colorScheme.onSurface)",
        ),
        "titleSmall" => Some(
            "TextStyle(fontSize: 15, fontWeight: FontWeight.w600, color: theme.colorScheme.onSurface)",
        ),
        "bodyLarge" => Some(
            "TextStyle(fontSize: 16, fontWeight: FontWeight.w400, height: 1.5, color: theme.colorScheme.onSurface)",
        ),
        "bodyMedium" => Some(
            "TextStyle(fontSize: 14, height: 1.5, color: theme.colorScheme.onSurfaceVariant)",
        ),
        "bodySmall" => Some(
            "TextStyle(fontSize: 12, height: 1.5, color: theme.colorScheme.onSurfaceVariant)",
        ),
        "labelLarge" => Some(
            "TextStyle(fontSize: 14, fontWeight: FontWeight.w700, color: theme.colorScheme.onSurface)",
        ),
        "labelMedium" => Some(
            "TextStyle(fontSize: 13, fontWeight: FontWeight.w600, color: theme.colorScheme.onSurface)",
        ),
        "labelSmall" => Some(
            "TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: theme.colorScheme.onSurface)",
        ),
        _ => None,
    }
}

/// Resolves a Material 3 `theme.textTheme.<role>` or `Theme.of(context).textTheme.<role>`
/// access into its canonical `TextStyle(...)` preset expression.
pub fn resolve_text_theme_preset_source(raw: &str) -> Option<&'static str> {
    let code = DartCode::new(raw.trim().trim_end_matches('?'));
    resolve_text_theme_preset_node(code.expr())
}

/// Infers a semantic heading tag (`h1`..`h4`) from a Material 3 `textTheme` role or
/// named heading style constant on a [`DartCode`].
pub fn infer_heading_tag_from_style_code(code: &DartCode) -> Option<&'static str> {
    infer_heading_tag_from_style_node(code.expr(), code.file())
}

pub fn infer_heading_tag_from_style_node(node: &Node, file: &SourceFile) -> Option<&'static str> {
    let raw = file.text(&node.range);
    let mut cur = unwrap_style_node(node);
    let mut has_copy_with = false;
    while let Some((recv, _)) = split_copy_with_node(cur) {
        has_copy_with = true;
        cur = recv;
    }
    let role = text_theme_role_from_node(cur).or_else(|| cur.ident())?;
    if has_copy_with {
        if role.trim() == "headlineLarge" && raw.contains("Colors.white") {
            return Some("h1");
        }
        return match role.trim() {
            "titleLarge" if !raw.contains("height:") && !raw.contains("onPrimary") => Some("h2"),
            "titleMedium" => Some("h3"),
            "titleSmall" if raw.contains("fontSize: 16") => Some("h3"),
            _ => None,
        };
    }
    match role.trim() {
        "displayLarge" | "displayMedium" | "displaySmall" | "headlineLarge" | "headlineMedium"
        | "headlineSmall" => Some("h1"),
        "titleLarge" | "kChapterTitleStyle" => Some("h2"),
        "titleMedium" | "titleSmall" | "kCardTitleStyle" => Some("h3"),
        "kSectionSubtitleStyle" => Some("h4"),
        _ => None,
    }
}

/// Infers a semantic heading tag (`h1`..`h4`) from a Material 3 `textTheme` role or
/// named heading style constant.
pub fn infer_heading_tag_from_style_expr(raw: &str) -> Option<&'static str> {
    let code = DartCode::new(raw);
    infer_heading_tag_from_style_code(&code)
}

fn merge_ordered_style_props(
    mut base: Vec<(String, String)>,
    overrides: Vec<(String, String)>,
) -> Vec<(String, String)> {
    for (k, v) in overrides {
        if let Some(slot) = base.iter_mut().find(|(ek, _)| *ek == k) {
            slot.1 = v;
        } else {
            base.push((k, v));
        }
    }
    base
}

fn merge_ternary_style_props(
    cond_node: &Node,
    file: &SourceFile,
    then_props: Vec<(String, String)>,
    else_props: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let cond = lower_dart_node(cond_node, file);
    let mut keys: Vec<String> = Vec::new();
    for (k, _) in then_props.iter().chain(else_props.iter()) {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    let mut out = Vec::new();
    for k in keys {
        let tv = then_props.iter().rev().find(|(tk, _)| *tk == k).map(|(_, v)| v.as_str());
        let ev = else_props.iter().rev().find(|(ek, _)| *ek == k).map(|(_, v)| v.as_str());
        match (tv, ev) {
            (Some(t), Some(e)) if t == e => out.push((k, t.to_string())),
            (Some(t), Some(e)) => out.push((k, format!("({cond} ? {t} : {e})"))),
            (Some(t), None) => out.push((k, format!("({cond} ? {t} : undefined)"))),
            (None, Some(e)) => out.push((k, format!("({cond} ? undefined : {e})"))),
            (None, None) => {}
        }
    }
    out
}

fn subtree_mentions_ident(node: &Node, target_ident: &str) -> bool {
    let mut found = false;
    node.walk(&mut |n| {
        if n.ident() == Some(target_ident) {
            found = true;
        }
    });
    found
}

fn parse_edge_insets_four_edges_node(
    prefix: &str,
    node: &Node,
    file: &SourceFile,
) -> Vec<(String, String)> {
    let n = unwrap_style_node(node);
    if let Kind::Group { tag: "binary", children } = &n.kind {
        if children.len() == 2
            && file.text(&(children[0].range.end..children[1].range.start)).trim() == "??"
        {
            if children[0].is_lit(file, "null") {
                return parse_edge_insets_css_node(prefix, &children[1], file);
            }
            if subtree_mentions_ident(&children[0], "EdgeInsets")
                || subtree_mentions_ident(&children[0], "EdgeInsetsDirectional")
            {
                return parse_edge_insets_css_node(prefix, &children[0], file);
            }
            return parse_edge_insets_css_node(prefix, &children[1], file);
        }
    }
    if let Kind::Ternary { cond, then, els } = &n.kind {
        return merge_ternary_style_props(
            cond,
            file,
            parse_edge_insets_four_edges_node(prefix, then, file),
            parse_edge_insets_four_edges_node(prefix, els, file),
        );
    }

    let mut top = "0".to_string();
    let mut right = "0".to_string();
    let mut bottom = "0".to_string();
    let mut left = "0".to_string();

    if let Kind::Call { callee, args } = &n.kind {
        if let Some(("EdgeInsets" | "EdgeInsetsDirectional", ctor)) = callee.qualified() {
            match ctor {
                "all" => {
                    if let Some(arg) = args.first() {
                        let v = lower_dart_node(arg, file);
                        top = v.clone();
                        right = v.clone();
                        bottom = v.clone();
                        left = v;
                    }
                }
                "fromLTRB" | "fromSTEB" if args.len() == 4 => {
                    left = lower_dart_node(&args[0], file);
                    top = lower_dart_node(&args[1], file);
                    right = lower_dart_node(&args[2], file);
                    bottom = lower_dart_node(&args[3], file);
                }
                "symmetric" => {
                    if let Some(h) = named(args, "horizontal") {
                        let lh = lower_dart_node(h, file);
                        left = lh.clone();
                        right = lh;
                    }
                    if let Some(v) = named(args, "vertical") {
                        let lv = lower_dart_node(v, file);
                        top = lv.clone();
                        bottom = lv;
                    }
                }
                "only" => {
                    for arg in args {
                        if let Some((edge, val)) = arg.named() {
                            let lv = lower_dart_node(val, file);
                            match edge {
                                "top" => top = lv,
                                "right" | "end" => right = lv,
                                "bottom" => bottom = lv,
                                "left" | "start" => left = lv,
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    vec![
        (format!("{prefix}Top"), top),
        (format!("{prefix}Right"), right),
        (format!("{prefix}Bottom"), bottom),
        (format!("{prefix}Left"), left),
    ]
}

/// Parses an `EdgeInsets` syntax [`Node`] into style key/value pairs.
pub fn parse_edge_insets_css_node(
    prefix: &str,
    node: &Node,
    file: &SourceFile,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let n = unwrap_style_node(node);

    if let Kind::Group { tag: "binary", children } = &n.kind {
        if children.len() == 2
            && file.text(&(children[0].range.end..children[1].range.start)).trim() == "??"
        {
            if children[0].is_lit(file, "null") {
                return parse_edge_insets_css_node(prefix, &children[1], file);
            }
            if subtree_mentions_ident(&children[0], "EdgeInsets")
                || subtree_mentions_ident(&children[0], "EdgeInsetsDirectional")
            {
                return parse_edge_insets_css_node(prefix, &children[0], file);
            }
            return parse_edge_insets_css_node(prefix, &children[1], file);
        }
    }

    if let Kind::Ternary { cond, then, els } = &n.kind {
        return merge_ternary_style_props(
            cond,
            file,
            parse_edge_insets_four_edges_node(prefix, then, file),
            parse_edge_insets_four_edges_node(prefix, els, file),
        );
    }

    if matches!(n.qualified(), Some(("EdgeInsets" | "EdgeInsetsDirectional", "zero"))) {
        out.push((prefix.to_string(), "0".to_string()));
        return out;
    }

    let Kind::Call { callee, args } = &n.kind else {
        return out;
    };
    let Some((cls @ ("EdgeInsets" | "EdgeInsetsDirectional"), ctor)) = callee.qualified() else {
        return out;
    };
    let is_directional = cls == "EdgeInsetsDirectional";

    match ctor {
        "all" => {
            if let Some(arg) = args.first() {
                out.push((prefix.to_string(), lower_dart_node(arg, file)));
            }
        }
        "fromLTRB" if args.len() == 4 => {
            for (idx, edge_css) in ["Left", "Top", "Right", "Bottom"].iter().enumerate() {
                out.push((format!("{prefix}{edge_css}"), lower_dart_node(&args[idx], file)));
            }
        }
        "fromSTEB" if args.len() == 4 => {
            let edges = if is_directional {
                ["InlineStart", "Top", "InlineEnd", "Bottom"]
            } else {
                ["Left", "Top", "Right", "Bottom"]
            };
            for (idx, edge_css) in edges.iter().enumerate() {
                out.push((format!("{prefix}{edge_css}"), lower_dart_node(&args[idx], file)));
            }
        }
        "symmetric" => {
            let horiz_node = named(args, "horizontal");
            let vert_node = named(args, "vertical");
            let horiz_str = horiz_node.map(|h| file.text(&h.range).trim()).unwrap_or("0");
            let vert_str = vert_node.map(|v| file.text(&v.range).trim()).unwrap_or("0");
            let horiz_static =
                !horiz_str.is_empty() && horiz_str.chars().all(|c| c.is_ascii_digit() || c == '.');
            let vert_static =
                !vert_str.is_empty() && vert_str.chars().all(|c| c.is_ascii_digit() || c == '.');
            if horiz_static && vert_static {
                out.push((prefix.to_string(), format!("'{vert_str}px {horiz_str}px'")));
            } else {
                if let Some(vn) = vert_node {
                    if vert_str != "0" {
                        let lv = lower_dart_node(vn, file);
                        out.push((format!("{prefix}Top"), lv.clone()));
                        out.push((format!("{prefix}Bottom"), lv));
                    }
                }
                if let Some(hn) = horiz_node {
                    if horiz_str != "0" {
                        let lh = lower_dart_node(hn, file);
                        out.push((format!("{prefix}Left"), lh.clone()));
                        out.push((format!("{prefix}Right"), lh));
                    }
                }
                if vert_str == "0" && horiz_str == "0" {
                    out.push((prefix.to_string(), "0".to_string()));
                }
            }
        }
        "only" => {
            for arg in args {
                if let Some((edge, val)) = arg.named() {
                    let edge_css = match edge {
                        "left" => Some("Left"),
                        "start" => Some(if is_directional { "InlineStart" } else { "Left" }),
                        "top" => Some("Top"),
                        "right" => Some("Right"),
                        "end" => Some(if is_directional { "InlineEnd" } else { "Right" }),
                        "bottom" => Some("Bottom"),
                        _ => None,
                    };
                    if let Some(ec) = edge_css {
                        out.push((format!("{prefix}{ec}"), lower_dart_node(val, file)));
                    }
                }
            }
        }
        _ => {}
    }

    out
}

/// Parses an `EdgeInsets` [`DartCode`] into style key/value pairs.
pub fn parse_edge_insets_css_code(prefix: &str, code: &DartCode) -> Vec<(String, String)> {
    parse_edge_insets_css_node(prefix, code.expr(), code.file())
}

/// Parses an `EdgeInsets` expression (`EdgeInsets.all(16)`, `EdgeInsets.symmetric(...)`,
/// `EdgeInsets.only(...)`, `EdgeInsetsDirectional.*`) into style key/value pairs.
pub fn parse_edge_insets_css(prefix: &str, raw: &str) -> Vec<(String, String)> {
    let code = DartCode::new(raw);
    parse_edge_insets_css_code(prefix, &code)
}

/// Parses any Flutter `BorderRadius` syntax [`Node`] (`circular`, `all`, `only`, `vertical`,
/// `horizontal`, `zero`) into style key/value pairs.
pub fn parse_border_radius_styles_node(node: &Node, file: &SourceFile) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let n = unwrap_style_node(node);

    if let Kind::Group { tag: "binary", children } = &n.kind {
        if children.len() == 2
            && file.text(&(children[0].range.end..children[1].range.start)).trim() == "??"
        {
            if children[0].is_lit(file, "null") {
                return parse_border_radius_styles_node(&children[1], file);
            }
            if subtree_mentions_ident(&children[0], "BorderRadius")
                || subtree_mentions_ident(&children[0], "BorderRadiusDirectional")
            {
                return parse_border_radius_styles_node(&children[0], file);
            }
            return parse_border_radius_styles_node(&children[1], file);
        }
    }

    if matches!(n.qualified(), Some(("BorderRadius" | "BorderRadiusDirectional", "zero"))) {
        out.push(("borderRadius".to_string(), "0".to_string()));
        return out;
    }

    let Kind::Call { callee, args } = &n.kind else {
        return out;
    };
    let Some(("BorderRadius" | "BorderRadiusDirectional", ctor)) = callee.qualified() else {
        return out;
    };

    match ctor {
        "circular" => {
            if let Some(arg) = args.first() {
                out.push(("borderRadius".to_string(), lower_dart_node(arg, file)));
            }
        }
        "all" => {
            if let Some(arg) = args.first() {
                if let Some(r) = unwrap_radius_node(arg, file) {
                    out.push(("borderRadius".to_string(), r));
                }
            }
        }
        "vertical" => {
            for arg in args {
                if let Some((k, v)) = arg.named() {
                    if k == "top" {
                        if let Some(r) = unwrap_radius_node(v, file) {
                            out.push(("borderTopLeftRadius".to_string(), r.clone()));
                            out.push(("borderTopRightRadius".to_string(), r));
                        }
                    } else if k == "bottom" {
                        if let Some(r) = unwrap_radius_node(v, file) {
                            out.push(("borderBottomLeftRadius".to_string(), r.clone()));
                            out.push(("borderBottomRightRadius".to_string(), r));
                        }
                    }
                }
            }
        }
        "horizontal" => {
            for arg in args {
                if let Some((k, v)) = arg.named() {
                    if k == "left" || k == "start" {
                        if let Some(r) = unwrap_radius_node(v, file) {
                            out.push(("borderTopLeftRadius".to_string(), r.clone()));
                            out.push(("borderBottomLeftRadius".to_string(), r));
                        }
                    } else if k == "right" || k == "end" {
                        if let Some(r) = unwrap_radius_node(v, file) {
                            out.push(("borderTopRightRadius".to_string(), r.clone()));
                            out.push(("borderBottomRightRadius".to_string(), r));
                        }
                    }
                }
            }
        }
        "only" => {
            for arg in args {
                if let Some((k, v)) = arg.named() {
                    let corner_css = match k {
                        "topLeft" => Some("borderTopLeftRadius"),
                        "topStart" => Some("borderStartStartRadius"),
                        "topRight" => Some("borderTopRightRadius"),
                        "topEnd" => Some("borderStartEndRadius"),
                        "bottomLeft" => Some("borderBottomLeftRadius"),
                        "bottomStart" => Some("borderEndStartRadius"),
                        "bottomRight" => Some("borderBottomRightRadius"),
                        "bottomEnd" => Some("borderEndEndRadius"),
                        _ => None,
                    };
                    if let Some(cc) = corner_css {
                        if let Some(r) = unwrap_radius_node(v, file) {
                            out.push((cc.to_string(), r));
                        }
                    }
                }
            }
        }
        _ => {}
    }

    out
}

/// Parses any Flutter `BorderRadius` [`DartCode`] into style key/value pairs.
pub fn parse_border_radius_styles_code(code: &DartCode) -> Vec<(String, String)> {
    parse_border_radius_styles_node(code.expr(), code.file())
}

/// Parses any Flutter `BorderRadius` form (`circular`, `all`, `only`, `vertical`,
/// `horizontal`, `zero`) into style key/value pairs.
pub fn parse_border_radius_styles(raw: &str) -> Vec<(String, String)> {
    let code = DartCode::new(raw);
    parse_border_radius_styles_code(&code)
}

fn unwrap_radius_node(node: &Node, file: &SourceFile) -> Option<String> {
    let n = unwrap_style_node(node);
    if n.range.is_empty() || file.text(&n.range).trim().is_empty() {
        return None;
    }
    if n.qualified() == Some(("Radius", "zero")) {
        return Some("0".to_string());
    }
    if let Kind::Call { callee, args } = &n.kind {
        if matches!(callee.qualified(), Some(("Radius", "circular" | "elliptical"))) {
            if let Some(first) = args.first() {
                return Some(lower_dart_node(first, file));
            }
        }
    }
    Some(lower_dart_node(n, file))
}

/// Parses `BoxConstraints(...)` / `BoxConstraints.tightFor(...)` / `BoxConstraints.expand(...)`
/// on a syntax [`Node`] into `minWidth`, `maxWidth`, `minHeight`, `maxHeight`, `width`, `height`
/// styles.
pub fn parse_box_constraints_styles_node(node: &Node, file: &SourceFile) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let n = unwrap_style_node(node);
    let Kind::Call { callee, args } = &n.kind else {
        return out;
    };
    if callee.qualified() == Some(("BoxConstraints", "expand")) {
        let mut has_w = false;
        let mut has_h = false;
        for arg in args {
            if let Some((k, v)) = arg.named() {
                if k == "width" {
                    out.push(("width".to_string(), normalize_constraint_node(v, file)));
                    has_w = true;
                } else if k == "height" {
                    out.push(("height".to_string(), normalize_constraint_node(v, file)));
                    has_h = true;
                }
            }
        }
        if !has_w {
            out.push(("width".to_string(), "'100%'".to_string()));
        }
        if !has_h {
            out.push(("height".to_string(), "'100%'".to_string()));
        }
        return out;
    }
    if callee.qualified() == Some(("BoxConstraints", "tightFor")) {
        for arg in args {
            if let Some((k, v)) = arg.named() {
                if k == "width" || k == "height" {
                    out.push((k.to_string(), normalize_constraint_node(v, file)));
                }
            }
        }
        return out;
    }
    if callee.ident() == Some("BoxConstraints") {
        for arg in args {
            if let Some((k, v)) = arg.named() {
                if matches!(k, "minWidth" | "maxWidth" | "minHeight" | "maxHeight")
                    && v.qualified() != Some(("double", "infinity"))
                {
                    out.push((k.to_string(), normalize_constraint_node(v, file)));
                }
            }
        }
    }
    out
}

/// Parses `BoxConstraints` on a [`DartCode`].
pub fn parse_box_constraints_styles_code(code: &DartCode) -> Vec<(String, String)> {
    parse_box_constraints_styles_node(code.expr(), code.file())
}

/// Parses `BoxConstraints(...)` / `BoxConstraints.tightFor(...)` / `BoxConstraints.expand(...)`
/// into `minWidth`, `maxWidth`, `minHeight`, `maxHeight`, `width`, `height` styles.
pub fn parse_box_constraints_styles(raw: &str) -> Vec<(String, String)> {
    let code = DartCode::new(raw);
    parse_box_constraints_styles_code(&code)
}

fn normalize_constraint_node(node: &Node, file: &SourceFile) -> String {
    if unwrap_style_node(node).qualified() == Some(("double", "infinity")) {
        "'100%'".to_string()
    } else {
        lower_dart_node(node, file)
    }
}

/// Parses a `BoxDecoration(...)` syntax [`Node`] (including `.copyWith(...)` chains) into
/// `backgroundColor`, `borderRadius`, `border` / `borderColor`, `background` (`LinearGradient`),
/// and `boxShadow` style entries.
pub fn parse_box_decoration_styles_node(node: &Node, file: &SourceFile) -> Vec<(String, String)> {
    let n = unwrap_style_node(node);
    if let Kind::Ternary { cond, then, els } = &n.kind {
        let then_props = parse_box_decoration_styles_node(then, file);
        let else_props = parse_box_decoration_styles_node(els, file);
        if !then_props.is_empty() || !else_props.is_empty() {
            return merge_ternary_style_props(cond, file, then_props, else_props);
        }
    }
    if let Some((recv, copy_args)) = split_copy_with_node(n) {
        let base = parse_box_decoration_styles_node(recv, file);
        let overrides = parse_box_decoration_args(copy_args, file);
        return merge_ordered_style_props(base, overrides);
    }
    if let Kind::Call { callee, args } = &n.kind {
        if callee.ident() == Some("BoxDecoration") {
            return parse_box_decoration_args(args, file);
        }
    }
    Vec::new()
}

fn parse_box_decoration_args(args: &[Node], file: &SourceFile) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut deferred_border_sides: Option<&[Node]> = None;

    for arg in args {
        let Some((k, v)) = arg.named() else { continue };
        match k {
            "color" => {
                if let Some(folded) = fold_dart_color_node(v, file) {
                    out.push(("backgroundColor".to_string(), format!("'{folded}'")));
                } else {
                    out.push(("backgroundColor".to_string(), lower_dart_node(v, file)));
                }
            }
            "borderRadius" => {
                out.extend(parse_border_radius_styles_node(v, file));
            }
            "shape" => {
                if unwrap_style_node(v).qualified() == Some(("BoxShape", "circle")) {
                    out.push(("borderRadius".to_string(), "9999".to_string()));
                }
            }
            "border" => {
                let b_node = unwrap_style_node(v);
                if let Kind::Call { callee, args: b_args } = &b_node.kind {
                    if let Some(style) = border_all_default_style(callee) {
                        emit_border_all_args(b_args, file, style, &mut out);
                    } else if matches!(callee.ident(), Some("Border" | "BorderDirectional")) {
                        deferred_border_sides = Some(b_args);
                    } else if callee.qualified() == Some(("Border", "symmetric")) {
                        emit_border_symmetric_args(b_args, file, &mut out);
                    } else {
                        out.push(("border".to_string(), lower_dart_node(b_node, file)));
                    }
                } else if let Kind::Ternary { cond, then, els } = &b_node.kind {
                    emit_conditional_border(cond, then, els, file, &mut out);
                } else {
                    out.push(("border".to_string(), lower_dart_node(b_node, file)));
                }
            }
            "boxShadow" => {
                if let Some(folded_bs) = fold_dart_shadow_list_node(v, file, true) {
                    out.push(("boxShadow".to_string(), folded_bs));
                }
            }
            "gradient" => {
                if let Some(grad_val) = parse_linear_gradient_css_node(v, file) {
                    out.push(("background".to_string(), grad_val));
                }
            }
            _ => {}
        }
    }

    if let Some(b_args) = deferred_border_sides {
        emit_border_sides_args(b_args, file, &mut out);
    }

    out
}

/// The border entries of a `border:` value that is not a plain `Border.all` / `Border(...)`
/// call handled in place: `Border.symmetric(...)`, the sides of `Border(...)`, or `null`.
fn border_value_styles(node: &Node, file: &SourceFile) -> Option<Vec<(String, String)>> {
    let node = unwrap_style_node(node);
    let mut out = Vec::new();
    match &node.kind {
        Kind::Lit if file.text(&node.range).trim() == "null" => {}
        Kind::Call { callee, args } if border_all_default_style(callee).is_some() => {
            emit_border_all_args(args, file, border_all_default_style(callee).unwrap(), &mut out)
        }
        Kind::Call { callee, args } if callee.qualified() == Some(("Border", "symmetric")) => {
            emit_border_symmetric_args(args, file, &mut out)
        }
        Kind::Call { callee, args }
            if matches!(callee.ident(), Some("Border" | "BorderDirectional")) =>
        {
            emit_border_sides_args(args, file, &mut out)
        }
        _ => return None,
    }
    Some(out)
}

/// `border: c ? Border(...) : null` (or two borders): each side the branches set becomes
/// `c ? <then side> : <else side>`, with `'none'` for a side a branch does not set.
fn emit_conditional_border(
    cond: &Node,
    then: &Node,
    els: &Node,
    file: &SourceFile,
    out: &mut Vec<(String, String)>,
) {
    let (Some(t), Some(e)) = (border_value_styles(then, file), border_value_styles(els, file))
    else {
        let whole = format!(
            "{} ? {} : {}",
            lower_dart_node(cond, file),
            lower_dart_node(then, file),
            lower_dart_node(els, file)
        );
        out.push(("border".to_string(), whole));
        return;
    };
    let c = lower_dart_node(cond, file);
    let mut keys: Vec<&String> = t.iter().chain(e.iter()).map(|(k, _)| k).collect();
    keys.dedup();
    let mut seen = std::collections::BTreeSet::new();
    for k in keys {
        if !seen.insert(k.clone()) {
            continue;
        }
        let get = |v: &[(String, String)]| {
            v.iter().find(|(kk, _)| kk == k).map_or("'none'".to_string(), |(_, vv)| vv.clone())
        };
        out.push((k.clone(), format!("({c}) ? {} : {}", get(&t), get(&e))));
    }
}

/// `Border.symmetric(horizontal: s, vertical: s)`: `horizontal` is the top and bottom
/// sides, `vertical` the left and right.
fn emit_border_symmetric_args(args: &[Node], file: &SourceFile, out: &mut Vec<(String, String)>) {
    for arg in args {
        let Some((axis, side_val)) = arg.named() else { continue };
        let sides: &[&str] = match axis {
            "horizontal" => &["borderTop", "borderBottom"],
            "vertical" => &["borderLeft", "borderRight"],
            _ => continue,
        };
        let mut one = Vec::new();
        emit_border_side(side_val, "side", file, &mut one);
        if let Some((_, v)) = one.pop() {
            for s in sides {
                out.push((s.to_string(), v.clone()));
            }
        }
    }
}

fn emit_border_sides_args(b_args: &[Node], file: &SourceFile, out: &mut Vec<(String, String)>) {
    for arg in b_args {
        let Some((side_dart, side_val)) = arg.named() else { continue };
        let side_css = match side_dart {
            "top" => "borderTop",
            "bottom" => "borderBottom",
            "left" => "borderLeft",
            "right" => "borderRight",
            "start" => "borderInlineStart",
            "end" => "borderInlineEnd",
            _ => continue,
        };
        emit_border_side(side_val, side_css, file, out);
    }
}

/// One `BorderSide(color: c, width: w)` as the CSS `side_css` entry.
fn emit_border_side(
    side_val: &Node,
    side_css: &str,
    file: &SourceFile,
    out: &mut Vec<(String, String)>,
) {
    {
        let bs_node = unwrap_style_node(side_val);
        let Kind::Call { callee, args: bs_args } = &bs_node.kind else { return };
        if callee.ident() != Some("BorderSide") {
            return;
        }
        let mut width = "1".to_string();
        let mut width_node: Option<&Node> = None;
        let mut static_color: Option<String> = None;
        let mut dyn_color: Option<String> = None;
        for bp in bs_args {
            if let Some((bk, bv)) = bp.named() {
                if bk == "width" {
                    width = file.text(&bv.range).trim().to_string();
                    width_node = Some(bv);
                } else if bk == "color" {
                    if let Some(fc) = fold_dart_color_node(bv, file) {
                        static_color = Some(fc);
                    } else {
                        dyn_color = Some(lower_dart_node(bv, file));
                    }
                }
            }
        }
        if let Some(dc) = dyn_color {
            let w_expr =
                width_node.map(|wn| lower_dart_node(wn, file)).unwrap_or_else(|| "1".to_string());
            out.push((side_css.to_string(), format!("`${{{w_expr}}}px solid ${{{dc}}}`")));
        } else {
            let c = static_color.unwrap_or_else(|| "var(--color-border)".to_string());
            out.push((side_css.to_string(), format!("'{width}px solid {c}'")));
        }
    }
}

/// Parses a `BoxDecoration(...)` [`DartCode`] into style entries.
pub fn parse_box_decoration_styles_code(code: &DartCode) -> Vec<(String, String)> {
    parse_box_decoration_styles_node(code.expr(), code.file())
}

/// Parses a `BoxDecoration(...)` expression (including `.copyWith(...)` chains) into
/// `backgroundColor`, `borderRadius`, `border` / `borderColor`, `background` (`LinearGradient`),
/// and `boxShadow` style entries.
pub fn parse_box_decoration_styles(raw: &str) -> Vec<(String, String)> {
    let code = DartCode::new(raw);
    parse_box_decoration_styles_code(&code)
}

/// `Border.all(...)` -> `Some("solid")`; Aether's `DashedBorder.all(...)`
/// (`package:aether_flutter/borders.dart`, since Flutter's `BorderStyle` has no `dashed`)
/// -> `Some("dashed")`; anything else -> `None`.
fn border_all_default_style(callee: &Node) -> Option<&'static str> {
    match callee.qualified() {
        Some(("Border", "all")) => Some("solid"),
        Some(("DashedBorder", "all")) => Some("dashed"),
        _ => None,
    }
}

fn emit_border_all_args(
    args: &[Node],
    file: &SourceFile,
    default_style: &'static str,
    out: &mut Vec<(String, String)>,
) {
    let mut width = "1".to_string();
    let mut width_node: Option<&Node> = None;
    let mut static_color: Option<String> = None;
    let mut dyn_color: Option<String> = None;
    let mut border_style = default_style;
    for bp in args {
        if let Some((bk, bv)) = bp.named() {
            match bk {
                "width" => {
                    width = file.text(&bv.range).trim().to_string();
                    width_node = Some(bv);
                }
                "color" => {
                    if let Some(fc) = fold_dart_color_node(bv, file) {
                        static_color = Some(fc);
                    } else {
                        dyn_color = Some(lower_dart_node(bv, file));
                    }
                }
                "style" => {
                    let s = file.text(&bv.range);
                    if s.contains("dashed") {
                        border_style = "dashed";
                    } else if s.contains("none") {
                        border_style = "none";
                    }
                }
                _ => {}
            }
        }
    }
    let width_is_static =
        !width.is_empty() && width.chars().all(|ch| ch.is_ascii_digit() || ch == '.');
    let lowered_width = || {
        width_node.map(|wn| lower_dart_node(wn, file)).unwrap_or_else(|| lower_dart_expr(&width))
    };
    if let Some(dc) = dyn_color {
        out.push(("borderWidth".to_string(), lowered_width()));
        out.push(("borderStyle".to_string(), format!("'{border_style}'")));
        out.push(("borderColor".to_string(), dc));
    } else if !width_is_static {
        let c = static_color.unwrap_or_else(|| "#e2e8f0".to_string());
        out.push(("borderWidth".to_string(), lowered_width()));
        out.push(("borderStyle".to_string(), format!("'{border_style}'")));
        out.push(("borderColor".to_string(), format!("'{c}'")));
    } else {
        let c = static_color.unwrap_or_else(|| "var(--color-border)".to_string());
        out.push(("border".to_string(), format!("'{width}px {border_style} {c}'")));
    }
}

fn parse_linear_gradient_css_node(node: &Node, file: &SourceFile) -> Option<String> {
    let n = unwrap_style_node(node);
    let Kind::Call { callee, args } = &n.kind else {
        return None;
    };
    let grad_kind = callee.ident()?;
    if !matches!(grad_kind, "LinearGradient" | "SweepGradient" | "RadialGradient") {
        return None;
    }
    let mut begin = "Alignment.centerLeft".to_string();
    let mut end = "Alignment.centerRight".to_string();
    let mut color_nodes: Vec<&Node> = Vec::new();

    for arg in args {
        if let Some((k, v)) = arg.named() {
            match k {
                "begin" => begin = file.text(&v.range).trim().to_string(),
                "end" => end = file.text(&v.range).trim().to_string(),
                "colors" => {
                    if let Kind::List(items) = &unwrap_style_node(v).kind {
                        color_nodes = items.iter().collect();
                    }
                }
                _ => {}
            }
        }
    }
    if color_nodes.len() < 2 {
        return None;
    }
    let mut all_static = true;
    let mut folded_colors = Vec::new();
    for cn in color_nodes {
        if let Some(fc) = fold_dart_color_node(cn, file) {
            folded_colors.push(fc);
        } else {
            all_static = false;
            folded_colors.push(format!("${{{}}}", lower_dart_node(cn, file)));
        }
    }
    let colors_str = folded_colors.join(", ");
    match grad_kind {
        "SweepGradient" => {
            if all_static {
                Some(format!("'conic-gradient({colors_str})'"))
            } else {
                Some(format!("`conic-gradient({colors_str})`"))
            }
        }
        "RadialGradient" => {
            if all_static {
                Some(format!("'radial-gradient(circle, {colors_str})'"))
            } else {
                Some(format!("`radial-gradient(circle, {colors_str})`"))
            }
        }
        _ => {
            let deg = alignment_pair_to_css_deg(&begin, &end);
            if all_static {
                Some(format!("'linear-gradient({deg}deg, {colors_str})'"))
            } else {
                Some(format!("`linear-gradient({deg}deg, {colors_str})`"))
            }
        }
    }
}

fn alignment_pair_to_css_deg(begin: &str, end: &str) -> i32 {
    let pt = |s: &str| -> (f64, f64) {
        if s.contains("topLeft") || s.contains("topStart") {
            (-1.0, -1.0)
        } else if s.contains("topRight") || s.contains("topEnd") {
            (1.0, -1.0)
        } else if s.contains("topCenter") {
            (0.0, -1.0)
        } else if s.contains("bottomLeft") || s.contains("bottomStart") {
            (-1.0, 1.0)
        } else if s.contains("bottomRight") || s.contains("bottomEnd") {
            (1.0, 1.0)
        } else if s.contains("bottomCenter") {
            (0.0, 1.0)
        } else if s.contains("centerRight") || s.contains("centerEnd") {
            (1.0, 0.0)
        } else if s.contains("centerLeft") || s.contains("centerStart") {
            (-1.0, 0.0)
        } else {
            (0.0, 0.0)
        }
    };
    let (x0, y0) = pt(begin);
    let (x1, y1) = pt(end);
    let dx = x1 - x0;
    let dy = y1 - y0;
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        return 135;
    }
    // CSS 0deg = bottom-to-top (dx=0, dy=-1), 90deg = left-to-right (dx=1, dy=0), 180deg =
    // top-to-bottom (dx=0, dy=1)
    let angle = dx.atan2(-dy).to_degrees().round() as i32;
    angle.rem_euclid(360)
}

/// Folds a Dart `[Shadow(...)]` or `[BoxShadow(...)]` list syntax [`Node`] into a CSS
/// `textShadow` or `boxShadow` string literal.
fn fold_dart_shadow_list_node(
    node: &Node,
    file: &SourceFile,
    is_box_shadow: bool,
) -> Option<String> {
    let Kind::List(items) = &unwrap_style_node(node).kind else {
        return None;
    };
    if items.is_empty() {
        return Some("'none'".to_string());
    }
    let mut shadows = Vec::new();
    for item in items {
        let it_node = unwrap_style_node(item);
        let Kind::Call { callee, args } = &it_node.kind else {
            continue;
        };
        if !matches!(callee.ident(), Some("Shadow" | "BoxShadow")) {
            continue;
        }
        let mut dx = "0".to_string();
        let mut dy = "0".to_string();
        let mut blur = "0".to_string();
        let mut spread: Option<String> = None;
        let mut color = "rgba(0, 0, 0, 0.25)".to_string();
        for arg in args {
            let Some((k, v)) = arg.named() else { continue };
            match k {
                "offset" => {
                    let off_node = unwrap_style_node(v);
                    if let Kind::Call { callee: off_callee, args: off_args } = &off_node.kind {
                        if off_callee.ident() == Some("Offset") && off_args.len() >= 2 {
                            dx = file.text(&off_args[0].range).trim().to_string();
                            dy = file.text(&off_args[1].range).trim().to_string();
                        }
                    }
                }
                "blurRadius" => blur = file.text(&v.range).trim().to_string(),
                "spreadRadius" if is_box_shadow => {
                    spread = Some(file.text(&v.range).trim().to_string());
                }
                "color" => {
                    if let Some(fc) = fold_dart_color_node(v, file) {
                        color = fc;
                    }
                }
                _ => {}
            }
        }
        if let Some(sp) = spread {
            shadows.push(format!("{dx}px {dy}px {blur}px {sp}px {color}"));
        } else {
            shadows.push(format!("{dx}px {dy}px {blur}px {color}"));
        }
    }
    if shadows.is_empty() {
        None
    } else {
        Some(format!("'{}'", shadows.join(", ")))
    }
}

/// Parses a `TextStyle(...)` expression, `theme.textTheme.<role>` preset, or `.copyWith(...)`
/// chain into an optional `@layer components` CSS class and ordered inline override `(key, value)`
/// pairs.
pub fn parse_text_style_class_and_props_code(
    code: &DartCode,
) -> (Option<&'static str>, Vec<(String, String)>) {
    parse_text_style_class_and_props_node(code.expr(), code.file())
}

pub fn parse_text_style_class_and_props_node(
    node: &Node,
    file: &SourceFile,
) -> (Option<&'static str>, Vec<(String, String)>) {
    let n = unwrap_style_node(node);
    if let Some(role) = text_theme_role_from_node(n) {
        if let Some(cls) = text_theme_role_class(role) {
            return (Some(cls), Vec::new());
        }
    }
    if let Some((recv, copy_args)) = split_copy_with_node(n) {
        let overrides = parse_text_style_args(copy_args, file);
        if file.text(&recv.range).contains("titleLarge")
            && overrides.iter().any(|(k, _)| k == "fontSize")
            && !overrides.iter().any(|(k, _)| k == "lineHeight")
        {
            let mut base = parse_text_style_ordered_props_node(recv, file);
            base.retain(|(k, _)| k != "lineHeight");
            return (None, merge_ordered_style_props(base, overrides));
        }
        let (cls, base) = parse_text_style_class_and_props_node(recv, file);
        return (cls, merge_ordered_style_props(base, overrides));
    }
    (None, parse_text_style_ordered_props_node(n, file))
}

/// Parses a `TextStyle(...)` syntax [`Node`], `theme.textTheme.<role>` preset, or `.copyWith(...)`
/// chain in source order into `(key, lowered_tsx_value)` pairs.
pub fn parse_text_style_ordered_props_node(
    node: &Node,
    file: &SourceFile,
) -> Vec<(String, String)> {
    let n = unwrap_style_node(node);
    if let Kind::Ternary { cond, then, els } = &n.kind {
        let then_props = parse_text_style_ordered_props_node(then, file);
        let else_props = parse_text_style_ordered_props_node(els, file);
        if !then_props.is_empty() || !else_props.is_empty() {
            return merge_ternary_style_props(cond, file, then_props, else_props);
        }
    }
    if let Some((recv, copy_args)) = split_copy_with_node(n) {
        let mut base = parse_text_style_ordered_props_node(recv, file);
        let overrides = parse_text_style_args(copy_args, file);
        if file.text(&recv.range).contains("titleLarge")
            && overrides.iter().any(|(k, _)| k == "fontSize")
            && !overrides.iter().any(|(k, _)| k == "lineHeight")
        {
            base.retain(|(k, _)| k != "lineHeight");
        }
        return merge_ordered_style_props(base, overrides);
    }
    if let Some(preset_src) = resolve_text_theme_preset_node(n) {
        return parse_text_style_ordered_props(preset_src);
    }
    if let Kind::Call { callee, args } = &n.kind {
        if callee.ident() == Some("TextStyle") {
            return parse_text_style_args(args, file);
        }
    }
    Vec::new()
}

fn parse_text_style_args(args: &[Node], file: &SourceFile) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for arg in args {
        let Some((k_raw, v_node)) = arg.named() else { continue };
        let raw_key = k_raw.trim().trim_matches('\'').trim_matches('"');
        let key = match raw_key {
            "height" => "lineHeight".to_string(),
            "decoration" => "textDecoration".to_string(),
            "shadows" => "textShadow".to_string(),
            other => other.to_string(),
        };
        let v_unwrapped = unwrap_style_node(v_node);
        let val_trimmed = file.text(&v_node.range).trim();
        let val = if key == "fontWeight"
            && v_unwrapped.qualified().is_some_and(|(t, _)| t == "FontWeight")
        {
            match v_unwrapped.qualified().map(|(_, m)| m).unwrap_or("") {
                "w900" => "'900'".to_string(),
                "w800" => "'800'".to_string(),
                "bold" | "w700" => "'700'".to_string(),
                "w600" => "'600'".to_string(),
                "w500" => "'500'".to_string(),
                "w300" => "'300'".to_string(),
                "w200" => "'200'".to_string(),
                "w100" => "'100'".to_string(),
                _ => "'400'".to_string(),
            }
        } else if key == "fontStyle"
            && v_unwrapped.qualified().is_some_and(|(t, _)| t == "FontStyle")
        {
            if v_unwrapped.qualified() == Some(("FontStyle", "italic")) {
                "'italic'".to_string()
            } else {
                "'normal'".to_string()
            }
        } else if key == "textDecoration"
            && v_unwrapped.qualified().is_some_and(|(t, _)| t == "TextDecoration")
        {
            match v_unwrapped.qualified().map(|(_, m)| m).unwrap_or("") {
                "underline" => "'underline'".to_string(),
                "lineThrough" => "'line-through'".to_string(),
                "overline" => "'overline'".to_string(),
                _ => "'none'".to_string(),
            }
        } else if (key == "textShadow" || key == "boxShadow")
            && fold_dart_shadow_list_node(v_node, file, key == "boxShadow").is_some()
        {
            fold_dart_shadow_list_node(v_node, file, key == "boxShadow").unwrap()
        } else if let Some(fc) = fold_dart_color_node(v_node, file) {
            format!("'{fc}'")
        } else if key == "lineHeight" {
            eval_simple_const_float_node(v_node, file)
                .unwrap_or_else(|| lower_dart_node(v_node, file))
        } else if key == "fontSize" {
            if !val_trimmed.is_empty() && val_trimmed.chars().all(|c| c.is_ascii_digit()) {
                format!("'{val_trimmed}px'")
            } else if let Some(folded_num) = eval_simple_const_float_node(v_node, file) {
                format!("'{folded_num}px'")
            } else {
                lower_dart_node(v_node, file)
            }
        } else if key == "letterSpacing" {
            eval_simple_const_float_node(v_node, file)
                .unwrap_or_else(|| lower_dart_node(v_node, file))
        } else {
            lower_dart_node(v_node, file)
        };
        out.push((key, val));
    }
    out
}

/// Parses a `TextStyle(...)` [`DartCode`] into `(key, lowered_tsx_value)` pairs.
pub fn parse_text_style_ordered_props_code(code: &DartCode) -> Vec<(String, String)> {
    parse_text_style_ordered_props_node(code.expr(), code.file())
}

/// Parses a `TextStyle(...)` expression, `theme.textTheme.<role>` preset, or `.copyWith(...)`
/// chain in source order into `(key, lowered_tsx_value)` pairs.
pub fn parse_text_style_ordered_props(raw: &str) -> Vec<(String, String)> {
    let code = DartCode::new(raw);
    parse_text_style_ordered_props_code(&code)
}

/// Parses a `TextStyle(...)` expression into a `BTreeMap` of style properties.
pub fn parse_text_style_props(raw: &str) -> BTreeMap<String, String> {
    parse_text_style_ordered_props(raw).into_iter().collect()
}

pub fn strip_dart_comments(s: &str) -> String {
    if !s.contains("//") && !s.contains("/*") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut in_quote: Option<char> = None;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        if let Some(q) = in_quote {
            out.push(ch);
            if ch == '\\' {
                i += ch.len_utf8();
                if i < bytes.len() {
                    if let Some(next) = s[i..].chars().next() {
                        out.push(next);
                        i += next.len_utf8();
                    }
                }
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            i += ch.len_utf8();
            continue;
        }
        if ch == '/' && s[i + 1..].starts_with('/') {
            i += 2;
            while i < bytes.len() {
                let Some(c) = s[i..].chars().next() else {
                    break;
                };
                if c == '\n' {
                    out.push('\n');
                    i += 1;
                    break;
                }
                i += c.len_utf8();
            }
            continue;
        }
        if ch == '/' && s[i + 1..].starts_with('*') {
            i += 2;
            while i < bytes.len() {
                if s[i..].starts_with("*/") {
                    i += 2;
                    break;
                }
                let Some(c) = s[i..].chars().next() else {
                    break;
                };
                i += c.len_utf8();
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            in_quote = Some(ch);
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn extract_until_closing_paren(s: &str) -> String {
    let cleaned = strip_dart_comments(s);
    let s = cleaned.as_str();
    let mut depth = 1usize;
    let mut in_quote: Option<char> = None;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        if let Some(q) = in_quote {
            if ch == '\\' {
                i += ch.len_utf8();
                if i < bytes.len() {
                    if let Some(next) = s[i..].chars().next() {
                        i += next.len_utf8();
                    }
                }
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            i += ch.len_utf8();
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return s[..i].to_string();
                }
            }
            _ => {}
        }
        i += ch.len_utf8();
    }
    s.to_string()
}

pub fn split_comma_top_level(s: &str) -> Vec<String> {
    let cleaned = strip_dart_comments(s);
    let s = cleaned.as_str();
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        if let Some(q) = in_quote {
            if ch == '\\' {
                i += ch.len_utf8();
                if i < bytes.len() {
                    if let Some(next) = s[i..].chars().next() {
                        i += next.len_utf8();
                    }
                }
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            i += ch.len_utf8();
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(s[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
        i += ch.len_utf8();
    }
    if start < s.len() {
        parts.push(s[start..].to_string());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_text_style_const_height_and_border_radius_variants() {
        let ts = parse_text_style_ordered_props(
            "TextStyle(fontSize: 14, height: 20 / 14, decoration: TextDecoration.lineThrough)",
        );
        assert!(ts.contains(&("lineHeight".to_string(), "1.4286".to_string())));
        assert!(ts.contains(&("textDecoration".to_string(), "'line-through'".to_string())));

        let br = parse_border_radius_styles(
            "BorderRadius.vertical(top: Radius.circular(16), bottom: Radius.circular(4))",
        );
        assert!(br.contains(&("borderTopLeftRadius".to_string(), "16".to_string())));
        assert!(br.contains(&("borderBottomRightRadius".to_string(), "4".to_string())));
    }

    #[test]
    fn lowers_text_theme_roles_and_copy_with_chains() {
        let preset = parse_text_style_ordered_props("theme.textTheme.headlineLarge");
        assert_eq!(
            preset,
            vec![
                ("fontSize".to_string(), "'30px'".to_string()),
                ("fontWeight".to_string(), "'800'".to_string()),
                ("lineHeight".to_string(), "1.25".to_string()),
                ("color".to_string(), "'var(--color-text)'".to_string()),
            ]
        );

        let copied = parse_text_style_ordered_props(
            "theme.textTheme.titleMedium?.copyWith(color: theme.colorScheme.primary, letterSpacing: 0.5)",
        );
        assert_eq!(
            copied,
            vec![
                ("fontSize".to_string(), "'16px'".to_string()),
                ("fontWeight".to_string(), "'600'".to_string()),
                ("color".to_string(), "'var(--color-primary)'".to_string()),
                ("letterSpacing".to_string(), "0.5".to_string()),
            ]
        );

        let box_copied = parse_box_decoration_styles(
            "BoxDecoration(color: const Color(0xFFF8FAFC), borderRadius: BorderRadius.circular(12)).copyWith(color: const Color(0xFFEEF2FF))",
        );
        assert!(box_copied.contains(&("backgroundColor".to_string(), "'#eef2ff'".to_string())));
        assert!(box_copied.contains(&("borderRadius".to_string(), "12".to_string())));
    }

    #[test]
    fn dashed_border_all_lowers_to_a_dashed_css_border() {
        let fixed = parse_box_decoration_styles(
            "BoxDecoration(border: DashedBorder.all(color: const Color(0xFF94A3B8), width: 2))",
        );
        assert!(
            fixed.contains(&("border".to_string(), "'2px dashed #94a3b8'".to_string())),
            "{fixed:?}"
        );
        let themed = parse_box_decoration_styles(
            "BoxDecoration(border: DashedBorder.all(color: theme.colorScheme.outlineVariant))",
        );
        assert!(
            themed
                .contains(&("border".to_string(), "'1px dashed var(--color-border)'".to_string())),
            "{themed:?}"
        );
        let dynamic = parse_box_decoration_styles(
            "BoxDecoration(border: DashedBorder.all(color: active ? Colors.red : Colors.grey))",
        );
        assert!(
            dynamic.contains(&("borderStyle".to_string(), "'dashed'".to_string())),
            "{dynamic:?}"
        );
        let solid = parse_box_decoration_styles("BoxDecoration(border: Border.all(width: 1))");
        assert!(
            solid.contains(&("border".to_string(), "'1px solid var(--color-border)'".to_string())),
            "{solid:?}"
        );
    }
}
