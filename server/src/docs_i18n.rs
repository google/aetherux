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

//! Localized documentation pages (`P5`).
//!
//! A Markdown page requested in a non-default locale is served from
//! `<mount dir>/<locale>/<file>.md` when that translation exists, and from the
//! default-locale file with an "untranslated" notice otherwise. Either way the
//! documentation shell (search, table of contents, pager) is localized from
//! the `aether.docs.*` catalog keys, and the sidebar and search index use the
//! translated titles.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aether_i18n_catalog::CatalogBundle;
use aether_md_compiler::{DocChrome, DocsManifest, ScreenBuildOptions, DOC_CHROME_KEYS};
use protobuf::Serialize;

use crate::config::AppConfig;

/// `es-MX` → `["es-MX", "es"]`; tags outside `[A-Za-z0-9-]` yield nothing.
fn locale_dir_candidates(locale: &str) -> Vec<String> {
    let tag = locale.trim().replace('_', "-");
    if tag.is_empty() || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Vec::new();
    }
    let mut out = vec![tag.clone()];
    if let Some((primary, _)) = tag.split_once('-') {
        if !primary.is_empty() {
            out.push(primary.to_string());
        }
    }
    out
}

/// True when `locale` is (a regional variant of) the app's default locale,
/// whose pages are the untranslated sources.
fn is_default_language(locale: &str, default_locale: &str) -> bool {
    let primary = |t: &str| t.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    locale.trim().is_empty() || primary(locale) == primary(default_locale)
}

/// The localized chrome labels for `locale`, resolved through the catalog's
/// fallback chain down to the built-in English `aether.docs.*` messages.
pub(crate) fn doc_chrome(bundle: &CatalogBundle, locale: &str) -> DocChrome {
    let mut strings = BTreeMap::new();
    for (key, _) in DOC_CHROME_KEYS {
        if let Some(text) = catalog_text(bundle, locale, key) {
            strings.insert((*key).to_string(), text);
        }
    }
    DocChrome { locale: locale.trim().to_string(), strings, ..DocChrome::default() }
}

/// The formatted text of catalog message `key` in `locale` (through the
/// catalog's fallback chain), or `None` when no locale defines it.
pub(crate) fn catalog_text(bundle: &CatalogBundle, locale: &str, key: &str) -> Option<String> {
    let msg = bundle.resolve_message(locale, key, false)?;
    let text = aether_common::format_message(
        &msg,
        &BTreeMap::new(),
        locale,
        &aether_common::FallbackI18nValueFormatter,
    );
    (!text.is_empty()).then_some(text)
}

/// A fingerprint of a mount's labels (docs title and label, navigation
/// categories, ...) as `locale` resolves them, so editing their translations in
/// the catalog invalidates every page that shows them.
pub(crate) fn mount_labels_fingerprint(
    bundle: &CatalogBundle,
    mount: &serde_json::Value,
    locale: &str,
) -> u64 {
    let mut joined = String::new();
    for (key, configured) in aether_md_compiler::docs_mount_label_keys(mount) {
        joined.push_str(&key);
        joined.push('=');
        joined.push_str(&catalog_text(bundle, locale, &key).unwrap_or(configured));
        joined.push('\n');
    }
    aether_common::fnv1a_64(joined.as_bytes())
}

struct LocalizedDocSource {
    default_path: PathBuf,
    file_name: String,
    canonical_route: String,
    /// `(locale dir, path)` of the translation, if there is one.
    translation: Option<(String, PathBuf)>,
}

fn resolve_localized_doc(
    app_cfg: &AppConfig,
    project_root: &Path,
    src_root: &Path,
    route: &str,
    locale: &str,
) -> Option<LocalizedDocSource> {
    if is_default_language(locale, &app_cfg.i18n.default_locale) {
        return None;
    }
    let (default_path, _rel, canonical_route) =
        crate::handlers::resolve_markdown_mount_file(app_cfg, project_root, src_root, route)?;
    let dir = default_path.parent()?;
    let file_name = default_path.file_name()?.to_str()?.to_string();
    let translation = locale_dir_candidates(locale).into_iter().find_map(|tag| {
        aether_md_compiler::localized_doc_path(dir, &tag, &file_name).map(|p| (tag, p))
    });
    Some(LocalizedDocSource { default_path, file_name, canonical_route, translation })
}

