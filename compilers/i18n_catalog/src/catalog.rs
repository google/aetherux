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

//! i18next JSON v4 catalog loader, key flattener, plural/ordinal/context suffix
//! normalizer, cross-locale validator, CLDR parent-chain resolver, and pseudo-locale
//! builder.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use aether_common::{DiagnosticSeverity, I18nMessage, I18nPlural, I18nToken};
use icu_locale::{Locale, LocaleCanonicalizer, LocaleFallbacker};
use icu_plurals::{PluralCategory, PluralRules};
use serde_json::Value;

use crate::parser::{
    parse_message, parse_message_for_locale, MessageParseError, MAX_MESSAGE_NESTING_DEPTH,
    NESTED_CONTEXT_SELECT_SUFFIX,
};
use crate::pseudo::{generate_ar_xb_message, generate_en_xa_message};

/// Built-in English framework strings under the reserved `aether.` prefix (Decision 8).
pub const BUILTIN_AETHER_MESSAGES: &[(&str, &str)] = &[
    ("aether.validation.required", "This field is required"),
    ("aether.validation.pattern", "Invalid format"),
    ("aether.validation.regex", "Invalid format"),
    ("aether.validation.minlength", "Must be at least {min} characters"),
    ("aether.validation.maxlength", "Must be at most {max} characters"),
    ("aether.validation.min", "Value must be at least {min}"),
    ("aether.validation.max", "Value must not exceed {max}"),
    ("aether.validation.cel", "Validation condition failed"),
    ("aether.validation.custom", "Validation condition failed"),
    ("aether.validation.invalid", "Invalid value"),
    // Documentation shell chrome (`P5`); keep in sync with
    // `aether_md_compiler::DOC_CHROME_KEYS`.
    ("aether.docs.search", "Search"),
    ("aether.docs.search_label", "Search documentation"),
    ("aether.docs.search_placeholder", "Search documentation... (Press Esc to exit)"),
    ("aether.docs.on_this_page", "On This Page"),
    ("aether.docs.previous", "Previous"),
    ("aether.docs.next", "Next"),
    ("aether.docs.toggle_navigation", "Toggle navigation menu"),
    ("aether.docs.toggle_theme", "Toggle color theme"),
    ("aether.docs.copy_markdown_url", "Copy Markdown URL"),
    ("aether.docs.untranslated", "This page has not been translated yet; showing the original."),
];

/// Returns the default English message text for a built-in `aether.*` key, if known.
pub fn builtin_aether_message_text(key: &str) -> Option<&'static str> {
    BUILTIN_AETHER_MESSAGES.iter().find_map(|&(k, v)| if k == key { Some(v) } else { None })
}

/// Returns the parsed [`I18nMessage`] AST for a built-in `aether.*` key, if known.
pub fn builtin_aether_message(key: &str) -> Option<I18nMessage> {
    let text = builtin_aether_message_text(key)?;
    parse_message(text).ok()
}

/// Structured diagnostic emitted during catalog loading and cross-locale validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDiagnostic {
    pub severity: DiagnosticSeverity,
    pub locale: String,
    pub key: Option<String>,
    pub kind: CatalogDiagnosticKind,
    pub message: String,
}

/// Specific category of [`CatalogDiagnostic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogDiagnosticKind {
    InvalidJson,
    NonStringLeaf,
    MessageParse(MessageParseError),
    MissingKeyInLocale,
    ExtraKeyInLocale,
    PlaceholderMismatch {
        expected: BTreeSet<String>,
        actual: BTreeSet<String>,
    },
    InvalidPluralCategory {
        plural_kind: String,
        category: String,
        valid_categories: Vec<String>,
    },
    UnknownReservedFrameworkKey,
    /// A key defined in both i18next JSON and an imported Android `strings.xml`
    /// (`P7b`); the JSON value wins.
    AndroidResourceConflict,
    /// An Android resource with no i18next equivalent (`<string-array>`, an
    /// unknown plural quantity, malformed XML) that was skipped.
    AndroidResourceSkipped,
    MissingFrameworkTranslation,
    MissingKeyInDefault,
    UnusedKey,
    KotlinKeyCollision {
        other_key: String,
        kotlin_ident: String,
    },
    UntranslatedAttributeLiteral {
        attribute: String,
        literal: String,
    },
    /// Syntax the message format cannot represent yet, kept as literal text: inline
    /// markup tags (`<b>…</b>`, until rich-text messages) or ICU MessageFormat 2
    /// declarations (`.input` / `.local` / `.match`).
    UnsupportedMessageSyntax {
        construct: String,
    },
}

impl fmt::Display for CatalogDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.key {
            Some(k) => {
                write!(f, "[{}][{}][{}] {}", self.severity.as_str(), self.locale, k, self.message)
            }
            None => write!(f, "[{}][{}] {}", self.severity.as_str(), self.locale, self.message),
        }
    }
}

/// Compiled catalog for a single locale.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocaleCatalog {
    pub locale: String,
    /// Primary compiled messages by canonical dot-separated key (`ns.key` or `key`).
    pub messages: BTreeMap<String, I18nMessage>,
    /// Ordinal compiled messages (`selectordinal`) for keys defined via `_ordinal_*`
    /// suffixes when `<base>` also has a cardinal plural or standalone ordinal.
    pub ordinal_messages: BTreeMap<String, I18nMessage>,
    /// Raw suffixed entries preserved for literal key lookup when called without
    /// `count` or `context` (e.g. `step_one`).
    pub literal_suffix_messages: BTreeMap<String, I18nMessage>,
}

impl LocaleCatalog {
    /// Looks up a message in this locale catalog by canonical key, optionally
    /// preferring ordinal forms (`t(key, { count, ordinal: true })`).
    pub fn get(&self, key: &str, ordinal: bool) -> Option<&I18nMessage> {
        let norm = normalize_catalog_key(key);
        if ordinal {
            if let Some(m) = self.ordinal_messages.get(&norm) {
                return Some(m);
            }
        }
        self.messages.get(&norm).or_else(|| self.literal_suffix_messages.get(&norm))
    }
}

/// Complete multi-locale catalog bundle for an Aether application.
#[derive(Debug, Clone, Default)]
pub struct CatalogBundle {
    pub default_locale: String,
    pub supported_locales: Vec<String>,
    pub locales: BTreeMap<String, LocaleCatalog>,
    pub diagnostics: Vec<CatalogDiagnostic>,
}

impl CatalogBundle {
    /// Loads a [`CatalogBundle`] from `locales_dir` on disk.
    ///
    /// Supports both `<locales_dir>/<locale>.json` and `<locales_dir>/<locale>/<namespace>.json`.
    /// When `en-XA` or `ar-XB` is listed in `supported_locales` and has no explicit
    /// JSON file on disk, its catalog is automatically generated from `default_locale`.
    pub fn load_from_dir(
        locales_dir: &Path,
        default_locale: &str,
        supported_locales: &[String],
    ) -> Result<Self, String> {
        let raw_files = Self::load_raw_files(locales_dir)?;
        Ok(Self::from_locale_json_map(default_locale, supported_locales, &raw_files))
    }

    /// Reads `<locales_dir>/<locale>.json` and `<locales_dir>/<locale>/<ns>.json`
    /// into `locale -> (namespace -> json)`.
    fn load_raw_files(
        locales_dir: &Path,
    ) -> Result<BTreeMap<String, BTreeMap<String, String>>, String> {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        if locales_dir.exists() {
            let entries = std::fs::read_dir(locales_dir).map_err(|e| {
                format!("failed to read locales_dir {}: {e}", locales_dir.display())
            })?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        let content = std::fs::read_to_string(&path).map_err(|e| {
                            format!("failed to read catalog file {}: {e}", path.display())
                        })?;
                        raw_files
                            .entry(stem.replace('_', "-"))
                            .or_default()
                            .insert("translation".to_string(), content);
                    }
                } else if path.is_dir() {
                    if let Some(locale_dir_name) = path.file_name().and_then(|s| s.to_str()) {
                        let locale_tag = locale_dir_name.replace('_', "-");
                        let ns_entries = std::fs::read_dir(&path).map_err(|e| {
                            format!("failed to read locale directory {}: {e}", path.display())
                        })?;
                        for ns_entry in ns_entries.flatten() {
                            let ns_path = ns_entry.path();
                            if ns_path.is_file()
                                && ns_path.extension().and_then(|s| s.to_str()) == Some("json")
                            {
                                if let Some(ns_stem) = ns_path.file_stem().and_then(|s| s.to_str())
                                {
                                    let content =
                                        std::fs::read_to_string(&ns_path).map_err(|e| {
                                            format!(
                                                "failed to read namespace file {}: {e}",
                                                ns_path.display()
                                            )
                                        })?;
                                    raw_files
                                        .entry(locale_tag.clone())
                                        .or_default()
                                        .insert(ns_stem.to_string(), content);
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(raw_files)
    }

    /// Like [`Self::load_from_dir`], plus translations imported from Android
    /// `res` directories (`"i18n": {"sources": ["locales", "android/res"]}`).
    ///
    /// i18next JSON wins when both define a key; each such key is reported as
    /// an [`CatalogDiagnosticKind::AndroidResourceConflict`] warning, and
    /// unrepresentable resources as [`CatalogDiagnosticKind::AndroidResourceSkipped`].
    pub fn load_from_sources(
        locales_dir: &Path,
        android_res_dirs: &[std::path::PathBuf],
        default_locale: &str,
        supported_locales: &[String],
    ) -> Result<Self, String> {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        if locales_dir.exists() {
            let json_only = Self::load_raw_files(locales_dir)?;
            raw_files = json_only;
        }
        let norm_default = default_locale.trim().replace('_', "-");
        let mut extra_diags = Vec::new();
        for res_dir in android_res_dirs {
            for (locale, strings) in
                crate::android_strings::load_android_res_dir(res_dir, &norm_default)
            {
                let ns_map = raw_files.entry(locale.clone()).or_default();
                let mut json: serde_json::Map<String, serde_json::Value> = ns_map
                    .get("translation")
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                for key in
                    crate::android_strings::merge_android_into_i18next(&mut json, &strings.messages)
                {
                    extra_diags.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        locale: locale.clone(),
                        key: Some(key.clone()),
                        kind: CatalogDiagnosticKind::AndroidResourceConflict,
                        message: format!(
                            "`{key}` is defined in both i18next JSON and {}; the JSON value wins.",
                            res_dir.display()
                        ),
                    });
                }
                for note in strings.warnings {
                    extra_diags.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        locale: locale.clone(),
                        key: None,
                        kind: CatalogDiagnosticKind::AndroidResourceSkipped,
                        message: note,
                    });
                }
                ns_map
                    .insert("translation".to_string(), serde_json::Value::Object(json).to_string());
            }
        }
        let mut bundle = Self::from_locale_json_map(default_locale, supported_locales, &raw_files);
        bundle.diagnostics.extend(extra_diags);
        Ok(bundle)
    }

