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

//! Compile-time i18n message catalog resolution, key normalization, and
//! react-i18next compatibility helpers (Milestone 5.5).

use super::*;
use aether_common::i18n_message::{I18nMessage, I18nToken};
use aether_i18n_catalog::{
    builtin_aether_message, builtin_aether_message_text, normalize_catalog_key, parse_message,
    CatalogBundle, CatalogDiagnosticKind,
};
use std::collections::BTreeSet;

/// The namespace and `keyPrefix` bound by `useTranslation(ns?, { keyPrefix? })`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct I18nScope {
    pub namespace: Option<String>,
    pub key_prefix: Option<String>,
}

impl I18nScope {
    /// Resolves a raw key against an optional call-site `{ ns }` override and
    /// this scope's `namespace` and `key_prefix`.
    ///
    /// Rules (R5.4):
    /// - An inline `ns:key` prefix on `raw_key` overrides the hook's `namespace` and `keyPrefix`
    ///   (`"translation"` is the default namespace and adds no prefix).
    /// - Otherwise `key_prefix` (if any) is prepended first, followed by `explicit_ns` (or
    ///   `self.namespace`) when non-empty and not `"translation"`.
    pub fn resolve_key(&self, raw_key: &str, explicit_ns: Option<&str>) -> String {
        let trimmed = raw_key.trim();
        if let Some((ns_part, rest_part)) = trimmed.split_once(':') {
            let ns_clean = ns_part.trim();
            let rest_clean = rest_part.trim();
            if !ns_clean.is_empty()
                && !rest_clean.is_empty()
                && !ns_clean.contains('.')
                && !ns_clean.contains(' ')
            {
                if ns_clean == "translation" {
                    return rest_clean.to_string();
                }
                return format!("{ns_clean}.{rest_clean}");
            }
        }

        let with_kp = match self.key_prefix.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(kp) => {
                let kp_clean = kp.trim_end_matches('.');
                if trimmed.is_empty() {
                    kp_clean.to_string()
                } else {
                    format!("{kp_clean}.{trimmed}")
                }
            }
            None => trimmed.to_string(),
        };

        let eff_ns = explicit_ns
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| self.namespace.as_deref().map(str::trim).filter(|s| !s.is_empty()));

        match eff_ns {
            Some(ns) if ns != "translation" => {
                if with_kp.is_empty() {
                    ns.to_string()
                } else {
                    format!("{ns}.{with_kp}")
                }
            }
            _ => with_kp,
        }
    }

    /// Returns the dot-terminated prefix (`"ns.kp."`, `"ns."`, `"kp."`, or `""`)
    /// for this scope when `t` is used with a prefix or passed as a value.
    pub fn scope_prefix(&self, explicit_ns: Option<&str>) -> String {
        let base = self.resolve_key("", explicit_ns);
        if base.is_empty() {
            String::new()
        } else {
            format!("{base}.")
        }
    }
}

/// Extracts a dotted key path from an i18next selector arrow function
/// (`$ => $.inbox.title` or `$ => $['inbox'].title`).
pub(crate) fn extract_selector_key(expr: &Expression<'_>) -> Option<String> {
    let Expression::ArrowFunctionExpression(arrow) = expr.without_parentheses() else {
        return None;
    };
    if arrow.params.items.len() != 1 || arrow.params.rest.is_some() {
        return None;
    }
    let param = arrow.params.items.first()?;
    let BindingPattern::BindingIdentifier(param_id) = &param.pattern else {
        return None;
    };
    let root_name = param_id.name.as_str();
    let body_expr = arrow_return_or_single_expr(arrow)?;
    let mut segments = Vec::new();
    let mut cur = body_expr.without_parentheses();
    loop {
        match cur {
            Expression::StaticMemberExpression(mem) => {
                segments.push(mem.property.name.as_str().to_string());
                cur = mem.object.without_parentheses();
            }
            Expression::ComputedMemberExpression(comp) => {
                let Expression::StringLiteral(s) = comp.expression.without_parentheses() else {
                    return None;
                };
                segments.push(s.value.as_str().to_string());
                cur = comp.object.without_parentheses();
            }
            Expression::Identifier(id) if id.name.as_str() == root_name => {
                break;
            }
            _ => return None,
        }
    }
    if segments.is_empty() {
        return None;
    }
    segments.reverse();
    Some(segments.join("."))
}

