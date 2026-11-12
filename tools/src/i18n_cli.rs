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

//! `aether_i18n` — CLI tool for `aether i18n extract`, `aether i18n lint` (`check`),
//! and `aether i18n gen-res` (Milestone 5.8).
//!
//! Walks JSX/TSX (`.tsx`, `.jsx`) and Kotlin Compose (`.kt`) source trees to:
//! 1. Extract `t(key, { defaultValue })`, `i18n.t(...)`, `Aether.i18n.t(...)`, selector `$ =>
//!    $.a.b`, dynamic template prefixes ``t(`status.${s}`)``, and Kotlin `stringResource` /
//!    `pluralStringResource` calls into `locales/<defaultLocale>.json` or
//!    `locales/<defaultLocale>/<namespace>.json` without clobbering existing translations.
//! 2. Validate cross-locale catalogs for missing translations, placeholder mismatches, CLDR plural
//!    category issues, unused catalog keys, and source keys missing from the default locale
//!    catalog.
//! 3. Generate a type-safe Kotlin `Res.kt` object (`Res.string.*`, `Res.plurals.*`) from the
//!    default locale catalog.

use aether_compiler::{
    extract_i18n_usage, CompileOptions, CompilerProfile, DiagnosticSeverity, DiskFileResolver,
    ExtractedI18nUsage, Source, Trust,
};
use aether_i18n_catalog::{
    builtin_aether_message_text, extract_missing_keys_to_dir, CatalogBundle, CatalogDiagnostic,
    CatalogDiagnosticKind, ExtractionReport,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(feature = "mcp_embedded"))]
use std::process::ExitCode;

/// Configuration resolved from CLI flags and/or `aether_app_config.json`.
#[derive(Debug, Clone)]
pub struct I18nCliConfig {
    pub src_dirs: Vec<PathBuf>,
    pub locales_dir: PathBuf,
    pub default_locale: String,
    pub supported_locales: Vec<String>,
    pub include_framework: bool,
    pub dry_run: bool,
    pub strict: bool,
    /// Skips the hardcoded-attribute-literal check (`a11yLabel`, `alt`, ...) so `lint`
    /// can gate catalog correctness in CI while an app adopts `t()` incrementally.
    pub skip_literal_check: bool,
    pub kotlin_package: String,
    pub output_path: Option<PathBuf>,
    /// Android `res` directories imported into the catalog (`i18n.sources`).
    pub android_res_dirs: Vec<PathBuf>,
    /// Catalog keys the app config references outside any screen source: the
    /// labels of each `markdown_mounts` entry (docs title and label, exit
    /// label, navigation categories), which the docs shell resolves at runtime.
    pub config_referenced_keys: BTreeSet<String>,
}

impl Default for I18nCliConfig {
    fn default() -> Self {
        Self {
            src_dirs: Vec::new(),
            locales_dir: PathBuf::from("locales"),
            default_locale: "en".to_string(),
            supported_locales: Vec::new(),
            include_framework: false,
            dry_run: false,
            strict: false,
            skip_literal_check: false,
            kotlin_package: "com.google.aetherux.generated".to_string(),
            output_path: None,
            android_res_dirs: Vec::new(),
            config_referenced_keys: BTreeSet::new(),
        }
    }
}

/// Aggregated i18n key usage across an entire project source tree (JSX/TSX + Kotlin).
#[derive(Debug, Clone, Default)]
pub struct ProjectI18nUsage {
    /// Every static key referenced -> optional inline `defaultValue`.
    pub referenced_keys: BTreeMap<String, Option<String>>,
    /// Every dynamic template prefix referenced (e.g. `"status."` from ``t(`status.${s}`)``).
    pub referenced_prefixes: BTreeSet<String>,
    /// Framework `aether.*` keys referenced by lowered form validation rules or controls.
    pub used_framework_keys: BTreeSet<String>,
    /// Hardcoded string literals found in localizable accessibility/text attributes
    /// (`a11yLabel`, `a11yHint`, `alt`, `placeholder`, `title`) as `(attribute, literal)` pairs.
    pub untranslated_attribute_literals: BTreeSet<(String, String)>,
    /// Number of `.tsx`/`.jsx` files scanned.
    pub jsx_files_scanned: usize,
    /// Number of `.kt` files scanned.
    pub kt_files_scanned: usize,
    /// Number of `.swift` files scanned.
    pub swift_files_scanned: usize,
}

impl ProjectI18nUsage {
    pub fn merge_jsx(&mut self, other: ExtractedI18nUsage) {
        for (k, dv) in other.referenced_keys {
            let entry = self.referenced_keys.entry(k).or_insert(None);
            if entry.is_none() && dv.is_some() {
                *entry = dv;
            }
        }
        self.referenced_prefixes.extend(other.referenced_prefixes);
        self.used_framework_keys.extend(other.used_framework_keys);
        self.untranslated_attribute_literals.extend(other.untranslated_attribute_literals);
    }

