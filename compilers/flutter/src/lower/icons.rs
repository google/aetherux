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

//! Lowers Flutter `Icon(Icons.<name>, size: S, color: C, semanticLabel: L)`
//! widgets directly into crisp 24x24 Material `<svg>` vector path nodes.

use crate::ast::WidgetNode;
use crate::expr::lower_dart_expr;
use crate::lower::state_class::SetterContext;
use crate::lower::widgets::format_element_attrs;
use crate::lower::wrapper_fold::{normalize_dimension, FoldedWrapperProps};
use crate::workspace::DartWorkspace;

/// Returns `true` if `Icons.<icon_member>` / `Symbols.<icon_member>` draws on every platform:
/// it lowers to one of the Material SVG paths below, it names an entry of the shared icon
/// catalog (`aether_common::icons`, `core/styles/icons.json`), or it names a glyph in the
/// Material Symbols variable font (`material:<name>`).
pub fn is_known_material_icon(icon_member: &str) -> bool {
    material_icon_svg_path(icon_member).is_some()
        || catalog_icon(icon_member).is_some()
        || material_symbol_icon(icon_member).is_some()
}

/// The shared-catalog icon `Icons.<icon_member>` names, as `(semantic name, implies outline)`,
/// for a member with no SVG path below (`Icons.videocam`).
fn catalog_icon(icon_member: &str) -> Option<(&'static str, bool)> {
    let clean =
        icon_member.trim().trim_start_matches("Icons.").trim_start_matches("Symbols.").trim();
    aether_common::icons::find_identifier(clean).map(|m| (m.name, m.implies_outline))
}

/// Resolves a non-catalog `Icons.<member>` / `Symbols.<member>` identifier against the Material
/// Symbols variable font, returning `(material_name, implies_outline)`.
pub fn material_symbol_icon(icon_member: &str) -> Option<(String, bool)> {
    let is_symbols_ns = icon_member.trim().starts_with("Symbols.");
    let clean =
        icon_member.trim().trim_start_matches("Icons.").trim_start_matches("Symbols.").trim();
    if aether_material_icons::is_material_symbol(clean) {
        return Some((clean.to_string(), is_symbols_ns));
    }
    for (suffix, implies_outline) in
        [("_outlined", true), ("_rounded", false), ("_sharp", false), ("_twotone", false)]
    {
        if let Some(stem) = clean.strip_suffix(suffix) {
            if aether_material_icons::is_material_symbol(stem) {
                return Some((stem.to_string(), implies_outline || is_symbols_ns));
            }
        }
    }
    None
}

/// Resolves an `AssetImage('icons/brand_mark.svg')` or `'icons/brand_mark.svg'` path string
/// against declared `icons.custom` entries.
pub fn resolve_custom_asset_icon(
    raw_expr: &str,
    icons_config: &aether_common::icons_config::IconsConfig,
) -> Option<String> {
    let trimmed = raw_expr.trim().trim_start_matches("const ").trim();
    let inner = trimmed
        .strip_prefix("AssetImage(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(trimmed)
        .trim();
    let unquoted = inner
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .or_else(|| inner.strip_prefix('"').and_then(|s| s.strip_suffix('"')))?
        .trim()
        .trim_start_matches('/');
    if let Some((canon, _)) = icons_config.resolve_custom_icon(unquoted) {
        return Some(canon.to_string());
    }
    for (k, entry) in &icons_config.custom.entries {
        if entry.src.trim_start_matches('/') == unquoted {
            return Some(k.clone());
        }
    }
    if unquoted.to_ascii_lowercase().ends_with(".svg") {
        if let Some(stem) = std::path::Path::new(unquoted).file_stem().and_then(|s| s.to_str()) {
            if let Some((canon, _)) = icons_config.resolve_custom_icon(stem) {
                return Some(canon.to_string());
            }
        }
    }
    None
}

/// Lowers `SvgPicture.asset('icons/brand_mark.svg', width: 24, height: 24)` (`SvgImage.asset`)
/// to `<Icon name="brand_mark" ... />` when the asset path matches a declared `icons.custom` entry.
pub fn try_lower_custom_svg_asset_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> Option<String> {
    let first = node.positional_args.first()?.as_str();
    let custom_name = resolve_custom_asset_icon(first, &ws.icons_config)?;
    let pad = "  ".repeat(indent);
    let size_raw = node
        .named_args
        .get("width")
        .or_else(|| node.named_args.get("height"))
        .map(|s| s.as_str())
        .unwrap_or("24");
    let size_dim = normalize_dimension(size_raw);
    let size_attr = format_svg_dim_attr(&size_dim);
    let mut aria_attrs = String::new();
    if let Some(sem) = node.named_args.get("semanticLabel") {
        let st = sem.as_str().trim();
        if sem.is_null() {
            aria_attrs.push_str(" aria-hidden=\"true\"");
        } else if (st.starts_with('\'') && st.ends_with('\''))
            || (st.starts_with('"') && st.ends_with('"'))
        {
            aria_attrs.push_str(&format!(" aria-label=\"{}\"", &st[1..st.len() - 1]));
        } else {
            aria_attrs.push_str(&format!(" aria-label={{{}}}", crate::expr::lower_dart_code(sem)));
        }
    } else if folded.a11y_label.is_none() {
        aria_attrs.push_str(" aria-hidden=\"true\"");
    }
    let base_attrs = format_element_attrs(folded, ws, setter_ctx);
    Some(format!("{pad}<Icon name=\"{custom_name}\" size={size_attr}{aria_attrs}{base_attrs} />"))
}

/// Resolves a Material `Icons.<member>` identifier to a 24x24 SVG `<path d="...">` string.
pub fn material_icon_svg_path(raw_member: &str) -> Option<&'static str> {
    let clean = raw_member.trim().trim_start_matches("Icons.").trim();
    if let Some(exact) = lookup_exact_icon_path(clean) {
        return Some(exact);
    }
    for suffix in [
        "_outlined",
        "_rounded",
        "_sharp",
        "_twotone",
        "_alt",
        "_alt_outlined",
        "_alt_rounded",
        "_alt_sharp",
    ] {
        if let Some(stem) = clean.strip_suffix(suffix) {
            if let Some(p) = lookup_exact_icon_path(stem) {
                return Some(p);
            }
        }
    }
    for prefix in ["rounded_", "sharp_", "twotone_", "outlined_"] {
        if let Some(stem) = clean.strip_prefix(prefix) {
            if let Some(p) = lookup_exact_icon_path(stem) {
                return Some(p);
            }
        }
    }
    None
}