/// Static keys, dynamic prefixes, and framework `aether.*` keys referenced by a
/// compiled screen (M5.8 `aether i18n extract` and catalog lint).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractedI18nUsage {
    /// Canonical keys referenced by the screen mapped to their inline `defaultValue`
    /// (or built-in `aether.*` default text) when present.
    pub referenced_keys: BTreeMap<String, Option<String>>,
    /// Dynamic prefixes referenced via `t(\`prefix.${x}\`)` or `t` scope escape.
    pub referenced_prefixes: BTreeSet<String>,
    /// Canonical `aether.*` framework keys used by the screen (including validation rules).
    pub used_framework_keys: BTreeSet<String>,
    /// Hardcoded string literals found in localizable accessibility/text attributes
    /// (`a11yLabel`, `a11yHint`, `alt`, `placeholder`, `title`) as `(attribute, literal)` pairs.
    pub untranslated_attribute_literals: BTreeSet<(String, String)>,
}

impl ExtractedI18nUsage {
    /// Merges another screen's extracted i18n usage into `self`.
    pub fn merge(&mut self, other: ExtractedI18nUsage) {
        for (k, v) in other.referenced_keys {
            let entry = self.referenced_keys.entry(k).or_insert(None);
            if entry.is_none() && v.is_some() {
                *entry = v;
            }
        }
        self.referenced_prefixes.extend(other.referenced_prefixes);
        self.used_framework_keys.extend(other.used_framework_keys);
        self.untranslated_attribute_literals.extend(other.untranslated_attribute_literals);
    }
}

static DISK_I18N_BUNDLE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<
        std::collections::HashMap<Vec<std::path::PathBuf>, (String, std::sync::Arc<CatalogBundle>)>,
    >,
> = std::sync::OnceLock::new();

#[derive(Default)]
pub(crate) struct I18nCatalogState {
    loaded: bool,
    from_disk: bool,
    has_catalog: bool,
    bundle: Option<std::sync::Arc<CatalogBundle>>,
    resolver_files: BTreeMap<String, BTreeMap<String, String>>,
    checked_namespaces: HashSet<String>,
    /// `i18n.default_locale` from `aether_app_config.json` (empty means `"en"`).
    default_locale: String,
    pub(super) messages: BTreeMap<String, I18nMessage>,
    pub(super) diagnostics: Vec<AetherDiagnostic>,
    pub(super) seen_diagnostics: HashSet<(String, u32, u32, String)>,
    pub(super) usage: ExtractedI18nUsage,
}