    /// Builds and validates a [`CatalogBundle`] from an in-memory map of
    /// `locale -> (namespace -> json_content)`.
    pub fn from_locale_json_map(
        default_locale: &str,
        supported_locales: &[String],
        raw_files: &BTreeMap<String, BTreeMap<String, String>>,
    ) -> Self {
        let norm_default = default_locale.trim().replace('_', "-");
        let mut all_supported: Vec<String> = supported_locales
            .iter()
            .map(|s| s.trim().replace('_', "-"))
            .filter(|s| !s.is_empty())
            .collect();
        if all_supported.is_empty() {
            for locale_key in raw_files.keys() {
                let norm_loc = locale_key.trim().replace('_', "-");
                if !norm_loc.is_empty()
                    && !crate::pseudo::is_pseudo_locale(&norm_loc)
                    && !all_supported.iter().any(|s| s.eq_ignore_ascii_case(&norm_loc))
                {
                    all_supported.push(norm_loc);
                }
            }
        }
        if !norm_default.is_empty()
            && !all_supported.iter().any(|s| s.eq_ignore_ascii_case(&norm_default))
        {
            all_supported.insert(0, norm_default.clone());
        }

        let mut bundle = Self {
            default_locale: norm_default.clone(),
            supported_locales: all_supported.clone(),
            locales: BTreeMap::new(),
            diagnostics: Vec::new(),
        };

        for (locale_key, ns_map) in raw_files {
            let norm_loc = locale_key.trim().replace('_', "-");
            let (cat, mut diags) = parse_locale_namespaces(&norm_loc, ns_map);
            bundle.diagnostics.append(&mut diags);
            bundle.locales.insert(norm_loc, cat);
        }

        // Generate en-XA and ar-XB pseudo-locales from the default catalog if not explicitly
        // supplied.
        if let Some(default_cat) = bundle.locales.get(&norm_default).cloned() {
            for target_pseudo in ["en-XA", "ar-XB"] {
                let already_present =
                    bundle.locales.keys().any(|k| k.eq_ignore_ascii_case(target_pseudo));
                if !already_present {
                    let pseudo_cat = build_pseudo_locale_catalog(&default_cat, target_pseudo);
                    bundle.locales.insert(target_pseudo.to_string(), pseudo_cat);
                }
            }
        }

        bundle.validate_cross_locale();
        bundle
    }

    /// Creates an empty [`CatalogBundle`] for `default_locale` and `supported_locales`
    /// (with built-in `aether.validation.*` messages and pseudo-locale support).
    pub fn empty(default_locale: &str, supported_locales: &[String]) -> Self {
        let raw_files = BTreeMap::new();
        Self::from_locale_json_map(default_locale, supported_locales, &raw_files)
    }

    /// Parses and validates a single locale's JSON string (in the default `"translation"`
    /// namespace).
    pub fn from_single_locale_json(
        locale: &str,
        json_str: &str,
    ) -> (LocaleCatalog, Vec<CatalogDiagnostic>) {
        let mut ns_map = BTreeMap::new();
        ns_map.insert("translation".to_string(), json_str.to_string());
        let norm_loc = locale.trim().replace('_', "-");
        let (cat, mut diags) = parse_locale_namespaces(&norm_loc, &ns_map);
        validate_locale_plurals_and_keys(&cat, &mut diags);
        (cat, diags)
    }

    /// Generates an `en-XA` or `ar-XB` [`LocaleCatalog`] from this bundle's default locale.
    pub fn generate_pseudo_locale(&self, pseudo_locale: &str) -> Option<LocaleCatalog> {
        let default_cat = self.find_locale_catalog(&self.default_locale)?;
        Some(build_pseudo_locale_catalog(default_cat, pseudo_locale))
    }

    /// Finds a [`LocaleCatalog`] by case-insensitive BCP-47 tag match.
    pub fn find_locale_catalog(&self, locale: &str) -> Option<&LocaleCatalog> {
        let norm = locale.trim().replace('_', "-");
        if let Some(exact) = self.locales.get(&norm) {
            return Some(exact);
        }
        self.locales
            .iter()
            .find_map(|(k, v)| if k.eq_ignore_ascii_case(&norm) { Some(v) } else { None })
    }

    /// Resolves a single key in `locale` using the CLDR parent fallback chain:
    /// `locale` -> CLDR parents (e.g. `es-419` -> `es`) -> `default_locale` -> built-in `aether.*`.
    pub fn resolve_message(&self, locale: &str, key: &str, ordinal: bool) -> Option<I18nMessage> {
        let norm_key = normalize_catalog_key(key);
        let chain = cldr_fallback_chain(locale, &self.default_locale);
        // An ordinal form anywhere in the fallback chain beats a cardinal form in a
        // closer locale: a cardinal `_one`/`_other` message picks the wrong CLDR
        // categories for ordinal numbers (`1st`, `2nd`, ...).
        if ordinal {
            for candidate_loc in &chain {
                if let Some(msg) = self
                    .find_locale_catalog(candidate_loc)
                    .and_then(|cat| cat.ordinal_messages.get(&norm_key))
                {
                    return Some(msg.clone());
                }
            }
        }
        for candidate_loc in &chain {
            if let Some(cat) = self.find_locale_catalog(candidate_loc) {
                if let Some(msg) = cat.get(&norm_key, false) {
                    return Some(msg.clone());
                }
            }
        }
        if norm_key.starts_with("aether.") {
            if let Some(msg) = builtin_aether_message(&norm_key) {
                let norm_loc = locale.trim().replace('_', "-");
                if norm_loc.eq_ignore_ascii_case("en-XA") {
                    return Some(crate::pseudo::generate_en_xa_message(&msg));
                }
                if norm_loc.eq_ignore_ascii_case("ar-XB") {
                    return Some(crate::pseudo::generate_ar_xb_message(&msg));
                }
                return Some(msg);
            }
        }
        None
    }

    /// Resolves a set of screen keys for `locale`, applying per-key CLDR parent fallback
    /// down to `default_locale`.
    ///
    /// Also respects fallback entries already present in `default_screen_messages` (such as
    /// compile-time `defaultValue` fallbacks for keys absent from disk catalogs).
    pub fn resolve_screen_messages(
        &self,
        locale: &str,
        default_screen_messages: &BTreeMap<String, I18nMessage>,
    ) -> BTreeMap<String, I18nMessage> {
        let mut resolved = BTreeMap::new();
        let norm_loc = locale.trim().replace('_', "-");
        for (key, default_msg) in default_screen_messages {
            let ordinal = key.ends_with("$ordinal");
            let lookup_key = key.strip_suffix("$ordinal").unwrap_or(key.as_str());
            if let Some(msg) = self.resolve_message(locale, lookup_key, ordinal) {
                resolved.insert(key.clone(), msg);
            } else if norm_loc.eq_ignore_ascii_case("en-XA") {
                resolved.insert(key.clone(), crate::pseudo::generate_en_xa_message(default_msg));
            } else if norm_loc.eq_ignore_ascii_case("ar-XB") {
                resolved.insert(key.clone(), crate::pseudo::generate_ar_xb_message(default_msg));
            } else {
                resolved.insert(key.clone(), default_msg.clone());
            }
        }
        resolved
    }

    /// Returns all canonical keys in the default locale catalog that start with `prefix`.
    pub fn keys_with_prefix(&self, prefix: &str) -> BTreeSet<String> {
        let norm_prefix = normalize_catalog_key(prefix);
        let mut out = BTreeSet::new();
        if let Some(cat) = self.find_locale_catalog(&self.default_locale) {
            for k in cat.messages.keys() {
                if k.starts_with(&norm_prefix) {
                    out.insert(k.clone());
                }
            }
        }
        out
    }

    /// Checks whether a canonical key exists in the default locale catalog (or built-in
    /// `aether.*`).
    pub fn exists_in_default(&self, key: &str) -> bool {
        let norm = normalize_catalog_key(key);
        if norm.starts_with("aether.") && builtin_aether_message_text(&norm).is_some() {
            return true;
        }
        self.find_locale_catalog(&self.default_locale)
            .and_then(|cat| cat.get(&norm, false))
            .is_some()
    }

