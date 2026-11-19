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

//! Vector icon configuration (`icons`) and app mark (`app_icon`) parsing for
//! `aether_app_config.json`.
//!
//! ```json
//! "app_icon": {
//!   "light": "/images/app_mark_black.svg",
//!   "dark": "/images/app_mark_white.svg"
//! },
//! "icons": {
//!   "material": {
//!     "weight": 400,
//!     "grade": 0,
//!     "include": ["trending_up", "rocket_launch"]
//!   },
//!   "custom": {
//!     "dir": "icons",
//!     "entries": {
//!       "brand_mark": { "src": "icons/brand/mark.svg", "tint": "original" },
//!       "receipt_check": { "src": "icons/receipt_check.svg", "mirror_rtl": true }
//!     },
//!     "overrides": {
//!       "home": { "src": "icons/home_brand.svg", "platforms": ["android", "web", "flutter"] }
//!     }
//!   }
//! }
//! ```
//!
//! This module has no protobuf or font/SVG dependency so compilers, the server,
//! Studio, and the bundler share one parser and validation pass.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::icons;

/// Named weight steps supported by the Material Symbols variable fonts.
pub const MATERIAL_WEIGHT_STEPS: [i32; 7] = [100, 200, 300, 400, 500, 600, 700];

/// Default Material Symbols weight when unset.
pub const DEFAULT_MATERIAL_WEIGHT: i32 = 400;

/// Default Material Symbols grade when unset (`-25`..=`200`).
pub const DEFAULT_MATERIAL_GRADE: i32 = 0;

/// Snaps a positive CSS / typography weight (`1`..=`1000`) to the nearest
/// 100-step Material Symbols instance (`100`..=`700`). Non-positive values
/// return `0` (meaning "use the app default weight").
#[inline]
pub fn snap_icon_weight(weight: i32) -> i32 {
    if weight <= 0 {
        return 0;
    }
    let clamped = weight.clamp(100, 700);
    ((clamped + 50) / 100) * 100
}

/// How a custom SVG icon's colors are rendered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IconTintMode {
    /// Collapses every visible fill and stroke to `currentColor` (the icon node's tint).
    #[default]
    Current,
    /// Preserves the SVG's own solid colors (`argb`), for multi-color brand marks.
    Original,
}

impl IconTintMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Original => "original",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "current" => Some(Self::Current),
            "original" => Some(Self::Original),
            _ => None,
        }
    }
}

/// Target platform selector in `icons.custom.overrides.<name>.platforms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IconOverridePlatform {
    Android,
    Ios,
    Web,
    Flutter,
    Macos,
    Linux,
    Windows,
}

impl IconOverridePlatform {
    /// Default override target platforms when `platforms` is omitted: overrides
    /// Material-backed clients while preserving native SF Symbols on iOS unless
    /// `"ios"` is explicitly listed.
    pub const DEFAULT_NON_IOS: [Self; 3] = [Self::Android, Self::Web, Self::Flutter];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Web => "web",
            Self::Flutter => "flutter",
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "android" => Some(Self::Android),
            "ios" => Some(Self::Ios),
            "web" => Some(Self::Web),
            "flutter" => Some(Self::Flutter),
            "macos" => Some(Self::Macos),
            "linux" => Some(Self::Linux),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }
}

/// Parsed `icons.material` settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialIconsConfig {
    /// App-wide default Material Symbols weight (`100`..=`700`, snapped to 100s).
    pub weight: i32,
    /// App-wide Material Symbols grade (`-25`..=`200`).
    pub grade: i32,
    /// Explicit Material icon names (`snake_case`, without `material:` prefix)
    /// to ship for dynamic runtime expressions. Sorted and deduplicated.
    pub include: Vec<String>,
}

impl Default for MaterialIconsConfig {
    fn default() -> Self {
        Self { weight: DEFAULT_MATERIAL_WEIGHT, grade: DEFAULT_MATERIAL_GRADE, include: Vec::new() }
    }
}

/// One custom SVG icon entry in `icons.custom.entries` (or discovered from `icons.custom.dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomIconEntry {
    /// Relative path to the `.svg` file (under `src/` or the app directory).
    pub src: String,
    pub tint: IconTintMode,
    pub mirror_rtl: bool,
    /// Optional viewBox override (`"min_x min_y width height"`).
    pub view_box: Option<String>,
}

