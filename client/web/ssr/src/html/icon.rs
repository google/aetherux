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

use std::collections::{BTreeMap, HashMap};

use aether_common::icons;
use aether_common::icons_config::snap_icon_weight;

/// One vector path inside a [`WebStoredGlyph`].
#[derive(Clone, Debug, PartialEq)]
pub struct WebIconPath {
    pub d: String,
    pub even_odd: bool,
    pub argb: u32,
    pub opacity: f32,
}

/// One glyph variant stored in a [`WebIconBundle`].
#[derive(Clone, Debug, PartialEq)]
pub struct WebStoredGlyph {
    pub fill: layout_rust_proto::IconFill,
    pub weight: i32,
    pub view_box: String,
    pub mirror_rtl: bool,
    pub paths: Vec<WebIconPath>,
}

/// Immutable web icon bundle attached to [`crate::FrozenAtomicRegistry`] so SSR can inline
/// deduplicated `<symbol id="ae-i-...">` sprites for custom SVGs, `Platform::Web` catalog
/// overrides, styled Material Symbols (`icon-style`), and `material:<name>` glyphs.
#[derive(Clone, Debug, Default)]
pub struct WebIconBundle {
    bundle_hash: String,
    sys_icons: HashMap<String, String>,
    web_overrides: HashMap<String, Vec<WebStoredGlyph>>,
    glyphs_by_name: HashMap<String, Vec<WebStoredGlyph>>,
}

impl WebIconBundle {
    pub fn from_proto(
        bundle: layout_rust_proto::IconBundleView<'_>,
        tokens: Option<layout_rust_proto::DesignTokensView<'_>>,
    ) -> Self {
        let bundle_hash = bundle.bundle_hash().to_str().unwrap_or("").trim().to_string();
        let mut sys_icons = HashMap::new();
        if let Some(dt) = tokens {
            for tok in dt.tokens().iter() {
                let key = tok.key().to_str().unwrap_or("");
                let rest = key
                    .strip_prefix("sys.icon.")
                    .or_else(|| key.strip_prefix("sys-icon-"))
                    .or_else(|| key.strip_prefix("--sys-icon-"));
                if let Some(icon_name) = rest {
                    if let Ok(val) = tok.string_val().to_str() {
                        let trimmed = val.trim();
                        if !icon_name.is_empty() && !trimmed.is_empty() {
                            sys_icons.insert(icon_name.to_string(), trimmed.to_string());
                        }
                    }
                }
            }
        }

        let mut web_overrides: HashMap<String, Vec<WebStoredGlyph>> = HashMap::new();
        let mut glyphs_by_name: HashMap<String, Vec<WebStoredGlyph>> = HashMap::new();
        for g in bundle.glyphs().iter() {
            let name = g.name().to_str().unwrap_or("").trim().to_string();
            if name.is_empty() || g.paths().is_empty() {
                continue;
            }
            if !g.platforms().is_empty()
                && !g.platforms().iter().any(|p| p == layout_rust_proto::Platform::Web)
            {
                continue;
            }
            let vb_raw = g.view_box().to_str().unwrap_or("").trim();
            let view_box =
                if vb_raw.is_empty() { "0 0 24 24".to_string() } else { vb_raw.to_string() };
            let mut paths = Vec::with_capacity(g.paths().len());
            for p in g.paths().iter() {
                let d = p.d().to_str().unwrap_or("").to_string();
                if d.is_empty() {
                    continue;
                }
                paths.push(WebIconPath {
                    d,
                    even_odd: p.even_odd(),
                    argb: p.argb(),
                    opacity: if p.opacity() > 0.0 { p.opacity().clamp(0.0, 1.0) } else { 1.0 },
                });
            }
            if paths.is_empty() {
                continue;
            }
            let stored = WebStoredGlyph {
                fill: g.fill(),
                weight: g.weight(),
                view_box,
                mirror_rtl: g.mirror_rtl(),
                paths,
            };
            if g.platforms().is_empty() {
                glyphs_by_name.entry(name).or_default().push(stored);
            } else {
                web_overrides.entry(name).or_default().push(stored);
            }
        }

        Self { bundle_hash, sys_icons, web_overrides, glyphs_by_name }
    }

