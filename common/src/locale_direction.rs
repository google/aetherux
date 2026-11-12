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

//! The natural text direction of a BCP 47 language tag: right to left for a
//! language written in a right-to-left script, left to right for everything
//! else.
//!
//! Every consumer resolves directions through this one helper, backed by
//! ICU4X's [`LocaleDirectionality`] and [`LocaleCanonicalizer`] (`icu_locale`
//! v2), so a locale gets the same CLDR-derived direction wherever it is
//! resolved. The server derives `sys.dir` and
//! `LayoutResponse.layout_direction` from the app locale or a screen's pinned
//! language with it (i18n plan M1), and the JSX compiler uses it to fold
//! `i18n.dir('ar')` to a constant (M4.6).
//!
//! Resolution rules:
//!
//! 1. Legacy `_` separators (as used by Java and Android) are normalized to `-`, the tag is parsed
//!    as a Unicode [`Locale`], and deprecated subtag aliases (such as `iw` → `he` and `ji` → `yi`)
//!    are canonicalized via [`LocaleCanonicalizer::new_extended()`].
//! 2. [`LocaleDirectionality::new_extended()`] resolves the script direction using CLDR's extended
//!    likely-subtags and script-direction data:
//!    - An explicit script subtag decides (`az-Arab` is RTL, `sd-Deva` is LTR; `Zzzz` is ignored).
//!    - Otherwise a regional script override decides (`pa-PK` is RTL in Arabic script; `sd-IN` is
//!      LTR in Devanagari).
//!    - Otherwise the language's likely script decides (`ar`, `he`, `fa`, `ckb`, `dv`, `ug`, and
//!      the pseudo-locale `ar-XB` are RTL; `en` and `en-XA` are LTR).
//! 3. Any tag that is empty, malformed, or has no RTL script in CLDR resolves to
//!    [`Direction::Ltr`], matching HTML's default document direction.

use std::borrow::Cow;

use icu_locale::{Locale, LocaleCanonicalizer, LocaleDirectionality};

const CANONICALIZER: LocaleCanonicalizer = LocaleCanonicalizer::new_extended();
const DIRECTIONALITY: LocaleDirectionality = LocaleDirectionality::new_extended();

/// A text direction, as `sys.dir` and HTML's `dir` attribute name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
}

impl Direction {
    /// The value `sys.dir` and HTML's `dir` attribute use: `"ltr"` or `"rtl"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Direction::Ltr => "ltr",
            Direction::Rtl => "rtl",
        }
    }
}

/// Canonicalizes a BCP 47 language tag via ICU4X [`LocaleCanonicalizer`],
/// returning `None` if `tag` is empty or cannot be parsed as a Unicode [`Locale`].
pub fn canonicalize_tag(tag: &str) -> Option<String> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized: Cow<'_, str> = if trimmed.contains('_') {
        Cow::Owned(trimmed.replace('_', "-"))
    } else {
        Cow::Borrowed(trimmed)
    };
    let mut locale = Locale::try_from_str(&normalized).ok()?;
    CANONICALIZER.canonicalize(&mut locale);
    Some(locale.to_string())
}

/// Whether `tag` is a pseudo-locale used for localization testing: any tag whose
/// region is `XA` (accented, expanded text, e.g. `en-XA`) or `XB` (mirrored
/// right-to-left text, e.g. `ar-XB`). Pseudo-locales are negotiable so developers
/// can preview them, but must never be advertised to crawlers (`hreflang`, sitemaps).
pub fn is_pseudo_locale(tag: &str) -> bool {
    let normalized: Cow<'_, str> = if tag.contains('_') {
        Cow::Owned(tag.trim().replace('_', "-"))
    } else {
        Cow::Borrowed(tag.trim())
    };
    let Ok(locale) = Locale::try_from_str(&normalized) else {
        return false;
    };
    matches!(locale.id.region.as_ref().map(|r| r.as_str()), Some("XA" | "XB"))
}

/// The natural direction of the language `tag` names, resolved via ICU4X
/// [`LocaleCanonicalizer`] and [`LocaleDirectionality`]. Anything that cannot
/// be parsed or placed in a right-to-left script resolves to [`Direction::Ltr`].
pub fn direction_for_tag(tag: &str) -> Direction {
    let normalized: Cow<'_, str> =
        if tag.contains('_') { Cow::Owned(tag.replace('_', "-")) } else { Cow::Borrowed(tag) };
    let Ok(mut locale) = Locale::try_from_str(&normalized) else {
        return Direction::Ltr;
    };
    CANONICALIZER.canonicalize(&mut locale);
    if DIRECTIONALITY.is_right_to_left(&locale.id) {
        Direction::Rtl
    } else {
        Direction::Ltr
    }
}

