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

//! Server-side locale negotiation and document language/direction resolution.
//!
//! Built on ICU4X (`icu_locale` v2):
//! - [`LocaleCanonicalizer::new_extended()`] for UTS #35 locale canonicalization (casing, `_` →
//!   `-`, and deprecated subtags such as `iw` → `he`, `in` → `id`, `ji` → `yi`).
//! - [`LocaleExpander::new_extended()`] for likely-subtag expansion (`zh-TW` → `zh-Hant`, `zh-CN` →
//!   `zh-Hans`, `az-IR` → `az-Arab`).
//! - [`LocaleFallbacker::new()`] for CLDR parent-chain walking (`es-MX` → `es-419` → `es`, `pt-AO`
//!   → `pt-PT` → `pt`, `en-AU` → `en-001` → `en`, `sr-ME` → `sr-Latn`).

use std::borrow::Cow;

use aether_common::locale_direction::{direction_for_tag, Direction};
use icu_locale::fallback::{
    LocaleFallbackConfig, LocaleFallbackPriority, LocaleFallbacker, LocaleFallbackerBorrowed,
};
use icu_locale::preferences::LocalePreferences;
use icu_locale::subtags::{region, Region, Script, Variants};
use icu_locale::{LanguageIdentifier, Locale, LocaleCanonicalizer, LocaleExpander};

use crate::config::AppI18nConfig;

const CANONICALIZER: LocaleCanonicalizer = LocaleCanonicalizer::new_extended();
const EXPANDER: LocaleExpander = LocaleExpander::new_extended();
const FALLBACKER: LocaleFallbackerBorrowed<'static> = LocaleFallbacker::new();

const PSEUDO_REGION_XA: Region = region!("XA");
const PSEUDO_REGION_XB: Region = region!("XB");

#[derive(Debug, Clone)]
struct SupportedEntry {
    tag: String,
    locale: Locale,
    max_id: LanguageIdentifier,
    max_script: Option<Script>,
    is_pseudo: bool,
}

impl SupportedEntry {
    fn from_tag(raw: &str) -> Option<Self> {
        let locale = parse_and_canonicalize(raw)?;
        let tag = locale.to_string();
        let mut max_id = locale.id.clone();
        EXPANDER.maximize(&mut max_id);
        let max_script = max_id.script;
        let is_pseudo = is_pseudo_region(locale.id.region);
        Some(Self { tag, locale, max_id, max_script, is_pseudo })
    }
}

#[inline]
fn is_pseudo_region(region: Option<Region>) -> bool {
    matches!(region, Some(r) if r == PSEUDO_REGION_XA || r == PSEUDO_REGION_XB)
}

fn parse_and_canonicalize(raw: &str) -> Option<Locale> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return None;
    }
    let normalized: Cow<'_, str> = if trimmed.contains('_') {
        Cow::Owned(trimmed.replace('_', "-"))
    } else {
        Cow::Borrowed(trimmed)
    };
    let mut locale = Locale::try_from_str(&normalized).ok()?;
    CANONICALIZER.canonicalize(&mut locale);
    if locale.id.language.is_unknown() {
        return None;
    }
    Some(locale)
}

/// Canonicalizes a BCP 47 language tag using UTS #35 rules: fixes casing, replaces `_` with `-`,
/// and maps legacy codes (`iw` → `he`, `in` → `id`, `ji` → `yi`). Returns `None` if `raw` is
/// empty, `"*"`, `"und"`, or not a valid BCP 47 locale tag.
pub fn canonicalize_tag(raw: &str) -> Option<String> {
    parse_and_canonicalize(raw).map(|loc| loc.to_string())
}

/// Matches a single candidate language tag against `supported_locales`:
///
/// 1. Canonicalize the tag (`LocaleCanonicalizer`).
/// 2. Try an exact match.
/// 3. Try the same language and script via likely subtags (`LocaleExpander`, e.g. `zh-TW` →
///    `zh-Hant`).
/// 4. Walk the CLDR parent chain (`LocaleFallbacker`, e.g. `es-MX` → `es-419` → `es`).
/// 5. Try the bare language (exact bare language first, then same-language + same-script).
///
/// Returns `None` if the candidate does not match any supported locale in steps 1–5.
pub fn match_supported_locale(candidate: &str, supported_locales: &[String]) -> Option<String> {
    let cand_loc = parse_and_canonicalize(candidate)?;
    let supported: Vec<SupportedEntry> =
        supported_locales.iter().filter_map(|s| SupportedEntry::from_tag(s)).collect();
    if supported.is_empty() {
        return None;
    }
    match_canonical_candidate(&cand_loc, &supported)
}

