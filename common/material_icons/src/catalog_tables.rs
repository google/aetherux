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

//! The per-client icon tables generated from the shared catalog (`core/styles/icons.json`,
//! `aether_common::icons`) and the Material Icons font: every catalog icon's glyph, in the form
//! each client draws it. iOS needs none (it draws the catalog's SF Symbols natively).
//!
//! - Android (`CatalogIconPaths.kt`) and web SSR (`catalog_icon_paths.rs`): the 24x24 SVG path of
//!   the filled glyph, and of the outline glyph for entries with an outline alias.
//! - Flutter (`catalog_icon_data.dart`): Flutter's own `Icons.*` constant (Flutter's
//!   `MaterialIcons` font uses its own codepoints, so the table names the constant, and a catalog
//!   name Flutter lacks fails the Dart build).
//!
//! The files are checked in and never edited by hand: `catalog_icon_tables --root <dir>`
//! rewrites them, and `catalog_tables_match_the_checked_in_files` fails when they drift.

use crate::material_svg_path;

/// Where each generated file lives, relative to the Aether repository root.
pub const KOTLIN_PATH: &str =
    "client/android/compose/sdk/src/com/google/aetherux/render/CatalogIconPaths.kt";
pub const DART_PATH: &str = "client/flutter/sdk/lib/src/widgets/catalog_icon_data.dart";
pub const RUST_PATH: &str = "client/web/ssr/src/html/catalog_icon_paths.rs";

/// One catalog icon's glyphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogGlyph {
    /// The catalog entry's Material name (what core resolves any catalog name to).
    pub material: String,
    /// The filled (baseline) 24x24 path.
    pub filled: String,
    /// The outline alias's Material name and path (`favorite` -> `favorite_border`).
    pub outline: Option<(String, String)>,
}

/// Every catalog icon's glyphs, sorted by Material name; `Err` lists the catalog names the font
/// does not draw (the catalog must only name glyphs every client can draw).
pub fn catalog_glyphs() -> Result<Vec<CatalogGlyph>, String> {
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for (_, entry) in aether_common::icons::table().entries() {
        let Some(filled) = material_svg_path(&entry.material).map(compact_path) else {
            missing.push(entry.material.clone());
            continue;
        };
        let outline = entry
            .outline_aliases
            .iter()
            .find_map(|alias| material_svg_path(alias).map(|d| (alias.clone(), compact_path(d))));
        out.push(CatalogGlyph { material: entry.material.clone(), filled, outline });
    }
    if !missing.is_empty() {
        return Err(format!("catalog icons the font does not draw: {}", missing.join(", ")));
    }
    out.sort_by(|a, b| a.material.cmp(&b.material));
    out.dedup_by(|a, b| a.material == b.material);
    Ok(out)
}

/// `d` with every coordinate rounded to 2 decimals (trailing zeros dropped): at most 0.005 of
/// the 24-unit box, invisible at any icon size, and about half the text.
pub fn compact_path(d: &str) -> String {
    let mut out = String::with_capacity(d.len() / 2);
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut String| {
        if num.is_empty() {
            return;
        }
        match num.parse::<f64>() {
            Ok(v) => {
                let mut t = format!("{:.2}", (v * 100.0).round() / 100.0);
                if t.contains('.') {
                    while t.ends_with('0') {
                        t.pop();
                    }
                    if t.ends_with('.') {
                        t.pop();
                    }
                }
                if t == "-0" {
                    t = "0".to_string();
                }
                out.push_str(&t);
            }
            Err(_) => out.push_str(num),
        }
        num.clear();
    };
    for c in d.chars() {
        if c.is_ascii_digit() || c == '.' || c == 'e' || (c == '-' && num.is_empty()) {
            num.push(c);
        } else {
            flush(&mut num, &mut out);
            out.push(c);
        }
    }
    flush(&mut num, &mut out);
    out
}

const LICENSE: &str = "Copyright 2026 Google LLC