/// Returns the direction of the first strong directional character in `text`
/// according to UAX #9 rules P2 and P3 (skipping directional isolate segments
/// `LRI`/`RLI`/`FSI`..`PDI`), or `None` if `text` contains no strong
/// directional characters outside isolates.
pub fn first_strong_direction(text: &str) -> Option<Direction> {
    use unicode_bidi::{bidi_class, BidiClass};
    let mut isolate_depth: u32 = 0;
    for ch in text.chars() {
        match bidi_class(ch) {
            BidiClass::LRI | BidiClass::RLI | BidiClass::FSI => {
                isolate_depth = isolate_depth.saturating_add(1);
            }
            BidiClass::PDI => {
                isolate_depth = isolate_depth.saturating_sub(1);
            }
            BidiClass::L if isolate_depth == 0 => return Some(Direction::Ltr),
            BidiClass::R | BidiClass::AL if isolate_depth == 0 => return Some(Direction::Rtl),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_pseudo_locale() {
        for tag in ["en-XA", "ar-XB", "en_XA", "ar-xb", " en-XA "] {
            assert!(is_pseudo_locale(tag), "{tag:?} is a pseudo-locale");
        }
        for tag in ["en", "ar", "ja", "es-419", "en-US", "xa", "", "not a tag!"] {
            assert!(!is_pseudo_locale(tag), "{tag:?} is not a pseudo-locale");
        }
    }

    fn assert_direction(tags: &[&str], expected: Direction) {
        for tag in tags {
            assert_eq!(direction_for_tag(tag), expected, "direction of {tag:?}");
        }
    }

    #[test]
    fn test_rtl_languages_scripts_and_pseudo_locale() {
        assert_direction(
            &[
                "ar-XB", "az-Arab", "pa-Arab", "iw", "ji", "ckb", "dv", "ug", "ar-EG", "he_IL",
                "fa-IR", "ur", "ps", "sd", "yi", "nqo", "syr",
            ],
            Direction::Rtl,
        );
    }

    #[test]
    fn test_ltr_languages_scripts_and_pseudo_locale() {
        assert_direction(
            &["sd-Deva", "en", "en-US", "zh-Hant", "en-XA", "es-419", "ja", "ko", "ru", "hi"],
            Direction::Ltr,
        );
    }

    #[test]
    fn test_empty_and_malformed_tags_are_ltr() {
        assert_direction(
            &[
                "",
                "-",
                "_",
                "ar-",
                "-ar",
                "ar--EG",
                "a",
                "1ar",
                "abcd",
                "arabicarabic",
                "ar EG",
                " ar",
                "ar-EG!",
                "عربي",
                "ar-toolongsubtag",
                "x-ar",
                "i-klingon",
            ],
            Direction::Ltr,
        );
    }

    #[test]
    fn test_case_and_separators_do_not_matter() {
        assert_direction(
            &["AR", "Ar-eG", "HE_il", "fa_AF", "AZ-ARAB", "pa_arab_pk"],
            Direction::Rtl,
        );
        assert_direction(&["SD-deva", "EN_us", "PA-in"], Direction::Ltr);
    }

    #[test]
    fn test_region_can_change_the_likely_script() {
        assert_direction(&["pa-PK", "sd", "sd-PK", "ku-IQ", "az-IR", "uz-AF"], Direction::Rtl);
        assert_direction(&["pa", "pa-IN", "sd-IN", "ug-KZ", "ku", "mey-SN"], Direction::Ltr);
    }

    #[test]
    fn test_explicit_script_beats_region() {
        assert_direction(&["sd-Arab-IN", "ug-Arab-KZ"], Direction::Rtl);
        assert_direction(&["pa-Guru-PK", "ar-Latn-EG"], Direction::Ltr);
    }

    #[test]
    fn test_unknown_script_and_undetermined_language() {
        // `Zzzz` counts as no script; private-use `Qaaa` and bare `und` are LTR.
        assert_direction(&["ar-Zzzz", "he-Zzzz-IL", "und-Arab", "und-Hebr"], Direction::Rtl);
        assert_direction(&["ar-Qaaa", "en-Zzzz", "und", "und-Latn", "qaa"], Direction::Ltr);
    }

    #[test]
    fn test_variants_and_extensions_are_preserved() {
        assert_direction(
            &["ar-EG-u-nu-latn", "he-x-private", "sd-u-rg-inzzzz", "ar-1996"],
            Direction::Rtl,
        );
        assert_direction(&["yue-HK", "en-GB-oxendict", "de-CH-1996"], Direction::Ltr);
    }

    #[test]
    fn test_rtl_scripts_decide_rtl() {
        for script in [
            "Adlm", "Arab", "Armi", "Avst", "Chrs", "Cprt", "Elym", "Gara", "Hatr", "Hebr", "Hung",
            "Khar", "Lydi", "Mand", "Mani", "Mend", "Merc", "Mero", "Narb", "Nbat", "Nkoo", "Orkh",
            "Ougr", "Palm", "Phli", "Phlp", "Phnx", "Prti", "Rohg", "Samr", "Sarb", "Sidt", "Sogd",
            "Sogo", "Syrc", "Thaa", "Yezi",
        ] {
            assert_eq!(direction_for_tag(&format!("und-{script}")), Direction::Rtl, "{script}");
            assert_eq!(direction_for_tag(&format!("en-{script}")), Direction::Rtl, "{script}");
        }
        assert_direction(&["und-Latn", "ar-Cyrl", "he-Deva"], Direction::Ltr);
    }

    #[test]
    fn test_direction_strings_match_sys_dir() {
        assert_eq!(Direction::Ltr.as_str(), "ltr");
        assert_eq!(Direction::Rtl.as_str(), "rtl");
    }

    #[test]
    fn test_first_strong_direction_uax9() {
        assert_eq!(first_strong_direction(""), None);
        assert_eq!(first_strong_direction("123 !@# 😀"), None);
        assert_eq!(first_strong_direction("  123 Hello مرحبا"), Some(Direction::Ltr));
        assert_eq!(first_strong_direction("  123 مرحبا Hello"), Some(Direction::Rtl));
        assert_eq!(first_strong_direction("שלום world"), Some(Direction::Rtl));
        // Characters inside directional isolates (U+2066..U+2068 .. U+2069) are skipped per UAX #9
        // P2.
        assert_eq!(first_strong_direction("\u{2067}مرحبا\u{2069} Hello"), Some(Direction::Ltr));
        assert_eq!(first_strong_direction("\u{2066}Hello\u{2069} مرحبا"), Some(Direction::Rtl));
    }
}