fn match_canonical_candidate(cand_loc: &Locale, supported: &[SupportedEntry]) -> Option<String> {
    let cand_is_pseudo = is_pseudo_region(cand_loc.id.region);

    // Step 2: Exact match (full Locale first, then LanguageIdentifier if the candidate had
    // Unicode/private extensions like `de-DE-u-co-phonebk`).
    for sup in supported {
        if sup.locale == *cand_loc {
            return Some(sup.tag.clone());
        }
    }
    if !cand_loc.extensions.is_empty() {
        for sup in supported {
            if sup.locale.extensions.is_empty() && sup.locale.id == cand_loc.id {
                return Some(sup.tag.clone());
            }
        }
    }
    // If the candidate is a pseudo-locale with a variant (e.g. `en-XA-fonipa`), allow matching
    // the base pseudo-locale (`en-XA`) with the same pseudo region.
    if cand_is_pseudo && !cand_loc.id.variants.is_empty() {
        let stripped = LanguageIdentifier {
            language: cand_loc.id.language,
            script: cand_loc.id.script,
            region: cand_loc.id.region,
            variants: Variants::default(),
        };
        for sup in supported {
            if sup.locale.extensions.is_empty() && sup.locale.id == stripped {
                return Some(sup.tag.clone());
            }
        }
    }

    // Non-pseudo candidates must never match pseudo-locales (`en-XA`, `ar-XB`) in steps 3–5.
    let mut max_cand = cand_loc.id.clone();
    EXPANDER.maximize(&mut max_cand);
    let cand_script = max_cand.script;

    // Step 3: Same language and script via likely subtags (`zh-TW` → `zh-Hant`, `zh-CN` →
    // `zh-Hans`, `az-IR` → `az-Arab`).
    if let Some(script) = cand_script {
        let lang_script = LanguageIdentifier {
            language: max_cand.language,
            script: Some(script),
            region: None,
            variants: Variants::default(),
        };
        for sup in supported {
            if !sup.is_pseudo && sup.locale.extensions.is_empty() && sup.locale.id == lang_script {
                return Some(sup.tag.clone());
            }
        }
        // If the candidate has an explicit script (or no region, e.g. `zh-Hant`) and a supported
        // locale maximizes to the exact same (language, script, region) triple (e.g. `zh-TW`),
        // match it here before walking parent/language fallbacks.
        if cand_loc.id.region.is_none() || cand_loc.id.script.is_some() {
            for sup in supported {
                if !sup.is_pseudo
                    && sup.locale.extensions.is_empty()
                    && sup.locale.id.variants.is_empty()
                    && sup.max_id == max_cand
                {
                    return Some(sup.tag.clone());
                }
            }
        }
    }

    // Step 4: Walk the CLDR parent chain (`es-MX` → `es-419` → `es`, `pt-AO` → `pt-PT` → `pt`,
    // `en-AU` → `en-001` → `en`, `sr-ME` → `sr-Latn`).
    let mut fb_config = LocaleFallbackConfig::default();
    fb_config.priority = LocaleFallbackPriority::Language;
    let prefs = LocalePreferences::from(cand_loc);
    let mut iter =
        FALLBACKER.for_config(fb_config).fallback_for(prefs.to_data_locale_language_priority());

    for _ in 0..16 {
        let current = iter.get();
        if current.is_unknown() {
            break;
        }
        let step_tag = current.to_string();
        if let Ok(step_loc) = Locale::try_from_str(&step_tag) {
            // Only match regional/script parent steps here (`es-419`, `pt-PT`, `en-001`,
            // `sr-Latn`). Bare-language steps (`es`, `pt`, `en`) are handled in Step 5
            // so that explicit script-matched regional fallbacks stay ordered
            // consistently.
            let is_bare_lang = step_loc.id.script.is_none()
                && step_loc.id.region.is_none()
                && step_loc.id.variants.is_empty()
                && step_loc.extensions.is_empty();
            if !is_bare_lang {
                for sup in supported {
                    if !sup.is_pseudo && sup.locale == step_loc {
                        return Some(sup.tag.clone());
                    }
                }
            }
        }
        iter.step();
    }

    // Step 5: Try the bare language.
    let bare_lang = LanguageIdentifier {
        language: cand_loc.id.language,
        script: None,
        region: None,
        variants: Variants::default(),
    };
    for sup in supported {
        if !sup.is_pseudo && sup.locale.extensions.is_empty() && sup.locale.id == bare_lang {
            return Some(sup.tag.clone());
        }
    }

    // Also allow a bare language or regional cousin to match a supported regional locale of the
    // same language when they share the same maximized script (e.g. `fr` or `fr-CA` matching
    // `fr-FR` when only `fr-FR` is in `supported_locales`, or `es-ES` matching `es-419`, while
    // `zh-TW` (Hant) never matches `zh-Hans` (Hans)).
    for sup in supported {
        if !sup.is_pseudo
            && sup.locale.id.language == cand_loc.id.language
            && sup.max_script == cand_script
        {
            return Some(sup.tag.clone());
        }
    }

    None
}

