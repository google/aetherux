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

//! Locale URL prefixes (`"i18n": { "url_strategy": "prefix" }`).
//!
//! Prefixes are virtual: `/es/docs` is served from the same screen as
//! `/docs`. The server strips a leading supported-locale segment before
//! routing and treats it as negotiation step 0 (it outranks `?lang=`, the
//! cookie and `Accept-Language`). Because the URL alone selects the locale, a
//! prefixed response does not `Vary` on `Accept-Language` or `Cookie`.

use crate::config::{AppI18nConfig, UrlStrategy};

/// The `Vary` value multi-locale responses carry (see
/// `handlers::layout::insert_locale_vary_header`).
pub(crate) const LOCALE_VARY: &str = "Accept-Language, Cookie";

/// Splits a leading locale segment off `path` when `i18n` uses prefixes:
/// `/es/docs/i18n` -> `("es", "/docs/i18n")`, `/ar-EG` -> `("ar-EG", "/")`.
/// The segment must canonicalize to a supported locale; anything else (a
/// route named like a language, an unsupported tag) is left alone.
pub(crate) fn split_locale_prefix<'a>(path: &'a str, i18n: &AppI18nConfig) -> Option<(String, &'a str)> {
    if i18n.url_strategy != UrlStrategy::Prefix {
        return None;
    }
    let rest = path.strip_prefix('/')?;
    let (segment, tail) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return None;
    }
    let canon = crate::negotiate::canonicalize_tag(segment)?;
    let locale = i18n.supported_locales.iter().find(|l| l.eq_ignore_ascii_case(&canon))?;
    Some((locale.clone(), if tail.is_empty() { "/" } else { tail }))
}

/// The public path of `route` in `locale`: `/es/docs`, or `/docs` for the
/// default locale unless `prefix_default_locale` is set. With the query
/// strategy the route is returned unchanged.
pub(crate) fn localized_path(route: &str, locale: &str, i18n: &AppI18nConfig) -> String {
    let route = if route.starts_with('/') { route.to_string() } else { format!("/{route}") };
    if i18n.url_strategy != UrlStrategy::Prefix
        || locale.is_empty()
        || (locale == i18n.default_locale && !i18n.prefix_default_locale)
    {
        return route;
    }
    if route == "/" {
        format!("/{locale}")
    } else {
        format!("/{locale}{route}")
    }
}

/// Rewrites a request query so the prefix locale wins: any `lang=` pair is
/// replaced by `lang=<locale>`.
pub(crate) fn query_with_lang(query: Option<&str>, locale: &str) -> String {
    let mut parts: Vec<&str> = query
        .unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty() && !p.starts_with("lang=") && *p != "lang")
        .collect();
    let lang = format!("lang={locale}");
    parts.push(&lang);
    parts.join("&")
}

/// Drops the locale `Vary` entry from a prefixed response's headers.
pub(crate) fn strip_locale_vary(headers: &mut axum::http::HeaderMap) {
    let kept: Vec<axum::http::HeaderValue> = headers
        .get_all(axum::http::header::VARY)
        .iter()
        .filter(|v| v.to_str().map(|s| s.trim() != LOCALE_VARY).unwrap_or(true))
        .cloned()
        .collect();
    headers.remove(axum::http::header::VARY);
    for v in kept {
        headers.append(axum::http::header::VARY, v);
    }
}