/// One catalog icon override in `icons.custom.overrides`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogIconOverride {
    /// Canonical semantic name of the overridden catalog entry (`icons::table()`).
    pub semantic_name: String,
    /// Relative path to the `.svg` file.
    pub src: String,
    pub tint: IconTintMode,
    /// Overrides the catalog entry's `mirror_rtl` when `Some(...)`.
    pub mirror_rtl: Option<bool>,
    /// Optional viewBox override (`"min_x min_y width height"`).
    pub view_box: Option<String>,
    /// Target platforms where this override replaces the catalog glyph.
    pub platforms: Vec<IconOverridePlatform>,
}

/// Parsed `icons.custom` settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomIconsConfig {
    /// Optional directory scanned for `*.svg` files (`<stem>.svg` -> icon `<stem>`).
    pub dir: Option<String>,
    /// Explicit custom icon declarations keyed by icon name.
    pub entries: BTreeMap<String, CustomIconEntry>,
    /// Catalog overrides keyed by canonical catalog semantic name.
    pub overrides: BTreeMap<String, CatalogIconOverride>,
}

/// Validated top-level `icons` configuration from `aether_app_config.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IconsConfig {
    pub material: MaterialIconsConfig,
    pub custom: CustomIconsConfig,
}

const ICONS_KEYS: &[&str] = &["material", "custom"];
const MATERIAL_KEYS: &[&str] = &["weight", "grade", "include"];
const CUSTOM_KEYS: &[&str] = &["dir", "entries", "overrides"];
const ENTRY_KEYS: &[&str] = &["src", "tint", "mirror_rtl", "view_box"];
const OVERRIDE_KEYS: &[&str] = &["src", "tint", "mirror_rtl", "view_box", "platforms"];

/// Resolves the app's own mark (`app_icon`, deprecated `icon`, or `logo` fallback)
/// from `aether_app_config.json`, returning `(resolved_value, deprecation_warning)`.
pub fn resolve_app_icon_value(config: &Value) -> (Option<&Value>, Option<String>) {
    let app_icon = config.get("app_icon").filter(|v| !v.is_null());
    let legacy_icon = config.get("icon").filter(|v| !v.is_null());
    let warning = match (app_icon.is_some(), legacy_icon.is_some()) {
        (true, true) => Some(
            "top-level `icon` in aether_app_config.json is deprecated and ignored because \
             `app_icon` is also set; remove `icon`"
                .to_string(),
        ),
        (false, true) => Some(
            "top-level `icon` in aether_app_config.json is deprecated; rename it to `app_icon` \
             (`icons` configures vector icon assets)"
                .to_string(),
        ),
        _ => None,
    };
    let resolved = app_icon.or(legacy_icon).or_else(|| config.get("logo").filter(|v| !v.is_null()));
    (resolved, warning)
}

/// Parses and validates a 4-number SVG `viewBox` (`"min_x min_y width height"`).
pub fn parse_view_box_numbers(raw: &str) -> Result<[f32; 4], String> {
    let parts: Vec<&str> = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 4 {
        return Err(format!(
            "view_box `{raw}` must contain 4 numbers (`min_x min_y width height`)"
        ));
    }
    let mut nums = [0.0f32; 4];
    for (i, p) in parts.iter().enumerate() {
        let v: f32 =
            p.parse().map_err(|_| format!("view_box `{raw}` contains invalid number `{p}`"))?;
        if !v.is_finite() {
            return Err(format!("view_box `{raw}` contains non-finite number `{p}`"));
        }
        nums[i] = v;
    }
    if nums[2] <= 0.0 || nums[3] <= 0.0 {
        return Err(format!(
            "view_box `{raw}` must have positive width and height (got {} x {})",
            nums[2], nums[3]
        ));
    }
    Ok(nums)
}