    /// Returns the map of keys suitable for `extract_missing_keys_to_dir`.
    /// By default, framework `aether.*` keys are provided by the built-in catalog
    /// unless `include_framework` is true.
    pub fn keys_for_extraction(&self, include_framework: bool) -> BTreeMap<String, Option<String>> {
        let mut out = BTreeMap::new();
        for (k, dv) in &self.referenced_keys {
            if !include_framework && k.starts_with("aether.") {
                continue;
            }
            out.insert(k.clone(), dv.clone());
        }
        if include_framework {
            for fk in &self.used_framework_keys {
                out.entry(fk.clone())
                    .or_insert_with(|| builtin_aether_message_text(fk).map(str::to_string));
            }
        }
        out
    }
}

/// Scans a list of source directories (or individual files) for JSX/TSX and Kotlin i18n usage.
pub fn scan_project_sources(src_dirs: &[PathBuf]) -> ProjectI18nUsage {
    let mut usage = ProjectI18nUsage::default();
    let resolver = DiskFileResolver;
    for root in src_dirs {
        if !root.exists() {
            continue;
        }
        if root.is_file() {
            scan_single_file(root, root.parent().unwrap_or(Path::new(".")), &resolver, &mut usage);
            continue;
        }
        let mut files = Vec::new();
        collect_source_files_recursive(root, &mut files);
        files.sort();
        for file in files {
            scan_single_file(&file, root, &resolver, &mut usage);
        }
    }
    usage
}

fn collect_source_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if name_str.starts_with('.')
                || name_str == "node_modules"
                || name_str == "dist"
                || name_str == "build"
                || name_str == "target"
            {
                continue;
            }
            collect_source_files_recursive(&path, out);
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if matches!(ext, "tsx" | "jsx" | "kt" | "swift") {
                    out.push(path);
                }
            }
        }
    }
}

fn scan_single_file(
    file: &Path,
    resolve_root: &Path,
    resolver: &DiskFileResolver,
    usage: &mut ProjectI18nUsage,
) {
    let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
        return;
    };
    match ext {
        "tsx" | "jsx" => {
            let opts = CompileOptions {
                profile: CompilerProfile::Permissive,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: Some(resolve_root),
                initial_state: None,
                component_libraries: &[],
            };
            let extracted = extract_i18n_usage(Source::File { path: file }, resolver, &opts);
            usage.jsx_files_scanned += 1;
            usage.merge_jsx(extracted);
        }
        "kt" => {
            if let Ok(source) = fs::read_to_string(file) {
                usage.kt_files_scanned += 1;
                extract_kotlin_i18n_usage_from_str(&source, usage);
            }
        }
        "swift" => {
            if let Ok(source) = fs::read_to_string(file) {
                usage.swift_files_scanned += 1;
                extract_swift_i18n_usage_from_str(&source, usage);
            }
        }
        _ => {}
    }
}

/// Extracts `String(localized: "...")`, `NSLocalizedString("...", ...)`, and `i18n.t("...")`
/// calls from SwiftUI source text.
pub fn extract_swift_i18n_usage_from_str(source: &str, usage: &mut ProjectI18nUsage) {
    for marker in ["String(localized:", "NSLocalizedString(", "i18n.t(", "Aether.i18n.t("] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = source[search_from..].find(marker) {
            let after = source[search_from + rel_idx + marker.len()..].trim_start();
            if let Some(stripped) = after.strip_prefix('"') {
                if let Some(end_q) = stripped.find('"') {
                    let key = &stripped[..end_q];
                    if !key.is_empty() && !key.contains("\\(") {
                        let dv = after[end_q + 1..].find("defaultValue:").and_then(|pos| {
                            let dv_after = after[end_q + 1 + pos + "defaultValue:".len()..]
                                .trim_start()
                                .strip_prefix('"')?;
                            let dv_end = dv_after.find('"')?;
                            Some(dv_after[..dv_end].to_string())
                        });
                        let entry = usage.referenced_keys.entry(key.to_string()).or_insert(None);
                        if entry.is_none() && dv.is_some() {
                            *entry = dv;
                        }
                    }
                }
            }
            search_from += rel_idx + marker.len();
        }
    }
}

