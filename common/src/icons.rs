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

//! Aether semantic icon names (`core/styles/icons.json`).
//!
//! An ICON node names its icon with a platform-neutral semantic name (`back`, `share`, `more`).
//! Each platform draws it from its own glyph set: SF Symbols on iOS, Material Symbols on Android
//! and the web. This table is the one place that maps between them, so core (and through it the
//! Android and iOS renderers), the web SSR and the Kotlin compiler all agree.
//!
//! A key matches an entry by its semantic name, one of its aliases (or outline aliases), or one
//! of its `sf` / `material` values, in that order of precedence. An outline alias
//! (`favorite_border`) also implies the outline fill when the node leaves `icon_fill` unspecified.
//! Glyph values may be shared between entries (`ellipsis` is both `more` and `more_vertical` on
//! iOS); a shared value resolves to the first entry that lists it. `sf:<symbol>` and
//! `material:<name>` name a glyph directly, bypassing the table, and draw nothing on platforms that
//! use the other set.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const ICONS_JSON: &str = include_str!("../../core/styles/icons.json");

/// Prefix of a raw SF Symbol name (`sf:square.and.arrow.up`).
pub const SF_PREFIX: &str = "sf:";
/// Prefix of a raw Material Symbols name (`material:ios_share`).
pub const MATERIAL_PREFIX: &str = "material:";
/// Optional explicit prefix of an app-defined custom SVG icon (`app:brand_mark`).
pub const APP_PREFIX: &str = "app:";

/// One semantic icon.
#[derive(Debug, Deserialize)]
pub struct IconEntry {
    /// SF Symbol name (iOS).
    pub sf: String,
    /// Material Symbols name (Android, web).
    pub material: String,
    /// Text the web draws until it ships an icon font; empty draws the Material name.
    #[serde(default)]
    pub glyph: String,
    /// Other names that resolve to this icon.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Other names that resolve to this icon drawn as an outline (`favorite_border`).
    #[serde(default)]
    pub outline_aliases: Vec<String>,
    /// The Material glyph points somewhere, so it is flipped in right-to-left layouts. SF Symbols
    /// that point localize themselves, so iOS ignores this.
    #[serde(default)]
    pub mirror_rtl: bool,
}

#[derive(Deserialize)]
struct IconsFile {
    icons: OrderedEntries,
}

/// The `icons` object, in file order (`serde_json::Map` sorts its keys).
struct OrderedEntries(Vec<(String, IconEntry)>);

impl<'de> Deserialize<'de> for OrderedEntries {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = OrderedEntries;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object of icon entries")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some((name, entry)) = map.next_entry::<String, IconEntry>()? {
                    out.push((name, entry));
                }
                Ok(OrderedEntries(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// The parsed table.
#[derive(Debug)]
pub struct IconTable {
    /// In file order.
    entries: Vec<(String, IconEntry)>,
    /// Every matching key to its index in `entries`, and whether it is an outline alias.
    index: HashMap<String, (usize, bool)>,
}

/// What a key matched.
#[derive(Clone, Copy, Debug)]
pub struct IconMatch<'a> {
    /// The semantic name.
    pub name: &'a str,
    pub entry: &'a IconEntry,
    /// The key was an outline alias: draw the outline unless the node says otherwise.
    pub implies_outline: bool,
}

/// [`IconTable::flags`]: the Material glyph is flipped in right-to-left layouts.
pub const FLAG_MIRROR_RTL: i32 = 1;
/// [`IconTable::flags`]: the name implies the outline fill (an outline alias).
pub const FLAG_IMPLIES_OUTLINE: i32 = 2;

/// The glyph set a platform draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconSet {
    SfSymbols,
    Material,
}

impl IconTable {
    fn parse(json: &str) -> Result<Self, String> {
        let file: IconsFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let entries = file.icons.0;
        let mut index = HashMap::new();
        // Names and aliases must be unique; glyph values may repeat (first entry wins).
        for (i, (name, entry)) in entries.iter().enumerate() {
            let plain = std::iter::once(name).chain(entry.aliases.iter()).map(|k| (k, false));
            let outline = entry.outline_aliases.iter().map(|k| (k, true));
            for (key, implies_outline) in plain.chain(outline) {
                if let Some((prev, _)) = index.insert(key.clone(), (i, implies_outline)) {
                    return Err(format!(
                        "icon key {key:?} names both {:?} and {name:?}",
                        entries[prev].0
                    ));
                }
            }
        }
        for (i, (_, entry)) in entries.iter().enumerate() {
            index.entry(entry.material.clone()).or_insert((i, false));
        }
        for (i, (_, entry)) in entries.iter().enumerate() {
            index.entry(entry.sf.clone()).or_insert((i, false));
        }
        Ok(Self { entries, index })
    }