/// Expands a sitemap for prefixed locales: every `<url>` whose `<loc>` is a
/// site path gets one entry per public locale, each listing all its
/// alternates (`xhtml:link rel="alternate" hreflang`) plus `x-default`.
/// `page_locales(path)` narrows that to the locales a page actually exists in
/// (a partially translated Markdown page), so untranslated fallbacks are
/// neither listed nor advertised; `None` means every public locale.
/// Returns `xml` unchanged for the query strategy or a single public locale.
pub(crate) fn localize_sitemap(
    xml: &str,
    i18n: &AppI18nConfig,
    page_locales: &dyn Fn(&str) -> Option<Vec<String>>,
) -> String {
    let locales: Vec<&String> = i18n
        .supported_locales
        .iter()
        .filter(|l| !aether_common::locale_direction::is_pseudo_locale(l))
        .collect();
    if i18n.url_strategy != UrlStrategy::Prefix || locales.len() < 2 {
        return xml.to_string();
    }
    let mut out = String::with_capacity(xml.len() * (locales.len() + 1));
    let mut rest = xml;
    while let Some(start) = rest.find("<url>") {
        let Some(end_rel) = rest[start..].find("</url>") else {
            break;
        };
        let end = start + end_rel + "</url>".len();
        out.push_str(&rest[..start]);
        let entry = &rest[start..end];
        match sitemap_loc(entry) {
            Some((loc_start, loc_end)) => {
                let loc = &entry[loc_start..loc_end];
                let (origin, path) = split_origin(loc);
                let available = page_locales(path);
                let page_locs: Vec<&String> = locales
                    .iter()
                    .copied()
                    .filter(|l| {
                        available
                            .as_ref()
                            .map_or(true, |a| a.iter().any(|x| x.eq_ignore_ascii_case(l)))
                    })
                    .collect();
                if page_locs.is_empty() {
                    out.push_str(entry);
                    rest = &rest[end..];
                    continue;
                }
                // A page in one locale has no alternates to advertise.
                let alternates = if page_locs.len() > 1 {
                    sitemap_alternates(origin, path, &page_locs, i18n)
                } else {
                    String::new()
                };
                for locale in &page_locs {
                    let localized = format!("{origin}{}", localized_path(path, locale, i18n));
                    out.push_str(&entry[..loc_start]);
                    out.push_str(&localized);
                    let after_loc = &entry[loc_end..entry.len() - "</url>".len()];
                    out.push_str(after_loc);
                    out.push_str(&alternates);
                    out.push_str("</url>");
                }
            }
            None => out.push_str(entry),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    if !out.contains("xmlns:xhtml=") {
        out = out.replacen("<urlset", "<urlset xmlns:xhtml=\"http://www.w3.org/1999/xhtml\"", 1);
    }
    out
}

fn sitemap_loc(entry: &str) -> Option<(usize, usize)> {
    let start = entry.find("<loc>")? + "<loc>".len();
    let end = start + entry[start..].find("</loc>")?;
    Some((start, end))
}

fn split_origin(loc: &str) -> (&str, &str) {
    if let Some(scheme_end) = loc.find("://") {
        let after = scheme_end + 3;
        match loc[after..].find('/') {
            Some(idx) => (&loc[..after + idx], &loc[after + idx..]),
            None => (loc, "/"),
        }
    } else {
        ("", loc)
    }
}

fn sitemap_alternates(origin: &str, path: &str, locales: &[&String], i18n: &AppI18nConfig) -> String {
    let mut s = String::new();
    for locale in locales {
        s.push_str(&format!(
            "<xhtml:link rel=\"alternate\" hreflang=\"{locale}\" href=\"{origin}{}\"/>",
            localized_path(path, locale, i18n)
        ));
    }
    let x_default = if i18n.prefix_default_locale {
        localized_path(path, &i18n.default_locale, i18n)
    } else {
        path.to_string()
    };
    s.push_str(&format!("<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{origin}{x_default}\"/>"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix_config(prefix_default: bool) -> AppI18nConfig {
        let mut cfg = AppI18nConfig::new(Some("en"), &["en", "es", "ar", "ja", "en-XA"], None, None);
        cfg.url_strategy = UrlStrategy::Prefix;
        cfg.prefix_default_locale = prefix_default;
        cfg
    }

    #[test]
    fn splits_only_supported_locale_segments() {
        let cfg = prefix_config(false);
        assert_eq!(split_locale_prefix("/es/docs/i18n", &cfg), Some(("es".to_string(), "/docs/i18n")));
        assert_eq!(split_locale_prefix("/ES", &cfg), Some(("es".to_string(), "/")));
        assert_eq!(split_locale_prefix("/ja/", &cfg), Some(("ja".to_string(), "/")));
        assert_eq!(split_locale_prefix("/docs/es", &cfg), None);
        assert_eq!(split_locale_prefix("/fr/docs", &cfg), None);
        assert_eq!(split_locale_prefix("/", &cfg), None);
        assert_eq!(split_locale_prefix("/_aether/layout", &cfg), None);
        // Query strategy never strips.
        let query = AppI18nConfig::new(Some("en"), &["en", "es"], None, None);
        assert_eq!(split_locale_prefix("/es/docs", &query), None);
    }

    #[test]
    fn localized_paths_honor_default_locale_policy() {
        let cfg = prefix_config(false);
        assert_eq!(localized_path("/docs", "es", &cfg), "/es/docs");
        assert_eq!(localized_path("/", "ar", &cfg), "/ar");
        assert_eq!(localized_path("/docs", "en", &cfg), "/docs");
        assert_eq!(localized_path("/docs", "en", &prefix_config(true)), "/en/docs");
    }

    #[test]
    fn query_lang_is_replaced_by_prefix_locale() {
        assert_eq!(query_with_lang(Some("lang=fr&x=1"), "es"), "x=1&lang=es");
        assert_eq!(query_with_lang(None, "ja"), "lang=ja");
    }

    #[test]
    fn strips_only_the_locale_vary_entry() {
        let mut h = axum::http::HeaderMap::new();
        h.append(axum::http::header::VARY, axum::http::HeaderValue::from_static("Sec-Fetch-Dest"));
        h.append(axum::http::header::VARY, axum::http::HeaderValue::from_static(LOCALE_VARY));
        strip_locale_vary(&mut h);
        let vary: Vec<&str> = h.get_all(axum::http::header::VARY).iter().filter_map(|v| v.to_str().ok()).collect();
        assert_eq!(vary, vec!["Sec-Fetch-Dest"]);
    }

    #[test]
    fn sitemap_gets_one_entry_per_public_locale_with_alternates() {
        let cfg = prefix_config(false);
        let xml = "<?xml version=\"1.0\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"><url><loc>https://a.dev/docs</loc><priority>0.8</priority></url></urlset>";
        let out = localize_sitemap(xml, &cfg, &|_| None);
        assert!(out.contains("xmlns:xhtml=\"http://www.w3.org/1999/xhtml\""), "{out}");
        assert_eq!(out.matches("<url>").count(), 4, "{out}");
        assert!(out.contains("<loc>https://a.dev/docs</loc><priority>0.8</priority>"), "{out}");
        assert!(out.contains("<loc>https://a.dev/es/docs</loc>"), "{out}");
        assert!(out.contains("hreflang=\"ja\" href=\"https://a.dev/ja/docs\""), "{out}");
        assert!(out.contains("hreflang=\"x-default\" href=\"https://a.dev/docs\""), "{out}");
        assert!(!out.contains("en-XA"), "pseudo-locales are never advertised: {out}");
        // The query strategy leaves the sitemap alone.
        let query = AppI18nConfig::new(Some("en"), &["en", "es"], None, None);
        assert_eq!(localize_sitemap(xml, &query, &|_| None), xml);
    }

    #[test]
    fn sitemap_lists_only_the_locales_a_page_is_translated_into() {
        let cfg = prefix_config(false);
        let xml = "<urlset><url><loc>https://a.dev/docs/i18n</loc></url><url><loc>https://a.dev/docs/other</loc></url><url><loc>https://a.dev/app</loc></url></urlset>";
        let out = localize_sitemap(xml, &cfg, &|path| match path {
            "/docs/i18n" => Some(vec!["en".to_string(), "es".to_string()]),
            "/docs/other" => Some(vec!["en".to_string()]),
            _ => None,
        });
        // i18n: en + es; other: en only; app: every public locale.
        assert_eq!(out.matches("<url>").count(), 2 + 1 + 4, "{out}");
        assert!(out.contains("<loc>https://a.dev/es/docs/i18n</loc>"), "{out}");
        assert!(!out.contains("/ja/docs/i18n"), "{out}");
        assert!(!out.contains("/ar/docs/i18n"), "{out}");
        assert!(out.contains("hreflang=\"es\" href=\"https://a.dev/es/docs/i18n\""), "{out}");
        assert!(!out.contains("/es/docs/other"), "{out}");
        assert!(!out.contains("href=\"https://a.dev/docs/other\""), "single-locale pages get no alternates: {out}");
        assert!(out.contains("<loc>https://a.dev/ja/app</loc>"), "{out}");
        // A filter that matches nothing keeps the original entry.
        let kept = localize_sitemap(xml, &cfg, &|_| Some(vec!["fr".to_string()]));
        assert_eq!(kept.matches("<url>").count(), 3, "{kept}");
    }
}
