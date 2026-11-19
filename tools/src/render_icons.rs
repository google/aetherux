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

//! 24x24 SVG path data for Material Icons, read from the Material Icons font, used when
//! `aether_render` rasterizes [`OP_DRAW_ICON_SLOT`].

use aether_common::icons::{catalog_variant, table, IconSet, MATERIAL_PREFIX, SF_PREFIX};
use aether_material_icons::{draw_material_symbol_path, is_material_symbol, MaterialSymbolsFamily};
use std::borrow::Cow;

/// Resolves an icon slot name for `icon_set` to a 24x24 SVG path, honoring
/// `sf:` / `material:` platform prefixes. `material:<name>` renders on every
/// platform (including `IconSet::SfSymbols`, matching the `IconBundle` runtime).
pub(super) fn resolve_icon_svg_path(
    raw_name: &str,
    icon_set: IconSet,
) -> Option<Cow<'static, str>> {
    if let Some(mat_name) = raw_name.strip_prefix(MATERIAL_PREFIX) {
        let mat_name = mat_name.trim();
        if let Some(d) = material_svg_path(mat_name) {
            return Some(Cow::Borrowed(d));
        }
        if is_material_symbol(mat_name) {
            if let Ok(drawn) =
                draw_material_symbol_path(mat_name, MaterialSymbolsFamily::Outlined, true, 400, 0)
            {
                return Some(Cow::Owned(drawn));
            }
        }
        return None;
    }

    let resolved = table().resolve(raw_name, icon_set);
    if resolved.is_empty() {
        return None;
    }
    if let Some(d) = material_svg_path(resolved) {
        return Some(Cow::Borrowed(d));
    }
    if icon_set == IconSet::Material && is_material_symbol(resolved) {
        if let Ok(drawn) =
            draw_material_symbol_path(resolved, MaterialSymbolsFamily::Outlined, true, 400, 0)
        {
            return Some(Cow::Owned(drawn));
        }
    }
    if icon_set == IconSet::SfSymbols && !raw_name.starts_with(SF_PREFIX) {
        if let Some((_, entry)) = table().lookup(raw_name) {
            return material_svg_path(&entry.material).map(Cow::Borrowed);
        }
    }
    if !raw_name.starts_with(SF_PREFIX) && !raw_name.starts_with(MATERIAL_PREFIX) {
        if let Some((_, entry)) = table().lookup(raw_name) {
            return material_svg_path(&entry.material).map(Cow::Borrowed);
        }
        // A variant of a known symbol (`checkmark.square.fill`, `delete_outlined`) draws
        // that symbol, as `aether fix` rewrites it (AE1093).
        if let Some(base) = catalog_variant(raw_name) {
            if let Some((_, entry)) = table().lookup(&base) {
                return material_svg_path(&entry.material).map(Cow::Borrowed);
            }
        }
        let snake = camel_to_snake(raw_name);
        if snake != raw_name {
            let resolved_snake = table().resolve(&snake, icon_set);
            if let Some(d) = material_svg_path(resolved_snake) {
                return Some(Cow::Borrowed(d));
            }
            if let Some((_, entry)) = table().lookup(&snake) {
                return material_svg_path(&entry.material).map(Cow::Borrowed);
            }
        }
    }
    None
}

fn camel_to_snake(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// The 24x24 SVG `d` path for a Material icon name, from the Material Icons font.
pub(super) fn material_svg_path(name: &str) -> Option<&'static str> {
    aether_material_icons::material_svg_path(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_table_glyph_draws() {
        let missing: Vec<&str> = table()
            .entries()
            .map(|(_, e)| e.material.as_str())
            .filter(|m| material_svg_path(m).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "icons.json glyphs with no Material Icons outline: {missing:?}"
        );
    }

    #[test]
    fn sf_variants_of_known_symbols_draw_their_base_symbol() {
        let base = resolve_icon_svg_path("checkmark.square", IconSet::SfSymbols);
        assert!(base.is_some());
        assert_eq!(resolve_icon_svg_path("checkmark.square.fill", IconSet::SfSymbols), base);
    }

    #[test]
    fn material_prefixed_symbols_draw_on_both_icon_sets() {
        let mat = resolve_icon_svg_path("material:rocket_launch", IconSet::Material);
        let ios = resolve_icon_svg_path("material:rocket_launch", IconSet::SfSymbols);
        assert!(mat.is_some(), "material:rocket_launch should draw in Material icon set");
        assert_eq!(mat, ios, "material:rocket_launch should draw identically on iOS too");
    }
}