/// Parses an HTTP `Accept-Language` header into candidate language tags ordered by descending
/// `q`-value (preserving original order on ties). Entries with `q=0`, invalid `q` weights outside
/// `(0.0, 1.0]`, or wildcard `"*"` are excluded.
pub fn parse_accept_language(header: &str) -> Vec<String> {
    #[derive(Debug)]
    struct WeightedTag {
        tag: String,
        q: f32,
        index: usize,
    }

    let mut items = Vec::new();
    for (index, part) in header.split(',').enumerate() {
        let mut segments = part.split(';');
        let Some(raw_tag) = segments.next().map(str::trim) else {
            continue;
        };
        if raw_tag.is_empty() || raw_tag == "*" {
            continue;
        }

        let mut q: f32 = 1.0;
        let mut valid = true;
        for param in segments {
            let param = param.trim();
            if param.is_empty() {
                continue;
            }
            if let Some(val_str) = param.strip_prefix("q=").or_else(|| param.strip_prefix("Q=")) {
                match val_str.trim().parse::<f32>() {
                    Ok(v) if v.is_finite() && (0.0..=1.0).contains(&v) => {
                        q = v;
                    }
                    _ => {
                        valid = false;
                        break;
                    }
                }
            }
        }
        if !valid || q <= 0.0 {
            continue;
        }
        items.push(WeightedTag { tag: raw_tag.to_string(), q, index });
    }

    items.sort_by(|a, b| b.q.total_cmp(&a.q).then_with(|| a.index.cmp(&b.index)));
    items.into_iter().map(|item| item.tag).collect()
}

/// Negotiates the active application locale (`sys.locale`) for a request according to R1.2:
///
/// 1. `?lang=` query parameter (if present and matches a supported locale).
/// 2. `ae_locale` cookie (if present and matches a supported locale).
/// 3. `Accept-Language` header candidates in descending `q`-value order.
/// 4. `config.default_locale` (canonicalized, defaulting to `"en"`).
///
/// Any source whose tag matches no supported locale is skipped rather than forcing
/// `default_locale`.
pub fn negotiate(
    config: &AppI18nConfig,
    query_lang: Option<&str>,
    cookie_lang: Option<&str>,
    accept_language: Option<&str>,
) -> String {
    let default_locale =
        canonicalize_tag(&config.default_locale).unwrap_or_else(|| "en".to_string());
    let mut supported: Vec<SupportedEntry> =
        config.supported_locales.iter().filter_map(|s| SupportedEntry::from_tag(s)).collect();
    if supported.is_empty() {
        if let Some(def_entry) = SupportedEntry::from_tag(&default_locale) {
            supported.push(def_entry);
        }
    } else if !supported.iter().any(|s| s.tag == default_locale) {
        if let Some(def_entry) = SupportedEntry::from_tag(&default_locale) {
            supported.insert(0, def_entry);
        }
    }

    // 1. ?lang= query parameter
    if let Some(q) = query_lang {
        if let Some(cand) = parse_and_canonicalize(q) {
            if let Some(matched) = match_canonical_candidate(&cand, &supported) {
                return matched;
            }
        }
    }

    // 2. ae_locale cookie
    if let Some(c) = cookie_lang {
        if let Some(cand) = parse_and_canonicalize(c) {
            if let Some(matched) = match_canonical_candidate(&cand, &supported) {
                return matched;
            }
        }
    }

    // 3. Accept-Language header in q-value order
    if let Some(al) = accept_language {
        for tag in parse_accept_language(al) {
            if let Some(cand) = parse_and_canonicalize(&tag) {
                if let Some(matched) = match_canonical_candidate(&cand, &supported) {
                    return matched;
                }
            }
        }
    }

    // 4. Default locale
    default_locale
}