    pub fn bundle_hash(&self) -> &str {
        &self.bundle_hash
    }

    pub fn effective_key<'a>(&'a self, raw_name: &'a str) -> &'a str {
        let stripped = icons::semantic_key(raw_name);
        if let Some(ov) = self.sys_icons.get(stripped) {
            return ov.as_str();
        }
        stripped
    }

    fn pick_variant(
        candidates: &[WebStoredGlyph],
        want_outline: bool,
        snapped_weight: i32,
    ) -> Option<&WebStoredGlyph> {
        let want_fill = if want_outline {
            layout_rust_proto::IconFill::Outline
        } else {
            layout_rust_proto::IconFill::Filled
        };
        if snapped_weight > 0 {
            if let Some(hit) =
                candidates.iter().find(|g| g.fill == want_fill && g.weight == snapped_weight)
            {
                return Some(hit);
            }
            if let Some(hit) = candidates.iter().find(|g| {
                g.fill == layout_rust_proto::IconFill::Unspecified && g.weight == snapped_weight
            }) {
                return Some(hit);
            }
        }
        if let Some(hit) = candidates.iter().find(|g| g.fill == want_fill && g.weight == 0) {
            return Some(hit);
        }
        if let Some(hit) = candidates
            .iter()
            .find(|g| g.fill == layout_rust_proto::IconFill::Unspecified && g.weight == 0)
        {
            return Some(hit);
        }
        candidates.iter().find(|g| g.fill == want_fill).or_else(|| candidates.first())
    }
}

/// How the web draws an icon (one table lookup).
pub(in crate::html) struct WebIcon<'a> {
    /// The Material name (`data-icon`); empty for an `sf:` name.
    pub(in crate::html) material: &'a str,
    /// The text drawn when there is no catalog glyph ([`catalog_icon_svg`]): the table's glyph,
    /// else the Material name.
    pub(in crate::html) glyph: &'a str,
    pub(in crate::html) mirror_rtl: bool,
    /// An outline alias (`favorite_border`): outline unless the node sets `icon_fill`.
    pub(in crate::html) implies_outline: bool,
}

/// [`WebIcon`] for icon `key`, a bare name (see [`icons::semantic_key`]).
pub(in crate::html) fn web_icon(key: &str) -> WebIcon<'_> {
    let plain =
        |name| WebIcon { material: name, glyph: name, mirror_rtl: false, implies_outline: false };
    if let Some(raw) = key.strip_prefix(icons::MATERIAL_PREFIX) {
        let mirror_rtl = icons::table().mirrors_in_rtl(raw);
        let implies_outline = icons::table().find(raw).is_some_and(|m| m.implies_outline);
        return WebIcon { material: raw, glyph: raw, mirror_rtl, implies_outline };
    }
    if let Some(raw) = key.strip_prefix(icons::APP_PREFIX) {
        return plain(raw);
    }
    if key.starts_with(icons::SF_PREFIX) {
        return plain("");
    }
    match icons::table().find(key) {
        Some(m) => WebIcon {
            material: &m.entry.material,
            glyph: if m.entry.glyph.is_empty() { &m.entry.material } else { &m.entry.glyph },
            mirror_rtl: m.entry.mirror_rtl,
            implies_outline: m.implies_outline,
        },
        None => plain(key),
    }
}

/// Sanitizes an icon name into a deterministic SVG `<symbol id="ae-i-...">` stem.
pub(in crate::html) fn sanitize_symbol_slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    out
}

pub(in crate::html) fn symbol_id_for(slug: &str, outline: bool, snapped_weight: i32) -> String {
    let clean = sanitize_symbol_slug(slug);
    let fill_sfx = if outline { "-o" } else { "" };
    if snapped_weight > 0 && snapped_weight != 400 {
        format!("ae-i-{clean}{fill_sfx}-w{snapped_weight}")
    } else {
        format!("ae-i-{clean}{fill_sfx}")
    }
}

fn format_opacity_attr(alpha: f32) -> String {
    if alpha >= 0.999 {
        return String::new();
    }
    let clamped = alpha.clamp(0.0, 1.0);
    let s = format!("{clamped:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    format!(" fill-opacity=\"{trimmed}\"")
}