fn validate_relative_svg_path(
    raw: &str,
    field_label: &str,
    must_end_svg: bool,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("`{field_label}` must not be empty"));
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return Err(format!(
            "`{field_label}` (`{trimmed}`) must be a relative path inside the app, not an absolute path"
        ));
    }
    for comp in p.components() {
        if matches!(comp, Component::ParentDir | Component::Prefix(_)) {
            return Err(format!(
                "`{field_label}` (`{trimmed}`) must not traverse parent directories (`..`)"
            ));
        }
    }
    if must_end_svg && !trimmed.to_ascii_lowercase().ends_with(".svg") {
        return Err(format!("`{field_label}` (`{trimmed}`) must point to a `.svg` file"));
    }
    Ok(trimmed.replace('\\', "/"))
}

/// Validates a custom icon name (bare identifier, no `material:` / `sf:` / `app:` prefix,
/// no collision with `core/styles/icons.json`).
pub fn validate_custom_icon_name(name: &str, context: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(format!("{context}: custom icon name must not be empty"));
    }
    if trimmed.contains(':') {
        return Err(format!(
            "{context}: custom icon name `{trimmed}` must not contain `:` \
             (use bare `{}` in config; `<Icon name=\"app:{}\"/>` is accepted automatically)",
            trimmed.split(':').next_back().unwrap_or(trimmed),
            trimmed.split(':').next_back().unwrap_or(trimmed)
        ));
    }
    if !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!(
            "{context}: custom icon name `{trimmed}` may only contain ASCII letters, digits, `_`, and `-`"
        ));
    }
    if let Some(m) = icons::find_identifier(trimmed)
        .or_else(|| icons::find_identifier(&trimmed.replace('-', "_")))
    {
        return Err(format!(
            "{context}: custom icon `{trimmed}` collides with built-in catalog icon `{}` \
             (Material `{}`, SF `{}`); use `icons.custom.overrides` to replace a catalog icon",
            m.name, m.entry.material, m.entry.sf
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_material_symbol_identifier(raw: &str, context: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let bare = trimmed.strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(trimmed);
    if bare.is_empty()
        || !bare.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!(
            "{context}: `{raw}` is not a valid Material icon name (expected lowercase `snake_case`, e.g. `trending_up`)"
        ));
    }
    Ok(bare.to_string())
}

impl IconsConfig {
    /// Parses and validates the top-level `icons` section of `aether_app_config.json`.
    /// Does not touch the filesystem; call [`Self::discover_dir_entries`] to merge
    /// `icons.custom.dir` `*.svg` files once the app root is known.
    pub fn from_app_config(config: &Value) -> Result<Self, String> {
        let icons_obj = match config.get("icons") {
            None | Some(Value::Null) => return Ok(Self::default()),
            Some(Value::Object(m)) => m,
            Some(other) => {
                return Err(format!(
                    "`icons` must be an object (`{{ \"material\": ..., \"custom\": ... }}`), not {other}"
                ))
            }
        };
        if let Some(unknown) = icons_obj.keys().find(|k| !ICONS_KEYS.contains(&k.as_str())) {
            return Err(format!(
                "`icons.{unknown}` is not a valid setting; use `material` or `custom`"
            ));
        }

        let material = match icons_obj.get("material") {
            None | Some(Value::Null) => MaterialIconsConfig::default(),
            Some(Value::Object(m)) => parse_material_config(m)?,
            Some(other) => return Err(format!("`icons.material` must be an object, not {other}")),
        };

        let custom = match icons_obj.get("custom") {
            None | Some(Value::Null) => CustomIconsConfig::default(),
            Some(Value::Object(m)) => parse_custom_config(m)?,
            Some(other) => return Err(format!("`icons.custom` must be an object, not {other}")),
        };

        Ok(Self { material, custom })
    }

    /// Scans `icons.custom.dir` (resolved under `<app_dir>/src/<dir>` first, then
    /// `<app_dir>/<dir>`) for `*.svg` files and inserts any stem not already declared in
    /// `icons.custom.entries`. Explicit `entries` win over directory-discovered defaults.
    pub fn discover_dir_entries(&mut self, app_dir: &Path) -> Result<(), String> {
        let Some(rel_dir) = self.custom.dir.clone() else {
            return Ok(());
        };
        let src_candidate = app_dir.join("src").join(&rel_dir);
        let root_candidate = app_dir.join(&rel_dir);
        let (scan_dir, prefix_rel) = if src_candidate.is_dir() {
            (src_candidate, rel_dir)
        } else if root_candidate.is_dir() {
            (root_candidate, rel_dir)
        } else {
            return Ok(());
        };

        let mut discovered = Vec::new();
        collect_svg_files_flat_or_nested(&scan_dir, &scan_dir, &prefix_rel, &mut discovered)?;
        discovered.sort_by(|a, b| a.0.cmp(&b.0));

        let mut seen_stems: BTreeMap<String, String> = BTreeMap::new();
        for (stem, rel_svg) in discovered {
            if let Some(prev) = seen_stems.insert(stem.clone(), rel_svg.clone()) {
                return Err(format!(
                    "`icons.custom.dir` contains duplicate icon stem `{stem}` (`{prev}` and `{rel_svg}`); \
                     rename one file or declare distinct names in `icons.custom.entries`"
                ));
            }
            if self.custom.entries.contains_key(&stem) {
                continue;
            }
            let validated_name =
                validate_custom_icon_name(&stem, &format!("`icons.custom.dir` (`{rel_svg}`)"))?;
            self.custom.entries.insert(
                validated_name,
                CustomIconEntry {
                    src: rel_svg,
                    tint: IconTintMode::Current,
                    mirror_rtl: false,
                    view_box: None,
                },
            );
        }
        Ok(())
    }

    /// Resolves a relative SVG `src` path (`icons/brand.svg`) against `<app_dir>/src/<src>`
    /// first, then `<app_dir>/<src>`.
    pub fn resolve_svg_path(app_dir: &Path, src: &str) -> PathBuf {
        let trimmed = src.trim().trim_start_matches('/');
        let in_src = app_dir.join("src").join(trimmed);
        if in_src.is_file() {
            return in_src;
        }
        let in_app = app_dir.join(trimmed);
        if in_app.is_file() {
            return in_app;
        }
        in_src
    }

    /// Validates custom icon names and `icons.material.include` against the Material Symbols
    /// glyph index (`is_material_symbol`):
    /// - Any custom icon name matching a Material Symbol name is rejected as a collision.
    /// - Any `icons.material.include` name missing from the Material Symbols font is rejected.
    pub fn validate_against_material_font(
        &self,
        is_material_symbol: impl Fn(&str) -> bool,
        suggest_material: impl Fn(&str) -> Option<&'static str>,
    ) -> Result<(), String> {
        for name in self.custom.entries.keys() {
            let snake = icons::pascal_to_snake(name).replace('-', "_");
            if is_material_symbol(name) || is_material_symbol(&snake) {
                let matched = if is_material_symbol(name) { name.as_str() } else { snake.as_str() };
                return Err(format!(
                    "`icons.custom` icon `{name}` collides with Material Symbols icon `{matched}`; \
                     choose an app-specific name (e.g. `brand_{snake}`) or use `<Icon name=\"material:{matched}\"/>`"
                ));
            }
        }
        for inc in &self.material.include {
            if !is_material_symbol(inc) {
                let hint = suggest_material(inc)
                    .map(|s| format!(" (did you mean `{s}`?)"))
                    .unwrap_or_default();
                return Err(format!(
                    "`icons.material.include` entry `{inc}` does not exist in Material Symbols{hint}"
                ));
            }
        }
        Ok(())
    }

    /// Returns `true` when `key` (bare or `app:<name>`) names a declared custom icon.
    pub fn has_custom_icon(&self, key: &str) -> bool {
        let bare = key.trim().strip_prefix(icons::APP_PREFIX).unwrap_or(key.trim());
        self.custom.entries.contains_key(bare)
    }

    /// Canonical custom icon name if `key` (bare or `app:<name>`) matches `icons.custom.entries`.
    pub fn resolve_custom_icon<'a>(&'a self, key: &str) -> Option<(&'a str, &'a CustomIconEntry)> {
        let bare = key.trim().strip_prefix(icons::APP_PREFIX).unwrap_or(key.trim());
        self.custom.entries.get_key_value(bare).map(|(k, v)| (k.as_str(), v))
    }

    /// Sorted list of custom icon names (for `CompileOptions`).
    pub fn custom_icon_names(&self) -> BTreeSet<String> {
        self.custom.entries.keys().cloned().collect()
    }
}