    /// Checks whether a canonical `aether.*` framework key has an explicit translation in
    /// every configured supported locale (Decision 8), emitting warnings for any locale
    /// that would fall back to Aether's built-in English.
    pub fn check_used_framework_keys(
        &self,
        used_aether_keys: &BTreeSet<String>,
    ) -> Vec<CatalogDiagnostic> {
        let mut diags = Vec::new();
        for key in used_aether_keys {
            if !key.starts_with("aether.") {
                continue;
            }
            for loc in &self.supported_locales {
                if crate::pseudo::is_pseudo_locale(loc) {
                    continue;
                }
                let is_english = |tag: &str| {
                    tag.eq_ignore_ascii_case("en") || tag.to_ascii_lowercase().starts_with("en-")
                };
                if is_english(loc) {
                    continue;
                }
                let chain = cldr_fallback_chain(loc, &self.default_locale);
                let has_explicit = chain.iter().any(|cand| {
                    !is_english(cand)
                        && self
                            .find_locale_catalog(cand)
                            .and_then(|cat| cat.messages.get(key))
                            .is_some()
                });
                if !has_explicit {
                    diags.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        locale: loc.clone(),
                        key: Some(key.clone()),
                        kind: CatalogDiagnosticKind::MissingFrameworkTranslation,
                        message: format!(
                            "framework key '{key}' is used by the app but has no translation in locale '{loc}'; run `aether i18n extract` and translate it so '{loc}' does not fall back to English"
                        ),
                    });
                }
            }
        }
        diags
    }

    /// Flags keys defined in the default locale catalog that are never referenced
    /// by any static key or dynamic key prefix in the application (M5.8).
    pub fn check_unused_keys(
        &self,
        referenced_keys: &BTreeSet<String>,
        referenced_prefixes: &BTreeSet<String>,
    ) -> Vec<CatalogDiagnostic> {
        let mut diags = Vec::new();
        let Some(default_cat) = self.find_locale_catalog(&self.default_locale) else {
            return diags;
        };
        let norm_refs: BTreeSet<String> =
            referenced_keys.iter().map(|k| normalize_catalog_key(k)).collect();
        let norm_prefixes: Vec<String> =
            referenced_prefixes.iter().map(|p| normalize_catalog_key(p)).collect();

        for key in default_cat.messages.keys() {
            if norm_refs.contains(key) {
                continue;
            }
            if norm_prefixes.iter().any(|p| p.is_empty() || key.starts_with(p)) {
                continue;
            }
            diags.push(CatalogDiagnostic {
                severity: DiagnosticSeverity::Warning,
                locale: self.default_locale.clone(),
                key: Some(key.clone()),
                kind: CatalogDiagnosticKind::UnusedKey,
                message: format!(
                    "key '{key}' in default locale '{}' is not referenced by any screen",
                    self.default_locale
                ),
            });
        }
        diags
    }

    /// Runs the full catalog lint suite against static/dynamic key usage from the
    /// application's source screens (M5.8):
    /// - Cross-locale validation diagnostics (`self.diagnostics`)
    /// - Referenced keys missing from the default locale catalog (`MissingKeyInDefault`)
    /// - Used `aether.*` framework keys missing translations in non-English supported locales
    ///   (`MissingFrameworkTranslation`)
    /// - Default-locale catalog keys unused by any screen (`UnusedKey`)
    pub fn lint_with_usage(
        &self,
        referenced_keys: &BTreeSet<String>,
        referenced_prefixes: &BTreeSet<String>,
        used_aether_keys: &BTreeSet<String>,
    ) -> Vec<CatalogDiagnostic> {
        let mut out = self.diagnostics.clone();
        for raw_key in referenced_keys {
            let key = normalize_catalog_key(raw_key);
            if key.is_empty() {
                continue;
            }
            if !self.exists_in_default(&key) {
                out.push(CatalogDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    locale: self.default_locale.clone(),
                    key: Some(key.clone()),
                    kind: CatalogDiagnosticKind::MissingKeyInDefault,
                    message: format!(
                        "key '{key}' is referenced in code but missing from default locale '{}'",
                        self.default_locale
                    ),
                });
            }
        }
        out.extend(self.check_used_framework_keys(used_aether_keys));
        out.extend(self.check_unused_keys(referenced_keys, referenced_prefixes));
        out
    }
}

/// Summary of keys added and locale files written by `aether i18n extract` (M5.8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractionReport {
    /// Newly added keys mapped to their extracted default text.
    pub added_keys: BTreeMap<String, String>,
    /// Paths of locale JSON files created or updated (or that would be updated under `--dry-run`).
    pub updated_files: Vec<std::path::PathBuf>,
}

/// Merges `new_entries` (`canonical_key -> default_text`) into an existing i18next JSON v4
/// catalog string without overwriting any existing key.
///
/// Dotted keys (`checkout.summary.pay`) are inserted as nested JSON objects when the
/// intermediate path does not collide with a primitive value. Returns the formatted
/// JSON string (with trailing newline) and the subset of `new_entries` that were added.
pub fn merge_extracted_keys_into_json_str(
    existing_json: &str,
    new_entries: &BTreeMap<String, String>,
) -> Result<(String, BTreeMap<String, String>), String> {
    let trimmed = existing_json.trim();
    let mut root_val: Value = if trimmed.is_empty() {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid JSON: {e}"))?
    };
    if !root_val.is_object() {
        return Err("catalog root must be a JSON object".to_string());
    }

    let mut existing_flat = BTreeMap::new();
    let mut dummy_diags = Vec::new();
    if let Some(obj) = root_val.as_object() {
        flatten_json_object("en", "", obj, &mut existing_flat, &mut dummy_diags);
    }
    let compiled_existing = compile_flattened_entries("en", &existing_flat, &mut dummy_diags);

    let mut added = BTreeMap::new();
    for (raw_key, default_text) in new_entries {
        let key = normalize_catalog_key(raw_key);
        if key.is_empty() {
            continue;
        }
        if existing_flat.contains_key(&key)
            || compiled_existing.messages.contains_key(&key)
            || compiled_existing.ordinal_messages.contains_key(&key)
            || compiled_existing.literal_suffix_messages.contains_key(&key)
        {
            continue;
        }
        insert_nested_json_key(&mut root_val, &key, default_text);
        added.insert(key, default_text.clone());
    }

    let mut formatted =
        serde_json::to_string_pretty(&root_val).map_err(|e| format!("serialize JSON: {e}"))?;
    formatted.push('\n');
    Ok((formatted, added))
}

fn insert_nested_json_key(root: &mut Value, dotted_key: &str, text: &str) {
    let segments: Vec<&str> = dotted_key.split('.').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return;
    }
    let mut cur = root;
    for (idx, seg) in segments.iter().enumerate() {
        let is_last = idx + 1 == segments.len();
        let Some(obj) = cur.as_object_mut() else {
            return;
        };
        if is_last {
            obj.entry((*seg).to_string()).or_insert_with(|| Value::String(text.to_string()));
            return;
        }
        let next_is_obj = obj.get(*seg).map(|v| v.is_object()).unwrap_or(false);
        if !obj.contains_key(*seg) {
            obj.insert((*seg).to_string(), Value::Object(serde_json::Map::new()));
        } else if !next_is_obj {
            // Intermediate segment is already a string leaf; insert the remaining path as a flat
            // key.
            let remainder = segments[idx..].join(".");
            obj.entry(remainder).or_insert_with(|| Value::String(text.to_string()));
            return;
        }
        cur = obj.get_mut(*seg).expect("just inserted or verified");
    }
}

/// Extracts any keys in `extracted_keys` (`canonical_key -> optional_default_value`) that
/// are not yet explicitly present in the default locale catalog under `locales_dir`,
/// including built-in `aether.*` framework keys (Decision 8, R5.5).
///
/// When `locales_dir/<default_locale>/<ns>.json` already exists for a key's leading
/// namespace segment `<ns>`, the key is merged into that namespace file (without the
/// `<ns>.` prefix); otherwise it is merged into `locales_dir/<default_locale>.json`.
pub fn extract_missing_keys_to_dir(
    locales_dir: &Path,
    default_locale: &str,
    extracted_keys: &BTreeMap<String, Option<String>>,
    dry_run: bool,
) -> Result<ExtractionReport, String> {
    let norm_default = {
        let t = default_locale.trim().replace('_', "-");
        if t.is_empty() {
            "en".to_string()
        } else {
            t
        }
    };
    let bundle = if locales_dir.is_dir() {
        CatalogBundle::load_from_dir(locales_dir, &norm_default, &[])?
    } else {
        CatalogBundle::from_locale_json_map(&norm_default, &[], &BTreeMap::new())
    };
    let existing_default = bundle.find_locale_catalog(&norm_default);

    // Group missing keys by target file (`None` -> `<default_locale>.json`, `Some(ns)` ->
    // `<default_locale>/<ns>.json`).
    let mut per_file_entries: BTreeMap<Option<String>, BTreeMap<String, String>> = BTreeMap::new();
    let locale_subdir = locales_dir.join(&norm_default);

    for (raw_key, opt_default) in extracted_keys {
        let key = normalize_catalog_key(raw_key);
        if key.is_empty() {
            continue;
        }
        // Check if explicitly present in the default locale catalog on disk.
        let explicitly_in_default = existing_default
            .map(|cat| {
                cat.messages.contains_key(&key)
                    || cat.ordinal_messages.contains_key(&key)
                    || cat.literal_suffix_messages.contains_key(&key)
            })
            .unwrap_or(false);
        if explicitly_in_default {
            continue;
        }

        let default_text = opt_default
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| builtin_aether_message_text(&key).map(str::to_string))
            .unwrap_or_else(|| key.clone());

        if let Some((ns, rest)) = key.split_once('.') {
            let ns_file = locale_subdir.join(format!("{ns}.json"));
            if ns_file.is_file() && !rest.is_empty() {
                per_file_entries
                    .entry(Some(ns.to_string()))
                    .or_default()
                    .insert(rest.to_string(), default_text);
                continue;
            }
        }
        per_file_entries.entry(None).or_default().insert(key, default_text);
    }

    let mut report = ExtractionReport::default();
    for (ns_opt, file_entries) in per_file_entries {
        if file_entries.is_empty() {
            continue;
        }
        let target_path = match &ns_opt {
            Some(ns) => locale_subdir.join(format!("{ns}.json")),
            None => locales_dir.join(format!("{norm_default}.json")),
        };
        let existing_content = if target_path.is_file() {
            std::fs::read_to_string(&target_path)
                .map_err(|e| format!("failed to read {}: {e}", target_path.display()))?
        } else {
            String::new()
        };
        let (merged_json, added_in_file) =
            merge_extracted_keys_into_json_str(&existing_content, &file_entries)?;
        if added_in_file.is_empty() {
            continue;
        }
        for (rel_k, v) in added_in_file {
            let full_k = match &ns_opt {
                Some(ns) => format!("{ns}.{rel_k}"),
                None => rel_k,
            };
            report.added_keys.insert(full_k, v);
        }
        report.updated_files.push(target_path.clone());
        if !dry_run {
            if let Some(parent) = target_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            std::fs::write(&target_path, merged_json)
                .map_err(|e| format!("failed to write {}: {e}", target_path.display()))?;
        }
    }

    Ok(report)
}

/// Metadata for a single catalog entry passed from the server to the Kotlin daemon (P5, M5.6a).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KotlinCatalogEntry {
    /// Valid Kotlin `Res` identifier (`inbox_title` for `inbox.title`), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Placeholder names in order of first appearance in the default-locale message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Selector variable name if this message has a cardinal or ordinal plural token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plural: Option<String>,
}