/// Extracts `stringResource(...)` and `pluralStringResource(...)` calls from Kotlin
/// Compose source text.
///
/// Recognizes:
/// - `stringResource(R.string.foo_bar, ...)` / `stringResource(Res.string.foo_bar, ...)`
/// - `stringResource("foo.bar", ...)` / `stringResource(id = "foo.bar", ...)`
/// - `pluralStringResource(R.plurals.cart_items, ...)` /
///   `pluralStringResource(Res.plurals.cart_items, ...)`
/// - `pluralStringResource("cart.items", ...)`
pub fn extract_kotlin_i18n_usage_from_str(source: &str, usage: &mut ProjectI18nUsage) {
    for callee in ["pluralStringResource", "stringResource"] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = source[search_from..].find(callee) {
            let call_start = search_from + rel_idx;
            // Ensure word boundary before callee (so `pluralStringResource` isn't matched twice by
            // `stringResource`).
            if call_start > 0 {
                let prev = source.as_bytes()[call_start - 1];
                if prev.is_ascii_alphanumeric() || prev == b'_' {
                    search_from = call_start + callee.len();
                    continue;
                }
            }
            let after_callee = &source[call_start + callee.len()..];
            let trimmed = after_callee.trim_start();
            if !trimmed.starts_with('(') {
                search_from = call_start + callee.len();
                continue;
            }
            let inside = &trimmed[1..];
            if let Some(first_arg) = extract_first_kotlin_arg(inside) {
                if let Some(key) = parse_kotlin_resource_arg(first_arg.trim()) {
                    usage.referenced_keys.entry(key).or_insert(None);
                }
            }
            search_from = call_start + callee.len();
        }
    }
}

fn extract_first_kotlin_arg(inside_parens: &str) -> Option<&str> {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in inside_parens.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    return Some(&inside_parens[..idx]);
                }
                depth -= 1;
            }
            ',' if depth == 0 => {
                return Some(&inside_parens[..idx]);
            }
            _ => {}
        }
    }
    None
}

fn parse_kotlin_resource_arg(arg: &str) -> Option<String> {
    let cleaned = if let Some(eq_pos) = arg.find('=') {
        let lhs = arg[..eq_pos].trim();
        if lhs == "id" || lhs == "resId" || lhs == "key" {
            arg[eq_pos + 1..].trim()
        } else {
            arg
        }
    } else {
        arg
    };

    if cleaned.starts_with('"') && cleaned.ends_with('"') && cleaned.len() >= 2 {
        let inner = &cleaned[1..cleaned.len() - 1];
        if !inner.contains('$') && !inner.is_empty() {
            return Some(inner.to_string());
        }
        return None;
    }

    for prefix in ["R.string.", "Res.string.", "R.plurals.", "Res.plurals.", "string.", "plurals."]
    {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            let ident: String =
                rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if !ident.is_empty() {
                return Some(ident);
            }
        }
    }
    None
}

/// Resolves a Kotlin resource identifier (e.g. `home_title`) against an existing
/// [`CatalogBundle`] if a canonical dotted key (`home.title`) maps to that Kotlin identifier.
fn resolve_kotlin_ident_to_catalog_key(bundle: &CatalogBundle, raw_key: &str) -> String {
    if bundle.exists_in_default(raw_key) {
        return raw_key.to_string();
    }
    for (canonical_key, entry) in bundle.kotlin_catalog_entries() {
        if entry.id.as_deref() == Some(raw_key) {
            return canonical_key;
        }
    }
    raw_key.to_string()
}

/// Runs the `extract` workflow and returns the [`ExtractionReport`].
pub fn run_extract(config: &I18nCliConfig) -> Result<(ProjectI18nUsage, ExtractionReport), String> {
    let usage = scan_project_sources(&config.src_dirs);
    let mut keys_to_extract = usage.keys_for_extraction(config.include_framework);

    // If the catalog already exists, resolve Kotlin normalized identifiers (e.g. `home_title`)
    // against existing dotted catalog keys (`home.title`) so we don't add a duplicate `home_title`
    // entry when `home.title` is already in `locales/en.json` or `locales/en/translation.json`.
    if config.locales_dir.exists() {
        if let Ok(existing_bundle) = CatalogBundle::load_from_dir(
            &config.locales_dir,
            &config.default_locale,
            &config.supported_locales,
        ) {
            let resolved_keys: Vec<String> = keys_to_extract
                .keys()
                .filter(|k| {
                    !existing_bundle.exists_in_default(k)
                        && resolve_kotlin_ident_to_catalog_key(&existing_bundle, k) != k.as_str()
                })
                .cloned()
                .collect();
            for k in resolved_keys {
                keys_to_extract.remove(&k);
            }
        }
    }

    let report = extract_missing_keys_to_dir(
        &config.locales_dir,
        &config.default_locale,
        &keys_to_extract,
        config.dry_run,
    )?;
    Ok((usage, report))
}