    /// The entry `key` names. `key` is a bare name, not a token reference (see
    /// [`semantic_key`]).
    pub fn find(&self, key: &str) -> Option<IconMatch<'_>> {
        self.index.get(key).map(|&(i, implies_outline)| {
            let (name, entry) = &self.entries[i];
            IconMatch { name, entry, implies_outline }
        })
    }

    /// The entry `key` names, as `(semantic name, entry)`.
    pub fn lookup(&self, key: &str) -> Option<(&str, &IconEntry)> {
        self.find(key).map(|m| (m.name, m.entry))
    }

    /// Every entry, in file order.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &IconEntry)> {
        self.entries.iter().map(|(n, e)| (n.as_str(), e))
    }

    /// The glyph `key` draws with in `set`: the entry's glyph for a known name, the raw name for an
    /// `sf:` / `material:` key of the same set, empty for one of the other set, and `key` itself
    /// for anything else (so a platform glyph name the table doesn't list still renders).
    pub fn resolve<'a>(&'a self, key: &'a str, set: IconSet) -> &'a str {
        if let Some(raw) = key.strip_prefix(SF_PREFIX) {
            return if set == IconSet::SfSymbols { raw } else { "" };
        }
        if let Some(raw) = key.strip_prefix(MATERIAL_PREFIX) {
            return if set == IconSet::Material { raw } else { "" };
        }
        match self.lookup(key) {
            Some((_, e)) => match set {
                IconSet::SfSymbols => &e.sf,
                IconSet::Material => &e.material,
            },
            None => key,
        }
    }

    /// Whether `key`'s Material glyph is flipped in right-to-left layouts.
    pub fn mirrors_in_rtl(&self, key: &str) -> bool {
        self.find(key).is_some_and(|m| m.entry.mirror_rtl)
    }

    /// `key`'s [`FLAG_MIRROR_RTL`] and [`FLAG_IMPLIES_OUTLINE`] bits; 0 for an unknown name.
    pub fn flags(&self, key: &str) -> i32 {
        self.find(key).map_or(0, |m| {
            (if m.entry.mirror_rtl { FLAG_MIRROR_RTL } else { 0 })
                | (if m.implies_outline { FLAG_IMPLIES_OUTLINE } else { 0 })
        })
    }
}

/// The table in `core/styles/icons.json`, parsed on first use.
pub fn table() -> &'static IconTable {
    static TABLE: OnceLock<IconTable> = OnceLock::new();
    TABLE.get_or_init(|| IconTable::parse(ICONS_JSON).expect("core/styles/icons.json is invalid"))
}

/// The catalog entry an icon identifier written in a platform dialect names, or `None` when no
/// entry does (`AE1093`: the clients draw only catalog names on every platform; any other name
/// reaches a platform as written, where it draws only if that platform's glyph set happens to
/// know it). The identifier is tried as written (`arrow_back`, `chevron.left`, an alias or an
/// outline alias such as `favorite_border`), then as the snake_case of a PascalCase / camelCase
/// identifier (Compose `Icons.Filled.ArrowBack` is `arrow_back`, `Looks3` is `looks_3`).
pub fn find_identifier(name: &str) -> Option<IconMatch<'static>> {
    let t = table();
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    t.find(name).or_else(|| {
        let snake = pascal_to_snake(name);
        if snake == name {
            None
        } else {
            t.find(&snake)
        }
    })
}