fn collect_svg_files_flat_or_nested(
    base_dir: &Path,
    curr_dir: &Path,
    prefix_rel: &str,
    out: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(curr_dir)
        .map_err(|e| format!("failed to read `icons.custom.dir` `{}`: {e}", curr_dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.')) {
            continue;
        }
        if path.is_dir() {
            collect_svg_files_flat_or_nested(base_dir, &path, prefix_rel, out)?;
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let rel_under_base =
                path.strip_prefix(base_dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let rel_svg = format!("{}/{}", prefix_rel.trim_end_matches('/'), rel_under_base);
            out.push((stem.to_string(), rel_svg));
        }
    }
    Ok(())
}

fn parse_material_config(
    m: &serde_json::Map<String, Value>,
) -> Result<MaterialIconsConfig, String> {
    if let Some(unknown) = m.keys().find(|k| !MATERIAL_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`icons.material.{unknown}` is not a valid setting; use `weight`, `grade`, or `include`"
        ));
    }
    let weight = match m.get("weight") {
        None | Some(Value::Null) => DEFAULT_MATERIAL_WEIGHT,
        Some(Value::Number(n)) => {
            let Some(w) = n.as_i64() else {
                return Err(format!(
                    "`icons.material.weight` must be an integer 100..=700, not {n}"
                ));
            };
            if !(100..=700).contains(&w) {
                return Err(format!(
                    "`icons.material.weight` must be between 100 and 700 (got {w})"
                ));
            }
            snap_icon_weight(w as i32)
        }
        Some(other) => {
            return Err(format!(
                "`icons.material.weight` must be an integer 100..=700, not {other}"
            ))
        }
    };

    let grade = match m.get("grade") {
        None | Some(Value::Null) => DEFAULT_MATERIAL_GRADE,
        Some(Value::Number(n)) => {
            let Some(g) = n.as_i64() else {
                return Err(format!(
                    "`icons.material.grade` must be an integer -25..=200, not {n}"
                ));
            };
            if !(-25..=200).contains(&g) {
                return Err(format!(
                    "`icons.material.grade` must be between -25 and 200 (got {g})"
                ));
            }
            g as i32
        }
        Some(other) => {
            return Err(format!("`icons.material.grade` must be an integer -25..=200, not {other}"))
        }
    };

    let mut include = Vec::new();
    match m.get("include") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                let Some(s) = item.as_str() else {
                    return Err(format!(
                        "`icons.material.include[{i}]` must be a string icon name, not {item}"
                    ));
                };
                include.push(validate_material_symbol_identifier(
                    s,
                    &format!("`icons.material.include[{i}]`"),
                )?);
            }
            include.sort();
            include.dedup();
        }
        Some(other) => {
            return Err(format!(
                "`icons.material.include` must be an array of icon names, not {other}"
            ))
        }
    }

    Ok(MaterialIconsConfig { weight, grade, include })
}