/// Lowers an `Icon(...)` `WidgetNode` (with folded wrapper props) into an `<svg>` element.
pub fn lower_icon_widget_to_tsx(
    node: &WidgetNode,
    folded: &mut FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);

    let size_raw = node.named_args.get("size").map(|s| s.as_str()).unwrap_or("24");
    let size_dim = normalize_dimension(size_raw);
    if folded.get_style("width").is_none() {
        folded.set_style("width", size_dim.clone());
    }
    if folded.get_style("height").is_none() {
        folded.set_style("height", size_dim.clone());
    }
    if folded.get_style("flexShrink").is_none() {
        folded.set_style("flexShrink", "0");
    }
    if node.named_args.get("matchTextDirection").is_some_and(crate::syntax::DartCode::is_true)
        && !folded.class_names.iter().any(|c| c == "rtl:-scale-x-100")
    {
        folded.class_names.push("rtl:-scale-x-100".to_string());
    }

    let size_attr = format_svg_dim_attr(&size_dim);
    let fill_attr = match node.named_args.get("color") {
        Some(c) => {
            if let Some(fc) = crate::expr::const_fold::fold_dart_color_code(c) {
                format!("fill=\"{fc}\"")
            } else {
                format!("fill={{{}}}", crate::expr::lower_dart_code(c))
            }
        }
        None => "fill=\"#0f172a\"".to_string(),
    };

    let mut aria_attrs = String::new();
    if let Some(sem) = node.named_args.get("semanticLabel") {
        let st = sem.as_str().trim();
        if sem.is_null() {
            aria_attrs.push_str(" aria-hidden=\"true\"");
        } else if (st.starts_with('\'') && st.ends_with('\''))
            || (st.starts_with('"') && st.ends_with('"'))
        {
            let inner = &st[1..st.len() - 1];
            aria_attrs.push_str(&format!(" aria-label=\"{inner}\""));
        } else {
            aria_attrs.push_str(&format!(" aria-label={{{}}}", crate::expr::lower_dart_code(sem)));
        }
    } else if folded.a11y_label.is_none() {
        aria_attrs.push_str(" aria-hidden=\"true\"");
    }

    let raw_icon_arg = node.positional_args.first().map(|s| s.as_str()).unwrap_or("Icons.circle");
    let explicit_fill_attr = node.named_args.get("fill").and_then(|fv| {
        let f = fv.as_str().trim();
        if f == "0.0" || f.ends_with(".Outline") || f.ends_with(".outline") {
            Some(" fill=\"outline\"")
        } else if f == "1.0" || f.ends_with(".Filled") || f.ends_with(".filled") {
            Some(" fill=\"filled\"")
        } else {
            None
        }
    });
    if let Some(w_val) = node.named_args.get("weight") {
        if folded.get_style("fontWeight").is_none() {
            let wt = w_val.as_str().trim().trim_end_matches(".0");
            if wt.chars().all(|c| c.is_ascii_digit()) {
                folded.set_style("fontWeight", wt.to_string());
            }
        }
    }

    // 1. Custom SVG icon via `ImageIcon(AssetImage('icons/brand_mark.svg'))` or
    //    `Icon(AssetImage(...))`
    if let Some(custom_name) = resolve_custom_asset_icon(raw_icon_arg, &ws.icons_config) {
        let tint_attr = if node.named_args.contains_key("color") {
            format!(" {}", fill_attr.replacen("fill", "tint", 1))
        } else {
            String::new()
        };
        let base_attrs = format_element_attrs(folded, ws, setter_ctx);
        return format!(
            "{pad}<Icon name=\"{custom_name}\" size={size_attr}{tint_attr}{aria_attrs}{base_attrs} />"
        );
    }

    // 2. Static string literal `Icon('material:...')` / `Icon('brand_mark')` / `Icon('settings')`
    let trimmed_arg = raw_icon_arg.trim();
    if (trimmed_arg.starts_with('\'') && trimmed_arg.ends_with('\'') && trimmed_arg.len() >= 2)
        || (trimmed_arg.starts_with('"') && trimmed_arg.ends_with('"') && trimmed_arg.len() >= 2)
    {
        let inner_lit = &trimmed_arg[1..trimmed_arg.len() - 1];
        if !inner_lit.contains('$') {
            let tint_attr = fill_attr.replacen("fill", "tint", 1);
            let fl = explicit_fill_attr.unwrap_or("");
            let base_attrs = format_element_attrs(folded, ws, setter_ctx);
            return format!(
                "{pad}<Icon name=\"{inner_lit}\" size={size_attr} {tint_attr}{fl}{aria_attrs}{base_attrs} />"
            );
        }
    }

    let is_symbols_expr = trimmed_arg.starts_with("Symbols.");
    if is_symbols_expr || try_resolve_static_icon_expr(raw_icon_arg).is_none() {
        if let Some((name, implies_outline)) =
            static_icon_member(raw_icon_arg).and_then(catalog_icon)
        {
            // A catalog icon without an SVG path here: an Aether `<Icon>`, which every client
            // draws from its own glyph set (SF Symbols on iOS, Material elsewhere).
            let tint_attr = fill_attr.replacen("fill", "tint", 1);
            let outline_attr =
                explicit_fill_attr.unwrap_or(if implies_outline || is_symbols_expr {
                    " fill=\"outline\""
                } else {
                    ""
                });
            let base_attrs = format_element_attrs(folded, ws, setter_ctx);
            return format!(
                "{pad}<Icon name=\"{name}\" size={size_attr} {tint_attr}{outline_attr}{aria_attrs}{base_attrs} />"
            );
        }
        if let Some((mat_name, implies_outline)) = static_icon_member(raw_icon_arg)
            .and_then(|m| material_symbol_icon(if is_symbols_expr { trimmed_arg } else { m }))
        {
            let tint_attr = fill_attr.replacen("fill", "tint", 1);
            let outline_attr = explicit_fill_attr.unwrap_or(if implies_outline {
                " fill=\"outline\""
            } else {
                ""
            });
            let base_attrs = format_element_attrs(folded, ws, setter_ctx);
            return format!(
                "{pad}<Icon name=\"material:{mat_name}\" size={size_attr} {tint_attr}{outline_attr}{aria_attrs}{base_attrs} />"
            );
        }
    }
    // A conditional between catalog / Material Symbol icons (`selected ? Icons.videocam :
    // Icons.add`) where at least one has no inline SVG path here: an `<Icon>` whose name follows
    // the condition.
    let members = icon_members(raw_icon_arg);
    if !members.is_empty()
        && !trimmed_arg.contains('[')
        && !trimmed_arg.contains("??")
        && members.iter().all(|m| catalog_icon(m).is_some() || material_symbol_icon(m).is_some())
        && members.iter().any(|m| material_icon_svg_path(m).is_none())
    {
        let name_expr = rewrite_icon_members(raw_icon_arg.trim(), |m| {
            if aether_common::icons::table().find(m).is_some() {
                format!("'{m}'")
            } else if let Some((cat_name, _)) = catalog_icon(m) {
                format!("'{cat_name}'")
            } else if let Some((mat, _)) = material_symbol_icon(m) {
                format!("'material:{mat}'")
            } else {
                format!("'{m}'")
            }
        });
        let tint_attr = fill_attr.replacen("fill", "tint", 1);
        let base_attrs = format_element_attrs(folded, ws, setter_ctx);
        return format!(
            "{pad}<Icon name={{{}}} size={size_attr} {tint_attr}{aria_attrs}{base_attrs} />",
            lower_dart_expr(&name_expr)
        );
    }
    // Dynamic string-typed icon expression (`String _icon = ...; Icon(_icon)` or string
    // interpolation): lower to `<Icon name={expr} ... />` so JSX `finish_icon_name` checks finite
    // literal branches and emits `AE1103` on unbounded runtime string expressions (leaving
    // `IconData` fields/maps on the `<svg><path d={...}/></svg>` path).
    if members.is_empty()
        && try_resolve_static_icon_expr(raw_icon_arg).is_none()
        && expr_is_string_icon_expr(trimmed_arg, setter_ctx)
    {
        let tint_attr = fill_attr.replacen("fill", "tint", 1);
        let fl = explicit_fill_attr.unwrap_or("");
        let base_attrs = format_element_attrs(folded, ws, setter_ctx);
        return format!(
            "{pad}<Icon name={{{}}} size={size_attr} {tint_attr}{fl}{aria_attrs}{base_attrs} />",
            lower_dart_expr(trimmed_arg)
        );
    }
    let d_attr = resolve_icon_d_attr(raw_icon_arg);
    let base_attrs = format_element_attrs(folded, ws, setter_ctx);

    format!(
        "{pad}<svg viewBox=\"0 0 24 24\" width={size_attr} height={size_attr}{aria_attrs}{base_attrs}>\n{pad}  <path {d_attr} {fill_attr} />\n{pad}</svg>"
    )
}