/// A fingerprint of the translated page for `route` in `locale`, mixed into
/// the layout fingerprint so editing a translation invalidates the ETag.
pub(crate) fn translated_doc_fingerprint(
    app_cfg: &AppConfig,
    project_root: &Path,
    src_root: &Path,
    route: &str,
    locale: &str,
) -> Option<u64> {
    let src = resolve_localized_doc(app_cfg, project_root, src_root, route, locale)?;
    let page = match src.translation {
        Some((_, path)) => {
            let bytes = std::fs::read(path).ok()?;
            aether_common::fnv1a_64(&bytes)
        }
        // Untranslated pages still differ from the default (banner + chrome).
        None => aether_common::fnv1a_64(locale.as_bytes()),
    };
    // The shell's mount labels come from the catalog, so their translations
    // are part of the page too.
    let labels = app_cfg
        .markdown_mounts
        .first()
        .map(|m| mount_labels_fingerprint(&crate::config::get_cached_catalog_bundle(), m, locale))
        .unwrap_or(0);
    Some(page ^ labels.rotate_left(1))
}

/// The supported locales the Markdown page behind `route` exists in: every
/// default-language locale (the source) plus each locale with a translation
/// (`<dir>/<locale>/<file>.md`, or its primary language), in
/// `supported_locales` order. `None` when `route` isn't a Markdown page or
/// the app has a single locale. Drives the page's `hreflang` alternates and
/// sitemap entries, so untranslated fallbacks aren't advertised.
pub(crate) fn markdown_page_locales(
    app_cfg: &AppConfig,
    project_root: &Path,
    src_root: &Path,
    route: &str,
) -> Option<Vec<String>> {
    let supported = &app_cfg.i18n.supported_locales;
    if supported.len() < 2 {
        return None;
    }
    let (default_path, _rel, _canonical) =
        crate::handlers::resolve_markdown_mount_file(app_cfg, project_root, src_root, route)?;
    let dir = default_path.parent()?;
    let file_name = default_path.file_name()?.to_str()?;
    let locales = supported
        .iter()
        .filter(|loc| {
            is_default_language(loc, &app_cfg.i18n.default_locale)
                || locale_dir_candidates(loc).iter().any(|tag| {
                    aether_md_compiler::localized_doc_path(dir, tag, file_name).is_some()
                })
        })
        .cloned()
        .collect();
    Some(locales)
}

/// Compiles the Markdown page behind `route` for `locale`, returning the
/// serialized `UIScreen`, or `None` when the route is not a Markdown page or
/// `locale` is the default language.
pub(crate) fn localized_markdown_screen_bytes(
    app_cfg: &AppConfig,
    project_root: &Path,
    src_root: &Path,
    route: &str,
    locale: &str,
    bundle: &CatalogBundle,
) -> Option<Vec<u8>> {
    let src = resolve_localized_doc(app_cfg, project_root, src_root, route, locale)?;
    let mut chrome = doc_chrome(bundle, locale);
    let source = match &src.translation {
        Some((tag, path)) => {
            chrome.content_lang = Some(tag.clone());
            std::fs::read_to_string(path).ok()?
        }
        None => {
            chrome.untranslated_banner = chrome.strings.get("aether.docs.untranslated").cloned();
            std::fs::read_to_string(&src.default_path).ok()?
        }
    };
    let manifest = crate::handlers::build_docs_manifest_from_source_for_locale(Some(locale));
    let mut sink = aether_common::DiagnosticSink::new();
    let opts = ScreenBuildOptions {
        current_file: Some(&src.file_name),
        current_route: Some(&src.canonical_route),
        sidebar: None,
        docs_manifest: manifest.as_ref(),
        app_name: &app_cfg.name,
        markdown_mounts: &app_cfg.markdown_mounts,
        chrome: Some(&chrome),
    };
    let (screen, _) = aether_md_compiler::build_markdown_screen(&source, opts, &mut sink);
    screen.serialize().ok()
}