/// `ArrowBack` -> `arrow_back`, `Looks3` -> `looks_3`, `Battery5Bar` -> `battery_5_bar`, and
/// Compose's `_3dRotation` (a leading `_` makes a digit-first name an identifier) ->
/// `3d_rotation`; a name that is already snake_case (or dotted) is returned unchanged.
pub fn pascal_to_snake(s: &str) -> String {
    let s = if s.starts_with('_') && s[1..].starts_with(|c: char| c.is_ascii_digit()) {
        &s[1..]
    } else {
        s
    };
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev: Option<char> = None;
    for c in s.chars() {
        let boundary = match prev {
            Some(p) if c.is_ascii_uppercase() => p.is_ascii_lowercase() || p.is_ascii_digit(),
            Some(p) if c.is_ascii_digit() => p.is_ascii_alphabetic(),
            _ => false,
        };
        if boundary && !out.ends_with('_') {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
        prev = Some(c);
    }
    out
}

/// The name in the table that `name` reaches by dropping only trailing variant parts, for a
/// name the table doesn't know: `arrow.up.circle.fill` is `arrow.up`, `airplane.circle.fill` is
/// `airplane`, `delete_outlined` is `delete`. The variant parts are the SF Symbols `fill`,
/// `circle`, `square`, `rectangle` and `inverse`, and the Material `_outlined`, `_outline`,
/// `_filled`, `_circle`, `_rounded`, `_sharp` and `_twotone`. Dropping one keeps the symbol and
/// changes only its frame or fill, so the author's meaning holds. `None` when `name` is known,
/// or when no such name is.
pub fn catalog_variant(name: &str) -> Option<String> {
    const SF_VARIANTS: [&str; 5] = ["fill", "circle", "square", "rectangle", "inverse"];
    const MATERIAL_VARIANTS: [&str; 7] =
        ["outlined", "outline", "filled", "circle", "rounded", "sharp", "twotone"];
    let t = table();
    if name.is_empty() || t.find(name).is_some() {
        return None;
    }
    let (sep, variants): (char, &[&str]) =
        if name.contains('.') { ('.', &SF_VARIANTS) } else { ('_', &MATERIAL_VARIANTS) };
    let mut parts: Vec<&str> = name.split(sep).collect();
    while parts.len() > 1 && parts.last().is_some_and(|p| variants.contains(p)) {
        parts.pop();
        let candidate = parts.join(&sep.to_string());
        if t.find(&candidate).is_some() {
            return Some(candidate);
        }
    }
    None
}

/// Strips the token spellings an icon name may arrive in (`var(--sys-icon-back)`, `$sys.icon.back`,
/// `--sys-icon-back`, `sys-icon-back`, `sys.icon.back`) down to the bare name (`back`).
pub fn semantic_key(raw: &str) -> &str {
    let trimmed = raw.trim();
    let unwrapped = trimmed
        .strip_prefix("var(")
        .and_then(|s| s.strip_suffix(')'))
        .map(|s| s.split(',').next().unwrap_or(s).trim())
        .or_else(|| trimmed.strip_prefix('$'))
        .unwrap_or(trimmed);
    unwrapped
        .strip_prefix("--sys-icon-")
        .or_else(|| unwrapped.strip_prefix("sys-icon-"))
        .or_else(|| unwrapped.strip_prefix("sys.icon."))
        .unwrap_or(unwrapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_identifier_reads_dialect_spellings() {
        let name = |s: &str| find_identifier(s).map(|m| m.name);
        assert_eq!(name("arrow_back"), Some("back"));
        assert_eq!(name("ArrowBack"), Some("back"), "Compose PascalCase");
        assert_eq!(name("chevron.backward"), Some("back"), "an SF Symbol");
        assert_eq!(name("Videocam"), Some("videocam"));
        assert_eq!(name("cottage"), Some("home"));
        assert_eq!(name("arrowtriangle.backward"), Some("arrow_left"));
        assert_eq!(name("arrowtriangle.forward"), Some("arrow_right"));
        assert_eq!(name("arrowtriangle.up"), Some("dropup"));
        assert!(find_identifier("FavoriteBorder").is_some_and(|m| m.implies_outline));
        assert_eq!(name(" settings "), Some("settings"));
        assert_eq!(name("NotAnIcon"), None);
        assert_eq!(name(""), None);
        assert_eq!(pascal_to_snake("Looks3"), "looks_3");
        assert_eq!(pascal_to_snake("Battery5Bar"), "battery_5_bar");
        assert_eq!(pascal_to_snake("_3dRotation"), "3d_rotation");
        assert_eq!(pascal_to_snake("battery_5_bar"), "battery_5_bar");
        assert_eq!(pascal_to_snake("chevron.left"), "chevron.left");
    }

    #[test]
    fn catalog_variant_drops_only_frame_and_fill_parts() {
        assert_eq!(catalog_variant("arrow.up.circle.fill").as_deref(), Some("arrow.up"));
        assert_eq!(catalog_variant("airplane.circle.fill").as_deref(), Some("airplane"));
        assert_eq!(catalog_variant("lock.shield.fill"), None, "shield is a different symbol");
        assert_eq!(catalog_variant("bolt.heart.fill"), None, "heart is a different symbol");
        assert_eq!(catalog_variant("airplane"), None, "a known name needs no variant");
        assert_eq!(catalog_variant("snowflake"), None);
        assert_eq!(catalog_variant(""), None);
        let known_material = table().entries().next().map(|(_, e)| e.material.clone()).unwrap();
        assert_eq!(
            catalog_variant(&format!("{known_material}_outlined")).as_deref(),
            Some(known_material.as_str())
        );
    }

    #[test]
    fn table_parses_and_names_are_unique() {
        let t = table();
        assert!(t.entries().count() >= 100);
        for (name, e) in t.entries() {
            assert!(!e.sf.is_empty() && !e.material.is_empty(), "{name}");
            assert!(!name.contains(':') && !name.contains('.'), "{name} must be a bare name");
        }
    }

    #[test]
    fn names_aliases_and_glyph_values_resolve() {
        let t = table();
        for key in ["back", "arrow_back", "chevron.backward"] {
            assert_eq!(t.lookup(key).map(|(n, _)| n), Some("back"), "{key}");
            assert_eq!(t.resolve(key, IconSet::SfSymbols), "chevron.backward");
            assert_eq!(t.resolve(key, IconSet::Material), "arrow_back");
        }
        assert_eq!(t.lookup("overflow").map(|(n, _)| n), Some("more"));
        assert_eq!(t.resolve("overflow", IconSet::Material), "more_horiz");
        // A shared SF value belongs to the first entry that lists it.
        assert_eq!(t.lookup("ellipsis").map(|(n, _)| n), Some("more"));
        assert_eq!(t.resolve("more_vert", IconSet::SfSymbols), "ellipsis");
        assert_eq!(t.resolve("more_vert", IconSet::Material), "more_vert");
        // File order, not key order: `menu` precedes `drag_handle`.
        assert_eq!(t.lookup("line.3.horizontal").map(|(n, _)| n), Some("menu"));
    }

    #[test]
    fn unknown_names_pass_through_and_prefixes_pick_a_set() {
        let t = table();
        assert_eq!(t.resolve("not_an_icon", IconSet::Material), "not_an_icon");
        assert_eq!(t.resolve("sf:wand.and.stars", IconSet::SfSymbols), "wand.and.stars");
        assert_eq!(t.resolve("sf:wand.and.stars", IconSet::Material), "");
        assert_eq!(t.resolve("material:auto_awesome", IconSet::Material), "auto_awesome");
        assert_eq!(t.resolve("material:auto_awesome", IconSet::SfSymbols), "");
    }

    #[test]
    fn outline_aliases_imply_the_outline_and_chevron_spellings_resolve() {
        let t = table();
        let m = t.find("favorite_border").unwrap();
        assert_eq!((m.name, m.implies_outline), ("favorite", true));
        assert!(!t.find("favorite").unwrap().implies_outline);
        assert_eq!(t.resolve("favorite_border", IconSet::SfSymbols), "heart");
        assert_eq!(t.flags("favorite_border"), FLAG_IMPLIES_OUTLINE);
        assert_eq!(t.flags("back"), FLAG_MIRROR_RTL);
        assert_eq!(t.flags("not_an_icon"), 0);
        // The SF spellings authors used before the table existed.
        assert_eq!(t.lookup("chevron.left").map(|(n, _)| n), Some("chevron_left"));
        assert_eq!(t.resolve("chevron.right", IconSet::SfSymbols), "chevron.forward");
        assert!(t.mirrors_in_rtl("chevron.left"));
        // A semantic name beats a glyph value: SF `forward` is fast_forward's glyph.
        assert_eq!(t.lookup("forward").map(|(n, _)| n), Some("forward"));
    }

    #[test]
    fn mirroring_follows_the_table() {
        let t = table();
        assert!(t.mirrors_in_rtl("back"));
        assert!(t.mirrors_in_rtl("arrow_forward"));
        assert!(!t.mirrors_in_rtl("share"));
        assert!(!t.mirrors_in_rtl("not_an_icon"));
    }

    #[test]
    fn semantic_key_strips_token_spellings() {
        for raw in
            ["back", " back ", "var(--sys-icon-back)", "var(--sys-icon-back, x)", "$sys.icon.back"]
        {
            assert_eq!(semantic_key(raw), "back", "{raw}");
        }
        assert_eq!(semantic_key("--sys-icon-back"), "back");
        assert_eq!(semantic_key("sys-icon-back"), "back");
        assert_eq!(semantic_key("sf:xmark"), "sf:xmark");
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let json = r#"{"icons": {
            "a": {"sf": "x", "material": "y", "aliases": ["b"]},
            "b": {"sf": "z", "material": "w"}
        }}"#;
        assert!(IconTable::parse(json).unwrap_err().contains("\"b\""));
        let json = r#"{"icons": {
            "a": {"sf": "x", "material": "y", "outline_aliases": ["c"]},
            "b": {"sf": "z", "material": "w", "aliases": ["c"]}
        }}"#;
        assert!(IconTable::parse(json).unwrap_err().contains("\"c\""));
    }
}