impl CatalogBundle {
    /// Builds the normalized map of canonical keys to [`KotlinCatalogEntry`] metadata
    /// from the default locale catalog for the Kotlin compiler daemon (P5, M5.6a).
    pub fn kotlin_catalog_entries(&self) -> BTreeMap<String, KotlinCatalogEntry> {
        let mut out = BTreeMap::new();
        let Some(default_cat) = self.find_locale_catalog(&self.default_locale) else {
            return out;
        };
        for (key, msg) in &default_cat.messages {
            out.insert(
                key.clone(),
                KotlinCatalogEntry {
                    id: kotlin_resource_identifier(key),
                    args: msg.placeholder_names_in_order(),
                    plural: msg.plural_var_name().map(str::to_string),
                },
            );
        }
        out
    }

    /// Serializes [`Self::kotlin_catalog_entries`] as a single-line JSON string for the
    /// `X-I18n-Catalog` HTTP header sent to the Kotlin daemon, or `""` when no default
    /// locale catalog is loaded.
    pub fn to_kotlin_catalog_header_json(&self) -> String {
        if self.find_locale_catalog(&self.default_locale).is_none() {
            return String::new();
        }
        let entries = self.kotlin_catalog_entries();
        serde_json::to_string(&entries).unwrap_or_else(|_| "{}".to_string())
    }

    /// Generates the typed Kotlin `Res.kt` source file (`Res.string.*` and `Res.plurals.*`)
    /// from the default locale catalog for IDE completion and compile-time verification (M5.6b).
    pub fn generate_kotlin_res_kt(&self, package_name: &str) -> String {
        let pkg = if package_name.trim().is_empty() {
            "com.google.aetherux.dsl"
        } else {
            package_name.trim()
        };
        let mut out = String::new();
        out.push_str("// Generated by Aether i18n catalog compiler — DO NOT EDIT.\n");
        out.push_str(&format!("package {pkg}\n\n"));
        out.push_str("object Res {\n");

        let entries = self.kotlin_catalog_entries();
        let mut seen_idents = BTreeSet::new();
        let mut string_lines = Vec::new();
        let mut plural_lines = Vec::new();

        for (key, entry) in &entries {
            let Some(ref ident) = entry.id else {
                continue;
            };
            if !seen_idents.insert(ident.clone()) {
                continue;
            }
            let escaped_key = key.replace('\\', "\\\\").replace('"', "\\\"");
            string_lines.push(format!("    const val {ident}: String = \"{escaped_key}\"\n"));
            if entry.plural.is_some() {
                plural_lines.push(format!("    const val {ident}: String = \"{escaped_key}\"\n"));
            }
        }

        out.push_str("  object string {\n");
        for line in &string_lines {
            out.push_str(line);
        }
        out.push_str("  }\n");

        out.push_str("  object plurals {\n");
        for line in &plural_lines {
            out.push_str(line);
        }
        out.push_str("  }\n");
        out.push_str("}\n");
        out
    }

    fn validate_cross_locale(&mut self) {
        let mut per_locale_diags = Vec::new();
        for cat in self.locales.values() {
            if !crate::pseudo::is_pseudo_locale(&cat.locale) {
                validate_locale_plurals_and_keys(cat, &mut per_locale_diags);
            }
        }
        self.diagnostics.append(&mut per_locale_diags);

        let Some(default_cat) = self.find_locale_catalog(&self.default_locale).cloned() else {
            return;
        };

        // Check Kotlin identifier collisions in default locale.
        let mut kotlin_idents: BTreeMap<String, String> = BTreeMap::new();
        for key in default_cat.messages.keys() {
            if let Some(ident) = kotlin_resource_identifier(key) {
                if let Some(prev_key) = kotlin_idents.get(&ident) {
                    if prev_key != key {
                        self.diagnostics.push(CatalogDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            locale: default_cat.locale.clone(),
                            key: Some(key.clone()),
                            kind: CatalogDiagnosticKind::KotlinKeyCollision {
                                other_key: prev_key.clone(),
                                kotlin_ident: ident.clone(),
                            },
                            message: format!(
                                "keys '{prev_key}' and '{key}' both map to the same Kotlin Res identifier 'Res.string.{ident}'"
                            ),
                        });
                    }
                } else {
                    kotlin_idents.insert(ident, key.clone());
                }
            }
        }

        for (loc, cat) in &self.locales {
            if loc.eq_ignore_ascii_case(&self.default_locale)
                || crate::pseudo::is_pseudo_locale(loc)
            {
                continue;
            }

            for (key, default_msg) in &default_cat.messages {
                match cat.messages.get(key) {
                    None => {
                        self.diagnostics.push(CatalogDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            locale: loc.clone(),
                            key: Some(key.clone()),
                            kind: CatalogDiagnosticKind::MissingKeyInLocale,
                            message: format!(
                                "key '{key}' is present in default locale '{}' but missing in '{loc}' (will fall back)",
                                self.default_locale
                            ),
                        });
                    }
                    Some(loc_msg) => {
                        let expected = default_msg.placeholder_names();
                        let actual = loc_msg.placeholder_names();
                        if expected != actual {
                            self.diagnostics.push(CatalogDiagnostic {
                                severity: DiagnosticSeverity::Error,
                                locale: loc.clone(),
                                key: Some(key.clone()),
                                kind: CatalogDiagnosticKind::PlaceholderMismatch {
                                    expected: expected.clone(),
                                    actual: actual.clone(),
                                },
                                message: format!(
                                    "placeholder mismatch for key '{key}' in locale '{loc}': expected {:?}, found {:?}",
                                    expected, actual
                                ),
                            });
                        }
                    }
                }
            }

            for key in cat.messages.keys() {
                if !default_cat.messages.contains_key(key)
                    && !(key.starts_with("aether.") && builtin_aether_message_text(key).is_some())
                {
                    self.diagnostics.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        locale: loc.clone(),
                        key: Some(key.clone()),
                        kind: CatalogDiagnosticKind::ExtraKeyInLocale,
                        message: format!(
                            "key '{key}' in locale '{loc}' does not exist in default locale '{}'",
                            self.default_locale
                        ),
                    });
                }
            }
        }
    }
}

/// Normalizes an i18next key reference (`common:button.save` -> `common.button.save`,
/// `translation:button.save` -> `button.save`).
pub fn normalize_catalog_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((ns, rest)) = trimmed.split_once(':') {
        let ns = ns.trim();
        let rest = rest.trim();
        if ns.is_empty() || ns == "translation" {
            rest.to_string()
        } else {
            format!("{ns}.{rest}")
        }
    } else {
        trimmed.to_string()
    }
}

/// Converts a catalog key (`inbox.unread_count`) into a valid Kotlin `Res` identifier
/// (`inbox_unread_count`), or returns `None` if the key contains characters that
/// cannot form a Kotlin identifier (such as spaces or punctuation).
pub fn kotlin_resource_identifier(key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    let mapped: String = key.chars().map(|c| if c == '.' || c == '-' { '_' } else { c }).collect();
    let mut chars = mapped.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(mapped)
}

fn build_pseudo_locale_catalog(source: &LocaleCatalog, pseudo_locale: &str) -> LocaleCatalog {
    let is_ar_xb = pseudo_locale.replace('_', "-").eq_ignore_ascii_case("ar-XB");
    let transform = |m: &I18nMessage| -> I18nMessage {
        if is_ar_xb {
            generate_ar_xb_message(m)
        } else {
            generate_en_xa_message(m)
        }
    };

    let messages = source.messages.iter().map(|(k, v)| (k.clone(), transform(v))).collect();
    let ordinal_messages =
        source.ordinal_messages.iter().map(|(k, v)| (k.clone(), transform(v))).collect();
    let literal_suffix_messages =
        source.literal_suffix_messages.iter().map(|(k, v)| (k.clone(), transform(v))).collect();

    LocaleCatalog {
        locale: pseudo_locale.to_string(),
        messages,
        ordinal_messages,
        literal_suffix_messages,
    }
}

fn parse_locale_namespaces(
    locale: &str,
    ns_map: &BTreeMap<String, String>,
) -> (LocaleCatalog, Vec<CatalogDiagnostic>) {
    let mut diags = Vec::new();
    let mut flat_raw: BTreeMap<String, String> = BTreeMap::new();

    for (ns, json_str) in ns_map {
        let parsed: Value = match serde_json::from_str(json_str) {
            Ok(v) => v,
            Err(e) => {
                diags.push(CatalogDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    locale: locale.to_string(),
                    key: None,
                    kind: CatalogDiagnosticKind::InvalidJson,
                    message: format!("invalid JSON in namespace '{ns}': {e}"),
                });
                continue;
            }
        };
        let Some(obj) = parsed.as_object() else {
            diags.push(CatalogDiagnostic {
                severity: DiagnosticSeverity::Error,
                locale: locale.to_string(),
                key: None,
                kind: CatalogDiagnosticKind::InvalidJson,
                message: format!("catalog root in namespace '{ns}' must be a JSON object"),
            });
            continue;
        };
        let prefix = if ns.is_empty() || ns == "translation" { String::new() } else { ns.clone() };
        flatten_json_object(locale, &prefix, obj, &mut flat_raw, &mut diags);
    }

    // Check for reserved `aether.*` keys that Aether does not define (Decision 8).
    for key in flat_raw.keys() {
        let base_key =
            strip_plural_or_ordinal_suffix(key).map(|(b, _, _)| b).unwrap_or(key.as_str());
        if base_key.starts_with("aether.") && builtin_aether_message_text(base_key).is_none() {
            diags.push(CatalogDiagnostic {
                severity: DiagnosticSeverity::Warning,
                locale: locale.to_string(),
                key: Some(key.clone()),
                kind: CatalogDiagnosticKind::UnknownReservedFrameworkKey,
                message: format!(
                    "key '{key}' uses the reserved 'aether.' framework prefix, which is not a recognized built-in Aether key"
                ),
            });
        }
    }

    let catalog = compile_flattened_entries(locale, &flat_raw, &mut diags);
    (catalog, diags)
}