fn render_paths_xml(paths: &[WebIconPath]) -> String {
    let mut out = String::with_capacity(paths.len() * 96);
    for p in paths {
        out.push_str("<path d=\"");
        crate::escape_html_into(&mut out, &p.d);
        out.push('"');
        if p.even_odd {
            out.push_str(" fill-rule=\"evenodd\"");
        }
        if p.argb != 0 {
            let a = ((p.argb >> 24) & 0xFF) as f32 / 255.0;
            let r = (p.argb >> 16) & 0xFF;
            let g = (p.argb >> 8) & 0xFF;
            let b = p.argb & 0xFF;
            out.push_str(&format!(" fill=\"#{r:02x}{g:02x}{b:02x}\""));
            out.push_str(&format_opacity_attr(a * p.opacity));
        } else {
            out.push_str(&format_opacity_attr(p.opacity));
        }
        out.push_str("/>");
    }
    out
}

fn render_symbol_xml(symbol_id: &str, view_box: &str, paths_xml: &str) -> String {
    format!(
        "<symbol id=\"{}\" viewBox=\"{}\">{paths_xml}</symbol>",
        symbol_id,
        crate::escape_html(view_box)
    )
}

fn render_use_svg(symbol_id: &str) -> String {
    format!(
        "<svg width=\"1em\" height=\"1em\" fill=\"currentColor\" \
         aria-hidden=\"true\" focusable=\"false\"><use href=\"#{symbol_id}\"/></svg>"
    )
}

fn render_inline_svg(view_box: &str, paths_xml: &str) -> String {
    format!(
        "<svg viewBox=\"{}\" width=\"1em\" height=\"1em\" fill=\"currentColor\" \
         aria-hidden=\"true\" focusable=\"false\">{paths_xml}</svg>",
        crate::escape_html(view_box)
    )
}

/// Full resolution of one icon occurrence on the web.
pub(in crate::html) struct ResolvedWebIcon {
    pub(in crate::html) data_icon: String,
    pub(in crate::html) fallback_glyph: String,
    pub(in crate::html) mirror_rtl: bool,
    pub(in crate::html) implies_outline: bool,
    pub(in crate::html) symbol: Option<(String, String, String)>, /* (symbol_id, symbol_xml,
                                                                   * inline_svg) */
}

impl ResolvedWebIcon {
    /// Emits `<svg><use href="#ae-i-..."/></svg>` when `icon_symbols` is active (registering the
    /// deduplicated `<symbol>` once per page), or inline `<svg viewBox=...>` when rendering an
    /// isolated DOM patch fragment, or escaped text fallback when unknown.
    pub(in crate::html) fn into_inner_html(
        self,
        icon_symbols: &mut Option<&mut BTreeMap<String, String>>,
    ) -> String {
        match self.symbol {
            Some((sym_id, sym_xml, inline_svg)) => {
                if let Some(map) = icon_symbols.as_deref_mut() {
                    map.entry(sym_id.clone()).or_insert(sym_xml);
                    render_use_svg(&sym_id)
                } else {
                    inline_svg
                }
            }
            None => crate::escape_html(&self.fallback_glyph),
        }
    }
}