fn parse_custom_config(m: &serde_json::Map<String, Value>) -> Result<CustomIconsConfig, String> {
    if let Some(unknown) = m.keys().find(|k| !CUSTOM_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`icons.custom.{unknown}` is not a valid setting; use `dir`, `entries`, or `overrides`"
        ));
    }

    let dir = match m.get("dir") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(validate_relative_svg_path(s, "icons.custom.dir", false)?),
        Some(other) => {
            return Err(format!("`icons.custom.dir` must be a string path, not {other}"))
        }
    };

    let mut entries = BTreeMap::new();
    match m.get("entries") {
        None | Some(Value::Null) => {}
        Some(Value::Object(obj)) => {
            for (raw_name, val) in obj {
                let name = validate_custom_icon_name(raw_name, "`icons.custom.entries`")?;
                let entry = parse_custom_entry(val, &format!("icons.custom.entries.{name}"))?;
                entries.insert(name, entry);
            }
        }
        Some(other) => {
            return Err(format!("`icons.custom.entries` must be an object, not {other}"))
        }
    }

    let mut overrides = BTreeMap::new();
    match m.get("overrides") {
        None | Some(Value::Null) => {}
        Some(Value::Object(obj)) => {
            for (raw_key, val) in obj {
                let trimmed = raw_key.trim();
                let Some(cat_match) = icons::table().find(trimmed) else {
                    return Err(format!(
                        "`icons.custom.overrides.{trimmed}` does not match any catalog icon in \
                         `core/styles/icons.json`; declare new app icons under `icons.custom.entries`"
                    ));
                };
                let sem = cat_match.name.to_string();
                if overrides.contains_key(&sem) {
                    return Err(format!(
                        "`icons.custom.overrides.{trimmed}` duplicates an override already defined for catalog icon `{sem}`"
                    ));
                }
                let ov = parse_catalog_override(
                    val,
                    &sem,
                    &format!("icons.custom.overrides.{trimmed}"),
                )?;
                overrides.insert(sem, ov);
            }
        }
        Some(other) => {
            return Err(format!("`icons.custom.overrides` must be an object, not {other}"))
        }
    }

    Ok(CustomIconsConfig { dir, entries, overrides })
}