fn flatten_json_object(
    locale: &str,
    prefix: &str,
    obj: &serde_json::Map<String, Value>,
    out: &mut BTreeMap<String, String>,
    diags: &mut Vec<CatalogDiagnostic>,
) {
    for (k, v) in obj {
        let full_key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        match v {
            Value::String(s) => {
                out.insert(full_key, s.clone());
            }
            Value::Object(child) => {
                flatten_json_object(locale, &full_key, child, out, diags);
            }
            _ => {
                diags.push(CatalogDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    locale: locale.to_string(),
                    key: Some(full_key.clone()),
                    kind: CatalogDiagnosticKind::NonStringLeaf,
                    message: format!(
                        "catalog value for key '{full_key}' must be a string or nested object"
                    ),
                });
            }
        }
    }
}

/// Detects message syntax that [`I18nMessage`] cannot represent and that would
/// otherwise render unexpectedly: ICU MessageFormat 2 declarations (a message
/// starting with `.input`, `.local` or `.match`), rich-text tags outside the
/// allowlist ([`aether_common::RICH_TEXT_TAGS`] or a numbered tag), and an allowed
/// opening tag with no closing tag. Returns `(construct, human-readable message)`.
///
/// A lone `<` or `>` (as in `"a < b"`) is not markup and is never reported.
pub fn detect_unsupported_message_syntax(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim_start();
    for decl in [".input", ".local", ".match"] {
        if let Some(rest) = trimmed.strip_prefix(decl) {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('{') {
                return Some((
                    decl.to_string(),
                    format!(
                        "message uses ICU MessageFormat 2 syntax (`{decl}`), which is not supported; \
                         use i18next suffixes or inline ICU MessageFormat 1"
                    ),
                ));
            }
        }
    }
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while let Some(off) = raw[i..].find('<') {
        let start = i + off;
        let name_start = start + 1;
        let name_len = raw[name_start..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
            .count();
        let name_end = name_start + name_len;
        if name_len > 0 && bytes[name_start].is_ascii_alphanumeric() {
            let name = &raw[name_start..name_end];
            let rest = &raw[name_end..];
            let self_closing = rest.starts_with("/>") || rest.starts_with(" />");
            let opens = rest.starts_with('>');
            let closed = raw[name_end..].contains(&format!("</{name}>"));
            let construct = format!("<{name}>");
            if (self_closing || (opens && closed)) && !aether_common::is_allowed_rich_text_tag(name)
            {
                return Some((
                    construct.clone(),
                    format!(
                        "message uses tag `{construct}`, which is not in the rich-text allowlist \
                         ({}, or a numbered tag such as `<0>`); it renders as plain text",
                        aether_common::RICH_TEXT_TAGS.join(", ")
                    ),
                ));
            }
            if opens && !closed && aether_common::is_allowed_rich_text_tag(name) {
                return Some((
                    construct.clone(),
                    format!(
                        "rich-text tag `{construct}` has no closing `</{name}>`, so it renders \
                         as literal text"
                    ),
                ));
            }
        }
        i = name_start;
    }
    None
}

/// Identifies whether `key` ends with an i18next cardinal or ordinal plural suffix:
/// returns `Some((base_key, is_ordinal, cldr_branch_selector))`.
fn strip_plural_or_ordinal_suffix(key: &str) -> Option<(&str, bool, &'static str)> {
    const ORDINAL_SUFFIXES: &[(&str, &str)] = &[
        ("_ordinal_zero", "zero"),
        ("_ordinal_one", "one"),
        ("_ordinal_two", "two"),
        ("_ordinal_few", "few"),
        ("_ordinal_many", "many"),
        ("_ordinal_other", "other"),
        ("_ordinal_0", "=0"),
        ("_ordinal_1", "=1"),
    ];
    for &(suffix, branch) in ORDINAL_SUFFIXES {
        if let Some(base) = key.strip_suffix(suffix) {
            if !base.is_empty() {
                return Some((base, true, branch));
            }
        }
    }

    const CARDINAL_SUFFIXES: &[(&str, &str)] = &[
        ("_zero", "zero"),
        ("_one", "one"),
        ("_two", "two"),
        ("_few", "few"),
        ("_many", "many"),
        ("_other", "other"),
        ("_0", "=0"),
        ("_1", "=1"),
    ];
    for &(suffix, branch) in CARDINAL_SUFFIXES {
        if let Some(base) = key.strip_suffix(suffix) {
            if !base.is_empty() {
                return Some((base, false, branch));
            }
        }
    }
    None
}

fn compile_flattened_entries(
    locale: &str,
    flat_raw: &BTreeMap<String, String>,
    diags: &mut Vec<CatalogDiagnostic>,
) -> LocaleCatalog {
    // 1. Identify which base keys form complete i18next cardinal or ordinal plural groups
    // (a group is active only when `<base>_other` or `<base>_ordinal_other` exists).
    let mut cardinal_groups: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut ordinal_groups: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    for (key, raw_val) in flat_raw {
        if let Some((base, is_ordinal, branch)) = strip_plural_or_ordinal_suffix(key) {
            if is_ordinal {
                let other_key = format!("{base}_ordinal_other");
                if flat_raw.contains_key(&other_key) {
                    ordinal_groups
                        .entry(base.to_string())
                        .or_default()
                        .insert(branch.to_string(), raw_val.clone());
                }
            } else {
                let other_key = format!("{base}_other");
                if flat_raw.contains_key(&other_key) {
                    cardinal_groups
                        .entry(base.to_string())
                        .or_default()
                        .insert(branch.to_string(), raw_val.clone());
                }
            }
        }
    }

    // 1b. Warn on syntax the message AST cannot represent yet; such text renders literally.
    for (key, raw_val) in flat_raw {
        if let Some((construct, message)) = detect_unsupported_message_syntax(raw_val) {
            diags.push(CatalogDiagnostic {
                severity: DiagnosticSeverity::Warning,
                locale: locale.to_string(),
                key: Some(key.clone()),
                kind: CatalogDiagnosticKind::UnsupportedMessageSyntax { construct },
                message,
            });
        }
    }

    // 2. Parse all standalone entries with `$t(...)` resolution and cycle detection.
    let mut parsed_flat: BTreeMap<String, I18nMessage> = BTreeMap::new();
    for key in flat_raw.keys() {
        let mut visiting = Vec::new();
        match resolve_and_parse_raw_key(key, false, flat_raw, &mut visiting, locale) {
            Ok(Some(msg)) => {
                parsed_flat.insert(key.clone(), msg);
            }
            Ok(None) => {}
            Err(err) => {
                diags.push(CatalogDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    locale: locale.to_string(),
                    key: Some(key.clone()),
                    kind: CatalogDiagnosticKind::MessageParse(err.clone()),
                    message: err.to_string(),
                });
            }
        }
    }

    let mut messages: BTreeMap<String, I18nMessage> = BTreeMap::new();
    let mut ordinal_messages: BTreeMap<String, I18nMessage> = BTreeMap::new();
    let mut literal_suffix_messages: BTreeMap<String, I18nMessage> = BTreeMap::new();

    // Populate non-suffixed keys and preserve suffixed keys in `literal_suffix_messages`.
    for (key, msg) in &parsed_flat {
        if let Some((base, is_ordinal, _)) = strip_plural_or_ordinal_suffix(key) {
            let in_group = if is_ordinal {
                ordinal_groups.contains_key(base)
            } else {
                cardinal_groups.contains_key(base)
            };
            if in_group {
                literal_suffix_messages.insert(key.clone(), msg.clone());
                continue;
            }
        }
        messages.insert(key.clone(), msg.clone());
    }

    // 3. Fold cardinal plural groups into `I18nPlural { name: "count", kind: "cardinal" }`.
    for (base, raw_branches) in &cardinal_groups {
        let mut compiled_branches = BTreeMap::new();
        let mut group_ok = true;
        for (branch_sel, branch_raw) in raw_branches {
            let mut visiting = vec![base.clone()];
            let mut resolver =
                |nested_key: &str| -> Result<Option<I18nMessage>, MessageParseError> {
                    resolve_and_parse_raw_key(nested_key, false, flat_raw, &mut visiting, locale)
                };
            match parse_message_for_locale(branch_raw, locale, true, &mut resolver) {
                Ok(branch_msg) => {
                    compiled_branches.insert(branch_sel.clone(), branch_msg);
                }
                Err(err) => {
                    group_ok = false;
                    diags.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        locale: locale.to_string(),
                        key: Some(format!("{base}_{branch_sel}")),
                        kind: CatalogDiagnosticKind::MessageParse(err.clone()),
                        message: err.to_string(),
                    });
                }
            }
        }
        if group_ok && compiled_branches.contains_key("other") {
            let plural_msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
                name: "count".to_string(),
                kind: "cardinal".to_string(),
                offset: 0.0,
                branches: compiled_branches,
            })]);
            messages.entry(base.clone()).or_insert(plural_msg);
        }
    }

    // 4. Fold ordinal plural groups into `I18nPlural { name: "count", kind: "ordinal" }`.
    for (base, raw_branches) in &ordinal_groups {
        let mut compiled_branches = BTreeMap::new();
        let mut group_ok = true;
        for (branch_sel, branch_raw) in raw_branches {
            let mut visiting = vec![base.clone()];
            let mut resolver =
                |nested_key: &str| -> Result<Option<I18nMessage>, MessageParseError> {
                    resolve_and_parse_raw_key(nested_key, false, flat_raw, &mut visiting, locale)
                };
            match parse_message_for_locale(branch_raw, locale, true, &mut resolver) {
                Ok(branch_msg) => {
                    compiled_branches.insert(branch_sel.clone(), branch_msg);
                }
                Err(err) => {
                    group_ok = false;
                    diags.push(CatalogDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        locale: locale.to_string(),
                        key: Some(format!("{base}_ordinal_{branch_sel}")),
                        kind: CatalogDiagnosticKind::MessageParse(err.clone()),
                        message: err.to_string(),
                    });
                }
            }
        }
        if group_ok && compiled_branches.contains_key("other") {
            let ord_msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
                name: "count".to_string(),
                kind: "ordinal".to_string(),
                offset: 0.0,
                branches: compiled_branches,
            })]);
            ordinal_messages.insert(base.clone(), ord_msg.clone());
            messages.entry(base.clone()).or_insert(ord_msg);
        }
    }

    // 5. Fold i18next context suffixes (`<base>_<context>`) when the bare `<base>`
    // key exists in `messages`.
    fold_context_suffixes(&mut messages, &mut literal_suffix_messages);

    LocaleCatalog {
        locale: locale.to_string(),
        messages,
        ordinal_messages,
        literal_suffix_messages,
    }
}