/// `i18n.default_locale` and `i18n.locales_dir` of the app config at
/// `path`, matching the Kotlin compiler's `AetherFirExtractor` (defaults:
/// `"en"` and `./locales`, relative to the config's directory).
fn app_config_i18n(path: &str, config: &serde_json::Value) -> (String, std::path::PathBuf) {
    let dir = std::path::Path::new(path).parent().unwrap_or_else(|| std::path::Path::new(""));
    let i18n = config.get("i18n");
    let field = |name: &str| {
        i18n.and_then(|v| v.get(name))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let default_locale = field("default_locale").unwrap_or("en").replace('_', "-");
    let locales_dir = dir.join(field("locales_dir").unwrap_or("./locales"));
    (default_locale, locales_dir)
}

impl<'a> Lowerer<'a> {
    /// The app's default (source) locale, from `aether_app_config.json`
    /// `i18n.default_locale` (defaulting to `"en"`).
    pub(super) fn i18n_default_locale(&self) -> String {
        self.ensure_i18n_catalog_loaded();
        let state = self.i18n.borrow();
        if state.default_locale.is_empty() {
            "en".to_string()
        } else {
            state.default_locale.clone()
        }
    }

    fn ensure_i18n_catalog_loaded(&self) {
        {
            let state = self.i18n.borrow();
            if state.loaded {
                return;
            }
        }

        // 1. Check disk `locales/` directories first without touching `FileResolver`
        // (so `RecordingResolver` in confinement tests never sees parent-dir probes).
        let root_dirs = self.app_config_root_dirs();
        let cache = DISK_I18N_BUNDLE_CACHE
            .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some((cached_locale, cached_bundle)) = guard.get(&root_dirs) {
                let mut state = self.i18n.borrow_mut();
                state.default_locale = cached_locale.clone();
                state.loaded = true;
                state.from_disk = true;
                state.has_catalog = !cached_bundle.locales.is_empty();
                state.bundle = Some(std::sync::Arc::clone(cached_bundle));
                return;
            }
        }

        // `aether_app_config.json` (read from disk, as the Kotlin compiler does) names
        // the default locale and may relocate the catalog directory.
        let mut default_locale = "en".to_string();
        let mut disk_candidates = Vec::new();
        if let Some((cfg_locale, cfg_locales_dir)) =
            self.app_config().map(|(path, config)| app_config_i18n(&path, &config))
        {
            default_locale = cfg_locale;
            disk_candidates.push(cfg_locales_dir);
        }
        disk_candidates.extend(root_dirs.iter().map(|dir| dir.join("locales")));
        self.i18n.borrow_mut().default_locale = default_locale.clone();

        for dir in disk_candidates {
            if dir.is_dir() {
                if let Ok(bundle) = CatalogBundle::load_from_dir(&dir, &default_locale, &[]) {
                    let bundle = std::sync::Arc::new(bundle);
                    if let Ok(mut guard) = cache.lock() {
                        guard.insert(
                            root_dirs,
                            (default_locale.clone(), std::sync::Arc::clone(&bundle)),
                        );
                    }
                    let mut state = self.i18n.borrow_mut();
                    state.loaded = true;
                    state.from_disk = true;
                    state.has_catalog = !bundle.locales.is_empty();
                    state.bundle = Some(bundle);
                    return;
                }
            }
        }

        // 2. Otherwise check `locales/<default>.json` inside `import_root` via `FileResolver`
        // (supports `MemoryFileResolver` in unit tests while staying strictly confined).
        let mut resolver_files: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let default_json = self.graph.import_root.join(format!("locales/{default_locale}.json"));
        if is_within(&default_json, &self.graph.import_root) {
            if let Ok(content) = self.graph.resolver.read_to_string(&default_json) {
                resolver_files
                    .entry(default_locale.clone())
                    .or_default()
                    .insert("translation".to_string(), content);
                for cand_loc in ["en", "es", "es-419", "ar", "de", "fr", "ja"] {
                    if cand_loc == default_locale {
                        continue;
                    }
                    let loc_path = self.graph.import_root.join(format!("locales/{cand_loc}.json"));
                    if is_within(&loc_path, &self.graph.import_root) {
                        if let Ok(loc_content) = self.graph.resolver.read_to_string(&loc_path) {
                            resolver_files
                                .entry(cand_loc.to_string())
                                .or_default()
                                .insert("translation".to_string(), loc_content);
                        }
                    }
                }
            }
        }

        let mut state = self.i18n.borrow_mut();
        state.loaded = true;
        state.from_disk = false;
        if !resolver_files.is_empty() {
            let bundle = CatalogBundle::from_locale_json_map(&default_locale, &[], &resolver_files);
            state.has_catalog = true;
            state.bundle = Some(std::sync::Arc::new(bundle));
            state.resolver_files = resolver_files;
        }
    }

    fn ensure_i18n_namespace_loaded(&self, ns: &str) {
        let ns_trimmed = ns.trim();
        if ns_trimmed.is_empty()
            || ns_trimmed == "translation"
            || ns_trimmed.contains('/')
            || ns_trimmed.contains('\\')
            || ns_trimmed.contains("..")
        {
            return;
        }
        self.ensure_i18n_catalog_loaded();
        {
            let mut state = self.i18n.borrow_mut();
            if state.from_disk || !state.checked_namespaces.insert(ns_trimmed.to_string()) {
                return;
            }
        }
        let default_locale = self.i18n_default_locale();
        let ns_path =
            self.graph.import_root.join(format!("locales/{default_locale}/{ns_trimmed}.json"));
        if !is_within(&ns_path, &self.graph.import_root) {
            return;
        }
        if let Ok(content) = self.graph.resolver.read_to_string(&ns_path) {
            let mut state = self.i18n.borrow_mut();
            state
                .resolver_files
                .entry(default_locale.clone())
                .or_default()
                .insert(ns_trimmed.to_string(), content);
            let bundle =
                CatalogBundle::from_locale_json_map(&default_locale, &[], &state.resolver_files);
            state.has_catalog = true;
            state.bundle = Some(std::sync::Arc::new(bundle));
        }
    }

    pub(super) fn push_i18n_diagnostic(
        &self,
        severity: DiagnosticSeverity,
        code: DiagnosticCode,
        message: String,
        explanation: &str,
        suggested_fix: Option<&str>,
        span: Span,
    ) {
        let mut state = self.i18n.borrow_mut();
        let dedup_key = (code.as_str().to_string(), span.start, span.end, message.clone());
        if !state.seen_diagnostics.insert(dedup_key) {
            return;
        }
        let resolved_span = self.resolve_source_span(
            span.start as usize,
            (span.end.saturating_sub(span.start)) as usize,
        );
        let file_path_str = self.walk.file_path.to_string_lossy();
        let mut diag =
            AetherDiagnostic::from_code(code, severity, &message, file_path_str.as_ref())
                .with_span(resolved_span)
                .with_explanation(explanation);
        if let Some(fix) = suggested_fix {
            diag = diag.with_suggested_fix(fix);
        }
        state.diagnostics.push(diag);
    }

    pub(super) fn record_i18n_key_entry(
        &self,
        key: &str,
        default_value: Option<&str>,
        ordinal: bool,
        span: Span,
    ) {
        let norm_key = normalize_catalog_key(key);
        if norm_key.is_empty() {
            return;
        }
        self.ensure_i18n_catalog_loaded();
        if let Some((ns_candidate, _)) = norm_key.split_once('.') {
            self.ensure_i18n_namespace_loaded(ns_candidate);
        }

        {
            let mut state = self.i18n.borrow_mut();
            let extracted_default = default_value
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| builtin_aether_message_text(&norm_key).map(str::to_string));
            let entry = state.usage.referenced_keys.entry(norm_key.clone()).or_insert(None);
            if entry.is_none() && extracted_default.is_some() {
                *entry = extracted_default;
            }
            if norm_key.starts_with("aether.") {
                state.usage.used_framework_keys.insert(norm_key.clone());
            }
        }

        if norm_key.starts_with("aether.") && builtin_aether_message_text(&norm_key).is_none() {
            self.push_i18n_diagnostic(
                DiagnosticSeverity::Warning,
                DiagnosticCode::UnsupportedJsxApi,
                format!(
                    "Key '{norm_key}' uses the reserved 'aether.' namespace but is not a recognized framework key."
                ),
                "The `aether.` prefix is reserved for framework-owned strings (`aether.validation.*`, `aether.a11y.*`, `aether.error.*`).",
                Some("Rename user-defined keys to avoid the `aether.` prefix, or use a canonical `aether.validation.*` key."),
                span,
            );
        }

        let (has_catalog, resolved_msg, resolved_ord) = {
            let state = self.i18n.borrow();
            let msg = state
                .bundle
                .as_ref()
                .and_then(|b| b.resolve_message(&b.default_locale, &norm_key, false))
                .or_else(|| builtin_aether_message(&norm_key));
            let ord_msg = if ordinal {
                state
                    .bundle
                    .as_ref()
                    .and_then(|b| b.resolve_message(&b.default_locale, &norm_key, true))
            } else {
                None
            };
            (state.has_catalog, msg, ord_msg)
        };

        if let Some(ord) = resolved_ord {
            let mut state = self.i18n.borrow_mut();
            state.messages.insert(format!("{norm_key}$ordinal"), ord.clone());
            state.messages.entry(norm_key).or_insert(ord);
            return;
        }

        if let Some(msg) = resolved_msg {
            let mut state = self.i18n.borrow_mut();
            state.messages.insert(norm_key, msg);
            return;
        }

        // Key is absent from the default catalog (or no catalog exists).
        if let Some(def_text) = default_value {
            let parsed = match parse_message(def_text) {
                Ok(m) => m,
                Err(err) => {
                    self.push_i18n_diagnostic(
                        DiagnosticSeverity::Error,
                        DiagnosticCode::UnsupportedJsxApi,
                        format!(
                            "Invalid ICU/i18next syntax in defaultValue for key '{norm_key}': {err}"
                        ),
                        "Inline defaultValue strings are parsed into the same I18nMessage AST as catalog entries.",
                        Some("Fix the placeholder or ICU brace syntax in defaultValue."),
                        span,
                    );
                    I18nMessage { tokens: vec![I18nToken::Literal(def_text.to_string())] }
                }
            };
            {
                let mut state = self.i18n.borrow_mut();
                state.messages.entry(norm_key.clone()).or_insert(parsed);
            }
            if has_catalog {
                self.push_i18n_diagnostic(
                    DiagnosticSeverity::Warning,
                    DiagnosticCode::UnsupportedJsxApi,
                    format!(
                        "Message key '{norm_key}' is missing from the default locale catalog; using inline defaultValue."
                    ),
                    "Every message key should reside in the default locale catalog (`locales/en.json`) so translators can localize it.",
                    Some("Run `aether i18n extract` or add the key to `locales/en.json`."),
                    span,
                );
            }
            return;
        }

        // No `defaultValue` provided.
        {
            let mut state = self.i18n.borrow_mut();
            state.messages.entry(norm_key.clone()).or_insert_with(|| I18nMessage {
                tokens: vec![I18nToken::Literal(norm_key.clone())],
            });
        }
        if has_catalog {
            self.push_i18n_diagnostic(
                DiagnosticSeverity::Error,
                DiagnosticCode::UnsupportedJsxApi,
                format!(
                    "Message key '{norm_key}' is missing from the default locale catalog and has no defaultValue."
                ),
                "Static message keys are verified against the default locale catalog at compile time so screens never render raw keys in production.",
                Some("Add the key to `locales/en.json` or supply a `{ defaultValue: '...' }` option."),
                span,
            );
        }
    }

    pub(super) fn record_i18n_prefix_entries(&self, prefix: &str, _span: Span) {
        let norm_prefix = normalize_catalog_key(prefix);
        {
            let mut state = self.i18n.borrow_mut();
            state.usage.referenced_prefixes.insert(norm_prefix.clone());
        }
        self.ensure_i18n_catalog_loaded();
        if let Some((ns_candidate, _)) = norm_prefix.split_once('.') {
            self.ensure_i18n_namespace_loaded(ns_candidate);
        }
        let mut entries_to_add = Vec::new();
        {
            let state = self.i18n.borrow();
            if let Some(ref bundle) = state.bundle {
                for key in bundle.keys_with_prefix(&norm_prefix) {
                    if let Some(msg) = bundle.resolve_message(&bundle.default_locale, &key, false) {
                        entries_to_add.push((key.clone(), msg));
                    }
                    if let Some(cat) = bundle.find_locale_catalog(&bundle.default_locale) {
                        if let Some(ord_msg) = cat.ordinal_messages.get(&key) {
                            entries_to_add.push((format!("{key}$ordinal"), ord_msg.clone()));
                        }
                    }
                }
            }
        }
        if !entries_to_add.is_empty() {
            let mut state = self.i18n.borrow_mut();
            for (k, v) in entries_to_add {
                state.messages.insert(k, v);
            }
        }
    }

    pub(super) fn record_i18n_scope_escape(&self, scope: &I18nScope, span: Span) {
        let prefix = scope.scope_prefix(None);
        if let Some(ref ns) = scope.namespace {
            self.ensure_i18n_namespace_loaded(ns);
        }
        self.record_i18n_prefix_entries(&prefix, span);
        self.push_i18n_diagnostic(
            DiagnosticSeverity::Warning,
            DiagnosticCode::UnsupportedJsxApi,
            "Passing `t` as a first-class value prevents per-key subsetting; all messages in its scope were included in the screen.".to_string(),
            "When `t` is passed as a value to another function or stored in a data structure, the compiler cannot statically determine which keys will be requested and must ship every key in the active namespace/prefix.",
            Some("Call `t('key')` directly where the translated string is needed."),
            span,
        );
    }

    pub(super) fn check_i18n_key_exists(&self, key: &str, scope: &I18nScope) -> bool {
        let resolved = scope.resolve_key(key, None);
        let norm_key = normalize_catalog_key(&resolved);
        if norm_key.is_empty() {
            return false;
        }
        if builtin_aether_message_text(&norm_key).is_some() {
            return true;
        }
        self.ensure_i18n_catalog_loaded();
        if let Some((ns_candidate, _)) = norm_key.split_once('.') {
            self.ensure_i18n_namespace_loaded(ns_candidate);
        }
        let state = self.i18n.borrow();
        if state.messages.contains_key(&norm_key) {
            return true;
        }
        state
            .bundle
            .as_ref()
            .and_then(|b| b.resolve_message(&b.default_locale, &norm_key, false))
            .is_some()
    }

    /// Records any `aether.validation.*` keys referenced by `ValidationRule`s with
    /// empty `error_message` on `node` during initial proto emission.
    pub(super) fn observe_node_validation_keys(&self, node: &layout_rust_proto::UINodeView<'_>) {
        if node.validation_rules().is_empty() && node.min_length() <= 0 {
            return;
        }
        let mut saw_minlength_rule = false;
        let mut state = self.i18n.borrow_mut();
        for rule in node.validation_rules().iter() {
            let rtype = rule.rule_type().to_str().unwrap_or("").trim().to_ascii_lowercase();
            if rtype == "minlength" {
                saw_minlength_rule = true;
            }
            if !rule.error_message().to_str().unwrap_or("").is_empty() {
                continue;
            }
            let key = match rtype.as_str() {
                "required" => Some("aether.validation.required"),
                "pattern" | "regex" => Some("aether.validation.pattern"),
                "minlength" => Some("aether.validation.minlength"),
                "maxlength" => Some("aether.validation.maxlength"),
                "min" => Some("aether.validation.min"),
                "max" => Some("aether.validation.max"),
                "cel" | "custom" => Some("aether.validation.cel"),
                _ => None,
            };
            if let Some(k) = key {
                state.usage.used_framework_keys.insert(k.to_string());
            }
        }
        if node.min_length() > 0 && !saw_minlength_rule {
            state.usage.used_framework_keys.insert("aether.validation.minlength".to_string());
        }
    }

    /// Finalizes any `aether.validation.*` keys collected during node emission,
    /// includes them in `UIScreen.messages` when a catalog is active, and runs
    /// Decision 8 missing-translation checks.
    pub(super) fn finalize_i18n_framework_keys(&self) {
        let (mut used_aether_keys, already_loaded) = {
            let state = self.i18n.borrow();
            (state.usage.used_framework_keys.clone(), state.loaded)
        };
        if !used_aether_keys.is_empty() && !already_loaded {
            self.ensure_i18n_catalog_loaded();
        }

        let mut catalog_warnings: Vec<String> = Vec::new();
        let mut unknown_reserved_warnings: Vec<String> = Vec::new();
        {
            let mut state = self.i18n.borrow_mut();
            for existing_key in state.messages.keys() {
                if existing_key.starts_with("aether.") {
                    used_aether_keys.insert(existing_key.clone());
                }
            }
            for key in &used_aether_keys {
                state.usage.used_framework_keys.insert(key.clone());
                let def_text = builtin_aether_message_text(key).map(str::to_string);
                let entry = state.usage.referenced_keys.entry(key.clone()).or_insert(None);
                if entry.is_none() && def_text.is_some() {
                    *entry = def_text;
                }
            }
            if !state.has_catalog {
                return;
            }
            let mut resolved_to_insert = Vec::new();
            if let Some(ref bundle) = state.bundle {
                for key in &used_aether_keys {
                    if let Some(msg) = bundle.resolve_message(&bundle.default_locale, key, false) {
                        resolved_to_insert.push((key.clone(), msg));
                    } else if let Some(msg) = builtin_aether_message(key) {
                        resolved_to_insert.push((key.clone(), msg));
                    }
                }
                for diag in bundle.check_used_framework_keys(&used_aether_keys) {
                    catalog_warnings.push(diag.message);
                }
                for diag in &bundle.diagnostics {
                    if diag.kind == CatalogDiagnosticKind::UnknownReservedFrameworkKey {
                        unknown_reserved_warnings.push(diag.message.clone());
                    }
                }
            }
            for (k, v) in resolved_to_insert {
                state.messages.entry(k).or_insert(v);
            }
        }

        for msg in unknown_reserved_warnings {
            self.push_i18n_diagnostic(
                DiagnosticSeverity::Warning,
                DiagnosticCode::UnsupportedJsxApi,
                msg,
                "The `aether.` prefix is reserved for framework-owned strings (`aether.validation.*`, `aether.a11y.*`, `aether.error.*`).",
                Some("Remove or rename unknown `aether.*` keys in your locale catalog."),
                Span::default(),
            );
        }
        for msg in catalog_warnings {
            self.push_i18n_diagnostic(
                DiagnosticSeverity::Warning,
                DiagnosticCode::UnsupportedJsxApi,
                msg,
                "Framework `aether.validation.*` strings default to English when a supported locale catalog does not provide an explicit translation (Decision 8).",
                Some("Run `aether i18n extract` and translate the `aether.validation.*` keys in your locale catalog."),
                Span::default(),
            );
        }
    }

    pub(super) fn record_untranslated_attribute_literal(&self, attr: &str, text: &str) {
        let trimmed = text.trim();
        let alpha_count = trimmed.chars().filter(|c| c.is_ascii_alphabetic()).count();
        if alpha_count >= 2 {
            self.i18n
                .borrow_mut()
                .usage
                .untranslated_attribute_literals
                .insert((attr.to_string(), trimmed.to_string()));
        }
    }

    pub(crate) fn take_i18n_usage(&self) -> ExtractedI18nUsage {
        std::mem::take(&mut self.i18n.borrow_mut().usage)
    }
}