fn parse_custom_entry(val: &Value, label: &str) -> Result<CustomIconEntry, String> {
    if let Some(s) = val.as_str() {
        return Ok(CustomIconEntry {
            src: validate_relative_svg_path(s, label, true)?,
            tint: IconTintMode::Current,
            mirror_rtl: false,
            view_box: None,
        });
    }
    let Some(obj) = val.as_object() else {
        return Err(format!("`{label}` must be a string `.svg` path or an object, not {val}"));
    };
    if let Some(unknown) = obj.keys().find(|k| !ENTRY_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`{label}.{unknown}` is not a valid setting; use `src`, `tint`, `mirror_rtl`, or `view_box`"
        ));
    }
    let src_val = obj
        .get("src")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{label}.src` is required and must be a `.svg` path string"))?;
    let src = validate_relative_svg_path(src_val, &format!("{label}.src"), true)?;

    let tint = match obj.get("tint") {
        None | Some(Value::Null) => IconTintMode::Current,
        Some(Value::String(s)) => IconTintMode::parse(s).ok_or_else(|| {
            format!("`{label}.tint` must be `\"current\"` or `\"original\"`, not `{s}`")
        })?,
        Some(other) => {
            return Err(format!(
                "`{label}.tint` must be `\"current\"` or `\"original\"`, not {other}"
            ))
        }
    };

    let mirror_rtl = match obj.get("mirror_rtl") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(other) => return Err(format!("`{label}.mirror_rtl` must be a boolean, not {other}")),
    };

    let view_box = parse_optional_view_box(obj.get("view_box"), &format!("{label}.view_box"))?;

    Ok(CustomIconEntry { src, tint, mirror_rtl, view_box })
}

fn parse_catalog_override(
    val: &Value,
    semantic_name: &str,
    label: &str,
) -> Result<CatalogIconOverride, String> {
    if let Some(s) = val.as_str() {
        return Ok(CatalogIconOverride {
            semantic_name: semantic_name.to_string(),
            src: validate_relative_svg_path(s, label, true)?,
            tint: IconTintMode::Current,
            mirror_rtl: None,
            view_box: None,
            platforms: IconOverridePlatform::DEFAULT_NON_IOS.to_vec(),
        });
    }
    let Some(obj) = val.as_object() else {
        return Err(format!("`{label}` must be a string `.svg` path or an object, not {val}"));
    };
    if let Some(unknown) = obj.keys().find(|k| !OVERRIDE_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "`{label}.{unknown}` is not a valid setting; use `src`, `tint`, `mirror_rtl`, `view_box`, or `platforms`"
        ));
    }
    let src_val = obj
        .get("src")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{label}.src` is required and must be a `.svg` path string"))?;
    let src = validate_relative_svg_path(src_val, &format!("{label}.src"), true)?;

    let tint = match obj.get("tint") {
        None | Some(Value::Null) => IconTintMode::Current,
        Some(Value::String(s)) => IconTintMode::parse(s).ok_or_else(|| {
            format!("`{label}.tint` must be `\"current\"` or `\"original\"`, not `{s}`")
        })?,
        Some(other) => {
            return Err(format!(
                "`{label}.tint` must be `\"current\"` or `\"original\"`, not {other}"
            ))
        }
    };

    let mirror_rtl = match obj.get("mirror_rtl") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(other) => return Err(format!("`{label}.mirror_rtl` must be a boolean, not {other}")),
    };

    let view_box = parse_optional_view_box(obj.get("view_box"), &format!("{label}.view_box"))?;

    let platforms = match obj.get("platforms") {
        None | Some(Value::Null) => IconOverridePlatform::DEFAULT_NON_IOS.to_vec(),
        Some(Value::Array(items)) => {
            if items.is_empty() {
                return Err(format!("`{label}.platforms` must not be empty"));
            }
            let mut list = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let Some(s) = item.as_str() else {
                    return Err(format!("`{label}.platforms[{i}]` must be a string, not {item}"));
                };
                let p = IconOverridePlatform::parse(s).ok_or_else(|| {
                    format!(
                        "`{label}.platforms[{i}]` (`{s}`) is not a supported platform \
                         (expected `android`, `ios`, `web`, `flutter`, `macos`, `linux`, or `windows`)"
                    )
                })?;
                list.push(p);
            }
            list.sort();
            list.dedup();
            list
        }
        Some(other) => {
            return Err(format!(
                "`{label}.platforms` must be an array of platform names, not {other}"
            ))
        }
    };

    Ok(CatalogIconOverride {
        semantic_name: semantic_name.to_string(),
        src,
        tint,
        mirror_rtl,
        view_box,
        platforms,
    })
}