fn fold_context_suffixes(
    messages: &mut BTreeMap<String, I18nMessage>,
    literal_suffix_messages: &mut BTreeMap<String, I18nMessage>,
) {
    let all_keys: Vec<String> = messages.keys().cloned().collect();
    let mut context_groups: BTreeMap<String, BTreeMap<String, (String, I18nMessage)>> =
        BTreeMap::new();

    for key in &all_keys {
        let last_segment_start = key.rfind('.').map(|i| i + 1).unwrap_or(0);
        let last_segment = &key[last_segment_start..];
        let Some(underscore_rel) = last_segment.rfind('_') else {
            continue;
        };
        if underscore_rel == 0 || underscore_rel + 1 >= last_segment.len() {
            continue;
        }
        let base_end = last_segment_start + underscore_rel;
        let base = &key[..base_end];
        let ctx_val = &key[base_end + 1..];

        // Only fold `<base>_<context>` if the bare `<base>` key itself exists in `messages`.
        if messages.contains_key(base) {
            if let Some(msg) = messages.get(key) {
                context_groups
                    .entry(base.to_string())
                    .or_default()
                    .insert(ctx_val.to_string(), (key.clone(), msg.clone()));
            }
        }
    }

    for (base, ctx_map) in context_groups {
        let Some(other_msg) = messages.get(&base).cloned() else {
            continue;
        };
        // Avoid double-wrapping if `base` was already an explicit ICU `{context, select, ...}`.
        if other_msg.tokens.len() == 1 {
            if let I18nToken::Plural(p) = &other_msg.tokens[0] {
                if p.kind == "select" && p.name == "context" {
                    continue;
                }
            }
        }
        let mut branches = BTreeMap::new();
        branches.insert("other".to_string(), other_msg);
        for (ctx_val, (full_ctx_key, ctx_msg)) in ctx_map {
            branches.insert(ctx_val, ctx_msg.clone());
            literal_suffix_messages.insert(full_ctx_key.clone(), ctx_msg);
            messages.remove(&full_ctx_key);
        }
        messages.insert(
            base,
            I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
                name: "context".to_string(),
                kind: "select".to_string(),
                offset: 0.0,
                branches,
            })]),
        );
    }
}

fn resolve_and_parse_raw_key(
    key: &str,
    in_plural: bool,
    flat_raw: &BTreeMap<String, String>,
    visiting: &mut Vec<String>,
    locale: &str,
) -> Result<Option<I18nMessage>, MessageParseError> {
    if let Some(base) = key.strip_suffix(NESTED_CONTEXT_SELECT_SUFFIX) {
        return resolve_context_select(base, flat_raw, visiting, locale);
    }
    let norm = normalize_catalog_key(key);
    if visiting.len() > MAX_MESSAGE_NESTING_DEPTH {
        return Err(MessageParseError::MaxNestingExceeded { offset: 0 });
    }
    if visiting.contains(&norm) {
        return Err(MessageParseError::NestedKeyCycle { key: norm, offset: 0 });
    }
    let Some(raw) = flat_raw.get(&norm) else {
        return resolve_plural_group(&norm, flat_raw, visiting, locale);
    };
    visiting.push(norm);
    let mut resolver = |nested: &str| -> Result<Option<I18nMessage>, MessageParseError> {
        resolve_and_parse_raw_key(nested, false, flat_raw, visiting, locale)
    };
    let res = parse_message_for_locale(raw, locale, in_plural, &mut resolver);
    visiting.pop();
    res.map(Some)
}

/// Resolves a nested `$t(key)` whose bare key is an i18next plural group
/// (`key_one` / `key_other` / `key_ordinal_*`) into a `count` plural.
fn resolve_plural_group(
    norm: &str,
    flat_raw: &BTreeMap<String, String>,
    visiting: &mut Vec<String>,
    locale: &str,
) -> Result<Option<I18nMessage>, MessageParseError> {
    let ordinal = !flat_raw.contains_key(&format!("{norm}_other"))
        && flat_raw.contains_key(&format!("{norm}_ordinal_other"));
    if !ordinal && !flat_raw.contains_key(&format!("{norm}_other")) {
        return Ok(None);
    }
    let prefix = if ordinal { format!("{norm}_ordinal_") } else { format!("{norm}_") };
    visiting.push(norm.to_string());
    let mut branches = BTreeMap::new();
    for (raw_key, raw_val) in flat_raw.range(prefix.clone()..) {
        if !raw_key.starts_with(&prefix) {
            break;
        }
        let Some((base, is_ordinal, branch)) = strip_plural_or_ordinal_suffix(raw_key) else {
            continue;
        };
        if base != norm || is_ordinal != ordinal {
            continue;
        }
        let mut resolver = |nested: &str| -> Result<Option<I18nMessage>, MessageParseError> {
            resolve_and_parse_raw_key(nested, false, flat_raw, visiting, locale)
        };
        match parse_message_for_locale(raw_val, locale, true, &mut resolver) {
            Ok(msg) => {
                branches.insert(branch.to_string(), msg);
            }
            Err(err) => {
                visiting.pop();
                return Err(err);
            }
        }
    }
    visiting.pop();
    Ok(Some(I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
        name: "count".to_string(),
        kind: if ordinal { "ordinal" } else { "cardinal" }.to_string(),
        offset: 0.0,
        branches,
    })])))
}

/// Builds `{context, select, <ctx> {key_<ctx>} … other {key}}` for
/// `$t(key, { context: "{{param}}" })`.
fn resolve_context_select(
    base: &str,
    flat_raw: &BTreeMap<String, String>,
    visiting: &mut Vec<String>,
    locale: &str,
) -> Result<Option<I18nMessage>, MessageParseError> {
    let norm = normalize_catalog_key(base);
    let Some(other) = resolve_and_parse_raw_key(&norm, false, flat_raw, visiting, locale)? else {
        return Ok(None);
    };
    let prefix = format!("{norm}_");
    let contexts: Vec<String> = flat_raw
        .range(prefix.clone()..)
        .take_while(|(k, _)| k.starts_with(&prefix))
        .map(|(k, _)| k[prefix.len()..].to_string())
        .filter(|ctx| {
            !ctx.is_empty()
                && !ctx.contains('.')
                && strip_plural_or_ordinal_suffix(&format!("{prefix}{ctx}")).is_none()
        })
        .collect();
    if contexts.is_empty() {
        return Ok(Some(other));
    }
    let mut branches = BTreeMap::new();
    branches.insert("other".to_string(), other);
    for ctx in contexts {
        if let Some(msg) =
            resolve_and_parse_raw_key(&format!("{prefix}{ctx}"), false, flat_raw, visiting, locale)?
        {
            branches.insert(ctx, msg);
        }
    }
    Ok(Some(I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
        name: "context".to_string(),
        kind: "select".to_string(),
        offset: 0.0,
        branches,
    })])))
}

fn validate_locale_plurals_and_keys(cat: &LocaleCatalog, diags: &mut Vec<CatalogDiagnostic>) {
    let (cardinal_cats, ordinal_cats) = cldr_categories_for_locale(&cat.locale);
    for (key, msg) in &cat.messages {
        validate_message_plurals(&cat.locale, key, msg, &cardinal_cats, &ordinal_cats, diags);
    }
    for (key, msg) in &cat.ordinal_messages {
        validate_message_plurals(&cat.locale, key, msg, &cardinal_cats, &ordinal_cats, diags);
    }
}