/// Reads the raw `.md` source bytes for `route` in `locale` (returning the
/// localized translation file when one exists, or the default-locale source
/// file otherwise), or `None` when `route` is not a Markdown-mounted page.
pub(crate) fn resolve_markdown_source_bytes(
    app_cfg: &AppConfig,
    project_root: &Path,
    src_root: &Path,
    route: &str,
    locale: &str,
) -> Option<Vec<u8>> {
    if !is_default_language(locale, &app_cfg.i18n.default_locale) {
        if let Some(src) = resolve_localized_doc(app_cfg, project_root, src_root, route, locale) {
            let target_path = match &src.translation {
                Some((_, path)) => path,
                None => &src.default_path,
            };
            return std::fs::read(target_path).ok();
        }
    }
    if let Some((default_path, _rel, _canonical)) =
        crate::handlers::resolve_markdown_mount_file(app_cfg, project_root, src_root, route)
    {
        return std::fs::read(&default_path).ok();
    }
    let clean = route.trim_start_matches('/').trim_end_matches(".md").trim_end_matches(".html");
    if !clean.is_empty() && !clean.contains("..") {
        let direct = src_root.join(format!("{clean}.md"));
        if direct.is_file() {
            return std::fs::read(&direct).ok();
        }
        let index = src_root.join(clean).join("index.md");
        if index.is_file() {
            return std::fs::read(&index).ok();
        }
    }
    None
}

/// The docs search index for `locale` (translated titles, headings and body
/// text where a translation exists), or `None` for the default language.
pub(crate) fn localized_search_index(
    app_cfg: &AppConfig,
    locale: &str,
) -> Option<Vec<aether_md_compiler::SearchIndexItem>> {
    if is_default_language(locale, &app_cfg.i18n.default_locale)
        || locale_dir_candidates(locale).is_empty()
    {
        return None;
    }
    let manifest: DocsManifest =
        crate::handlers::build_docs_manifest_from_source_for_locale(Some(locale))?;
    Some(manifest.search_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_dir_candidates_walk_to_the_primary_language_and_reject_paths() {
        assert_eq!(locale_dir_candidates("es-MX"), vec!["es-MX".to_string(), "es".to_string()]);
        assert_eq!(locale_dir_candidates("ja"), vec!["ja".to_string()]);
        assert_eq!(locale_dir_candidates("pt_BR"), vec!["pt-BR".to_string(), "pt".to_string()]);
        assert!(locale_dir_candidates("../etc").is_empty());
        assert!(locale_dir_candidates("").is_empty());
    }

    #[test]
    fn default_language_variants_are_not_localized() {
        assert!(is_default_language("en-GB", "en"));
        assert!(is_default_language("", "en"));
        assert!(!is_default_language("es", "en"));
    }

    #[test]
    fn doc_chrome_falls_back_to_builtin_english() {
        let bundle = CatalogBundle::default();
        let chrome = doc_chrome(&bundle, "fr");
        assert_eq!(chrome.locale, "fr");
        assert_eq!(
            chrome.strings.get("aether.docs.on_this_page").map(String::as_str),
            Some("On This Page")
        );
        assert!(chrome.strings.contains_key("aether.docs.untranslated"));
    }

    #[test]
    fn markdown_page_locales_lists_only_existing_translations() {
        let root = std::env::temp_dir().join(format!("aether_page_locales_{}", std::process::id()));
        let docs = root.join("docs");
        std::fs::create_dir_all(docs.join("es")).unwrap();
        std::fs::create_dir_all(docs.join("ja")).unwrap();
        std::fs::write(docs.join("i18n.md"), "# I18n").unwrap();
        std::fs::write(docs.join("other.md"), "# Other").unwrap();
        std::fs::write(docs.join("es").join("i18n.md"), "# I18n (es)").unwrap();
        std::fs::write(docs.join("ja").join("other.md"), "# Other (ja)").unwrap();

        let mut cfg = AppConfig::default();
        cfg.markdown_mounts = vec![serde_json::json!({ "route": "/docs", "dir": "docs" })];
        cfg.i18n = crate::config::AppI18nConfig::new(
            Some("en"),
            &["en", "en-GB", "es-MX", "ar", "ja", "en-XA"],
            None,
            None,
        );

        let page = markdown_page_locales(&cfg, &root, &root, "/docs/i18n").unwrap();
        // es-MX resolves through its primary language, like page serving does.
        assert_eq!(page, vec!["en", "en-GB", "es-MX", "en-XA"]);
        let other = markdown_page_locales(&cfg, &root, &root, "/docs/other").unwrap();
        assert_eq!(other, vec!["en", "en-GB", "ja", "en-XA"]);
        assert!(markdown_page_locales(&cfg, &root, &root, "/jsx/01_layout").is_none());

        cfg.i18n = crate::config::AppI18nConfig::new(Some("en"), &["en"], None, None);
        assert!(markdown_page_locales(&cfg, &root, &root, "/docs/i18n").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