/// Runs the `lint` (`check`) workflow and returns the combined diagnostics.
pub fn run_lint(
    config: &I18nCliConfig,
) -> Result<(ProjectI18nUsage, Vec<CatalogDiagnostic>), String> {
    let bundle = CatalogBundle::load_from_sources(
        &config.locales_dir,
        &config.android_res_dirs,
        &config.default_locale,
        &config.supported_locales,
    )?;

    let usage = scan_project_sources(&config.src_dirs);
    if usage.jsx_files_scanned == 0 && usage.kt_files_scanned == 0 {
        return Ok((usage, bundle.diagnostics.clone()));
    }

    let mut canonical_referenced_keys = BTreeSet::new();
    for raw_key in usage.referenced_keys.keys() {
        let resolved = resolve_kotlin_ident_to_catalog_key(&bundle, raw_key);
        canonical_referenced_keys.insert(resolved);
    }
    canonical_referenced_keys.extend(config.config_referenced_keys.iter().cloned());

    let mut diagnostics = bundle.lint_with_usage(
        &canonical_referenced_keys,
        &usage.referenced_prefixes,
        &usage.used_framework_keys,
    );
    let literals = if config.skip_literal_check {
        BTreeSet::new()
    } else {
        usage.untranslated_attribute_literals.clone()
    };
    for (attr, literal) in &literals {
        diagnostics.push(CatalogDiagnostic {
            severity: DiagnosticSeverity::Warning,
            locale: config.default_locale.clone(),
            key: Some(attr.clone()),
            kind: CatalogDiagnosticKind::UntranslatedAttributeLiteral {
                attribute: attr.clone(),
                literal: literal.clone(),
            },
            message: format!(
                "Attribute `{attr}` contains hardcoded literal \"{literal}\"; wrap user-facing accessibility and text attributes in `t('...')`."
            ),
        });
    }
    Ok((usage, diagnostics))
}