fn validate_message_plurals(
    locale: &str,
    key: &str,
    msg: &I18nMessage,
    cardinal_cats: &[&'static str],
    ordinal_cats: &[&'static str],
    diags: &mut Vec<CatalogDiagnostic>,
) {
    for tok in &msg.tokens {
        if let I18nToken::Plural(p) = tok {
            if p.kind == "cardinal" || p.kind == "ordinal" {
                let valid = if p.kind == "ordinal" { ordinal_cats } else { cardinal_cats };
                for branch_key in p.branches.keys() {
                    if !branch_key.starts_with('=') && !valid.contains(&branch_key.as_str()) {
                        let valid_vec: Vec<String> = valid.iter().map(|&s| s.to_string()).collect();
                        diags.push(CatalogDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            locale: locale.to_string(),
                            key: Some(key.to_string()),
                            kind: CatalogDiagnosticKind::InvalidPluralCategory {
                                plural_kind: p.kind.clone(),
                                category: branch_key.clone(),
                                valid_categories: valid_vec.clone(),
                            },
                            message: format!(
                                "{} plural category '{branch_key}' in key '{key}' is not used by CLDR for locale '{locale}' (valid categories: {})",
                                p.kind,
                                valid_vec.join(", ")
                            ),
                        });
                    }
                }
            }
            for branch_msg in p.branches.values() {
                validate_message_plurals(
                    locale,
                    key,
                    branch_msg,
                    cardinal_cats,
                    ordinal_cats,
                    diags,
                );
            }
        }
    }
}

fn cldr_categories_for_locale(locale_tag: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let norm = locale_tag.trim().replace('_', "-");
    let mut locale: Locale =
        norm.parse().or_else(|_| "en".parse()).unwrap_or_else(|_| Locale::UNKNOWN);
    let canonicalizer = LocaleCanonicalizer::new_extended();
    let _ = canonicalizer.canonicalize(&mut locale);

    let cardinal = match PluralRules::try_new_cardinal((&locale).into()) {
        Ok(rules) => rules.categories().map(category_to_str).collect(),
        Err(_) => vec!["one", "other"],
    };
    let ordinal = match PluralRules::try_new_ordinal((&locale).into()) {
        Ok(rules) => rules.categories().map(category_to_str).collect(),
        Err(_) => vec!["other"],
    };
    (cardinal, ordinal)
}

fn category_to_str(cat: PluralCategory) -> &'static str {
    match cat {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

/// Returns the CLDR fallback chain of locale tags starting at `locale`, stepping
/// through CLDR parent locales (`es-419` -> `es`, `zh-Hant-HK` -> `zh-Hant` -> `zh`),
/// and ending at `default_locale`.
pub fn cldr_fallback_chain(locale: &str, default_locale: &str) -> Vec<String> {
    let mut chain = Vec::new();
    let norm = locale.trim().replace('_', "-");
    if !norm.is_empty() {
        chain.push(norm.clone());
        if let Ok(mut loc) = norm.parse::<Locale>() {
            let canonicalizer = LocaleCanonicalizer::new_extended();
            let _ = canonicalizer.canonicalize(&mut loc);
            let canon_str = loc.to_string();
            if !chain.iter().any(|c| c.eq_ignore_ascii_case(&canon_str)) {
                chain.push(canon_str);
            }
            let fallbacker = LocaleFallbacker::new();
            let mut it = fallbacker.for_config(Default::default()).fallback_for(loc.into());
            loop {
                let cur = it.get();
                if cur.is_unknown() {
                    break;
                }
                let tag = cur.to_string();
                if !chain.iter().any(|c| c.eq_ignore_ascii_case(&tag)) {
                    chain.push(tag);
                }
                it.step();
            }
        }
        // Also ensure simple subtag prefix stripping (e.g. `ar-XB` -> `ar`) is present.
        let mut cur_prefix = norm.as_str();
        while let Some((parent, _)) = cur_prefix.rsplit_once('-') {
            if !parent.is_empty() && !chain.iter().any(|c| c.eq_ignore_ascii_case(parent)) {
                chain.push(parent.to_string());
            }
            cur_prefix = parent;
        }
    }
    let norm_default = default_locale.trim().replace('_', "-");
    if !norm_default.is_empty() && !chain.iter().any(|c| c.eq_ignore_ascii_case(&norm_default)) {
        chain.push(norm_default);
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i18next_suffixes_and_inline_icu_produce_identical_asts() {
        let i18next_json = r##"{
            "unread_0": "No messages",
            "unread_one": "{{count}} message for {{user}}",
            "unread_other": "{{count}} messages for {{user}}",
            "pound_items_one": "# item",
            "pound_items_other": "# items",
            "rank_ordinal_one": "#st",
            "rank_ordinal_two": "#nd",
            "rank_ordinal_few": "#rd",
            "rank_ordinal_other": "#th",
            "friend": "A friend",
            "friend_male": "A boyfriend",
            "friend_female": "A girlfriend",
            "step_one": "Step 1: Sign in"
        }"##;

        let icu_json = r##"{
            "unread": "{count, plural, =0 {No messages} one {{count} message for {user}} other {{count} messages for {user}}}",
            "pound_items": "{count, plural, one {# item} other {# items}}",
            "rank": "{count, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}",
            "friend": "{context, select, female {A girlfriend} male {A boyfriend} other {A friend}}",
            "step_one": "Step 1: Sign in"
        }"##;

        let (i18next_cat, i18next_diags) =
            CatalogBundle::from_single_locale_json("en-US", i18next_json);
        let (icu_cat, icu_diags) = CatalogBundle::from_single_locale_json("en-US", icu_json);

        assert!(i18next_diags.is_empty(), "unexpected i18next diags: {i18next_diags:?}");
        assert!(icu_diags.is_empty(), "unexpected icu diags: {icu_diags:?}");

        for key in ["unread", "pound_items", "rank", "friend", "step_one"] {
            assert_eq!(
                i18next_cat.get(key, false),
                icu_cat.get(key, false),
                "AST mismatch for key '{key}'"
            );
        }
    }

    #[test]
    fn flattens_nested_objects_namespaces_and_inlines_dollar_t() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut en_ns = BTreeMap::new();
        en_ns.insert(
            "common".to_string(),
            r#"{ "brand": "AetherUX", "button": { "save": "Save in $t(common:brand)" } }"#
                .to_string(),
        );
        en_ns.insert(
            "translation".to_string(),
            r#"{ "inbox": { "title": "Welcome to $t(common:brand), {{name}}!" } }"#.to_string(),
        );
        raw_files.insert("en-US".to_string(), en_ns);

        let bundle =
            CatalogBundle::from_locale_json_map("en-US", &["en-US".to_string()], &raw_files);
        assert!(bundle.diagnostics.is_empty(), "diags: {:?}", bundle.diagnostics);

        let save = bundle
            .resolve_message("en-US", "common:button.save", false)
            .expect("common.button.save");
        assert_eq!(save, I18nMessage::literal("Save in AetherUX"));

        let title = bundle.resolve_message("en-US", "inbox.title", false).expect("inbox.title");
        assert_eq!(
            title,
            I18nMessage::new(vec![
                I18nToken::Literal("Welcome to AetherUX, ".to_string()),
                I18nToken::Arg("name".to_string()),
                I18nToken::Literal("!".to_string()),
            ])
        );
    }

    #[test]
    fn validates_placeholders_and_cldr_plural_categories_across_locales() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut en_ns = BTreeMap::new();
        en_ns.insert(
            "translation".to_string(),
            r#"{
                "greeting": "Hello, {name}!",
                "items": "{count, plural, one {# item} other {# items}}"
            }"#
            .to_string(),
        );
        raw_files.insert("en-US".to_string(), en_ns);

        let mut ja_ns = BTreeMap::new();
        // Japanese only uses 'other' in CLDR cardinal plurals, so 'one' should trigger
        // InvalidPluralCategory. Also 'greeting' uses '{username}' instead of '{name}',
        // triggering PlaceholderMismatch.
        ja_ns.insert(
            "translation".to_string(),
            r#"{
                "greeting": "こんにちは、{username}さん！",
                "items": "{count, plural, one {#個} other {#個}}"
            }"#
            .to_string(),
        );
        raw_files.insert("ja".to_string(), ja_ns);

        let bundle = CatalogBundle::from_locale_json_map(
            "en-US",
            &["en-US".to_string(), "ja".to_string()],
            &raw_files,
        );

        let has_placeholder_mismatch = bundle.diagnostics.iter().any(|d| {
            d.locale == "ja"
                && d.key.as_deref() == Some("greeting")
                && matches!(d.kind, CatalogDiagnosticKind::PlaceholderMismatch { .. })
        });
        assert!(has_placeholder_mismatch, "expected PlaceholderMismatch: {:?}", bundle.diagnostics);

        let has_invalid_plural_cat = bundle.diagnostics.iter().any(|d| {
            d.locale == "ja"
                && d.key.as_deref() == Some("items")
                && matches!(
                    &d.kind,
                    CatalogDiagnosticKind::InvalidPluralCategory { category, .. } if category == "one"
                )
        });
        assert!(has_invalid_plural_cat, "expected InvalidPluralCategory: {:?}", bundle.diagnostics);
    }

    #[test]
    fn resolves_cldr_parent_fallback_and_generates_pseudo_locales() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut en_ns = BTreeMap::new();
        en_ns.insert(
            "translation".to_string(),
            r#"{ "save": "Save", "cancel": "Cancel" }"#.to_string(),
        );
        raw_files.insert("en-US".to_string(), en_ns);

        let mut es_ns = BTreeMap::new();
        es_ns.insert("translation".to_string(), r#"{ "save": "Guardar" }"#.to_string());
        raw_files.insert("es".to_string(), es_ns);

        let bundle = CatalogBundle::from_locale_json_map(
            "en-US",
            &["en-US".to_string(), "es-419".to_string(), "es".to_string()],
            &raw_files,
        );

        // es-419 -> es ("Guardar") for "save", and es-419 -> es -> en-US ("Cancel") for "cancel".
        assert_eq!(
            bundle.resolve_message("es-419", "save", false),
            Some(I18nMessage::literal("Guardar"))
        );
        assert_eq!(
            bundle.resolve_message("es-419", "cancel", false),
            Some(I18nMessage::literal("Cancel"))
        );

        // Pseudo-locales en-XA and ar-XB are automatically generated from en-US.
        let en_xa = bundle.resolve_message("en-XA", "save", false).expect("en-XA save");
        assert_eq!(en_xa, I18nMessage::literal("[Šåṽé one]"));

        let ar_xb = bundle.resolve_message("ar-XB", "save", false).expect("ar-XB save");
        assert!(matches!(&ar_xb.tokens[0], I18nToken::Literal(s) if s.contains('\u{202E}')));
    }

    #[test]
    fn generates_kotlin_catalog_metadata_and_res_kt() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut en_ns = BTreeMap::new();
        en_ns.insert(
            "translation".to_string(),
            r#"{
                "welcome_user": "Welcome, {{name}} from {{city}}!",
                "inbox": { "title": "Inbox" },
                "unread_messages_one": "{{count}} unread message for {{user}}",
                "unread_messages_other": "{{count}} unread messages for {{user}}"
            }"#
            .to_string(),
        );
        raw_files.insert("en".to_string(), en_ns);

        let bundle = CatalogBundle::from_locale_json_map("en", &["en".to_string()], &raw_files);
        let entries = bundle.kotlin_catalog_entries();

        let welcome = entries.get("welcome_user").expect("welcome_user");
        assert_eq!(welcome.id.as_deref(), Some("welcome_user"));
        assert_eq!(welcome.args, vec!["name".to_string(), "city".to_string()]);
        assert_eq!(welcome.plural, None);

        let inbox = entries.get("inbox.title").expect("inbox.title");
        assert_eq!(inbox.id.as_deref(), Some("inbox_title"));
        assert!(inbox.args.is_empty());

        let unread = entries.get("unread_messages").expect("unread_messages");
        assert_eq!(unread.id.as_deref(), Some("unread_messages"));
        assert_eq!(unread.args, vec!["count".to_string(), "user".to_string()]);
        assert_eq!(unread.plural.as_deref(), Some("count"));

        let header_json = bundle.to_kotlin_catalog_header_json();
        assert!(!header_json.contains('\n'));
        assert!(header_json.contains("\"inbox.title\""));

        let res_kt = bundle.generate_kotlin_res_kt("com.google.aetherux.dsl");
        assert!(res_kt.contains("object Res {"));
        assert!(res_kt.contains("const val inbox_title: String = \"inbox.title\""));
        assert!(res_kt.contains("const val welcome_user: String = \"welcome_user\""));
        assert!(res_kt.contains(
            "object plurals {\n    const val unread_messages: String = \"unread_messages\"\n  }"
        ));
    }

    #[test]
    fn check_used_framework_keys_respects_cldr_fallback_and_warns_when_missing() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        raw_files.insert(
            "en".to_string(),
            BTreeMap::from([(
                "translation".to_string(),
                r#"{"aether": {"custom_bad": "Nope"}}"#.to_string(),
            )]),
        );
        raw_files.insert(
            "es".to_string(),
            BTreeMap::from([(
                "translation".to_string(),
                r#"{"aether": {"validation": {"required": "Campo obligatorio"}}}"#.to_string(),
            )]),
        );
        raw_files.insert(
            "es-419".to_string(),
            BTreeMap::from([("translation".to_string(), r#"{}"#.to_string())]),
        );
        raw_files.insert(
            "ar".to_string(),
            BTreeMap::from([("translation".to_string(), r#"{}"#.to_string())]),
        );

        let bundle = CatalogBundle::from_locale_json_map("en", &[], &raw_files);
        assert!(
            bundle
                .diagnostics
                .iter()
                .any(|d| d.kind == CatalogDiagnosticKind::UnknownReservedFrameworkKey
                    && d.key.as_deref() == Some("aether.custom_bad")),
            "expected UnknownReservedFrameworkKey diagnostic: {:?}",
            bundle.diagnostics
        );

        let used = BTreeSet::from(["aether.validation.required".to_string()]);
        let diags = bundle.check_used_framework_keys(&used);
        // `es` and `es-419` (via fallback to `es`) have a translation; only `ar` should warn.
        assert_eq!(diags.len(), 1, "unexpected diagnostics: {diags:?}");
        assert_eq!(diags[0].locale, "ar");
        assert_eq!(diags[0].key.as_deref(), Some("aether.validation.required"));
        assert_eq!(diags[0].kind, CatalogDiagnosticKind::MissingFrameworkTranslation);
    }

    #[test]
    fn lint_with_usage_flags_unused_and_missing_keys() {
        let mut raw_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        raw_files.insert(
            "en".to_string(),
            BTreeMap::from([(
                "translation".to_string(),
                r#"{
                    "greeting": "Hello",
                    "stale_unused": "Old string",
                    "status": {
                        "ready": "Ready",
                        "busy": "Busy"
                    }
                }"#
                .to_string(),
            )]),
        );
        let bundle = CatalogBundle::from_locale_json_map("en", &["en".to_string()], &raw_files);
        let refs = BTreeSet::from(["greeting".to_string(), "missing.in.catalog".to_string()]);
        let prefixes = BTreeSet::from(["status.".to_string()]);
        let used_fw = BTreeSet::new();

        let diags = bundle.lint_with_usage(&refs, &prefixes, &used_fw);
        assert!(
            diags.iter().any(|d| d.kind == CatalogDiagnosticKind::UnusedKey
                && d.key.as_deref() == Some("stale_unused")),
            "expected UnusedKey for stale_unused: {diags:?}"
        );
        assert!(
            !diags.iter().any(|d| d.kind == CatalogDiagnosticKind::UnusedKey
                && (d.key.as_deref() == Some("status.ready")
                    || d.key.as_deref() == Some("status.busy"))),
            "status.* covered by prefix should not be flagged unused: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| d.kind == CatalogDiagnosticKind::MissingKeyInDefault
                && d.key.as_deref() == Some("missing.in.catalog")),
            "expected MissingKeyInDefault for missing.in.catalog: {diags:?}"
        );
    }

    #[test]
    fn merge_extracted_keys_preserves_existing_and_nests_dotted_keys() {
        let existing = r#"{"greeting": "Keep me", "checkout": {"title": "Checkout"}}"#;
        let new_entries = BTreeMap::from([
            ("greeting".to_string(), "Do not overwrite".to_string()),
            ("checkout.summary.pay".to_string(), "Pay now".to_string()),
            ("aether.validation.required".to_string(), "This field is required".to_string()),
        ]);
        let (merged_json, added) =
            merge_extracted_keys_into_json_str(existing, &new_entries).expect("merge");
        assert_eq!(added.len(), 2);
        assert!(!added.contains_key("greeting"));
        assert_eq!(added.get("checkout.summary.pay").map(String::as_str), Some("Pay now"));
        assert_eq!(
            added.get("aether.validation.required").map(String::as_str),
            Some("This field is required")
        );

        let parsed: serde_json::Value = serde_json::from_str(&merged_json).expect("valid json");
        assert_eq!(parsed["greeting"], "Keep me");
        assert_eq!(parsed["checkout"]["title"], "Checkout");
        assert_eq!(parsed["checkout"]["summary"]["pay"], "Pay now");
        assert_eq!(parsed["aether"]["validation"]["required"], "This field is required");
    }

    #[test]
    fn ordinal_lookup_prefers_farther_ordinal_over_closer_cardinal() {
        let mut fr_ca = LocaleCatalog { locale: "fr-CA".to_string(), ..Default::default() };
        fr_ca.messages.insert("rank".to_string(), I18nMessage::literal("cardinal fr-CA"));
        let mut fr = LocaleCatalog { locale: "fr".to_string(), ..Default::default() };
        fr.ordinal_messages.insert("rank".to_string(), I18nMessage::literal("ordinal fr"));
        fr.messages.insert("rank".to_string(), I18nMessage::literal("cardinal fr"));
        let mut locales = BTreeMap::new();
        locales.insert("fr-CA".to_string(), fr_ca);
        locales.insert("fr".to_string(), fr);
        let bundle = CatalogBundle {
            default_locale: "en".to_string(),
            supported_locales: vec!["fr-CA".to_string(), "fr".to_string()],
            locales,
            diagnostics: Vec::new(),
        };
        assert_eq!(
            bundle.resolve_message("fr-CA", "rank", true),
            Some(I18nMessage::literal("ordinal fr"))
        );
        assert_eq!(
            bundle.resolve_message("fr-CA", "rank", false),
            Some(I18nMessage::literal("cardinal fr-CA"))
        );
    }

    #[test]
    fn detects_markup_and_messageformat2_but_not_plain_angle_brackets() {
        for (raw, construct) in [
            ("Read our <b>terms</b> first", None),
            ("Tap <link>here</link>.", None),
            ("Line one<br/>line two", None),
            ("Tap <0>here</0>.", None),
            ("Read our <u>terms</u> first", Some("<u>")),
            ("Line<hr/>break", Some("<hr>")),
            ("<b>unclosed bold", Some("<b>")),
            (".match {$count :number}\n1 {{one}}\n* {{many}}", Some(".match")),
            ("  .input {$n :number} {{{$n}}}", Some(".input")),
            ("a < b and c > d", None),
            ("Use 2 <3 hearts", None),
            ("{{count}} items", None),
            (".matchless text", None),
        ] {
            assert_eq!(
                detect_unsupported_message_syntax(raw).map(|(c, _)| c),
                construct.map(str::to_string),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn unsupported_message_syntax_is_a_warning_and_still_compiles_literally() {
        let mut raw = BTreeMap::new();
        raw.entry("en".to_string()).or_insert_with(BTreeMap::new).insert(
            "translation".to_string(),
            r#"{"legal": "Read our <u>terms</u>", "rich": "Read our <b>terms</b>", "plain": "Hello"}"#
                .to_string(),
        );
        let bundle = CatalogBundle::from_locale_json_map("en", &[], &raw);
        let warnings: Vec<_> = bundle
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, CatalogDiagnosticKind::UnsupportedMessageSyntax { .. }))
            .collect();
        assert_eq!(warnings.len(), 1, "{:?}", bundle.diagnostics);
        assert_eq!(warnings[0].severity, DiagnosticSeverity::Warning);
        assert_eq!(warnings[0].key.as_deref(), Some("legal"));
        let tag = |name: &str, text: &str| {
            I18nToken::Tag(aether_common::I18nTag {
                name: name.to_string(),
                children: I18nMessage::literal(text),
            })
        };
        assert_eq!(
            bundle.resolve_message("en", "legal", false),
            Some(I18nMessage::new(vec![I18nToken::Literal("Read our ".into()), tag("u", "terms")]))
        );
        assert_eq!(
            bundle.resolve_message("en", "rich", false),
            Some(I18nMessage::new(vec![I18nToken::Literal("Read our ".into()), tag("b", "terms")]))
        );
    }

    #[test]
    fn load_from_sources_imports_android_strings_and_json_wins() {
        let base = std::env::var("TEST_TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join(format!("aether_android_sources_{}", std::process::id()));
        let locales = base.join("locales");
        let res = base.join("res");
        std::fs::create_dir_all(&locales).unwrap();
        std::fs::create_dir_all(res.join("values")).unwrap();
        std::fs::create_dir_all(res.join("values-es-rMX")).unwrap();
        std::fs::create_dir_all(res.join("values-night")).unwrap();
        std::fs::write(locales.join("en.json"), r#"{"title": "From JSON"}"#).unwrap();
        std::fs::write(
            res.join("values/strings.xml"),
            r#"<resources><string name="title">From XML</string><string name="hello">Hi %1$s</string>
               <plurals name="cart"><item quantity="one">%d item</item><item quantity="other">%d items</item></plurals></resources>"#,
        )
        .unwrap();
        std::fs::write(
            res.join("values-es-rMX/strings.xml"),
            r#"<resources><string name="hello">Hola %1$s</string></resources>"#,
        )
        .unwrap();
        std::fs::write(
            res.join("values-night/strings.xml"),
            r#"<resources><string name="hello">ignored</string></resources>"#,
        )
        .unwrap();

        let bundle = CatalogBundle::load_from_sources(
            &locales,
            std::slice::from_ref(&res),
            "en",
            &["en".to_string(), "es-MX".to_string()],
        )
        .unwrap();
        let text = |loc: &str, key: &str, params: &[(&str, &str)]| {
            let msg = bundle.resolve_message(loc, key, false).expect(key);
            let p: BTreeMap<String, String> =
                params.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
            let mut p = p;
            p.insert("useIsolating".into(), "false".into());
            aether_common::format_message(&msg, &p, loc, &aether_common::FallbackI18nValueFormatter)
        };
        assert_eq!(text("en", "title", &[]), "From JSON");
        assert_eq!(text("en", "hello", &[("arg1", "Ada")]), "Hi Ada");
        assert_eq!(text("es-MX", "hello", &[("arg1", "Ada")]), "Hola Ada");
        assert_eq!(text("en", "cart", &[("count", "2")]), "2 items");
        assert!(bundle
            .diagnostics
            .iter()
            .any(|d| d.kind == CatalogDiagnosticKind::AndroidResourceConflict
                && d.key.as_deref() == Some("title")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