/// Resolves `raw_name` for `(node_fill, css_weight)` against `bundle_opt` (when attached to
/// [`crate::FrozenAtomicRegistry`]) with compiled-in `catalog_icon_paths` as baseline fallback.
pub(in crate::html) fn resolve_web_icon(
    raw_name: &str,
    node_fill: layout_rust_proto::IconFill,
    css_weight: i32,
    bundle_opt: Option<&WebIconBundle>,
) -> ResolvedWebIcon {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return ResolvedWebIcon {
            data_icon: String::new(),
            fallback_glyph: String::new(),
            mirror_rtl: false,
            implies_outline: false,
            symbol: None,
        };
    }
    let effective = match bundle_opt {
        Some(b) => b.effective_key(trimmed),
        None => icons::semantic_key(trimmed),
    };
    if effective.is_empty() || effective.starts_with(icons::SF_PREFIX) {
        return ResolvedWebIcon {
            data_icon: String::new(),
            fallback_glyph: String::new(),
            mirror_rtl: false,
            implies_outline: false,
            symbol: None,
        };
    }
    let snapped_weight = if css_weight > 0 { snap_icon_weight(css_weight) } else { 0 };
    let is_explicit_material = effective.starts_with(icons::MATERIAL_PREFIX);
    let is_explicit_app = effective.starts_with(icons::APP_PREFIX);

    // 1. Catalog icons (unless explicitly `material:` or `app:` prefixed).
    if !is_explicit_material && !is_explicit_app {
        if let Some(cat) = icons::table().find(effective) {
            let implies_outline = cat.implies_outline;
            let outline = match node_fill {
                layout_rust_proto::IconFill::Outline => true,
                layout_rust_proto::IconFill::Filled => false,
                _ => implies_outline,
            };
            let data_icon = cat.entry.material.clone();
            let fallback_glyph = if cat.entry.glyph.is_empty() {
                cat.entry.material.clone()
            } else {
                cat.entry.glyph.clone()
            };
            if let Some(b) = bundle_opt {
                // 1a. `Platform::Web` override for this catalog icon.
                if let Some(ovs) = b.web_overrides.get(cat.name) {
                    if let Some(ov) = ovs.first() {
                        let sym_id = format!("ae-i-{}-ov", sanitize_symbol_slug(cat.name));
                        let p_xml = render_paths_xml(&ov.paths);
                        let sym_xml = render_symbol_xml(&sym_id, &ov.view_box, &p_xml);
                        let inl = render_inline_svg(&ov.view_box, &p_xml);
                        return ResolvedWebIcon {
                            data_icon,
                            fallback_glyph,
                            mirror_rtl: cat.entry.mirror_rtl || ov.mirror_rtl,
                            implies_outline,
                            symbol: Some((sym_id, sym_xml, inl)),
                        };
                    }
                }
                // 1b. Styled catalog glyph from `IconBundle`.
                if let Some(list) = b.glyphs_by_name.get(cat.name) {
                    if let Some(hit) = WebIconBundle::pick_variant(list, outline, snapped_weight) {
                        let eff_weight = if hit.weight > 0 { hit.weight } else { 0 };
                        let sym_id = symbol_id_for(&cat.entry.material, outline, eff_weight);
                        let p_xml = render_paths_xml(&hit.paths);
                        let sym_xml = render_symbol_xml(&sym_id, &hit.view_box, &p_xml);
                        let inl = render_inline_svg(&hit.view_box, &p_xml);
                        return ResolvedWebIcon {
                            data_icon,
                            fallback_glyph,
                            mirror_rtl: cat.entry.mirror_rtl || hit.mirror_rtl,
                            implies_outline,
                            symbol: Some((sym_id, sym_xml, inl)),
                        };
                    }
                }
            }
            // 1c. Baseline compiled-in `catalog_icon_paths`.
            let baseline_path = outline
                .then(|| super::catalog_icon_paths::outline(&cat.entry.material))
                .flatten()
                .or_else(|| super::catalog_icon_paths::filled(&cat.entry.material));
            let symbol = baseline_path.map(|d| {
                let effective_outline =
                    outline && super::catalog_icon_paths::outline(&cat.entry.material).is_some();
                let sym_id = symbol_id_for(&cat.entry.material, effective_outline, 0);
                let p_xml = format!("<path d=\"{d}\"/>");
                let sym_xml = render_symbol_xml(&sym_id, "0 0 24 24", &p_xml);
                let inl = render_inline_svg("0 0 24 24", &p_xml);
                (sym_id, sym_xml, inl)
            });
            return ResolvedWebIcon {
                data_icon,
                fallback_glyph,
                mirror_rtl: cat.entry.mirror_rtl,
                implies_outline,
                symbol,
            };
        }
    }

    // 2. Custom SVG icon (`brand_mark` or `app:brand_mark`).
    if !is_explicit_material {
        let bare_custom = effective.strip_prefix(icons::APP_PREFIX).unwrap_or(effective).trim();
        if let Some(b) = bundle_opt {
            if let Some(list) = b.glyphs_by_name.get(bare_custom) {
                let outline = node_fill == layout_rust_proto::IconFill::Outline;
                if let Some(hit) = WebIconBundle::pick_variant(list, outline, snapped_weight) {
                    let sym_id = format!("ae-i-{}", sanitize_symbol_slug(bare_custom));
                    let p_xml = render_paths_xml(&hit.paths);
                    let sym_xml = render_symbol_xml(&sym_id, &hit.view_box, &p_xml);
                    let inl = render_inline_svg(&hit.view_box, &p_xml);
                    return ResolvedWebIcon {
                        data_icon: bare_custom.to_string(),
                        fallback_glyph: bare_custom.to_string(),
                        mirror_rtl: hit.mirror_rtl,
                        implies_outline: false,
                        symbol: Some((sym_id, sym_xml, inl)),
                    };
                }
            }
        }
        if is_explicit_app {
            return ResolvedWebIcon {
                data_icon: bare_custom.to_string(),
                fallback_glyph: bare_custom.to_string(),
                mirror_rtl: false,
                implies_outline: false,
                symbol: None,
            };
        }
    }

    // 3. `material:<name>` or runtime Material Symbol name.
    let mat_bare = effective.strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(effective).trim();
    let cat_match = icons::table().find(mat_bare);
    let implies_outline = cat_match.is_some_and(|m| m.implies_outline);
    let base_mirror_rtl = cat_match.is_some_and(|m| m.entry.mirror_rtl);
    let outline = match node_fill {
        layout_rust_proto::IconFill::Outline => true,
        layout_rust_proto::IconFill::Filled => false,
        _ => implies_outline,
    };
    if let Some(b) = bundle_opt {
        let prefixed = format!("{}{mat_bare}", icons::MATERIAL_PREFIX);
        let hit_opt = b
            .glyphs_by_name
            .get(&prefixed)
            .and_then(|list| WebIconBundle::pick_variant(list, outline, snapped_weight))
            .or_else(|| {
                cat_match.and_then(|cat| {
                    b.glyphs_by_name
                        .get(cat.name)
                        .and_then(|list| WebIconBundle::pick_variant(list, outline, snapped_weight))
                })
            });
        if let Some(hit) = hit_opt {
            let eff_weight = if hit.weight > 0 { hit.weight } else { 0 };
            let sym_id = symbol_id_for(mat_bare, outline, eff_weight);
            let p_xml = render_paths_xml(&hit.paths);
            let sym_xml = render_symbol_xml(&sym_id, &hit.view_box, &p_xml);
            let inl = render_inline_svg(&hit.view_box, &p_xml);
            return ResolvedWebIcon {
                data_icon: mat_bare.to_string(),
                fallback_glyph: mat_bare.to_string(),
                mirror_rtl: base_mirror_rtl || hit.mirror_rtl,
                implies_outline,
                symbol: Some((sym_id, sym_xml, inl)),
            };
        }
    }

    // Baseline fallback for `material:<catalog_glyph>` when no `WebIconBundle` is attached.
    let baseline_path = outline
        .then(|| super::catalog_icon_paths::outline(mat_bare))
        .flatten()
        .or_else(|| super::catalog_icon_paths::filled(mat_bare));
    let symbol = baseline_path.map(|d| {
        let effective_outline = outline && super::catalog_icon_paths::outline(mat_bare).is_some();
        let sym_id = symbol_id_for(mat_bare, effective_outline, 0);
        let p_xml = format!("<path d=\"{d}\"/>");
        let sym_xml = render_symbol_xml(&sym_id, "0 0 24 24", &p_xml);
        let inl = render_inline_svg("0 0 24 24", &p_xml);
        (sym_id, sym_xml, inl)
    });
    ResolvedWebIcon {
        data_icon: mat_bare.to_string(),
        fallback_glyph: mat_bare.to_string(),
        mirror_rtl: base_mirror_rtl,
        implies_outline,
        symbol,
    }
}