fn parse_optional_view_box(val: Option<&Value>, label: &str) -> Result<Option<String>, String> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let nums = parse_view_box_numbers(s).map_err(|e| format!("`{label}`: {e}"))?;
            Ok(Some(format!(
                "{} {} {} {}",
                fmt_vb_num(nums[0]),
                fmt_vb_num(nums[1]),
                fmt_vb_num(nums[2]),
                fmt_vb_num(nums[3])
            )))
        }
        Some(other) => {
            Err(format!("`{label}` must be a string `\"min_x min_y width height\"`, not {other}"))
        }
    }
}

fn fmt_vb_num(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let mut s = format!("{rounded:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_full_icons_config_and_snaps_weights() {
        let cfg_json = json!({
            "app_icon": {
                "light": "/images/mark_light.svg",
                "dark": "/images/mark_dark.svg"
            },
            "icons": {
                "material": {
                    "weight": 450,
                    "grade": 25,
                    "include": ["material:trending_up", "rocket_launch", "trending_up"]
                },
                "custom": {
                    "dir": "icons",
                    "entries": {
                        "brand_mark": {
                            "src": "icons/brand/mark.svg",
                            "tint": "original",
                            "view_box": "0 0 32.0 32"
                        },
                        "receipt_check": {
                            "src": "icons/receipt_check.svg",
                            "mirror_rtl": true
                        }
                    },
                    "overrides": {
                        "home": {
                            "src": "icons/home_brand.svg",
                            "platforms": ["web", "android", "flutter"]
                        }
                    }
                }
            }
        });

        let (app_icon, warn) = resolve_app_icon_value(&cfg_json);
        assert!(app_icon.is_some());
        assert!(warn.is_none());

        let parsed = IconsConfig::from_app_config(&cfg_json).expect("valid icons config");
        assert_eq!(parsed.material.weight, 500);
        assert_eq!(parsed.material.grade, 25);
        assert_eq!(parsed.material.include, vec!["rocket_launch", "trending_up"]);
        assert_eq!(parsed.custom.dir.as_deref(), Some("icons"));
        assert!(parsed.has_custom_icon("brand_mark"));
        assert!(parsed.has_custom_icon("app:brand_mark"));
        let brand = parsed.custom.entries.get("brand_mark").expect("brand_mark");
        assert_eq!(brand.tint, IconTintMode::Original);
        assert_eq!(brand.view_box.as_deref(), Some("0 0 32 32"));

        let home_ov = parsed.custom.overrides.get("home").expect("home override");
        assert_eq!(
            home_ov.platforms,
            vec![
                IconOverridePlatform::Android,
                IconOverridePlatform::Web,
                IconOverridePlatform::Flutter,
            ]
        );
    }

    #[test]
    fn app_icon_deprecation_warning_and_precedence() {
        let legacy_only = json!({ "icon": "/favicon.svg" });
        let (val, warn) = resolve_app_icon_value(&legacy_only);
        assert_eq!(val.and_then(Value::as_str), Some("/favicon.svg"));
        assert!(warn.as_deref().unwrap_or("").contains("rename it to `app_icon`"));

        let both = json!({ "app_icon": "/new.svg", "icon": "/old.svg" });
        let (val2, warn2) = resolve_app_icon_value(&both);
        assert_eq!(val2.and_then(Value::as_str), Some("/new.svg"));
        assert!(warn2.as_deref().unwrap_or("").contains("ignored because `app_icon` is also set"));
    }

    #[test]
    fn rejects_catalog_and_material_collisions_and_bad_paths() {
        let catalog_collision = json!({
            "icons": {
                "custom": {
                    "entries": {
                        "home": "icons/home.svg"
                    }
                }
            }
        });
        let err = IconsConfig::from_app_config(&catalog_collision).unwrap_err();
        assert!(err.contains("collides with built-in catalog icon"), "{err}");

        let hyphen_catalog_collision = json!({
            "icons": {
                "custom": {
                    "entries": {
                        "arrow-back": "icons/arrow-back.svg"
                    }
                }
            }
        });
        let err_hyph = IconsConfig::from_app_config(&hyphen_catalog_collision).unwrap_err();
        assert!(err_hyph.contains("collides with built-in catalog icon"), "{err_hyph}");

        let hyphen_material_collision = IconsConfig::from_app_config(&json!({
            "icons": {
                "custom": {
                    "entries": {
                        "rocket-launch": "icons/rocket-launch.svg"
                    }
                }
            }
        }))
        .expect("syntactically valid");
        let err_mat_hyph = hyphen_material_collision
            .validate_against_material_font(|n| n == "rocket_launch", |_| None)
            .unwrap_err();
        assert!(err_mat_hyph.contains("collides with Material Symbols"), "{err_mat_hyph}");

        let bad_override = json!({
            "icons": {
                "custom": {
                    "overrides": {
                        "not_a_catalog_icon": "icons/custom.svg"
                    }
                }
            }
        });
        let err2 = IconsConfig::from_app_config(&bad_override).unwrap_err();
        assert!(err2.contains("does not match any catalog icon"), "{err2}");

        let parent_traversal = json!({
            "icons": {
                "custom": {
                    "entries": {
                        "brand_logo": "../outside/logo.svg"
                    }
                }
            }
        });
        let err3 = IconsConfig::from_app_config(&parent_traversal).unwrap_err();
        assert!(err3.contains("parent directories"), "{err3}");

        let valid_custom = IconsConfig::from_app_config(&json!({
            "icons": {
                "material": { "include": ["rocket_lanch"] },
                "custom": { "entries": { "brand_mark": "icons/brand.svg" } }
            }
        }))
        .expect("syntactically valid");
        let err4 = valid_custom
            .validate_against_material_font(
                |n| n == "rocket_launch",
                |n| (n == "rocket_lanch").then_some("rocket_launch"),
            )
            .unwrap_err();
        assert!(err4.contains("did you mean `rocket_launch`?"), "{err4}");
    }

    #[test]
    fn override_defaults_to_non_ios_platforms_unless_ios_listed() {
        let cfg = IconsConfig::from_app_config(&json!({
            "icons": {
                "custom": {
                    "overrides": {
                        "search": "icons/search_brand.svg"
                    }
                }
            }
        }))
        .expect("valid");
        let ov = cfg.custom.overrides.get("search").expect("search");
        assert!(!ov.platforms.contains(&IconOverridePlatform::Ios));

        let cfg_with_ios = IconsConfig::from_app_config(&json!({
            "icons": {
                "custom": {
                    "overrides": {
                        "search": {
                            "src": "icons/search_brand.svg",
                            "platforms": ["ios", "android"]
                        }
                    }
                }
            }
        }))
        .expect("valid");
        let ov_ios = cfg_with_ios.custom.overrides.get("search").expect("search");
        assert!(ov_ios.platforms.contains(&IconOverridePlatform::Ios));
    }
}