Licensed under the Apache License, Version 2.0 (the \"License\");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an \"AS IS\" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.";

const GENERATED: &str = "GENERATED by `common/material_icons:catalog_icon_tables` from \
`core/styles/icons.json` and the Material Icons font. Do not edit; regenerate instead.";

fn header(comment: &str) -> String {
    let mut s = String::new();
    for line in LICENSE.lines() {
        if line.is_empty() {
            s.push_str(comment.trim_end());
        } else {
            s.push_str(comment);
            s.push_str(line);
        }
        s.push('\n');
    }
    s.push('\n');
    s.push_str(&wrap_comment(comment, GENERATED));
    s
}

/// The column the formatters (rustfmt, ktfmt, dart format) wrap at: generated lines stay within it
/// so `hg fix` leaves the files as generated and the staleness test holds.
const MAX_WIDTH: usize = 100;

/// `text` as `comment`-prefixed lines, greedily wrapped at [`MAX_WIDTH`].
fn wrap_comment(comment: &str, text: &str) -> String {
    let mut out = String::new();
    let mut line = String::from(comment);
    for word in text.split_whitespace() {
        if line.len() > comment.len() && line.len() + 1 + word.len() > MAX_WIDTH {
            out.push_str(line.trim_end());
            out.push('\n');
            line = String::from(comment);
        }
        if line.len() > comment.len() {
            line.push(' ');
        }
        line.push_str(word);
    }
    out.push_str(line.trim_end());
    out.push('\n');
    out
}

/// A Kotlin `when` arm, broken after `->` the way ktfmt breaks one wider than [`MAX_WIDTH`].
fn kotlin_arm(key: &str, value: &str) -> String {
    let one_line = format!("      \"{key}\" -> \"{value}\"");
    if one_line.len() <= MAX_WIDTH {
        format!("{one_line}\n")
    } else {
        format!("      \"{key}\" ->\n        \"{value}\"\n")
    }
}

/// The Android table: `CatalogIconPaths.filled(material)` / `.outline(material)`.
pub fn kotlin_table(glyphs: &[CatalogGlyph]) -> String {
    let mut s = header("// ");
    s.push_str("\npackage com.google.aetherux.render\n\n");
    s.push_str(
        "/** 24x24 Material glyph paths for every catalog icon, keyed by Material name. */\n",
    );
    s.push_str("internal object CatalogIconPaths {\n");
    s.push_str("  /** The filled (baseline) glyph of catalog icon [material], or null. */\n");
    s.push_str("  @JvmStatic\n  fun filled(material: String): String? =\n    when (material) {\n");
    for g in glyphs {
        s.push_str(&kotlin_arm(&g.material, &g.filled));
    }
    s.push_str("      else -> null\n    }\n\n");
    s.push_str(
        "  /** The outline glyph of catalog icon [material] (its outline alias), or null. */\n",
    );
    s.push_str("  @JvmStatic\n  fun outline(material: String): String? =\n    when (material) {\n");
    for g in glyphs {
        if let Some((_, d)) = &g.outline {
            s.push_str(&kotlin_arm(&g.material, d));
        }
    }
    s.push_str("      else -> null\n    }\n}\n");
    s
}

/// The Flutter table: `catalogIconData(material, outline: ...)` -> Flutter's `Icons.*`.
pub fn dart_table(glyphs: &[CatalogGlyph]) -> String {
    let mut s = header("// ");
    s.push_str("\nimport 'package:flutter/material.dart' show IconData, Icons;\n\n");
    s.push_str(
        "/// Flutter's `Icons` constant for catalog icon [material] (its outline alias's when\n",
    );
    s.push_str("/// [outline] and it has one), or null for a name outside the catalog.\n");
    s.push_str("IconData? catalogIconData(String material, {bool outline = false}) =>\n");
    s.push_str("    switch (material) {\n");
    for g in glyphs {
        match &g.outline {
            Some((alias, _)) => s.push_str(&format!(
                "      '{}' => outline ? Icons.{alias} : Icons.{},\n",
                g.material, g.material
            )),
            None => s.push_str(&format!("      '{}' => Icons.{},\n", g.material, g.material)),
        }
    }
    s.push_str("      _ => null,\n    };\n");
    s
}

/// The web SSR table: `filled(material)` / `outline(material)`.
pub fn rust_table(glyphs: &[CatalogGlyph]) -> String {
    let mut s = header("// ");
    s.push_str(
        "\n//! 24x24 Material glyph paths for every catalog icon, keyed by Material name.\n\n",
    );
    s.push_str("/// The filled (baseline) glyph of catalog icon `material`.\n");
    s.push_str("pub(crate) fn filled(material: &str) -> Option<&'static str> {\n");
    s.push_str("    Some(match material {\n");
    for g in glyphs {
        s.push_str(&format!("        \"{}\" => \"{}\",\n", g.material, g.filled));
    }
    s.push_str("        _ => return None,\n    })\n}\n\n");
    s.push_str("/// The outline glyph of catalog icon `material` (its outline alias).\n");
    s.push_str("pub(crate) fn outline(material: &str) -> Option<&'static str> {\n");
    s.push_str("    Some(match material {\n");
    for g in glyphs {
        if let Some((_, d)) = &g.outline {
            s.push_str(&format!("        \"{}\" => \"{}\",\n", g.material, d));
        }
    }
    s.push_str("        _ => return None,\n    })\n}\n");
    s
}

/// The three generated files, as `(path relative to the repository root, contents)`.
pub fn generated_files() -> Result<Vec<(&'static str, String)>, String> {
    let glyphs = catalog_glyphs()?;
    Ok(vec![
        (KOTLIN_PATH, kotlin_table(&glyphs)),
        (DART_PATH, dart_table(&glyphs)),
        (RUST_PATH, rust_table(&glyphs)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_paths_round_coordinates_to_two_decimals() {
        assert_eq!(
            compact_path("M9 16.171875L19.59375 5.578125L21 6.984375L-0.001 3.5Z"),
            "M9 16.17L19.59 5.58L21 6.98L0 3.5Z"
        );
        assert_eq!(compact_path("Q1.006 2.0 3 4C10 -2.5 0.125 7"), "Q1.01 2 3 4C10 -2.5 0.13 7");
    }

    #[test]
    fn every_catalog_icon_has_a_glyph() {
        let glyphs = catalog_glyphs().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(glyphs.len(), aether_common::icons::table().entries().count());
        let fav = glyphs.iter().find(|g| g.material == "favorite").expect("favorite");
        assert_eq!(fav.outline.as_ref().map(|(a, _)| a.as_str()), Some("favorite_border"));
        assert!(glyphs
            .iter()
            .find(|g| g.material == "videocam")
            .is_some_and(|g| g.outline.is_none()));
    }

    /// The checked-in tables are what the generator writes today (paths from the test's `env`:
    /// `CATALOG_ICONS_KOTLIN`, `CATALOG_ICONS_DART`, `CATALOG_ICONS_RUST`).
    #[test]
    fn catalog_tables_match_the_checked_in_files() {
        let files = generated_files().unwrap_or_else(|e| panic!("{e}"));
        for ((rel, want), var) in
            files.iter().zip(["CATALOG_ICONS_KOTLIN", "CATALOG_ICONS_DART", "CATALOG_ICONS_RUST"])
        {
            let path = std::env::var(var).unwrap_or_else(|_| panic!("{var} is not set"));
            let got = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert!(
                got == *want,
                "{rel} is stale: run `catalog_icon_tables --root <repository root>` to regenerate it"
            );
        }
    }
}