/// Attempts to populate defaults from `aether_app_config.json` in `base_dir` if present.
pub fn load_defaults_from_app_config(base_dir: &Path, config: &mut I18nCliConfig) {
    let config_path = base_dir.join("aether_app_config.json");
    let Ok(raw) = fs::read_to_string(&config_path) else {
        return;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    if let Some(i18n) = json.get("i18n") {
        if let Some(arr) = i18n.get("sources").and_then(|v| v.as_array()) {
            config.android_res_dirs = arr
                .iter()
                .filter_map(|v| v.as_str())
                .map(|src| base_dir.join(src))
                .filter(|p| aether_i18n_catalog::android_strings::is_android_res_dir(p))
                .collect();
        }
        if let Some(dir) = i18n.get("locales_dir").and_then(|v| v.as_str()) {
            if !dir.is_empty() {
                config.locales_dir = base_dir.join(dir);
            }
        }
        if let Some(def_loc) = i18n.get("default_locale").and_then(|v| v.as_str()) {
            if !def_loc.is_empty() {
                config.default_locale = def_loc.to_string();
            }
        }
        if let Some(arr) = i18n.get("supported_locales").and_then(|v| v.as_array()) {
            let locs: Vec<String> =
                arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
            if !locs.is_empty() {
                config.supported_locales = locs;
            }
        }
    }
    if let Some(mounts) = json.get("markdown_mounts").and_then(|v| v.as_array()) {
        for mount in mounts {
            for (key, _) in aether_md_compiler::docs_mount_label_keys(mount) {
                config.config_referenced_keys.insert(key);
            }
        }
    }
    if config.src_dirs.is_empty() {
        let candidate_src = base_dir.join("src");
        if candidate_src.exists() {
            config.src_dirs.push(candidate_src);
        }
    }
}

fn print_usage() {
    eprintln!(
        "Usage: aether i18n <subcommand> [options]

Subcommands:
  extract   Scan JSX/TSX and Kotlin sources and merge missing keys into locales/<defaultLocale>.json
  lint      Validate cross-locale catalogs (placeholders, CLDR plurals, missing/unused keys)
  check     Alias for `lint`
  gen-res   Generate Kotlin `Res.kt` object from default locale catalog

Options:
  --src <dir>              Source directory or file to scan (repeatable; defaults to ./src)
  --locales <dir>          Path to locales directory (defaults to i18n.locales_dir or ./locales)
  --default-locale <tag>   Default BCP-47 locale (defaults to i18n.default_locale or en)
  --app-dir <dir>          App directory containing aether_app_config.json (defaults to .)
  --include-framework      Include framework `aether.*` keys when extracting
  --dry-run                Preview keys that would be extracted without writing files
  --strict                 Fail with exit code 1 on any warning (including unused or missing target keys)
  --skip-literal-check     `lint`: do not report hardcoded a11yLabel/a11yHint/alt/placeholder/title literals
  --package <pkg>          Kotlin package name for `gen-res` (default: com.google.aetherux.generated)
  --out <file>             Output file path for `gen-res` (writes to stdout if omitted)"
    );
}

pub fn is_error_diagnostic(d: &CatalogDiagnostic, strict: bool) -> bool {
    if strict {
        return true;
    }
    matches!(d.severity, DiagnosticSeverity::Error | DiagnosticSeverity::Fatal)
}

#[cfg(not(feature = "mcp_embedded"))]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help" || a == "help") {
        print_usage();
        return if args.is_empty() { ExitCode::from(1) } else { ExitCode::SUCCESS };
    }

    let subcommand = args[0].as_str();
    let mut app_dir = PathBuf::from(".");
    let mut explicit_src: Vec<PathBuf> = Vec::new();
    let mut explicit_locales: Option<PathBuf> = None;
    let mut explicit_default_locale: Option<String> = None;
    let mut include_framework = false;
    let mut dry_run = false;
    let mut strict = false;
    let mut skip_literal_check = false;
    let mut kotlin_package = "com.google.aetherux.generated".to_string();
    let mut output_path: Option<PathBuf> = None;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--src" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    explicit_src.push(PathBuf::from(val));
                }
            }
            "--locales" | "--locales-dir" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    explicit_locales = Some(PathBuf::from(val));
                }
            }
            "--default-locale" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    explicit_default_locale = Some(val.clone());
                }
            }
            "--app-dir" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    app_dir = PathBuf::from(val);
                }
            }
            "--include-framework" => {
                include_framework = true;
            }
            "--dry-run" => {
                dry_run = true;
            }
            "--strict" => {
                strict = true;
            }
            "--skip-literal-check" => {
                skip_literal_check = true;
            }
            "--package" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    kotlin_package = val.clone();
                }
            }
            "--out" | "-o" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    output_path = Some(PathBuf::from(val));
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                print_usage();
                return ExitCode::from(1);
            }
        }
        i += 1;
    }

    let mut config = I18nCliConfig {
        include_framework,
        dry_run,
        strict,
        skip_literal_check,
        kotlin_package,
        output_path,
        ..I18nCliConfig::default()
    };
    config.locales_dir = app_dir.join("locales");
    load_defaults_from_app_config(&app_dir, &mut config);

    if !explicit_src.is_empty() {
        config.src_dirs = explicit_src;
    } else if config.src_dirs.is_empty() {
        config.src_dirs.push(app_dir.join("src"));
    }
    if let Some(loc) = explicit_locales {
        config.locales_dir = loc;
    }
    if let Some(def) = explicit_default_locale {
        config.default_locale = def;
    }

    match subcommand {
        "extract" => match run_extract(&config) {
            Ok((usage, report)) => {
                println!(
                    "Scanned {} JSX/TSX file(s) and {} Kotlin file(s).",
                    usage.jsx_files_scanned, usage.kt_files_scanned
                );
                println!(
                    "Extracted {} new key(s) across {} file(s){}.",
                    report.added_keys.len(),
                    report.updated_files.len(),
                    if config.dry_run { " (dry run)" } else { "" }
                );
                for (key, val) in &report.added_keys {
                    println!("  + {key} = {val:?}");
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("aether i18n extract failed: {err}");
                ExitCode::from(1)
            }
        },
        "lint" | "check" => match run_lint(&config) {
            Ok((usage, diagnostics)) => {
                println!(
                    "Checked locales in '{}' (default locale '{}'; scanned {} JSX/TSX and {} Kotlin file(s)).",
                    config.locales_dir.display(),
                    config.default_locale,
                    usage.jsx_files_scanned,
                    usage.kt_files_scanned
                );
                if diagnostics.is_empty() {
                    println!("✓ No i18n catalog issues found.");
                    return ExitCode::SUCCESS;
                }
                let mut error_count = 0usize;
                let mut warn_count = 0usize;
                for d in &diagnostics {
                    let is_err = is_error_diagnostic(d, config.strict);
                    let key_str = d.key.as_deref().unwrap_or("<catalog>");
                    if is_err {
                        error_count += 1;
                        eprintln!("  [ERROR] [{}] {}: {}", d.locale, key_str, d.message);
                    } else {
                        warn_count += 1;
                        println!("  [WARN]  [{}] {}: {}", d.locale, key_str, d.message);
                    }
                }
                println!("Completed with {} error(s) and {} warning(s).", error_count, warn_count);
                if error_count > 0 {
                    ExitCode::from(1)
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(err) => {
                eprintln!("aether i18n lint failed: {err}");
                ExitCode::from(1)
            }
        },
        "gen-res" => {
            let bundle = match CatalogBundle::load_from_dir(
                &config.locales_dir,
                &config.default_locale,
                &config.supported_locales,
            ) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Failed to load catalog: {e}");
                    return ExitCode::from(1);
                }
            };
            let kt_src = bundle.generate_kotlin_res_kt(&config.kotlin_package);
            if let Some(ref out_path) = config.output_path {
                if let Some(parent) = out_path.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        eprintln!("Failed to create parent directory: {e}");
                        return ExitCode::from(1);
                    }
                }
                if let Err(e) = fs::write(out_path, kt_src) {
                    eprintln!("Failed to write {}: {e}", out_path.display());
                    return ExitCode::from(1);
                }
                println!("Wrote Kotlin Res object to {}", out_path.display());
            } else {
                print!("{kt_src}");
            }
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("Unknown subcommand: {other}");
            print_usage();
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_i18n_catalog::CatalogDiagnosticKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn make_temp_project(name: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "aether_i18n_cli_test_{}_{}_{}",
            std::process::id(),
            name,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp project dir");
        dir
    }

    #[test]
    fn extract_scans_jsx_and_kotlin_and_preserves_existing_translations() {
        let proj = make_temp_project("extract_e2e");
        let src_dir = proj.join("src");
        let locales_dir = proj.join("locales");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(locales_dir.join("en")).expect("create locales/en");

        // Pre-populate locales/en.json with an existing key and locales/en/checkout.json for the
        // checkout namespace
        fs::write(
            locales_dir.join("en.json"),
            r#"{
  "home": {
    "title": "Existing Welcome Title"
  },
  "status": {
    "active": "Active",
    "pending": "Pending"
  }
}
"#,
        )
        .expect("write initial en.json");
        fs::write(locales_dir.join("en/checkout.json"), "{}\n").expect("write checkout.json");

        // Write a TSX route using useTranslation, keyPrefix, selector, template prefix, and
        // namespace
        fs::write(
            src_dir.join("Home.tsx"),
            r#"
import React, { useState } from 'react';
import { View, Text, Button } from '@aether/ui';
import { useTranslation } from 'react-i18next';

export default function HomeScreen() {
  const [state] = useState('active');
  const { t } = useTranslation('translation', { keyPrefix: 'home' });
  const { t: tCheckout } = useTranslation('checkout');
  return (
    <View>
      <Text>{t('title', { defaultValue: 'Overridden Title Should Not Clobber' })}</Text>
      <Text>{t('subtitle', { defaultValue: 'Fresh Subtitle' })}</Text>
      <Text>{t($ => $.footer.copyright, { defaultValue: '2026 Acme' })}</Text>
      <Text>{tCheckout('pay_now', { defaultValue: 'Pay {{amount}}' })}</Text>
    </View>
  );
}
"#,
        )
        .expect("write Home.tsx");

        // Write a standalone shared component without default export
        fs::write(
            src_dir.join("StatusBadge.tsx"),
            r#"
import React from 'react';
import { Text } from '@aether/ui';
import { useTranslation } from 'react-i18next';

export function StatusBadge({ status }: { status: string }) {
  const { t } = useTranslation();
  return <Text>{t(`status.${status}`)}</Text>;
}
"#,
        )
        .expect("write StatusBadge.tsx");

        // Write a Kotlin Compose file referencing R.string.home_title and a new key
        // R.string.kotlin_only
        fs::write(
            src_dir.join("Profile.kt"),
            r#"
package com.example

fun ProfileCard() {
    Text(stringResource(R.string.home_title))
    Text(stringResource(R.string.kotlin_only))
    Text(pluralStringResource(R.plurals.cart_items, count, count))
}
"#,
        )
        .expect("write Profile.kt");

        let config = I18nCliConfig {
            src_dirs: vec![src_dir.clone()],
            locales_dir: locales_dir.clone(),
            default_locale: "en".to_string(),
            ..I18nCliConfig::default()
        };

        let (usage, report) = run_extract(&config).expect("run_extract");
        assert_eq!(usage.jsx_files_scanned, 2);
        assert_eq!(usage.kt_files_scanned, 1);
        assert!(usage.referenced_prefixes.contains("status."));

        // `home.title` was already in en.json (and R.string.home_title resolves to it!),
        // so it must be preserved and not duplicated.
        assert!(!report.added_keys.contains_key("home.title"));
        assert!(!report.added_keys.contains_key("home_title"));
        assert_eq!(
            report.added_keys.get("home.subtitle").map(String::as_str),
            Some("Fresh Subtitle")
        );
        assert_eq!(
            report.added_keys.get("home.footer.copyright").map(String::as_str),
            Some("2026 Acme")
        );
        assert_eq!(
            report.added_keys.get("checkout.pay_now").map(String::as_str),
            Some("Pay {{amount}}")
        );
        assert!(report.added_keys.contains_key("kotlin_only"));
        assert!(report.added_keys.contains_key("cart_items"));

        // Verify en.json content
        let trans_raw = fs::read_to_string(locales_dir.join("en.json")).expect("read en.json");
        let trans_json: serde_json::Value =
            serde_json::from_str(&trans_raw).expect("parse en.json");
        assert_eq!(trans_json["home"]["title"], "Existing Welcome Title");
        assert_eq!(trans_json["home"]["subtitle"], "Fresh Subtitle");
        assert_eq!(trans_json["home"]["footer"]["copyright"], "2026 Acme");
        assert_eq!(trans_json["kotlin_only"], "kotlin_only");

        // Verify checkout.json namespace file was updated
        let checkout_raw =
            fs::read_to_string(locales_dir.join("en/checkout.json")).expect("read checkout");
        let checkout_json: serde_json::Value =
            serde_json::from_str(&checkout_raw).expect("parse checkout");
        assert_eq!(checkout_json["pay_now"], "Pay {{amount}}");

        // Re-running extract is idempotent (0 added keys, 0 files written)
        let (_, report2) = run_extract(&config).expect("second run_extract");
        assert!(report2.added_keys.is_empty());
        assert!(report2.updated_files.is_empty());

        let _ = fs::remove_dir_all(&proj);
    }

    #[test]
    fn lint_detects_missing_target_placeholder_unused_and_missing_default() {
        let proj = make_temp_project("lint_e2e");
        let src_dir = proj.join("src");
        let locales_dir = proj.join("locales");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&locales_dir).expect("create locales");

        fs::write(
            locales_dir.join("en.json"),
            r#"{
  "greeting": "Hello {{name}}!",
  "items_one": "{{count}} item",
  "items_other": "{{count}} items",
  "status": {
    "online": "Online",
    "offline": "Offline"
  },
  "orphan_key": "Nobody uses me"
}
"#,
        )
        .expect("write en.json");

        // Spanish catalog with:
        // - wrong placeholder `{{user}}` in `greeting`
        // - invalid plural category `items_many` (actually `many` is valid in es, let's use
        //   `items_two` which is invalid in `es`!)
        // - missing `status.online` and `status.offline`
        fs::write(
            locales_dir.join("es.json"),
            r#"{
  "greeting": "Hola {{user}}!",
  "items_one": "{{count}} artículo",
  "items_two": "{{count}} artículos",
  "items_other": "{{count}} artículos"
}
"#,
        )
        .expect("write es.json");

        // Source file references:
        // - `greeting`
        // - `items`
        // - `status.${s}` (protects status.online and status.offline from UnusedKey!)
        // - `undeclared_key` (triggers MissingKeyInDefault!)
        fs::write(
            src_dir.join("Screen.tsx"),
            r#"
import React, { useState } from 'react';
import { View, Text } from '@aether/ui';
import { useTranslation } from 'react-i18next';

export default function Screen() {
  const [s] = useState('online');
  const [count] = useState(3);
  const { t } = useTranslation();
  return (
    <View>
      <Text>{t('greeting', { name: 'Ada' })}</Text>
      <Text>{t('items', { count })}</Text>
      <Text>{t(`status.${s}`)}</Text>
      <Text>{t('undeclared_key')}</Text>
    </View>
  );
}
"#,
        )
        .expect("write Screen.tsx");

        let config = I18nCliConfig {
            src_dirs: vec![src_dir.clone()],
            locales_dir: locales_dir.clone(),
            default_locale: "en".to_string(),
            ..I18nCliConfig::default()
        };

        let (_, diagnostics) = run_lint(&config).expect("run_lint");

        // 1. PlaceholderMismatch on `greeting` in `es`
        assert!(diagnostics.iter().any(|d| {
            d.locale == "es"
                && d.key.as_deref() == Some("greeting")
                && matches!(d.kind, CatalogDiagnosticKind::PlaceholderMismatch { .. })
        }));
        // 2. InvalidPluralCategory on `items` in `es` (`two` is not a Spanish CLDR plural category)
        assert!(diagnostics.iter().any(|d| {
            d.locale == "es"
                && d.key.as_deref() == Some("items")
                && matches!(d.kind, CatalogDiagnosticKind::InvalidPluralCategory { .. })
        }));
        // 3. UnusedKey on `orphan_key`, but NOT on `status.online` or `status.offline`
        assert!(diagnostics.iter().any(|d| {
            d.key.as_deref() == Some("orphan_key")
                && matches!(d.kind, CatalogDiagnosticKind::UnusedKey)
        }));
        assert!(!diagnostics.iter().any(|d| {
            d.key.as_deref().unwrap_or("").starts_with("status.")
                && matches!(d.kind, CatalogDiagnosticKind::UnusedKey)
        }));
        // 4. MissingKeyInDefault on `undeclared_key`
        assert!(diagnostics.iter().any(|d| {
            d.key.as_deref() == Some("undeclared_key")
                && matches!(d.kind, CatalogDiagnosticKind::MissingKeyInDefault)
        }));

        let _ = fs::remove_dir_all(&proj);
    }

    #[test]
    fn lint_detects_untranslated_a11y_and_text_attribute_literals() {
        let proj = make_temp_project("lint_a11y_attrs");
        let src_dir = proj.join("src");
        let locales_dir = proj.join("locales");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&locales_dir).expect("create locales");

        fs::write(
            locales_dir.join("en.json"),
            r#"{
  "localized_label": "Close dialog"
}
"#,
        )
        .expect("write en.json");

        fs::write(
            src_dir.join("A11yScreen.tsx"),
            r#"
import React from 'react';
import { Screen, Button, Input, Image } from '@aether/ui';
import { useTranslation } from 'react-i18next';

export default function A11yScreen() {
  const { t } = useTranslation();
  return (
    <Screen title="Hardcoded Screen Title">
      <Button a11yLabel="Hardcoded Label" a11yHint="Hardcoded Hint" title="Hardcoded Tooltip">
        OK
      </Button>
      <Button a11yLabel={t('localized_label')}>
        Localized
      </Button>
      <Input placeholder="Search items" />
      <Image src="/logo.png" alt="Company logo" />
    </Screen>
  );
}
"#,
        )
        .expect("write A11yScreen.tsx");

        let config = I18nCliConfig {
            src_dirs: vec![src_dir.clone()],
            locales_dir: locales_dir.clone(),
            default_locale: "en".to_string(),
            ..I18nCliConfig::default()
        };

        let (_, diagnostics) = run_lint(&config).expect("run_lint");

        for expected_attr in ["a11yLabel", "a11yHint", "alt", "placeholder", "title"] {
            assert!(
                diagnostics.iter().any(|d| matches!(
                    &d.kind,
                    CatalogDiagnosticKind::UntranslatedAttributeLiteral { attribute, .. }
                        if attribute == expected_attr
                )),
                "Expected UntranslatedAttributeLiteral diagnostic for {expected_attr}, got: {diagnostics:#?}"
            );
        }
        assert!(
            !diagnostics.iter().any(|d| matches!(
                &d.kind,
                CatalogDiagnosticKind::UntranslatedAttributeLiteral { literal, .. }
                    if literal == "Close dialog" || literal == "localized_label"
            )),
            "Localized t('localized_label') must not be flagged as untranslated: {diagnostics:#?}"
        );

        let skipping = I18nCliConfig { skip_literal_check: true, ..config };
        let (_, diagnostics) = run_lint(&skipping).expect("run_lint --skip-literal-check");
        assert!(
            !diagnostics.iter().any(|d| matches!(
                d.kind,
                CatalogDiagnosticKind::UntranslatedAttributeLiteral { .. }
            )),
            "--skip-literal-check must suppress literal findings: {diagnostics:#?}"
        );

        let _ = fs::remove_dir_all(&proj);
    }

    #[test]
    fn lint_counts_markdown_mount_labels_as_referenced() {
        let proj = make_temp_project("docs_mount_labels");
        let src_dir = proj.join("src");
        let locales_dir = proj.join("locales");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&locales_dir).expect("create locales");
        fs::write(
            src_dir.join("Home.tsx"),
            "export default function Home() { return <Screen title={t('home.title')} />; }\n",
        )
        .expect("write Home.tsx");
        fs::write(
            locales_dir.join("en.json"),
            r#"{"home": {"title": "Home"}, "docs": {"title": "Docs", "label": "Docs",
                "exit_label": "Back", "nav": {"start": "Start", "additional_resources": "More"}},
                "stale": "Unused"}"#,
        )
        .expect("write en.json");
        fs::write(
            proj.join("aether_app_config.json"),
            r#"{"markdown_mounts": [{"dir": "docs", "title": "Docs", "title_key": "docs.title",
                "docs_label": "Docs", "exit_label": "Back",
                "navigation": [{"category": "Start", "key": "docs.nav.start", "items": []}]}]}"#,
        )
        .expect("write aether_app_config.json");

        let mut config = I18nCliConfig {
            locales_dir: locales_dir.clone(),
            skip_literal_check: true,
            ..I18nCliConfig::default()
        };
        load_defaults_from_app_config(&proj, &mut config);
        let (_, diagnostics) = run_lint(&config).expect("run_lint");
        let unused: Vec<&str> = diagnostics
            .iter()
            .filter(|d| matches!(d.kind, CatalogDiagnosticKind::UnusedKey))
            .filter_map(|d| d.key.as_deref())
            .collect();
        assert_eq!(unused, vec!["stale"], "{diagnostics:#?}");

        let _ = fs::remove_dir_all(&proj);
    }
}