/// Resolves the document `<html lang>` and root layout direction (`<html dir>`, `sys.dir`,
/// `LayoutResponse.layout_direction`) for a screen according to R1.4:
///
/// - `lang` is the screen's pinned `language_tag` (canonicalized if valid) when non-empty, else
///   `negotiated_locale`.
/// - `dir` is resolved from:
///   1. `screen_layout_direction`, the screen's pinned root direction (`AUTO` and unspecified do
///      not pin it),
///   2. `config.direction` (`"ltr"` or `"rtl"`),
///   3. the natural CLDR script direction of the resolved `lang` (`direction_for_tag`).
pub fn resolve_screen_locale_and_dir(
    config: &AppI18nConfig,
    negotiated_locale: &str,
    screen_language_tag: Option<&str>,
    screen_layout_direction: Option<Direction>,
) -> (String, Direction) {
    let document_lang = screen_language_tag
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| canonicalize_tag(s).unwrap_or_else(|| s.to_string()))
        .unwrap_or_else(|| negotiated_locale.to_string());

    let root_dir = screen_layout_direction.unwrap_or_else(|| {
        if config.direction.eq_ignore_ascii_case("ltr") {
            Direction::Ltr
        } else if config.direction.eq_ignore_ascii_case("rtl") {
            Direction::Rtl
        } else {
            direction_for_tag(&document_lang)
        }
    });

    (document_lang, root_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    fn make_config(default_locale: &str, supported: &[&str]) -> AppI18nConfig {
        AppI18nConfig::new(Some(default_locale), supported, None, None)
    }

    #[test]
    fn test_canonicalize_tag_legacy_codes_casing_and_separators() {
        let cases = [
            ("en_us", Some("en-US")),
            ("EN-US", Some("en-US")),
            ("zh_hant_hk", Some("zh-Hant-HK")),
            ("iw", Some("he")),
            ("iw_IL", Some("he-IL")),
            ("in", Some("id")),
            ("in-ID", Some("id-ID")),
            ("ji", Some("yi")),
            ("ar-xb", Some("ar-XB")),
            ("en_xa", Some("en-XA")),
            ("es-419", Some("es-419")),
            ("", None),
            ("   ", None),
            ("*", None),
            ("und", None),
            ("not a locale!", None),
        ];
        for (input, expected) in cases {
            assert_eq!(canonicalize_tag(input).as_deref(), expected, "canonicalize_tag({input:?})");
        }
    }

    #[test]
    fn test_negotiate_table_driven_matching_and_precedence() {
        struct Case {
            name: &'static str,
            default_locale: &'static str,
            supported: &'static [&'static str],
            query_lang: Option<&'static str>,
            cookie_lang: Option<&'static str>,
            accept_language: Option<&'static str>,
            expected: &'static str,
        }

        let cases = [
            // Default when no i18n inputs are present
            Case {
                name: "default_fallback_when_no_inputs",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: None,
                cookie_lang: None,
                accept_language: None,
                expected: "en-US",
            },
            // Exact match and canonicalization
            Case {
                name: "exact_match_with_underscore_and_case",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: Some("ES_419"),
                cookie_lang: None,
                accept_language: None,
                expected: "es-419",
            },
            // Legacy language codes: iw -> he, in -> id, ji -> yi
            Case {
                name: "legacy_iw_matches_he",
                default_locale: "en-US",
                supported: &["en-US", "he", "id", "yi"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("iw-IL, en;q=0.8"),
                expected: "he",
            },
            Case {
                name: "legacy_in_matches_id",
                default_locale: "en-US",
                supported: &["en-US", "he", "id", "yi"],
                query_lang: Some("in"),
                cookie_lang: None,
                accept_language: None,
                expected: "id",
            },
            Case {
                name: "legacy_ji_matches_yi",
                default_locale: "en-US",
                supported: &["en-US", "he", "id", "yi"],
                query_lang: None,
                cookie_lang: Some("ji"),
                accept_language: None,
                expected: "yi",
            },
            // Likely subtags: zh-TW / zh-HK -> zh-Hant, zh-CN / zh-SG -> zh-Hans, az-IR -> az-Arab
            Case {
                name: "likely_subtags_zh_tw_to_zh_hant",
                default_locale: "en-US",
                supported: &["en-US", "zh-Hans", "zh-Hant"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("zh-TW, en;q=0.8"),
                expected: "zh-Hant",
            },
            Case {
                name: "likely_subtags_zh_hk_to_zh_hant",
                default_locale: "en-US",
                supported: &["en-US", "zh-Hans", "zh-Hant"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("zh-HK"),
                expected: "zh-Hant",
            },
            Case {
                name: "likely_subtags_zh_cn_to_zh_hans",
                default_locale: "en-US",
                supported: &["en-US", "zh-Hans", "zh-Hant"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("zh-CN"),
                expected: "zh-Hans",
            },
            Case {
                name: "likely_subtags_az_ir_to_az_arab",
                default_locale: "en-US",
                supported: &["en-US", "az-Arab"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("az-IR"),
                expected: "az-Arab",
            },
            Case {
                name: "script_mismatch_zh_tw_does_not_match_zh_hans",
                default_locale: "en-US",
                supported: &["en-US", "zh-Hans"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("zh-TW"),
                expected: "en-US",
            },
            // CLDR parent chain: es-MX -> es-419 -> es, es-AR -> es-419, pt-AO -> pt-PT, sr-ME ->
            // sr-Latn
            Case {
                name: "cldr_parent_es_mx_to_es_419",
                default_locale: "en-US",
                supported: &["en-US", "es", "es-419"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("es-MX"),
                expected: "es-419",
            },
            Case {
                name: "cldr_parent_es_mx_to_es_when_es_419_absent",
                default_locale: "en-US",
                supported: &["en-US", "es"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("es-MX"),
                expected: "es",
            },
            Case {
                name: "cldr_parent_pt_ao_to_pt_pt_over_pt_br",
                default_locale: "en-US",
                supported: &["en-US", "pt-BR", "pt-PT"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("pt-AO"),
                expected: "pt-PT",
            },
            Case {
                name: "cldr_parent_sr_me_to_sr_latn",
                default_locale: "en-US",
                supported: &["en-US", "sr", "sr-Latn"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("sr-ME"),
                expected: "sr-Latn",
            },
            // Bare language fallback (R2.1: fr-CA with ["en-US", "fr"] -> "fr")
            Case {
                name: "bare_language_fr_ca_to_fr",
                default_locale: "en-US",
                supported: &["en-US", "fr"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("fr-CA"),
                expected: "fr",
            },
            Case {
                name: "bare_language_zh_tw_to_bare_zh",
                default_locale: "en-US",
                supported: &["en-US", "zh"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("zh-TW"),
                expected: "zh",
            },
            // q-values ordering, ties, and q=0 exclusion
            Case {
                name: "q_values_respect_weights_and_skip_unsupported",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("de;q=0.9, ja;q=0.7, ar;q=0.8"),
                expected: "ar",
            },
            Case {
                name: "q_zero_is_rejected",
                default_locale: "en-US",
                supported: &["en-US", "ar", "ja"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("ar;q=0, ja;q=0.5"),
                expected: "ja",
            },
            Case {
                name: "q_ties_preserve_header_order",
                default_locale: "en-US",
                supported: &["en-US", "ar", "ja"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("ja;q=0.8, ar;q=0.8"),
                expected: "ja",
            },
            // Source precedence: ?lang= > ae_locale cookie > Accept-Language > default_locale
            Case {
                name: "precedence_query_beats_cookie_and_accept_language",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: Some("ja"),
                cookie_lang: Some("ar"),
                accept_language: Some("es-MX"),
                expected: "ja",
            },
            Case {
                name: "precedence_cookie_beats_accept_language",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: None,
                cookie_lang: Some("ar"),
                accept_language: Some("ja"),
                expected: "ar",
            },
            Case {
                name: "unsupported_query_skips_to_cookie_not_default",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: Some("tlh"),
                cookie_lang: Some("ar"),
                accept_language: Some("ja"),
                expected: "ar",
            },
            Case {
                name: "unsupported_cookie_skips_to_accept_language_not_default",
                default_locale: "en-US",
                supported: &["en-US", "es-419", "ar", "ja"],
                query_lang: None,
                cookie_lang: Some("tlh"),
                accept_language: Some("es-AR"),
                expected: "es-419",
            },
            // Pseudo-locales: en-XA and ar-XB match when explicitly requested, but never for
            // ordinary en-* or ar-* candidates.
            Case {
                name: "pseudo_locale_en_xa_matches_when_requested",
                default_locale: "en-US",
                supported: &["en-US", "en-XA", "ar-XB", "ar"],
                query_lang: Some("en-xa"),
                cookie_lang: None,
                accept_language: None,
                expected: "en-XA",
            },
            Case {
                name: "pseudo_locale_ar_xb_matches_when_requested",
                default_locale: "en-US",
                supported: &["en-US", "en-XA", "ar-XB", "ar"],
                query_lang: None,
                cookie_lang: Some("ar_XB"),
                accept_language: None,
                expected: "ar-XB",
            },
            Case {
                name: "normal_locale_never_falls_back_to_pseudo_locale",
                default_locale: "en-US",
                supported: &["en-US", "ar-XB"],
                query_lang: None,
                cookie_lang: None,
                accept_language: Some("ar-EG"),
                expected: "en-US",
            },
        ];

        for c in cases {
            let cfg = make_config(c.default_locale, c.supported);
            let actual = negotiate(&cfg, c.query_lang, c.cookie_lang, c.accept_language);
            assert_eq!(actual, c.expected, "case: {}", c.name);
        }
    }

    #[test]
    fn test_resolve_screen_locale_and_dir_precedence() {
        let cfg_auto = make_config("en-US", &["en-US", "ar"]);
        // Unpinned LTR negotiated locale
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "en-US", None, None),
            ("en-US".to_string(), Direction::Ltr)
        );
        // Unpinned RTL negotiated locale
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "ar", None, None),
            ("ar".to_string(), Direction::Rtl)
        );
        // Pinned screen language (ar) on an LTR negotiated locale (en-US) flips document lang and
        // dir
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "en-US", Some("ar"), None),
            ("ar".to_string(), Direction::Rtl)
        );
        // A pinned LTR screen direction overrides natural RTL direction of ar
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "ar", Some("ar"), Some(Direction::Ltr)),
            ("ar".to_string(), Direction::Ltr)
        );
        // A pinned RTL screen direction overrides natural LTR direction of en-US
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "en-US", None, Some(Direction::Rtl)),
            ("en-US".to_string(), Direction::Rtl)
        );
        // An AUTO screen direction does not pin the root direction; it falls back to the language
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_auto, "ar-XB", None, None),
            ("ar-XB".to_string(), Direction::Rtl)
        );

        // AppConfig i18n.direction = "rtl" forces RTL unless screen pins LTR
        let cfg_forced_rtl = AppI18nConfig::new(Some("en-US"), &["en-US"], None, Some("rtl"));
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_forced_rtl, "en-US", None, None),
            ("en-US".to_string(), Direction::Rtl)
        );
        assert_eq!(
            resolve_screen_locale_and_dir(&cfg_forced_rtl, "en-US", None, Some(Direction::Ltr)),
            ("en-US".to_string(), Direction::Ltr)
        );
    }

    #[test]
    fn test_app_config_i18n_deserialization_and_defaults() {
        // Omitted i18n block defaults to "en", ["en"], "locales", "auto"
        let default_cfg: AppConfig = serde_json::from_str(r#"{"name": "app"}"#).unwrap();
        assert_eq!(default_cfg.i18n.default_locale, "en");
        assert_eq!(default_cfg.i18n.supported_locales, vec!["en"]);
        assert_eq!(default_cfg.i18n.locales_dir, "locales");
        assert_eq!(default_cfg.i18n.direction, "auto");

        // Explicit i18n block canonicalizes tags and ensures default_locale is in supported_locales
        let custom_cfg: AppConfig = serde_json::from_str(
            r#"{
                "name": "app",
                "i18n": {
                    "default_locale": "en_us",
                    "supported_locales": ["es_419", "iw", "AR-XB"],
                    "locales_dir": "custom_locales",
                    "direction": "RTL"
                }
            }"#,
        )
        .unwrap();
        assert_eq!(custom_cfg.i18n.default_locale, "en-US");
        assert_eq!(custom_cfg.i18n.supported_locales, vec!["en-US", "es-419", "he", "ar-XB"]);
        assert_eq!(custom_cfg.i18n.locales_dir, "custom_locales");
        assert_eq!(custom_cfg.i18n.direction, "rtl");
    }
}