/// Formats the hidden per-page SVG `<symbol>` sprite appended at the end of `#ae-root`.
pub(in crate::html) fn format_icon_sprite_svg(symbols: &BTreeMap<String, String>) -> String {
    if symbols.is_empty() {
        return String::new();
    }
    let total_len: usize = symbols.values().map(|s| s.len()).sum::<usize>() + 64;
    let mut out = String::with_capacity(total_len);
    out.push_str("<svg id=\"ae-icon-sprite\" style=\"display:none\" aria-hidden=\"true\">");
    for xml in symbols.values() {
        out.push_str(xml);
    }
    out.push_str("</svg>");
    out
}

/// Extracts all candidate icon string literals reachable from `expr` (including static map/array
/// entries in `state_val` when `expr` indexes into a state/derived constant).
pub(in crate::html) fn collect_icon_expr_literals(
    expr: &expr_rust_proto::ExprView<'_>,
    state_val: Option<&serde_json::Value>,
    out: &mut Vec<String>,
) {
    if expr.has_const_expr() {
        if expr.const_expr().has_string_value() {
            if let Ok(s) = expr.const_expr().string_value().to_str() {
                let t = s.trim();
                if !t.is_empty() && !out.iter().any(|x| x == t) {
                    out.push(t.to_string());
                }
            }
        }
        return;
    }
    if expr.has_ident_expr() {
        if let (Some(st), Ok(name)) = (state_val, expr.ident_expr().name().to_str()) {
            let key = name.trim_start_matches("state.").trim_start_matches("props.");
            if let Some(val) = st.get(key) {
                collect_json_strings(val, out);
            }
        }
        return;
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        if sel.has_operand() {
            collect_icon_expr_literals(&sel.operand(), state_val, out);
        }
        return;
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let fn_name = call.function().to_str().unwrap_or("");
        if matches!(fn_name, "_?_:_" | "_?:_") && call.args().len() == 3 {
            if let Some(a1) = call.args().get(1) {
                collect_icon_expr_literals(&a1, state_val, out);
            }
            if let Some(a2) = call.args().get(2) {
                collect_icon_expr_literals(&a2, state_val, out);
            }
            return;
        }
        if fn_name == "_[_]" && call.args().len() == 2 {
            if let Some(a0) = call.args().get(0) {
                collect_icon_expr_literals(&a0, state_val, out);
            }
            return;
        }
        if matches!(fn_name, "??" | "_||_" | "coalesce") {
            for arg in call.args().iter() {
                collect_icon_expr_literals(&arg, state_val, out);
            }
            return;
        }
        return;
    }
    if expr.has_struct_expr() {
        for entry in expr.struct_expr().entries() {
            if entry.has_value() {
                collect_icon_expr_literals(&entry.value(), state_val, out);
            }
        }
    } else if expr.has_list_expr() {
        for elem in expr.list_expr().elements() {
            collect_icon_expr_literals(&elem, state_val, out);
        }
    }
}