fn format_svg_dim_attr(size_dim: &str) -> String {
    let trimmed = size_dim.trim();
    if trimmed.chars().all(|c| c.is_ascii_digit() || c == '.') {
        format!("{{{trimmed}}}")
    } else {
        format!("{{{trimmed}}}")
    }
}

fn resolve_icon_d_attr(raw_expr: &str) -> String {
    let trimmed = raw_expr.trim();
    if let Some(path_d) = try_resolve_static_icon_expr(trimmed) {
        return format!("d=\"{path_d}\"");
    }
    let lowered_expr = rewrite_icons_in_expr(trimmed);
    format!("d={{{}}}", lower_dart_expr(&lowered_expr))
}

fn try_resolve_static_icon_expr(expr: &str) -> Option<&'static str> {
    static_icon_member(expr).and_then(material_icon_svg_path)
}

/// The member a static icon expression names: `Icons.add` or a string literal is `add`; `None`
/// for a conditional or any other dynamic expression.
fn static_icon_member(expr: &str) -> Option<&str> {
    let clean = expr.trim().trim_matches('(').trim_matches(')').trim();
    if clean.contains('?') || clean.contains(':') {
        return None;
    }
    clean
        .strip_prefix("Icons.")
        .or_else(|| clean.strip_prefix("Symbols."))
        .or_else(|| clean.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .or_else(|| clean.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
}

pub fn any_material_svg_path(raw_member: &str) -> Option<String> {
    if let Some(static_d) = material_icon_svg_path(raw_member) {
        return Some(static_d.to_string());
    }
    if let Some((cat_name, implies_outline)) = catalog_icon(raw_member) {
        if let Some((_, entry)) = aether_common::icons::table().lookup(cat_name) {
            if let Some(static_d) = material_icon_svg_path(&entry.material) {
                return Some(static_d.to_string());
            }
            if let Ok(drawn) = aether_material_icons::draw_material_symbol_path(
                &entry.material,
                aether_material_icons::MaterialSymbolsFamily::Outlined,
                !implies_outline,
                400,
                0,
            ) {
                return Some(drawn);
            }
        }
    }
    if let Some((mat_name, implies_outline)) = material_symbol_icon(raw_member) {
        if let Ok(drawn) = aether_material_icons::draw_material_symbol_path(
            &mat_name,
            aether_material_icons::MaterialSymbolsFamily::Outlined,
            !implies_outline,
            400,
            0,
        ) {
            return Some(drawn);
        }
    }
    None
}

fn expr_is_string_icon_expr(expr: &str, setter_ctx: &SetterContext) -> bool {
    let clean = expr.trim().trim_start_matches("widget.").trim();
    if clean.contains('\'') || clean.contains('"') {
        return true;
    }
    let root_ident: String =
        clean.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if let Some(ty) = setter_ctx.field_types.get(&root_ident) {
        if ty.contains("IconData") {
            return false;
        }
        if ty.contains("String") {
            return true;
        }
    }
    false
}

fn rewrite_icons_in_expr(expr: &str) -> String {
    rewrite_icon_members(expr, |member| {
        let d = any_material_svg_path(member).unwrap_or_else(|| FALLBACK_CIRCLE_PATH.to_string());
        format!("'{d}'")
    })
}

/// Every `Icons.<member>` an expression reads (`c ? Icons.videocam : Icons.add` reads
/// `videocam` and `add`), in order.
pub fn icon_members(expr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for_each_icon_member(expr, |_, _, member| out.push(member));
    out
}

/// `expr` with each `Icons.<member>` replaced by `replace(member)`.
fn rewrite_icon_members(expr: &str, replace: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(expr.len() + 64);
    let mut last = 0usize;
    for_each_icon_member(expr, |start, end, member| {
        out.push_str(&expr[last..start]);
        out.push_str(&replace(member));
        last = end;
    });
    out.push_str(&expr[last..]);
    out
}

/// Calls `f(start, end, member)` for each `Icons.<member>` or `Symbols.<member>` in `expr`,
/// where `start..end` is the byte range of the whole reference.
fn for_each_icon_member<'e>(expr: &'e str, mut f: impl FnMut(usize, usize, &'e str)) {
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    while i < expr.len() {
        let next_icons = expr[i..].find("Icons.").map(|o| (i + o, "Icons."));
        let next_symbols = expr[i..].find("Symbols.").map(|o| (i + o, "Symbols."));
        let Some((start, prefix)) = (match (next_icons, next_symbols) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        }) else {
            break;
        };
        let ident_before =
            start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
        let member_start = start + prefix.len();
        let mut end = member_start;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        if !ident_before && end > member_start {
            f(start, end, &expr[member_start..end]);
        }
        i = end.max(start + 1);
    }
}

const FALLBACK_CIRCLE_PATH: &str =
    "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2z";

fn lookup_exact_icon_path(name: &str) -> Option<&'static str> {
    let p = match name {
        // Navigation & arrows
        "arrow_back" | "back" => "M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z",
        "arrow_back_ios" | "arrow_back_ios_new" => {
            "M17.77 3.77L16 2 6 12l10 10 1.77-1.77L9.54 12z"
        }
        "arrow_forward" => "M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z",
        "arrow_forward_ios" => "M6.23 20.23L8 22l10-10L8 2 6.23 3.77 14.46 12z",
        "arrow_upward" => "M4 12l1.41 1.41L11 7.83V20h2V7.83l5.58 5.59L20 12l-8-8-8 8z",
        "arrow_downward" => "M20 12l-1.41-1.41L13 16.17V4h-2v12.17l-5.58-5.59L4 12l8 8 8-8z",
        "arrow_drop_down" => "M7 10l5 5 5-5z",
        "arrow_drop_up" => "M7 14l5-5 5 5z",
        "arrow_right" => "M10 17l5-5-5-5v10z",
        "arrow_left" => "M14 7l-5 5 5 5V7z",
        "chevron_left" | "navigate_before" => "M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z",
        "chevron_right" | "navigate_next" => "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z",
        "expand_more" | "keyboard_arrow_down" => {
            "M16.59 8.59L12 13.17 7.41 8.59 6 10l6 6 6-6z"
        }
        "expand_less" | "keyboard_arrow_up" => "M12 8l-6 6 1.41 1.41L12 10.83l4.59 4.58L18 14z",
        "keyboard_arrow_left" => "M15.41 16.59L10.83 12l4.58-4.59L14 6l-6 6 6 6 1.41-1.41z",
        "keyboard_arrow_right" => "M8.59 16.59L13.17 12 8.59 7.41 10 6l6 6-6 6-1.41-1.41z",
        "unfold_more" => {
            "M12 5.83L15.17 9l1.41-1.41L12 3 7.41 7.59 8.83 9 12 5.83zm0 12.34L8.83 15l-1.41 1.41L12 21l4.59-4.59L15.17 15 12 18.17z"
        }
        "close" | "clear" => {
            "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"
        }
        "menu" => "M3 18h18v-2H3v2zm0-5h18v-2H3v2zm0-7v2h18V6H3z",
        "more_vert" => {
            "M12 8c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm0 2c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0 6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z"
        }
        "more_horiz" => {
            "M6 10c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm12 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm-6 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z"
        }
        "drag_handle" => "M20 9H4v2h16V9zM4 15h16v-2H4v2z",
        "drag_indicator" => {
            "M11 18c0 1.1-.9 2-2 2s-2-.9-2-2 .9-2 2-2 2 .9 2 2zm-2-8c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0-6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm6 4c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm0 2c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0 6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z"
        }
        "open_in_new" | "launch" => {
            "M19 19H5V5h7V3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2v-7h-2v7zM14 3v2h3.59l-9.83 9.83 1.41 1.41L19 6.41V10h2V3h-7z"
        }
        "fullscreen" => {
            "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z"
        }
        "fullscreen_exit" => {
            "M5 16h3v3h2v-5H5v2zm3-8H5v2h5V5H8v3zm6 11h2v-3h3v-2h-5v5zm2-11V5h-2v5h5V8h-3z"
        }

        // Common actions & editing
        "add" => "M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z",
        "add_circle" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm5 11h-4v4h-2v-4H7v-2h4V7h2v4h4v2z"
        }
        "add_circle_outline" => {
            "M13 7h-2v4H7v2h4v4h2v-4h4v-2h-4V7zm-1-5C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"
        }
        "remove" => "M19 13H5v-2h14v2z",
        "remove_circle" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm5 11H7v-2h10v2z"
        }
        "remove_circle_outline" => {
            "M7 11v2h10v-2H7zm5-9C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"
        }
        "check" | "done" => "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
        "done_all" => {
            "M18 7l-1.41-1.41-6.34 6.34 1.41 1.41L18 7zm4.24-1.41L11.66 16.17 7.48 12l-1.41 1.41L11.66 19l12-12-1.42-1.41zM.41 13.41L6 19l1.41-1.41L1.83 12 .41 13.41z"
        }
        "check_circle" | "verified" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-2 15l-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z"
        }
        "check_circle_outline" => {
            "M16.59 7.58L10 14.17l-3.59-3.58L5 12l5 5 8-8zM12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8z"
        }
        "cancel" => {
            "M12 2C6.47 2 2 6.47 2 12s4.47 10 10 10 10-4.47 10-10S17.53 2 12 2zm5 13.59L15.59 17 12 13.41 8.41 17 7 15.59 10.59 12 7 8.41 8.41 7 12 10.59 15.59 7 17 8.41 13.41 12 17 15.59z"
        }
        "check_box" => {
            "M19 3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.11 0 2-.9 2-2V5c0-1.1-.89-2-2-2zm-9 14l-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z"
        }
        "check_box_outline_blank" => {
            "M19 5v14H5V5h14m0-2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2z"
        }
        "radio_button_checked" => {
            "M12 7c-2.76 0-5 2.24-5 5s2.24 5 5 5 5-2.24 5-5-2.24-5-5-5zm0-5C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8z"
        }
        "radio_button_unchecked" | "radio_button_off" | "circle_outlined" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8z"
        }
        "circle" | "lens" => FALLBACK_CIRCLE_PATH,
        "delete" => {
            "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z"
        }
        "delete_outline" => {
            "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM8 9h8v10H8V9zm7.5-5l-1-1h-5l-1 1H5v2h14V4z"
        }
        "edit" | "create" => {
            "M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04c.39-.39.39-1.02 0-1.41l-2.34-2.34a.9959.9959 0 00-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z"
        }
        "search" => {
            "M15.5 14h-.79l-.28-.27A6.471 6.471 0 0016 9.5 6.5 6.5 0 109.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"
        }
        "settings" => {
            "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58a.49.49 0 00.12-.61l-1.92-3.32a.488.488 0 00-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54a.484.484 0 00-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58a.49.49 0 00-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"
        }
        "tune" | "sliders" => {
            "M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z"
        }
        "filter_list" | "sort" => "M10 18h4v-2h-4v2zM3 6v2h18V6H3zm3 7h12v-2H6v2z",
        "refresh" | "autorenew" => {
            "M17.65 6.35A7.958 7.958 0 0012 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08A5.99 5.99 0 0112 18c-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z"
        }
        "replay" | "undo" => {
            "M12 5V1L7 6l5 5V7c3.31 0 6 2.69 6 6s-2.69 6-6 6-6-2.69-6-6H4c0 4.42 3.58 8 8 8s8-3.58 8-8-3.58-8-8-8z"
        }
        "backspace" | "backspace_outlined" => {
            "M22 3H7c-.69 0-1.23.35-1.59.88L0 12l5.41 8.11c.36.53.9.89 1.59.89h15c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-3 12.59L17.59 17 14 13.41 10.41 17 9 15.59 12.59 12 9 8.41 10.41 7 14 10.59 17.59 7 19 8.41 15.41 12 19 15.59z"
        }
        "copy" | "content_copy" => {
            "M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z"
        }
        "push_pin" => "M16 9V4h1c.55 0 1-.45 1-1s-.45-1-1-1H7c-.55 0-1 .45-1 1s.45 1 1 1h1v5c0 1.66-1.34 3-3 3v2h5.97v7l1 1 1-1v-7H19v-2c-1.66 0-3-1.34-3-3z",

        // Social, engagement & ratings
        "star" | "grade" => {
            "M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z"
        }
        "star_border" | "star_outline" => {
            "M22 9.24l-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z"
        }
        "star_half" => {
            "M22 9.24l-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4V6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z"
        }
        "favorite" => {
            "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z"
        }
        "favorite_border" | "favorite_outline" => {
            "M16.5 3c-1.74 0-3.41.81-4.5 2.09C10.91 3.81 9.24 3 7.5 3 4.42 3 2 5.42 2 8.5c0 3.78 3.4 6.86 8.55 11.54L12 21.35l1.45-1.32C18.6 15.36 22 12.28 22 8.5 22 5.42 19.58 3 16.5 3zm-4.4 15.55l-.1.1-.1-.1C7.14 14.24 4 11.39 4 8.5 4 6.5 5.5 5 7.5 5c1.54 0 3.04.99 3.57 2.36h1.87C13.46 5.99 14.96 5 16.5 5c2 0 3.5 1.5 3.5 3.5 0 2.89-3.14 5.74-7.9 10.05z"
        }
        "thumb_up" | "thumb_up_alt" => {
            "M1 21h4V9H1v12zm22-11c0-1.1-.9-2-2-2h-6.31l.95-4.57.03-.32c0-.41-.17-.79-.44-1.06L14.17 1 7.59 7.59C7.22 7.95 7 8.45 7 9v10c0 1.1.9 2 2 2h9c.83 0 1.54-.5 1.84-1.22l3.02-7.05c.09-.23.14-.47.14-.73v-2z"
        }
        "thumb_up_outlined" | "thumb_up_off_alt" => {
            "M9 21h9c.83 0 1.54-.5 1.84-1.22l3.02-7.05c.09-.23.14-.47.14-.73v-2c0-1.1-.9-2-2-2h-6.31l.95-4.57.03-.32c0-.41-.17-.79-.44-1.06L14.17 1 7.58 7.59C7.22 7.95 7 8.45 7 9v10c0 1.1.9 2 2 2zM9 9l4.34-4.34L12 10h9v2l-3 7H9V9zM1 9h4v12H1z"
        }
        "thumb_down" | "thumb_down_alt" => {
            "M15 3H6c-.83 0-1.54.5-1.84 1.22l-3.02 7.05c-.09.23-.14.47-.14.73v2c0 1.1.9 2 2 2h6.31l-.95 4.57-.03.32c0 .41.17.79.44 1.06L9.83 23l6.59-6.59c.36-.36.58-.86.58-1.41V5c0-1.1-.9-2-2-2zm4 0v12h4V3h-4z"
        }
        "thumb_down_outlined" | "thumb_down_off_alt" => {
            "M15 3H6c-.83 0-1.54.5-1.84 1.22l-3.02 7.05c-.09.23-.14.47-.14.73v2c0 1.1.9 2 2 2h6.31l-.95 4.57-.03.32c0 .41.17.79.44 1.06L9.83 23l6.58-6.59c.37-.36.59-.86.59-1.41V5c0-1.1-.9-2-2-2zm0 12l-4.34 4.34L12 14H3v-2l3-7h9v10zm4-12h4v12h-4z"
        }
        "bookmark" => "M17 3H7c-1.1 0-1.99.9-1.99 2L5 21l7-3 7 3V5c0-1.1-.9-2-2-2z",
        "bookmark_border" | "bookmark_outline" => {
            "M17 3H7c-1.1 0-1.99.9-1.99 2L5 21l7-3 7 3V5c0-1.1-.9-2-2-2zm0 15l-5-2.18L7 18V5h10v13z"
        }
        "share" => {
            "M18 16.08c-.76 0-1.44.3-1.96.77L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.25.81 2.04.81 1.66 0 3-1.34 3-3s-1.34-3-3-3-3 1.34-3 3c0 .24.04.47.09.7L8.04 9.81C7.5 9.31 6.79 9 6 9c-1.66 0-3 1.34-3 3s1.34 3 3 3c.79 0 1.5-.31 2.04-.81l7.12 4.16c-.05.21-.08.43-.08.65 0 1.61 1.31 2.92 2.92 2.92 1.61 0 2.92-1.31 2.92-2.92s-1.31-2.92-2.92-2.92z"
        }
        "ios_share" => {
            "M16 5l-1.42 1.42-1.59-1.59V16h-1.98V4.83L9.42 6.42 8 5l4-4 4 4zm4 5v11c0 1.1-.9 2-2 2H6c-1.11 0-2-.9-2-2V10c0-1.11.89-2 2-2h3v2H6v11h12V10h-3V8h3c1.1 0 2 .89 2 2z"
        }
        "comment" | "chat_bubble" => {
            "M20 2H4c-1.1 0-2 .9-2 2v18l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2z"
        }
        "chat_bubble_outline" | "mode_comment_outlined" => {
            "M20 2H4c-1.1 0-2 .9-2 2v18l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H6l-2 2V4h16v12z"
        }
        "reply" => "M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1-5-4-10-11-11z",
        "send" => "M2.01 21L23 12 2.01 3 2 10l15 2-15 2z",

        // Media, audio & playlists
        "play_arrow" => "M8 5v14l11-7z",
        "play_circle" | "play_circle_fill" | "play_circle_filled" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-2 14.5v-9l6 4.5-6 4.5z"
        }
        "play_circle_outline" => {
            "M10 16.5l6-4.5-6-4.5v9zM12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"
        }
        "pause" => "M6 19h4V5H6v14zm8-14v14h4V5h-4z",
        "pause_circle" | "pause_circle_filled" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 14H9V8h2v8zm4 0h-2V8h2v8z"
        }
        "pause_circle_outline" => {
            "M9 16h2V8H9v8zm3-14C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm1-4h2V8h-2v8z"
        }
        "stop" => "M6 6h12v12H6z",
        "skip_next" => "M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z",
        "skip_previous" => "M6 6h2v12H6zm3.5 6l8.5 6V6z",
        "fast_forward" => "M4 18l8.5-6L4 6v12zm9-12v12l8.5-6L13 6z",
        "fast_rewind" => "M11 18V6l-8.5 6 8.5 6zm.5-6l8.5 6V6l-8.5 6z",
        "forward_10" | "replay_10" | "speed" => {
            "M20.38 8.57l-1.23 1.85a8 8 0 01-.22 7.58H5.07A8 8 0 0115.58 6.85l1.85-1.23A10 10 0 003.35 19a2 2 0 001.72 1h13.85a2 2 0 001.74-1 10 10 0 00-.27-10.44zm-9.79 6.84a2 2 0 002.83 0l5.66-8.49-8.49 5.66a2 2 0 000 2.83z"
        }
        "volume_up" => {
            "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z"
        }
        "volume_down" => {
            "M18.5 12c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM5 9v6h4l5 5V4L9 9H5z"
        }
        "volume_mute" => "M7 9v6h4l5 5V4l-5 5H7z",
        "volume_off" => {
            "M16.5 12c0-1.77-1.02-3.29-2.5-4.03v2.21l2.45 2.45c.03-.2.05-.41.05-.63zm2.5 0c0 .94-.2 1.82-.54 2.64l1.51 1.51C20.63 14.91 21 13.5 21 12c0-4.28-2.99-7.86-7-8.77v2.06c2.89.86 5 3.54 5 6.71zM4.27 3L3 4.27 7.73 9H3v6h4l5 5v-6.73l4.25 4.25c-.67.52-1.42.93-2.25 1.18v2.06c1.38-.31 2.63-.95 3.69-1.81L19.73 21 21 19.73l-9-9L4.27 3zM12 4L9.91 6.09 12 8.18V4z"
        }
        "music_note" | "audiotrack" => {
            "M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z"
        }
        "playlist_play" => "M3 10h11v2H3v-2zm0-4h11v2H3V6zm0 8h7v2H3v-2zm13-1v8l6-4-6-4z",
        "playlist_add" => {
            "M14 10H3v2h11v-2zm0-4H3v2h11V6zm4 8v-4h-2v4h-4v2h4v4h2v-4h4v-2h-4zM3 16h7v-2H3v2z"
        }
        "playlist_add_check" => {
            "M14 10H3v2h11v-2zm0-4H3v2h11V6zM3 16h7v-2H3v2zm19.5-4.5L17 17l-3.5-3.5 1.41-1.41L17 14.17l4.09-4.09 1.41 1.42z"
        }
        "queue_music" => {
            "M15 6H3v2h12V6zm0 4H3v2h12v-2zM3 16h8v-2H3v2zM17 6v8.18c-.31-.11-.65-.18-1-.18-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3V8h3V6h-5z"
        }
        "shuffle" => {
            "M10.59 9.17L5.41 4 4 5.41l5.17 5.17 1.42-1.41zM14.5 4l2.04 2.04L4 18.59 5.41 20 17.96 7.46 20 9.5V4h-5.5zm.33 9.41l-1.41 1.41 3.13 3.13L14.5 20H20v-5.5l-2.04 2.04-3.13-3.13z"
        }
        "repeat" => "M7 7h10v3l4-4-4-4v3H5v6h2V7zm10 10H7v-3l-4 4 4 4v-3h12v-6h-2v4z",
        "subtitles" | "closed_caption" => {
            "M19 4H5c-1.11 0-2 .9-2 2v12c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm-8 7H9.5v-.5h-2v3h2V13H11v1c0 .55-.45 1-1 1H7c-.55 0-1-.45-1-1v-4c0-.55.45-1 1-1h3c.55 0 1 .45 1 1v1zm7 0h-1.5v-.5h-2v3h2V13H18v1c0 .55-.45 1-1 1h-3c-.55 0-1-.45-1-1v-4c0-.55.45-1 1-1h3c.55 0 1 .45 1 1v1z"
        }
        "mic" => {
            "M12 14c1.66 0 2.99-1.34 2.99-3L15 5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3zm5.3-3c0 3-2.54 5.1-5.3 5.1S6.7 14 6.7 11H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c3.28-.48 6-3.3 6-6.72h-1.7z"
        }
        "mic_off" => {
            "M19 11h-1.7c0 .74-.16 1.43-.43 2.05l1.23 1.23c.56-.98.9-2.09.9-3.28zm-4.02.17c0-.06.02-.11.02-.17V5c0-1.66-1.34-3-3-3S9 3.34 9 5v.18l5.98 5.99zM4.27 3L3 4.27l6.01 6.01V11c0 1.66 1.33 3 2.99 3 .22 0 .44-.03.65-.08l1.66 1.66c-.71.33-1.5.52-2.31.52-2.76 0-5.3-2.1-5.3-5.1H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c.91-.13 1.77-.45 2.54-.9L19.73 21 21 19.73 4.27 3z"
        }

        // Status, alerts & info
        "info" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-6h2v6zm0-8h-2V7h2v2z"
        }
        "info_outline" => {
            "M11 7h2v2h-2zm0 4h2v6h-2zm1-9C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"
        }
        "warning" | "warning_amber" | "report_problem" => {
            "M1 21h22L12 2 1 21zm12-3h-2v-2h2v2zm0-4h-2v-4h2v4z"
        }
        "error" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-2h2v2zm0-4h-2V7h2v6z"
        }
        "error_outline" => {
            "M11 15h2v2h-2zm0-8h2v6h-2zm.99-5C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8z"
        }
        "help" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 17h-2v-2h2v2zm2.07-7.75l-.9.92C13.45 12.9 13 13.5 13 15h-2v-.5c0-1.1.45-2.1 1.17-2.83l1.24-1.26c.37-.36.59-.86.59-1.41 0-1.1-.9-2-2-2s-2 .9-2 2H8c0-2.21 1.79-4 4-4s4 1.79 4 4c0 .88-.36 1.68-.93 2.25z"
        }
        "help_outline" => {
            "M11 18h2v-2h-2v2zm1-16C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm0-14c-2.21 0-4 1.79-4 4h2c0-1.1.9-2 2-2s2 .9 2 2c0 2-3 1.75-3 5h2c0-2.25 3-2.5 3-5 0-2.21-1.79-4-4-4z"
        }
        "bolt" | "flash_on" => "M11 21h-1l1-7H7.5c-.58 0-.57-.32-.38-.66l.07-.12L13 3h1l-1 7h3.5c.49 0 .56.33.47.51l-.07.15L11 21z",

        // User, home, security & commerce
        "home" => "M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z",
        "person" | "account_circle" => {
            "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z"
        }
        "person_outline" => {
            "M12 5.9c1.16 0 2.1.94 2.1 2.1s-.94 2.1-2.1 2.1S9.9 9.16 9.9 8s.94-2.1 2.1-2.1m0 9c2.97 0 6.1 1.46 6.1 2.1v1.1H5.9V17c0-.64 3.13-2.1 6.1-2.1M12 4C9.79 4 8 5.79 8 8s1.79 4 4 4 4-1.79 4-4-1.79-4-4-4zm0 9c-2.67 0-8 1.34-8 4v3h16v-3c0-2.66-5.33-4-8-4z"
        }
        "group" | "people" => {
            "M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z"
        }
        "notifications" => {
            "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z"
        }
        "notifications_none" | "notifications_outlined" => {
            "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.9 2 2 2zm6-6v-5c0-3.07-1.63-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.64 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2zm-2 1H8v-6c0-2.48 1.51-4.5 4-4.5s4 2.02 4 4.5v6z"
        }
        "notifications_off" => {
            "M20 18.69L7.84 6.14 5.27 3.49 4 4.76l2.8 2.8v.01c-.52.99-.8 2.16-.8 3.42v5l-2 2v1h13.73l2 2L21 19.72l-1-1.03zM12 22c1.11 0 2-.89 2-2h-4c0 1.11.89 2 2 2zm6-7.32V11c0-3.08-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68c-.15.03-.29.08-.42.12-.1.03-.2.07-.3.11h-.01c-.01 0-.01 0-.02.01-.23.09-.46.2-.68.31 0 0-.01 0-.01.01L18 14.68z"
        }
        "lock" | "https" => {
            "M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm-6 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zm3.1-9H8.9V6c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2z"
        }
        "lock_open" => {
            "M12 17c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm6-9h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6h1.9c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm0 12H6V10h12v10z"
        }
        "lock_outline" => {
            "M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zM9 6c0-1.66 1.34-3 3-3s3 1.34 3 3v2H9V6zm9 14H6V10h12v10zm-6-3c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2z"
        }
        "public" | "language" => {
            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2v1.93zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39z"
        }
        "visibility" | "remove_red_eye" => {
            "M12 4.5C7 4.5 2.73 7.61 1 12c1.73 4.39 6 7.5 11 7.5s9.27-3.11 11-7.5c-1.73-4.39-6-7.5-11-7.5zM12 17c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5zm0-8c-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3-1.34-3-3-3z"
        }
        "visibility_off" => {
            "M12 7c2.76 0 5 2.24 5 5 0 .65-.13 1.26-.36 1.83l2.92 2.92c1.51-1.26 2.7-2.89 3.43-4.75-1.73-4.39-6-7.5-11-7.5-1.4 0-2.74.25-3.98.7l2.16 2.16C10.74 7.13 11.35 7 12 7zM2 4.27l2.28 2.28.46.46A11.804 11.804 0 001 12c1.73 4.39 6 7.5 11 7.5 1.55 0 3.03-.3 4.38-.84l.42.42L19.73 22 21 20.73 3.27 3 2 4.27zM7.53 9.8l1.55 1.55c-.05.21-.08.43-.08.65 0 1.66 1.34 3 3 3 .22 0 .44-.03.65-.08l1.55 1.55c-.67.33-1.41.53-2.2.53-2.76 0-5-2.24-5-5 0-.79.2-1.53.53-2.2zm4.31-.78l3.15 3.15.02-.16c0-1.66-1.34-3-3-3l-.17.01z"
        }
        "shopping_cart" => {
            "M7 18c-1.1 0-1.99.9-1.99 2S5.9 22 7 22s2-.9 2-2-.9-2-2-2zM1 2v2h2l3.6 7.59-1.35 2.45c-.16.28-.25.61-.25.96 0 1.1.9 2 2 2h12v-2H7.42c-.14 0-.25-.11-.25-.25l.03-.12.9-1.63h7.45c.75 0 1.41-.41 1.75-1.03l3.58-6.49A1.003 1.003 0 0020 4H5.21l-.94-2H1zm16 16c-1.1 0-1.99.9-1.99 2s.89 2 1.99 2 2-.9 2-2-.9-2-2-2z"
        }
        "shopping_bag" => {
            "M18 6h-2c0-2.21-1.79-4-4-4S8 3.79 8 6H6c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-6-2c1.1 0 2 .9 2 2h-4c0-1.1.9-2 2-2zm6 16H6V8h2v2c0 .55.45 1 1 1s1-.45 1-1V8h4v2c0 .55.45 1 1 1s1-.45 1-1V8h2v12z"
        }
        "credit_card" | "payment" => {
            "M20 4H4c-1.11 0-1.99.89-1.99 2L2 18c0 1.11.89 2 2 2h16c1.11 0 2-.89 2-2V6c0-1.11-.89-2-2-2zm0 14H4v-6h16v6zm0-10H4V6h16v2z"
        }
        "local_offer" | "sell" => {
            "M21.41 11.58l-9-9C12.05 2.22 11.55 2 11 2H4c-1.1 0-2 .9-2 2v7c0 .55.22 1.05.59 1.42l9 9c.36.36.86.58 1.41.58.55 0 1.05-.22 1.41-.59l7-7c.37-.36.59-.86.59-1.41 0-.55-.23-1.06-.59-1.42zM5.5 7C4.67 7 4 6.33 4 5.5S4.67 4 5.5 4 7 4.67 7 5.5 6.33 7 5.5 7z"
        }

        // Time, location, files & misc
        "access_time" | "schedule" | "query_builder" => {
            "M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zm.5-13H11v6l5.25 3.15.75-1.23-4.5-2.67z"
        }
        "history" => {
            "M13 3c-4.97 0-9 4.03-9 9H1l3.89 3.89.07.14L9 12H6c0-3.87 3.13-7 7-7s7 3.13 7 7-3.13 7-7 7c-1.93 0-3.68-.79-4.94-2.06l-1.42 1.42A8.954 8.954 0 0013 21c4.97 0 9-4.03 9-9s-4.03-9-9-9zm-1 5v5l4.28 2.54.72-1.21-3.5-2.08V8H12z"
        }
        "calendar_today" | "event" => {
            "M20 3h-1V1h-2v2H7V1H5v2H4c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 18H4V8h16v13z"
        }
        "location_on" | "place" | "room" => {
            "M12 2C8.13 2 5 5.13 5 9c0 5.25 7 13 7 13s7-7.75 7-13c0-3.87-3.13-7-7-7zm0 9.5a2.5 2.5 0 010-5 2.5 2.5 0 010 5z"
        }
        "mail" | "email" => {
            "M20 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 4l-8 5-8-5V6l8 5 8-5v2z"
        }
        "mail_outline" => {
            "M20 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 14H4V8l8 5 8-5v10zm-8-7L4 6h16l-8 5z"
        }
        "phone" | "call" => {
            "M6.62 10.79c1.44 2.83 3.76 5.14 6.59 6.59l2.2-2.2c.27-.27.67-.36 1.02-.24 1.12.37 2.33.57 3.57.57.55 0 1 .45 1 1V20c0 .55-.45 1-1 1-9.39 0-17-7.61-17-17 0-.55.45-1 1-1h3.5c.55 0 1 .45 1 1 0 1.25.2 2.45.57 3.57.11.35.03.74-.25 1.02l-2.2 2.2z"
        }
        "camera_alt" | "photo_camera" => {
            "M12 12m-3.2 0a3.2 3.2 0 106.4 0 3.2 3.2 0 10-6.4 0M9 2L7.17 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2h-3.17L15 2H9zm3 15c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5z"
        }
        "image" | "photo" => {
            "M21 19V5c0-1.1-.9-2-2-2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2zM8.5 13.5l2.5 3.01L14.5 12l4.5 6H5l3.5-4.5z"
        }
        "folder" | "inbox" | "all_inbox" | "archive" | "inventory" | "inventory_2" => {
            "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z"
        }
        "assignment" | "checklist" | "task" => {
            "M19 3h-4.18C14.4 1.84 13.3 1 12 1c-1.3 0-2.4.84-2.82 2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-7 0c.55 0 1 .45 1 1s-.45 1-1 1-1-.45-1-1 .45-1 1-1zm2 14H7v-2h7v2zm3-4H7v-2h10v2zm0-4H7V7h10v2z"
        }
        "download" | "file_download" => "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z",
        "upload" | "file_upload" => "M9 16h6v-6h4l-7-7-7 7h4zm-4 2h14v2H5z",
        "trending_up" => "M16 6l2.29 2.29-4.88 4.88-4-4L2 16.59 3.41 18l6-6 4 4 6.3-6.29L22 12V6z",
        "trending_down" => {
            "M16 18l2.29-2.29-4.88-4.88-4 4L2 7.41 3.41 6l6 6 4-4 6.3 6.29L22 12v6z"
        }
        "bar_chart" | "leaderboard" => "M5 9.2h3V19H5zM10.6 5h2.8v14h-2.8zm5.6 8H19v6h-2.8z",
        "wb_sunny" | "light_mode" | "wb_twilight" => {
            "M6.76 4.84l-1.8-1.79-1.41 1.41 1.79 1.79 1.42-1.41zM4 10.5H1v2h3v-2zm9-9.95h-2V3.5h2V.55zm7.45 3.91l-1.41-1.41-1.79 1.79 1.41 1.41 1.79-1.79zm-3.21 13.7l1.79 1.8 1.41-1.41-1.8-1.79-1.4 1.4zM20 10.5v2h3v-2h-3zm-8-5c-3.31 0-6 2.69-6 6s2.69 6 6 6 6-2.69 6-6-2.69-6-6-6zm-1 16.95h2V19.5h-2v2.95zm-7.45-3.91l1.41 1.41 1.79-1.8-1.41-1.41-1.79 1.8z"
        }
        "flag" | "outlined_flag" => "M14.4 6L14 4H5v17h2v-7h5.6l.4 2h7V6z",
        "keyboard" => {
            "M20 5H4c-1.1 0-1.99.9-1.99 2L2 17c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm-9 3h2v2h-2V8zm0 3h2v2h-2v-2zM8 8h2v2H8V8zm0 3h2v2H8v-2zm-1 2H5v-2h2v2zm0-3H5V8h2v2zm9 7H8v-2h8v2zm0-4h-2v-2h2v2zm0-3h-2V8h2v2zm3 3h-2v-2h2v2zm0-3h-2V8h2v2z"
        }
        "ev_station" => {
            "M19.77 7.23l.01-.01-3.72-3.72L15 4.56l2.11 2.11c-.94.36-1.61 1.26-1.61 2.33 0 1.38 1.12 2.5 2.5 2.5.36 0 .69-.08 1-.21v7.21c0 .55-.45 1-1 1s-1-.45-1-1V14c0-1.1-.9-2-2-2h-1V5c0-1.1-.9-2-2-2H6c-1.1 0-2 .9-2 2v16h10v-7.5h1.5v5a2.5 2.5 0 005 0V9c0-.69-.28-1.32-.73-1.77zM18 10c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1zM8 18v-4.5H6L10 6v5h2l-4 7z"
        }
        "dark_mode" | "nights_stay" | "brightness_2" => {
            "M12 3a9 9 0 109 9c0-.46-.04-.92-.1-1.36a5.389 5.389 0 01-4.4 2.26 5.403 5.403 0 01-3.14-9.8c-.44-.06-.9-.1-1.36-.1z"
        }
        "calculate" => {
            "M19 3H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-5.97 4.06L14.09 6l1.41 1.41L16.91 6l1.06 1.06-1.41 1.41 1.41 1.41-1.06 1.06-1.41-1.4-1.41 1.41-1.06-1.06 1.41-1.41-1.41-1.42zm-6.78.66h5v1.5h-5v-1.5zM11.5 16h-2v2H8v-2H6v-1.5h2v-2h1.5v2h2V16zm6.5 1.25h-5v-1.5h5v1.5zm0-2.5h-5v-1.5h5v1.5z"
        }
        "code" => {
            "M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z"
        }
        "wifi" => {
            "M1 9l2 2c4.97-4.97 13.03-4.97 18 0l2-2C16.93 2.93 7.08 2.93 1 9zm8 8l3 3 3-3a4.237 4.237 0 00-6 0zm-4-4l2 2a7.074 7.074 0 0110 0l2-2C15.14 9.14 8.87 9.14 5 13z"
        }
        "auto_awesome" | "sparkles" => {
            "M19 9l1.25-2.75L23 5l-2.75-1.25L19 1l-1.25 2.75L15 5l2.75 1.25L19 9zm-7.5.5L9 4 6.5 9.5 1 12l5.5 2.5L9 20l2.5-5.5L17 12l-5.5-2.5zM19 15l-1.25 2.75L15 19l2.75 1.25L19 23l1.25-2.75L23 19l-2.75-1.25L19 15z"
        }
        "account_balance_wallet" | "wallet" => {
            "M21 18v1c0 1.1-.9 2-2 2H5c-1.11 0-2-.9-2-2V5c0-1.1.89-2 2-2h14c1.1 0 2 .9 2 2v1h-9c-1.11 0-2 .9-2 2v8c0 1.1.89 2 2 2h9zm-9-2h10V8H12v8zm4-2.5c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"
        }
        "analytics" | "insights" | "auto_graph" | "show_chart" => {
            "M3.5 18.49l6-6.01 4 4L22 6.92l-1.41-1.41-7.09 7.97-4-4L2 16.99z"
        }
        "book" | "menu_book" => {
            "M18 2H6c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 4h5v8l-2.5-1.5L6 12V4z"
        }
        "cloud" | "cloud_circle" => {
            "M19.35 10.04C18.67 6.59 15.64 4 12 4 9.11 4 6.6 5.64 5.35 8.04 2.34 8.36 0 10.91 0 14c0 3.31 2.69 6 6 6h13c2.76 0 5-2.24 5-5 0-2.64-2.05-4.78-4.65-4.96z"
        }
        "dangerous" | "gpp_bad" => {
            "M15.73 3H8.27L3 8.27v7.46L8.27 21h7.46L21 15.73V8.27L15.73 3zM17 15.74L15.74 17 12 13.26 8.26 17 7 15.74 10.74 12 7 8.26 8.26 7 12 10.74 15.74 7 17 8.26 13.26 12 17 15.74z"
        }
        "dashboard" | "view_kanban" => {
            "M3 13h8V3H3v10zm0 8h8v-6H3v6zm10 0h8V11h-8v10zm0-18v6h8V3h-8z"
        }
        "directions_car" | "electric_car" => {
            "M18.92 6.01C18.72 5.42 18.16 5 17.5 5h-11c-.66 0-1.21.42-1.42 1.01L3 12v8c0 .55.45 1 1 1h1c.55 0 1-.45 1-1v-1h12v1c0 .55.45 1 1 1h1c.55 0 1-.45 1-1v-8l-2.08-5.99zM6.5 16c-.83 0-1.5-.67-1.5-1.5S5.67 13 6.5 13s1.5.67 1.5 1.5S7.33 16 6.5 16zm11 0c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5zM5 11l1.5-4.5h11L19 11H5z"
        }
        "dns" | "storage" => {
            "M20 13H4c-.55 0-1 .45-1 1v6c0 .55.45 1 1 1h16c.55 0 1-.45 1-1v-6c0-.55-.45-1-1-1zM7 19c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zM20 3H4c-.55 0-1 .45-1 1v6c0 .55.45 1 1 1h16c.55 0 1-.45 1-1V4c0-.55-.45-1-1-1zM7 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z"
        }
        "eco" | "energy_savings_leaf" => {
            "M6.05 8.05c-2.73 2.73-2.73 7.15-.02 9.88 1.47-3.4 4.09-6.24 7.36-7.93-2.77 2.34-4.71 5.61-5.39 9.32 2.6 1.23 5.8.78 7.95-1.37C19.43 14.47 20 4 20 4S9.53 4.57 6.05 8.05z"
        }
        "emoji_events" => {
            "M19 5h-2V3H7v2H5c-1.1 0-2 .9-2 2v1c0 2.55 1.92 4.63 4.39 4.94.63 1.5 1.98 2.63 3.61 2.96V19H7v2h10v-2h-4v-3.1c1.63-.33 2.98-1.46 3.61-2.96C19.08 12.63 21 10.55 21 8V7c0-1.1-.9-2-2-2zM5 8V7h2v3.82C5.84 10.4 5 9.3 5 8zm14 0c0 1.3-.84 2.4-2 2.82V7h2v1z"
        }
        "fiber_manual_record" | "lens_blur" | "radar" => {
            "M12 4C7.58 4 4 7.58 4 12s3.58 8 8 8 8-3.58 8-8-3.58-8-8-8z"
        }
        "flight" | "flight_takeoff" | "rocket_launch" => {
            "M21 16v-2l-8-5V3.5c0-.83-.67-1.5-1.5-1.5S10 2.67 10 3.5V9l-8 5v2l8-2.5V19l-2 1.5V22l3.5-1 3.5 1v-1.5L13 19v-5.5l8 2.5z"
        }
        "groups" => {
            "M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z"
        }
        "hub" => {
            "M17 16l-4-4V8.82C14.16 8.4 15 7.3 15 6c0-1.66-1.34-3-3-3S9 4.34 9 6c0 1.3.84 2.4 2 2.82V12l-4 4H3v5h5v-3.05l4-4.2 4 4.2V21h5v-5h-4z"
        }
        "local_fire_department" | "whatshot" => {
            "M13.5.67s.74 2.65.74 4.8c0 2.06-1.35 3.73-3.41 3.73-2.07 0-3.63-1.67-3.63-3.73l.03-.36C5.21 7.51 4 10.62 4 14c0 4.42 3.58 8 8 8s8-3.58 8-8C20 8.61 17.41 3.8 13.5.67zM11.71 19c-1.78 0-3.22-1.4-3.22-3.14 0-1.62 1.05-2.76 2.81-3.12 1.77-.36 3.6-1.21 4.62-2.58.39 1.29.59 2.65.59 4.04 0 2.65-2.15 4.8-4.8 4.8z"
        }
        "navigation" => "M12 2L4.5 20.29l.71.71L12 18l6.79 3 .71-.71z",
        "palette" => {
            "M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"
        }
        "receipt_long" => {
            "M19.5 3.5L18 2l-1.5 1.5L15 2l-1.5 1.5L12 2l-1.5 1.5L9 2 7.5 3.5 6 2v14H3v3c0 1.66 1.34 3 3 3h12c1.66 0 3-1.34 3-3V2l-1.5 1.5zM19 19c0 .55-.45 1-1 1s-1-.45-1-1v-3H8V5h11v14z"
        }
        "restaurant" => {
            "M11 9H9V2H7v7H5V2H3v7c0 2.12 1.66 3.84 3.75 3.97V22h2.5v-9.03C11.34 12.84 13 11.12 13 9V2h-2v7zm5-3v8h2.5v8H21V2c-2.76 0-5 2.24-5 4z"
        }
        "school" => "M5 13.18v4L12 21l7-3.82v-4L12 17l-7-3.82zM12 3L1 9l11 6 9-4.91V17h2V9L12 3z",
        "science" => {
            "M19.8 18.4L14 10.67V6.5l1.35-1.69c.26-.33.03-.81-.39-.81H9.04c-.42 0-.65.48-.39.81L10 6.5v4.17L4.2 18.4c-.49.66-.02 1.6.8 1.6h14c.82 0 1.29-.94.8-1.6z"
        }
        "security" | "shield" => {
            "M12 1L3 5v6c0 5.55 3.84 10.74 9 12 5.16-1.26 9-6.45 9-12V5l-9-4z"
        }
        "swap_horiz" | "swap_horizontal_circle" => {
            "M6.99 11L3 15l3.99 4v-3H14v-2H6.99v-3zM21 9l-3.99-4v3H10v2h7.01v3L21 9z"
        }
        "sync" => {
            "M12 4V1L8 5l4 4V6c3.31 0 6 2.69 6 6 0 1.01-.25 1.97-.7 2.8l1.46 1.46C19.54 15.03 20 13.57 20 12c0-4.42-3.58-8-8-8zm0 14c-3.31 0-6-2.69-6-6 0-1.01.25-1.97.7-2.8L5.24 7.74C4.46 8.97 4 10.43 4 12c0 4.42 3.58 8 8 8v3l4-4-4-4v3z"
        }
        "timer" => {
            "M15 1H9v2h6V1zm-4 13h2V8h-2v6zm8.03-6.61l1.42-1.42c-.43-.51-.9-.99-1.41-1.41l-1.42 1.42C16.07 4.74 14.12 4 12 4c-4.97 0-9 4.03-9 9s4.02 9 9 9 9-4.03 9-9c0-2.12-.74-4.07-1.97-5.61zM12 20c-3.87 0-7-3.13-7-7s3.13-7 7-7 7 3.13 7 7-3.13 7-7 7z"
        }
        _ => return None,
    };
    Some(p)
}