fn collect_json_strings(val: &serde_json::Value, out: &mut Vec<String>) {
    match val {
        serde_json::Value::String(s) => {
            let t = s.trim();
            if !t.is_empty() && !out.iter().any(|x| x == t) {
                out.push(t.to_string());
            }
        }
        serde_json::Value::Array(items) => {
            if items.len() <= 32 {
                for item in items {
                    collect_json_strings(item, out);
                }
            }
        }
        serde_json::Value::Object(map) => {
            if map.len() <= 32 {
                for v in map.values() {
                    collect_json_strings(v, out);
                }
            }
        }
        _ => {}
    }
}

/// Inline `<svg>` for catalog icon `material` (a Material name), sized to the font and tinted with
/// `currentColor`; `None` for a name outside the catalog. `outline` picks the outline alias when
/// the icon has one, else the filled glyph (the font has no other outline set).
pub(in crate::html) fn catalog_icon_svg(material: &str, outline: bool) -> Option<String> {
    let path = outline
        .then(|| super::catalog_icon_paths::outline(material))
        .flatten()
        .or_else(|| super::catalog_icon_paths::filled(material))?;
    Some(format!(
        "<svg viewBox=\"0 0 24 24\" width=\"1em\" height=\"1em\" fill=\"currentColor\" \
         aria-hidden=\"true\" focusable=\"false\"><path d=\"{path}\"/></svg>"
    ))
}

/// The inner HTML of an icon span without sprite deduplication: the catalog glyph as inline SVG,
/// else the escaped text glyph.
pub(in crate::html) fn icon_inner_html(icon: &WebIcon<'_>, outline: bool) -> String {
    catalog_icon_svg(icon.material, outline).unwrap_or_else(|| crate::escape_html(icon.glyph))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_icons_draw_svg_and_others_keep_text() {
        let video = web_icon("videocam");
        let html = icon_inner_html(&video, false);
        assert!(html.starts_with("<svg") && html.contains("<path d=\"M"), "{html}");
        let filled = icon_inner_html(&web_icon("favorite"), false);
        let outline = icon_inner_html(&web_icon("favorite"), true);
        assert_ne!(filled, outline);
        // No outline alias: the filled glyph.
        assert_eq!(icon_inner_html(&video, true), html);
        assert_eq!(icon_inner_html(&web_icon("not_an_icon"), false), "not_an_icon");
        assert_eq!(icon_inner_html(&web_icon("sf:star.fill"), false), "");
    }

    #[test]
    fn sprite_deduplicates_symbols_and_honors_multicolor_and_overrides() {
        use layout_rust_proto::{IconBundle, IconFill, IconGlyph, IconPath, Platform};

        let mut bundle = IconBundle::new();
        bundle.set_bundle_hash("web12345");

        let mut rocket = IconGlyph::new();
        rocket.set_name("material:rocket_launch");
        rocket.set_fill(IconFill::Filled);
        let mut rp = IconPath::new();
        rp.set_d("M2 2L22 12L2 22Z");
        rocket.paths_mut().push(rp);
        bundle.glyphs_mut().push(rocket);

        let mut brand = IconGlyph::new();
        brand.set_name("brand_mark");
        brand.set_view_box("0 0 32 32");
        let mut bp1 = IconPath::new();
        bp1.set_d("M0 0H16V16H0Z");
        bp1.set_even_odd(true);
        bp1.set_argb(0xFF4285F4);
        brand.paths_mut().push(bp1);
        let mut bp2 = IconPath::new();
        bp2.set_d("M16 16H32V32H16Z");
        bp2.set_opacity(0.5);
        brand.paths_mut().push(bp2);
        bundle.glyphs_mut().push(brand);

        let mut home_ov = IconGlyph::new();
        home_ov.set_name("home");
        home_ov.platforms_mut().push(Platform::Web);
        let mut hp = IconPath::new();
        hp.set_d("M1 1H23V23H1Z");
        home_ov.paths_mut().push(hp);
        bundle.glyphs_mut().push(home_ov);

        let wb = WebIconBundle::from_proto(bundle.as_view(), None);
        let mut symbols = BTreeMap::new();

        let r1 = resolve_web_icon("material:rocket_launch", IconFill::Unspecified, 0, Some(&wb))
            .into_inner_html(&mut Some(&mut symbols));
        let r2 = resolve_web_icon("material:rocket_launch", IconFill::Unspecified, 0, Some(&wb))
            .into_inner_html(&mut Some(&mut symbols));
        assert_eq!(r1, r2);
        assert!(r1.contains("<use href=\"#ae-i-rocket_launch\"/>"), "{r1}");
        assert_eq!(symbols.len(), 1);

        let b_html = resolve_web_icon("app:brand_mark", IconFill::Unspecified, 0, Some(&wb))
            .into_inner_html(&mut Some(&mut symbols));
        assert!(b_html.contains("<use href=\"#ae-i-brand_mark\"/>"), "{b_html}");

        let h_html = resolve_web_icon("home", IconFill::Unspecified, 0, Some(&wb))
            .into_inner_html(&mut Some(&mut symbols));
        assert!(h_html.contains("<use href=\"#ae-i-home-ov\"/>"), "{h_html}");

        let sprite = format_icon_sprite_svg(&symbols);
        assert!(sprite.contains("viewBox=\"0 0 32 32\""), "{sprite}");
        assert!(sprite.contains("fill-rule=\"evenodd\""), "{sprite}");
        assert!(sprite.contains("fill=\"#4285f4\""), "{sprite}");
        assert!(sprite.contains("fill-opacity=\"0.5\""), "{sprite}");
    }
}
