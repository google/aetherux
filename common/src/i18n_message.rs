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

//! Typed internationalized message AST shared across compile-time catalog
//! loaders (`compilers/i18n_catalog`), compilers (`compilers/jsx`,
//! `compilers/compose`), `server`, `client/web/ssr`, and `core`.
//!
//! At compile time, both i18next syntax (`{{name}}`, `{{- name}}`,
//! `{{v, number}}`, `{{v, currency(USD)}}`, `{{v, datetime}}`, `$t(key)`,
//! `_one`/`_other`/`_ordinal_*`/`_<context>` key suffixes) and inline ICU
//! MessageFormat 1 (`{name}`, `{v, number, ...}`, `{d, date, ...}`,
//! `{n, plural, offset:1 =0 {...} one {...} other {...}}`,
//! `{n, selectordinal, ...}`, `{x, select, ...}`, `#`, apostrophe escaping)
//! normalize to [`I18nMessage`].
//!
//! The AST is deliberately source-format neutral: it carries no i18next- or
//! ICU-specific syntax, so additional catalog loaders (for example ICU
//! MessageFormat 2 or Android `strings.xml`) can target it without changing
//! any runtime. Constructs the AST can't represent yet (MF2 declarations,
//! rich-text markup tags) are reported by the catalog loader as
//! `UnsupportedMessageSyntax` warnings rather than silently degraded.

use std::collections::{BTreeMap, BTreeSet};

use icu_locale::{Locale, LocaleCanonicalizer};
use icu_plurals::{PluralCategory, PluralOperands, PluralRules};
use serde::{Deserialize, Serialize};

use crate::number_format::{
    format_number_fallback, js_string_to_number, DateTimeFormatOptions, NumberFormatOptions,
};

/// Unicode First Strong Isolate (`U+2068`) wrapping interpolated message parameters (R5.2).
pub const FSI_CHAR: char = '\u{2068}';

/// Unicode Pop Directional Isolate (`U+2069`) closing an isolated message parameter (R5.2).
pub const PDI_CHAR: char = '\u{2069}';

fn is_zero_offset(offset: &f64) -> bool {
    *offset == 0.0
}

/// A compiled message AST consisting of a sequence of [`I18nToken`] nodes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct I18nMessage {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<I18nToken>,
}

/// A single node in an [`I18nMessage`] AST.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum I18nToken {
    /// Plain literal text span.
    Literal(String),
    /// Simple string/value interpolation (`{name}` or `{{name}}`).
    Arg(String),
    /// Locale-formatted number or date/time argument (`{v, number, ...}` or `{d, date, ...}`).
    FormattedArg(I18nFormattedArg),
    /// Cardinal plural (`{n, plural, ...}`), ordinal plural (`{n, selectordinal, ...}`),
    /// or gender/context selector (`{x, select, ...}`).
    Plural(I18nPlural),
    /// The `#` pound placeholder inside a cardinal or ordinal plural branch,
    /// formatted as `value - offset` in the active message locale.
    Pound(bool),
    /// Rich-text markup (`<b>terms</b>`, `<link>continue</link>`, `<br/>`).
    /// Plain-text formatting renders only the children (`<br/>` becomes a
    /// newline); [`format_message_rich`] also reports where each tag's text
    /// landed so a host can style it. Markup is never rendered as HTML.
    Tag(I18nTag),
}

/// A rich-text tag inside an [`I18nMessage`] (see [`I18nToken::Tag`]).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct I18nTag {
    /// Tag name as written in the catalog (`"b"`, `"link"`, `"0"`).
    pub name: String,
    /// Content between the opening and closing tag; empty for `<br/>`-style
    /// self-closing tags.
    #[serde(default, skip_serializing_if = "I18nMessage::is_empty")]
    pub children: I18nMessage,
}

/// Rich-text tag names a catalog message may use (allowlist v1). Numbered
/// i18next tags (`<0>`, `<1>`) are also accepted and are mapped by the
/// `<Trans components>` map like any other name.
pub const RICH_TEXT_TAGS: &[&str] = &["b", "strong", "i", "em", "code", "br", "link"];

/// Returns `true` if `name` is an allowed rich-text tag name.
pub fn is_allowed_rich_text_tag(name: &str) -> bool {
    RICH_TEXT_TAGS.contains(&name) || (!name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))
}

/// Tag names a message may use for line breaks, rendered as `"\n"`.
pub const LINE_BREAK_TAGS: &[&str] = &["br"];

/// A styled range produced by [`format_message_rich`]: the text of tag `tag`
/// occupies UTF-16 code units `[start, start + length)` of the formatted
/// string, matching `StyledRun.start_index` / `length` on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct I18nRichRun {
    /// Tag name (`"b"`, `"link"`).
    pub tag: String,
    /// UTF-16 start offset.
    pub start: usize,
    /// UTF-16 length.
    pub length: usize,
}

/// A formatted number or date/time placeholder inside an [`I18nMessage`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct I18nFormattedArg {
    /// Argument variable name.
    pub name: String,
    /// `"number"`, `"date"`, `"relativetime"` or `"list"`.
    pub kind: String,
    /// Preset or style specifier (e.g. `"decimal"`, `"integer"`, `"percent"`,
    /// `"compact"`, `"currency:USD"`, `"date"`, `"shortDate"`, `"longDate"`,
    /// `"full"`, `"shortTime"`, `"longTime"`, `"dateTime"`). For `relativetime` it
    /// is `<unit>[:<style>][:<numeric>]` (`"day"`, `"hour:short:auto"`); for `list`
    /// it is `[<type>][:<style>]` (`"conjunction"`, `"disjunction:short"`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
}

/// A plural, ordinal, or select switch inside an [`I18nMessage`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct I18nPlural {
    /// Selector variable name (e.g. `"count"`, `"gender"`, `"context"`).
    pub name: String,
    /// One of `"cardinal"`, `"ordinal"`, or `"select"`.
    pub kind: String,
    /// Optional numeric offset subtracted before plural category selection and `#` rendering.
    #[serde(default, skip_serializing_if = "is_zero_offset")]
    pub offset: f64,
    /// Map from branch selector (`"=0"`, `"=1"`, `"zero"`, `"one"`, `"two"`,
    /// `"few"`, `"many"`, `"other"`, or custom select value) to its sub-message.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, I18nMessage>,
}

impl I18nMessage {
    /// Creates an [`I18nMessage`] from a vector of tokens.
    pub fn new(tokens: Vec<I18nToken>) -> Self {
        Self { tokens }
    }

    /// Creates an [`I18nMessage`] containing a single literal text token (or empty if `text` is
    /// empty).
    pub fn literal(text: impl Into<String>) -> Self {
        let s = text.into();
        if s.is_empty() {
            Self { tokens: Vec::new() }
        } else {
            Self { tokens: vec![I18nToken::Literal(s)] }
        }
    }

    /// Returns `true` if the message has no tokens.
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Appends literal text, coalescing with a trailing [`I18nToken::Literal`] when present.
    pub fn push_literal(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(I18nToken::Literal(existing)) = self.tokens.last_mut() {
            existing.push_str(text);
        } else {
            self.tokens.push(I18nToken::Literal(text.to_string()));
        }
    }

    /// Appends another [`I18nMessage`]'s tokens into `self`, coalescing adjacent literals.
    pub fn append_message(&mut self, other: &I18nMessage) {
        for token in &other.tokens {
            match token {
                I18nToken::Literal(s) => self.push_literal(s),
                other_tok => self.tokens.push(other_tok.clone()),
            }
        }
    }

    /// Returns the sorted set of all argument names referenced anywhere in this message
    /// (including selector variables and nested plural/select branches).
    pub fn placeholder_names(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        self.collect_placeholder_names(&mut set);
        set
    }

    fn collect_placeholder_names(&self, out: &mut BTreeSet<String>) {
        for token in &self.tokens {
            match token {
                I18nToken::Literal(_) | I18nToken::Pound(_) => {}
                I18nToken::Arg(name) => {
                    out.insert(name.clone());
                }
                I18nToken::FormattedArg(f) => {
                    out.insert(f.name.clone());
                }
                I18nToken::Plural(p) => {
                    out.insert(p.name.clone());
                    for branch in p.branches.values() {
                        branch.collect_placeholder_names(out);
                    }
                }
                I18nToken::Tag(t) => t.children.collect_placeholder_names(out),
            }
        }
    }

    /// Returns unique argument names in order of first appearance.
    ///
    /// For plural/select tokens, branches are visited in a canonical order
    /// (`=0`, `=1`, ..., `zero`, `one`, `two`, `few`, `many`, `other`, then
    /// lexicographical) so positional argument mapping in Kotlin
    /// `stringResource` is deterministic.
    pub fn placeholder_names_in_order(&self) -> Vec<String> {
        let mut list = Vec::new();
        let mut seen = BTreeSet::new();
        self.collect_placeholder_names_ordered(&mut list, &mut seen);
        list
    }

    fn collect_placeholder_names_ordered(
        &self,
        list: &mut Vec<String>,
        seen: &mut BTreeSet<String>,
    ) {
        for token in &self.tokens {
            match token {
                I18nToken::Literal(_) | I18nToken::Pound(_) => {}
                I18nToken::Arg(name) => {
                    if seen.insert(name.clone()) {
                        list.push(name.clone());
                    }
                }
                I18nToken::FormattedArg(f) => {
                    if seen.insert(f.name.clone()) {
                        list.push(f.name.clone());
                    }
                }
                I18nToken::Plural(p) => {
                    if seen.insert(p.name.clone()) {
                        list.push(p.name.clone());
                    }
                    // Visit standard CLDR categories in canonical order first, then any remaining
                    // keys.
                    const CANONICAL_ORDER: &[&str] =
                        &["=0", "=1", "=2", "zero", "one", "two", "few", "many", "other"];
                    for &cat in CANONICAL_ORDER {
                        if let Some(branch) = p.branches.get(cat) {
                            branch.collect_placeholder_names_ordered(list, seen);
                        }
                    }
                    for (k, branch) in &p.branches {
                        if !CANONICAL_ORDER.contains(&k.as_str()) {
                            branch.collect_placeholder_names_ordered(list, seen);
                        }
                    }
                }
                I18nToken::Tag(t) => t.children.collect_placeholder_names_ordered(list, seen),
            }
        }
    }

    /// Returns the selector variable name of the first cardinal or ordinal
    /// plural token in this message, if any.
    pub fn plural_var_name(&self) -> Option<&str> {
        for token in &self.tokens {
            if let I18nToken::Plural(p) = token {
                if p.kind == "cardinal" || p.kind == "ordinal" {
                    return Some(p.name.as_str());
                }
                for branch in p.branches.values() {
                    if let Some(inner) = branch.plural_var_name() {
                        return Some(inner);
                    }
                }
            }
            if let I18nToken::Tag(t) = token {
                if let Some(inner) = t.children.plural_var_name() {
                    return Some(inner);
                }
            }
        }
        None
    }

    /// Returns `true` if this message (or any nested branch) contains an
    /// [`I18nToken::Tag`].
    pub fn has_tags(&self) -> bool {
        self.tokens.iter().any(|token| match token {
            I18nToken::Tag(_) => true,
            I18nToken::Plural(p) => p.branches.values().any(I18nMessage::has_tags),
            _ => false,
        })
    }

    /// Collects every tag name used in this message (including nested branches).
    pub fn tag_names(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        self.collect_tag_names(&mut set);
        set
    }

    fn collect_tag_names(&self, out: &mut BTreeSet<String>) {
        for token in &self.tokens {
            match token {
                I18nToken::Tag(t) => {
                    out.insert(t.name.clone());
                    t.children.collect_tag_names(out);
                }
                I18nToken::Plural(p) => {
                    for branch in p.branches.values() {
                        branch.collect_tag_names(out);
                    }
                }
                _ => {}
            }
        }
    }

    /// Returns `true` if this message (or any nested branch) contains a
    /// [`I18nToken::FormattedArg`] or [`I18nToken::Pound`] that uses host
    /// number/date formatting.
    pub fn has_formatted_args(&self) -> bool {
        for token in &self.tokens {
            match token {
                I18nToken::FormattedArg(_) | I18nToken::Pound(_) => return true,
                I18nToken::Plural(p) => {
                    if p.branches.values().any(I18nMessage::has_formatted_args) {
                        return true;
                    }
                }
                I18nToken::Tag(t) => {
                    if t.children.has_formatted_args() {
                        return true;
                    }
                }
                I18nToken::Literal(_) | I18nToken::Arg(_) => {}
            }
        }
        false
    }
}

/// Pluggable number and date/time formatter used when walking an [`I18nMessage`].
///
/// In `core`, this delegates to the host `AetherLocaleFormatter` with `locale`
/// defaulting to `sys.locale` (Decision 11: numbers and dates inside messages
/// format in the message's locale). In `client/web/ssr` and unit tests,
/// [`FallbackI18nValueFormatter`] provides deterministic `en-US` fallback formatting.
pub trait I18nValueFormatter {
    /// Formats `value` as a number using `preset` (e.g. `"decimal"`, `"integer"`,
    /// `"percent"`, `"compact"`, `"currency:USD"`) in `locale`.
    fn format_number(&self, value: f64, preset: &str, locale: &str) -> String;

    /// Formats `value` (epoch milliseconds or ISO-8601 string) as a date/time
    /// using `preset` (e.g. `"date"`, `"shortDate"`, `"longDate"`, `"full"`,
    /// `"shortTime"`, `"longTime"`, `"dateTime"`) in `locale`.
    fn format_date(&self, value: &str, preset: &str, locale: &str) -> String;

    /// Formats `value` as a relative time. `preset` is `<unit>[:<style>][:<numeric>]`
    /// (e.g. `"day"`, `"hour:short"`, `"day:long:auto"`), as produced by the catalog
    /// loader for i18next `{{v, relativetime(day)}}`.
    fn format_relative_time(&self, value: f64, preset: &str, locale: &str) -> String {
        let (unit, opts) = split_relative_time_preset(preset, locale);
        crate::relative_list_format::format_relative_time_fallback(value, &unit, &opts)
    }

    /// Formats `items` as a locale list. `preset` is `[<type>][:<style>]` (e.g.
    /// `"conjunction"`, `"disjunction:short"`), as produced by the catalog loader for
    /// i18next `{{v, list}}`.
    fn format_list(&self, items: &[String], preset: &str, locale: &str) -> String {
        let opts = list_preset_options(preset, locale);
        crate::relative_list_format::format_list_fallback(items, &opts)
    }
}

/// Splits a message `relativetime` preset (`<unit>[:<style>][:<numeric>]`) into the
/// unit and [`RelativeTimeFormatOptions`](crate::relative_list_format::RelativeTimeFormatOptions)
/// for `locale`. The unit defaults to `"day"`, matching i18next.
pub fn split_relative_time_preset(
    preset: &str,
    locale: &str,
) -> (String, crate::relative_list_format::RelativeTimeFormatOptions) {
    let trimmed = preset.trim();
    let (unit, rest) = match trimmed.split_once(':') {
        Some((u, r)) => (u.trim(), r),
        None => (trimmed, ""),
    };
    let mut opts = crate::relative_list_format::RelativeTimeFormatOptions::from_preset(rest);
    let loc = locale.trim();
    if opts.locale.is_none() && !loc.is_empty() {
        opts.locale = Some(loc.to_string());
    }
    let unit = if unit.is_empty() { "day" } else { unit };
    (unit.to_string(), opts)
}

/// Expands a message `list` preset (`[<type>][:<style>]`) into
/// [`ListFormatOptions`](crate::relative_list_format::ListFormatOptions) for `locale`.
pub fn list_preset_options(
    preset: &str,
    locale: &str,
) -> crate::relative_list_format::ListFormatOptions {
    let mut opts = crate::relative_list_format::ListFormatOptions::from_preset(preset);
    let loc = locale.trim();
    if opts.locale.is_none() && !loc.is_empty() {
        opts.locale = Some(loc.to_string());
    }
    opts
}

/// Deterministic pure-Rust `en-US` fallback formatter for [`I18nMessage`] evaluation
/// in SSR and headless tests where no platform `AetherLocaleFormatter` is registered.
#[derive(Debug, Clone, Copy, Default)]
pub struct FallbackI18nValueFormatter;

impl I18nValueFormatter for FallbackI18nValueFormatter {
    fn format_number(&self, value: f64, preset: &str, locale: &str) -> String {
        let mut opts = if preset.trim().is_empty() {
            NumberFormatOptions::default()
        } else {
            NumberFormatOptions::from_preset(preset)
        };
        if opts.locale.is_none() && !locale.trim().is_empty() {
            opts.locale = Some(locale.trim().to_string());
        }
        format_number_fallback(value, &opts)
    }

    fn format_date(&self, value: &str, preset: &str, _locale: &str) -> String {
        let trimmed = value.trim();
        if let Ok(ms) = trimmed.parse::<i64>() {
            return format_epoch_ms_fallback(ms, preset);
        }
        if let Ok(f) = trimmed.parse::<f64>() {
            if f.is_finite() && f.abs() < 8.64e15 {
                return format_epoch_ms_fallback(f as i64, preset);
            }
        }
        if let Some(ms) = parse_iso8601_to_epoch_ms(trimmed) {
            return format_epoch_ms_fallback(ms, preset);
        }
        trimmed.to_string()
    }
}

/// Converts a proleptic Gregorian civil date to days since 1970-01-01
/// (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses a minimal ISO-8601 subset (`YYYY-MM-DD[THH:MM[:SS[.fff]]][Z|±HH:MM]`)
/// into epoch milliseconds. Values without an offset are treated as UTC, matching
/// the fallback formatter's UTC rendering.
fn parse_iso8601_to_epoch_ms(s: &str) -> Option<i64> {
    fn num(s: &str) -> Option<i64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    let (date_part, time_part) = match s.find(['T', 't', ' ']) {
        Some(idx) => (&s[..idx], Some(&s[idx + 1..])),
        None => (s, None),
    };
    let mut date_it = date_part.split('-');
    let year_s = date_it.next()?;
    if year_s.len() != 4 {
        return None;
    }
    let year = num(year_s)?;
    let month = num(date_it.next()?)?;
    let day = num(date_it.next()?)?;
    if date_it.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * 86_400_000;
    let Some(time) = time_part else {
        return Some(ms);
    };
    let (clock, offset_ms) = if let Some(stripped) = time.strip_suffix(['Z', 'z']) {
        (stripped, 0i64)
    } else if let Some(idx) = time.rfind(['+', '-']) {
        let (clock, off) = time.split_at(idx);
        let sign = if off.starts_with('-') { -1 } else { 1 };
        let off = &off[1..];
        let (oh, om) = match off.split_once(':') {
            Some((h, m)) => (num(h)?, num(m)?),
            None if off.len() == 4 && off.bytes().all(|b| b.is_ascii_digit()) => {
                (num(&off[..2])?, num(&off[2..])?)
            }
            None => (num(off)?, 0),
        };
        if oh > 23 || om > 59 {
            return None;
        }
        (clock, sign * (oh * 3_600_000 + om * 60_000))
    } else {
        (time, 0)
    };
    let (hms, frac) = match clock.split_once('.') {
        Some((hms, frac)) => (hms, Some(frac)),
        None => (clock, None),
    };
    let mut hms_it = hms.split(':');
    let hours = num(hms_it.next()?)?;
    let minutes = num(hms_it.next()?)?;
    let seconds = match hms_it.next() {
        Some(sec) => num(sec)?,
        None => 0,
    };
    if hms_it.next().is_some() || hours > 24 || minutes > 59 || seconds > 60 {
        return None;
    }
    let millis = match frac {
        Some(f) => {
            let digits: String = f.chars().take(3).collect();
            num(&digits)? * 10i64.pow(3 - digits.len() as u32)
        }
        None => 0,
    };
    ms += hours * 3_600_000 + minutes * 60_000 + seconds * 1000 + millis;
    Some(ms - offset_ms)
}

fn format_epoch_ms_fallback(ts_millis: i64, preset: &str) -> String {
    let mut opts = DateTimeFormatOptions::from_preset(preset);
    // Message presets only populate `preset`; translate them into `date_style`/`time_style`
    // so the fallback honors `{t, time, short}`, `{d, date, long}`, etc.
    let mut long_time = false;
    let mut weekday = false;
    let mut iso = false;
    if opts.date_style.is_none() && opts.time_style.is_none() {
        let (ds, ts): (Option<&str>, Option<&str>) = match opts.preset.as_deref().unwrap_or("") {
            "short" | "shortDate" | "short_date" => (Some("short"), None),
            "long" | "longDate" | "long_date" => (Some("long"), None),
            "full" => {
                weekday = true;
                (Some("long"), None)
            }
            "time" | "shortTime" | "short_time" => (None, Some("short")),
            "longTime" | "long_time" => {
                long_time = true;
                (None, Some("medium"))
            }
            "dateTime" | "datetime" | "shortDateTime" | "short_datetime" => {
                (Some("medium"), Some("short"))
            }
            "longDateTime" | "long_datetime" => (Some("long"), Some("short")),
            "iso" => {
                iso = true;
                (None, None)
            }
            // `date`, `medium`, `relative*` and unknown presets render as a medium date.
            _ => (Some("medium"), None),
        };
        opts.date_style = ds.map(str::to_string);
        opts.time_style = ts.map(str::to_string);
    }
    let secs = ts_millis.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem_secs = secs.rem_euclid(86_400);
    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    if iso {
        let millis = ts_millis.rem_euclid(1000);
        return format!(
            "{year:04}-{m:02}-{d:02}T{hours:02}:{minutes:02}:{seconds:02}.{millis:03}Z"
        );
    }
    const WEEKDAYS: [&str; 7] =
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let weekday_name = WEEKDAYS[(days + 4).rem_euclid(7) as usize];

    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const SHORT_MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let m_idx = (m.clamp(1, 12) - 1) as usize;
    let (h12, ampm) = match hours {
        0 => (12, "AM"),
        1..=11 => (hours, "AM"),
        12 => (12, "PM"),
        _ => (hours - 12, "PM"),
    };
    let time_12h = if long_time {
        format!("{h12}:{minutes:02}:{seconds:02} {ampm}")
    } else {
        format!("{h12}:{minutes:02} {ampm}")
    };

    if let Some(ds) = opts.date_style.as_deref() {
        let date_part = match ds {
            "short" => format!("{m}/{d}/{year}"),
            "full" => format!("{weekday_name}, {} {d}, {year}", MONTHS[m_idx]),
            "long" if weekday => format!("{weekday_name}, {} {d}, {year}", MONTHS[m_idx]),
            "long" => format!("{} {d}, {year}", MONTHS[m_idx]),
            _ => format!("{} {d}, {year}", SHORT_MONTHS[m_idx]),
        };
        if opts.time_style.is_some() {
            return format!("{date_part}, {time_12h}");
        }
        return date_part;
    }
    if opts.time_style.is_some() {
        return time_12h;
    }
    format!("{} {d}, {year}", SHORT_MONTHS[m_idx])
}

/// Converts an `f64` into [`PluralOperands`], preserving visible fractional digits
/// so non-integer numbers (such as `1.5`) select the proper CLDR category (`other`
/// in English, Polish, and Russian) identically to JavaScript `Intl.PluralRules`.
pub fn f64_to_plural_operands(value: f64) -> PluralOperands {
    if !value.is_finite() {
        return PluralOperands::from(0u64);
    }
    let abs = value.abs();
    if abs.fract() == 0.0 && abs < 1e18 {
        return PluralOperands::from(abs as u64);
    }
    let formatted = format!("{abs:.6}");
    if let Some((int_part, dec_part)) = formatted.split_once('.') {
        let dec_trimmed = dec_part.trim_end_matches('0');
        if dec_trimmed.is_empty() {
            return PluralOperands::from(int_part.parse::<u64>().unwrap_or(0));
        }
        let clean = format!("{int_part}.{dec_trimmed}");
        if let Ok(ops) = clean.parse::<PluralOperands>() {
            return ops;
        }
    }
    PluralOperands::from(abs as u64)
}

/// Selects the CLDR plural category (`"zero"`, `"one"`, `"two"`, `"few"`,
/// `"many"`, or `"other"`) for `value` in `locale_tag` using `icu_plurals` v2.
pub fn select_plural_category(locale_tag: &str, value: f64, ordinal: bool) -> &'static str {
    let norm = locale_tag.trim().replace('_', "-");
    let effective_tag = if norm.eq_ignore_ascii_case("en-XA") {
        "en"
    } else if norm.eq_ignore_ascii_case("ar-XB") {
        "ar"
    } else if norm.is_empty() {
        "en"
    } else {
        norm.as_str()
    };

    let mut locale: Locale =
        effective_tag.parse().or_else(|_| "en".parse()).unwrap_or(Locale::UNKNOWN);
    let canonicalizer = LocaleCanonicalizer::new_extended();
    let _ = canonicalizer.canonicalize(&mut locale);

    let operands = f64_to_plural_operands(value);
    let cat = if ordinal {
        PluralRules::try_new_ordinal((&locale).into())
            .map(|rules| rules.category_for(operands))
            .unwrap_or(PluralCategory::Other)
    } else {
        PluralRules::try_new_cardinal((&locale).into())
            .map(|rules| rules.category_for(operands))
            .unwrap_or(PluralCategory::Other)
    };

    match cat {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

/// Normalizes an i18next namespace key (`common:button.save` -> `common.button.save`,
/// `translation:button.save` -> `button.save`).
pub fn normalize_message_key(raw: &str) -> String {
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

/// Evaluates a compiled [`I18nMessage`] AST into a plain string for `locale` and `params`.
///
/// Follows R5.2 and Decision 11:
/// - Returns plain text, never HTML.
/// - Interpolated parameters ([`I18nToken::Arg`] and [`I18nToken::FormattedArg`]) are wrapped in
///   Unicode `FSI` (`\u{2068}`) … `PDI` (`\u{2069}`) when the message sequence contains more than
///   one token (matching Project Fluent's `useIsolating` default), unless `params` sets
///   `"useIsolating"` (or legacy `"isolateBidi"`) to `"false"`. Single-token plural/select branches
///   inherit isolation from the enclosing message.
/// - Missing parameters render as `{name}`.
/// - Numbers and dates inside messages format in `locale` (`sys.locale`).
/// - `#` ([`I18nToken::Pound`]) inside a plural branch formats `count - offset` as a decimal number
///   in `locale`.
pub fn format_message(
    msg: &I18nMessage,
    params: &BTreeMap<String, String>,
    locale: &str,
    formatter: &dyn I18nValueFormatter,
) -> String {
    let opted_out = |name: &str| matches!(params.get(name).map(|s| s.trim()), Some("false" | "0"));
    let use_isolating = !opted_out("useIsolating") && !opted_out("isolateBidi");
    let mut out = String::new();
    format_message_inner(
        msg,
        params,
        locale,
        formatter,
        None,
        use_isolating,
        false,
        &mut out,
        &mut None,
    );
    out
}

/// Like [`format_message`], but also returns the UTF-16 range each
/// [`I18nToken::Tag`]'s content occupies in the result (outermost tags first
/// when nested), for hosts that render rich text from typed runs.
pub fn format_message_rich(
    msg: &I18nMessage,
    params: &BTreeMap<String, String>,
    locale: &str,
    formatter: &dyn I18nValueFormatter,
) -> (String, Vec<I18nRichRun>) {
    let opted_out = |name: &str| matches!(params.get(name).map(|s| s.trim()), Some("false" | "0"));
    let use_isolating = !opted_out("useIsolating") && !opted_out("isolateBidi");
    let mut out = String::new();
    let mut runs = Some(Vec::new());
    format_message_inner(
        msg,
        params,
        locale,
        formatter,
        None,
        use_isolating,
        false,
        &mut out,
        &mut runs,
    );
    (out, runs.unwrap_or_default())
}

/// Pushes `val` into `out`, wrapped in FSI/PDI when `isolate` is set and `val` is non-empty.
fn push_placeable(out: &mut String, val: &str, isolate: bool) {
    if isolate && !val.is_empty() {
        out.push(FSI_CHAR);
        out.push_str(val);
        out.push(PDI_CHAR);
    } else {
        out.push_str(val);
    }
}

/// Pushes the `{name}` marker emitted for a missing parameter (matching the web
/// runtime and i18next's `skipOnVariables` behavior).
fn push_missing_param(out: &mut String, name: &str) {
    out.push('{');
    out.push_str(name);
    out.push('}');
}

#[allow(clippy::too_many_arguments)]
fn format_message_inner(
    msg: &I18nMessage,
    params: &BTreeMap<String, String>,
    locale: &str,
    formatter: &dyn I18nValueFormatter,
    active_plural_value: Option<f64>,
    use_isolating: bool,
    parent_isolating: bool,
    out: &mut String,
    runs: &mut Option<Vec<I18nRichRun>>,
) {
    // A single-token plural/select branch still sits inside surrounding text of the
    // outer message, so isolation is inherited from the enclosing sequence.
    let isolate_placeables = use_isolating && (msg.tokens.len() > 1 || parent_isolating);
    let eff_locale = if locale.trim().is_empty() { "en" } else { locale.trim() };

    for token in &msg.tokens {
        match token {
            I18nToken::Literal(text) => {
                out.push_str(text);
            }
            I18nToken::Tag(tag) => {
                if tag.children.is_empty() && LINE_BREAK_TAGS.contains(&tag.name.as_str()) {
                    out.push('\n');
                    continue;
                }
                let start = runs.as_ref().map(|_| out.encode_utf16().count());
                let run_index = runs.as_ref().map(Vec::len);
                format_message_inner(
                    &tag.children,
                    params,
                    eff_locale,
                    formatter,
                    active_plural_value,
                    use_isolating,
                    isolate_placeables,
                    out,
                    runs,
                );
                if let (Some(list), Some(start), Some(idx)) = (runs.as_mut(), start, run_index) {
                    let end = out.encode_utf16().count();
                    if end > start {
                        let run = I18nRichRun { tag: tag.name.clone(), start, length: end - start };
                        list.insert(idx.min(list.len()), run);
                    }
                }
            }
            I18nToken::Arg(name) => match params.get(name) {
                Some(val) => push_placeable(out, val, isolate_placeables),
                None => push_missing_param(out, name),
            },
            I18nToken::FormattedArg(f) => {
                let Some(raw_val) = params.get(&f.name).map(String::as_str) else {
                    push_missing_param(out, &f.name);
                    continue;
                };
                let formatted = if f.kind == "date" {
                    let preset = if f.preset.is_empty() { "date" } else { f.preset.as_str() };
                    formatter.format_date(raw_val, preset, eff_locale)
                } else if f.kind == "list" {
                    let items = crate::relative_list_format::list_items_from_json(
                        &serde_json::Value::String(raw_val.to_string()),
                    );
                    formatter.format_list(&items, &f.preset, eff_locale)
                } else if f.kind == "relativetime" {
                    let num = js_string_to_number(raw_val);
                    let num = if raw_val.trim().is_empty() || num.is_nan() { 0.0 } else { num };
                    formatter.format_relative_time(num, &f.preset, eff_locale)
                } else {
                    let num = if raw_val.trim().is_empty() {
                        0.0
                    } else {
                        let parsed = js_string_to_number(raw_val);
                        if parsed.is_nan() {
                            0.0
                        } else {
                            parsed
                        }
                    };
                    let preset = if f.preset.is_empty() { "decimal" } else { f.preset.as_str() };
                    formatter.format_number(num, preset, eff_locale)
                };
                push_placeable(out, &formatted, isolate_placeables);
            }
            I18nToken::Plural(p) => {
                if p.kind == "select" {
                    let raw_sel = params.get(&p.name).map(String::as_str).unwrap_or("");
                    let branch = if !raw_sel.is_empty() {
                        p.branches.get(raw_sel).or_else(|| p.branches.get("other"))
                    } else {
                        p.branches.get("other")
                    };
                    if let Some(branch_msg) = branch {
                        format_message_inner(
                            branch_msg,
                            params,
                            eff_locale,
                            formatter,
                            active_plural_value,
                            use_isolating,
                            isolate_placeables,
                            out,
                            runs,
                        );
                    }
                } else {
                    let raw_num = params.get(&p.name).map(String::as_str).unwrap_or("0");
                    let n = if raw_num.trim().is_empty() {
                        0.0
                    } else {
                        let parsed = js_string_to_number(raw_num);
                        if parsed.is_nan() {
                            0.0
                        } else {
                            parsed
                        }
                    };

                    // 1. Exact value match (`=0`, `=1`, ...) is checked against the un-offset value
                    //    `n`.
                    let exact_branch =
                        if n.is_finite() && n.fract() == 0.0 && n.abs() < (i64::MAX as f64) {
                            let exact_int = if n == 0.0 { 0i64 } else { n as i64 };
                            let exact_key = format!("={exact_int}");
                            p.branches.get(&exact_key)
                        } else {
                            None
                        };

                    let adjusted = n - p.offset;
                    let branch = exact_branch.or_else(|| {
                        let cat = select_plural_category(eff_locale, adjusted, p.kind == "ordinal");
                        p.branches.get(cat).or_else(|| p.branches.get("other"))
                    });

                    if let Some(branch_msg) = branch {
                        format_message_inner(
                            branch_msg,
                            params,
                            eff_locale,
                            formatter,
                            Some(adjusted),
                            use_isolating,
                            isolate_placeables,
                            out,
                            runs,
                        );
                    }
                }
            }
            I18nToken::Pound(_) => {
                if let Some(plural_val) = active_plural_value {
                    let formatted = formatter.format_number(plural_val, "decimal", eff_locale);
                    out.push_str(&formatted);
                } else {
                    out.push('#');
                }
            }
        }
    }
}

/// Resolves `key` in `messages` (handling `ns:key` normalization, `ordinal: true`
/// `$ordinal` lookup, `context` suffix fallback, and `defaultValue` fallback)
/// and formats the resolved [`I18nMessage`].
pub fn resolve_and_format_message(
    messages: &BTreeMap<String, I18nMessage>,
    key: &str,
    params: &BTreeMap<String, String>,
    locale: &str,
    formatter: &dyn I18nValueFormatter,
) -> String {
    match resolve_message(messages, key, params) {
        Ok(msg) => format_message(msg, params, locale, formatter),
        Err(fallback) => fallback,
    }
}

/// Like [`resolve_and_format_message`], but also returns the rich-text runs of
/// the resolved message (see [`format_message_rich`]). Fallback text has no runs.
pub fn resolve_and_format_message_rich(
    messages: &BTreeMap<String, I18nMessage>,
    key: &str,
    params: &BTreeMap<String, String>,
    locale: &str,
    formatter: &dyn I18nValueFormatter,
) -> (String, Vec<I18nRichRun>) {
    match resolve_message(messages, key, params) {
        Ok(msg) => format_message_rich(msg, params, locale, formatter),
        Err(fallback) => (fallback, Vec::new()),
    }
}

/// Serializes rich-text runs as the compact JSON array the CEL function
/// `formatMessageRuns` returns: `[{"tag":"b","start":9,"length":5}]`.
pub fn rich_runs_to_json(runs: &[I18nRichRun]) -> String {
    serde_json::to_string(runs).unwrap_or_else(|_| "[]".to_string())
}

/// Finds the message `formatMessage(key, params)` would format, or the
/// fallback text (`defaultValue`, else the key) when there is none.
fn resolve_message<'m>(
    messages: &'m BTreeMap<String, I18nMessage>,
    key: &str,
    params: &BTreeMap<String, String>,
) -> Result<&'m I18nMessage, String> {
    let mut effective_key = normalize_message_key(key);
    // An explicit `ns:` prefix in the key wins over the `ns` option (i18next semantics).
    let key_has_ns = key.contains(':');
    if let Some(ns) = params
        .get("ns")
        .map(|s| s.trim())
        .filter(|s| !key_has_ns && !s.is_empty() && *s != "translation")
    {
        let prefix = format!("{ns}.");
        if !effective_key.starts_with(&prefix) {
            effective_key = format!("{ns}.{effective_key}");
        }
    }

    let is_ordinal = matches!(params.get("ordinal").map(|s| s.trim()), Some("true" | "1"));

    // 1. If `ordinal: true`, prefer `{key}$ordinal` when present.
    if is_ordinal {
        let ord_key = format!("{effective_key}$ordinal");
        if let Some(msg) = messages.get(&ord_key) {
            return Ok(msg);
        }
    }

    // 2. If `context` is provided and `{key}_{context}` exists as a standalone entry,
    // prefer `{key}` when it was already compiled into a `{context, select, ...}` AST,
    // or `{key}_{context}` otherwise.
    if let Some(ctx) = params.get("context").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if let Some(msg) = messages.get(&effective_key) {
            let is_context_select = msg.tokens.iter().any(
                |t| matches!(t, I18nToken::Plural(p) if p.kind == "select" && p.name == "context"),
            );
            if is_context_select {
                return Ok(msg);
            }
        }
        let ctx_key = format!("{effective_key}_{ctx}");
        if let Some(msg) = messages.get(&ctx_key) {
            return Ok(msg);
        }
    }

    // 3. Direct lookup of `effective_key` (or raw `key`).
    if let Some(msg) = messages.get(&effective_key).or_else(|| messages.get(key)) {
        return Ok(msg);
    }

    // 4. Fallback for dynamic template-literal keys absent from the catalog:
    // return `defaultValue` / `_default` if supplied, else the key itself (R5.2).
    if let Some(def_val) =
        params.get("defaultValue").or_else(|| params.get("_default")).filter(|s| !s.is_empty())
    {
        return Err(def_val.clone());
    }

    Err(key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params_from(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|&(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn coalesce_literals_and_collect_placeholders() {
        let mut msg = I18nMessage::default();
        msg.push_literal("Hello ");
        msg.push_literal("world, ");
        msg.tokens.push(I18nToken::Arg("name".to_string()));
        msg.push_literal("!");
        assert_eq!(
            msg.tokens,
            vec![
                I18nToken::Literal("Hello world, ".to_string()),
                I18nToken::Arg("name".to_string()),
                I18nToken::Literal("!".to_string()),
            ]
        );
        assert_eq!(msg.placeholder_names_in_order(), vec!["name".to_string()]);
        assert!(!msg.has_formatted_args());
    }

    #[test]
    fn plural_var_and_formatted_arg_detection() {
        let mut branches = BTreeMap::new();
        branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" item for ".to_string()),
                I18nToken::Arg("user".to_string()),
            ]),
        );
        branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" items for ".to_string()),
                I18nToken::Arg("user".to_string()),
                I18nToken::Literal(" (".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "total".to_string(),
                    kind: "number".to_string(),
                    preset: "currency:USD".to_string(),
                }),
                I18nToken::Literal(")".to_string()),
            ]),
        );
        let msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 0.0,
            branches,
        })]);

        assert_eq!(msg.plural_var_name(), Some("count"));
        assert_eq!(
            msg.placeholder_names_in_order(),
            vec!["count".to_string(), "user".to_string(), "total".to_string()]
        );
        assert!(msg.has_formatted_args());
    }

    #[test]
    fn fsi_pdi_isolation_wraps_interpolated_args_in_multi_token_messages() {
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Welcome, ".to_string()),
            I18nToken::Arg("name".to_string()),
            I18nToken::Literal("!".to_string()),
        ]);
        let rendered = format_message(
            &msg,
            &params_from(&[("name", "إيان")]),
            "en",
            &FallbackI18nValueFormatter,
        );
        assert_eq!(rendered, "Welcome, \u{2068}إيان\u{2069}!");

        // Single-token message `{name}` has no surrounding text, so no FSI/PDI wrapping is needed.
        let single = I18nMessage::new(vec![I18nToken::Arg("name".to_string())]);
        let rendered_single = format_message(
            &single,
            &params_from(&[("name", "إيان")]),
            "en",
            &FallbackI18nValueFormatter,
        );
        assert_eq!(rendered_single, "إيان");
    }

    #[test]
    fn arabic_six_category_cardinal_plurals_and_exact_zero() {
        let mut branches = BTreeMap::new();
        branches.insert("=0".to_string(), I18nMessage::literal("لا توجد رسائل"));
        branches.insert("zero".to_string(), I18nMessage::literal("صفر رسائل"));
        branches.insert("one".to_string(), I18nMessage::literal("رسالة واحدة"));
        branches.insert("two".to_string(), I18nMessage::literal("رسالتان"));
        branches.insert(
            "few".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" رسائل".to_string()),
            ]),
        );
        branches.insert(
            "many".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" رسالة".to_string()),
            ]),
        );
        branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" من الرسائل".to_string()),
            ]),
        );
        let msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 0.0,
            branches,
        })]);

        let eval = |n: &str| {
            format_message(&msg, &params_from(&[("count", n)]), "ar", &FallbackI18nValueFormatter)
        };
        // Exact `=0` takes precedence over CLDR `zero`.
        assert_eq!(eval("0"), "لا توجد رسائل");
        assert_eq!(eval("1"), "رسالة واحدة");
        assert_eq!(eval("2"), "رسالتان");
        assert_eq!(eval("3"), "3 رسائل");
        assert_eq!(eval("10"), "10 رسائل");
        assert_eq!(eval("11"), "11 رسالة");
        assert_eq!(eval("99"), "99 رسالة");
        assert_eq!(eval("100"), "100 من الرسائل");
    }

    #[test]
    fn russian_and_polish_cardinal_plurals() {
        let mut ru_branches = BTreeMap::new();
        ru_branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal(" файл".to_string())]),
        );
        ru_branches.insert(
            "few".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" файла".to_string()),
            ]),
        );
        ru_branches.insert(
            "many".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" файлов".to_string()),
            ]),
        );
        ru_branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" файла".to_string()),
            ]),
        );
        let ru_msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 0.0,
            branches: ru_branches,
        })]);

        let eval_ru = |n: &str| {
            format_message(
                &ru_msg,
                &params_from(&[("count", n)]),
                "ru",
                &FallbackI18nValueFormatter,
            )
        };
        assert_eq!(eval_ru("0"), "0 файлов");
        assert_eq!(eval_ru("1"), "1 файл");
        assert_eq!(eval_ru("2"), "2 файла");
        assert_eq!(eval_ru("4"), "4 файла");
        assert_eq!(eval_ru("5"), "5 файлов");
        assert_eq!(eval_ru("11"), "11 файлов");
        assert_eq!(eval_ru("21"), "21 файл");
        assert_eq!(eval_ru("22"), "22 файла");
        assert_eq!(eval_ru("25"), "25 файлов");
        assert_eq!(eval_ru("1.5"), "1.5 файла");

        // Polish: 21 is `many` (unlike Russian where 21 is `one`), while 22 is `few`.
        let mut pl_branches = BTreeMap::new();
        pl_branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal(" plik".to_string())]),
        );
        pl_branches.insert(
            "few".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" pliki".to_string()),
            ]),
        );
        pl_branches.insert(
            "many".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" plików".to_string()),
            ]),
        );
        pl_branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" pliku".to_string()),
            ]),
        );
        let pl_msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 0.0,
            branches: pl_branches,
        })]);

        let eval_pl = |n: &str| {
            format_message(
                &pl_msg,
                &params_from(&[("count", n)]),
                "pl",
                &FallbackI18nValueFormatter,
            )
        };
        assert_eq!(eval_pl("1"), "1 plik");
        assert_eq!(eval_pl("2"), "2 pliki");
        assert_eq!(eval_pl("5"), "5 plików");
        assert_eq!(eval_pl("12"), "12 plików");
        assert_eq!(eval_pl("21"), "21 plików");
        assert_eq!(eval_pl("22"), "22 pliki");
        assert_eq!(eval_pl("1.5"), "1.5 pliku");
    }

    #[test]
    fn offset_plural_select_and_ordinal_evaluation() {
        // {count, plural, offset:1 =0 {Nobody liked this} =1 {{host} liked this} one {{host} and #
        // other person liked this} other {{host} and # other people liked this}}
        let mut branches = BTreeMap::new();
        branches.insert("=0".to_string(), I18nMessage::literal("Nobody liked this"));
        branches.insert(
            "=1".to_string(),
            I18nMessage::new(vec![
                I18nToken::Arg("host".to_string()),
                I18nToken::Literal(" liked this".to_string()),
            ]),
        );
        branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![
                I18nToken::Arg("host".to_string()),
                I18nToken::Literal(" and ".to_string()),
                I18nToken::Pound(true),
                I18nToken::Literal(" other person liked this".to_string()),
            ]),
        );
        branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Arg("host".to_string()),
                I18nToken::Literal(" and ".to_string()),
                I18nToken::Pound(true),
                I18nToken::Literal(" other people liked this".to_string()),
            ]),
        );
        let msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 1.0,
            branches,
        })]);

        assert_eq!(
            format_message(
                &msg,
                &params_from(&[("count", "0"), ("host", "Ada")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "Nobody liked this"
        );
        assert_eq!(
            format_message(
                &msg,
                &params_from(&[("count", "1"), ("host", "Ada")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "\u{2068}Ada\u{2069} liked this"
        );
        assert_eq!(
            format_message(
                &msg,
                &params_from(&[("count", "2"), ("host", "Ada")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "\u{2068}Ada\u{2069} and 1 other person liked this"
        );
        assert_eq!(
            format_message(
                &msg,
                &params_from(&[("count", "5"), ("host", "Ada")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "\u{2068}Ada\u{2069} and 4 other people liked this"
        );

        // Ordinal (`selectordinal`)
        let mut ord_branches = BTreeMap::new();
        ord_branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal("st".to_string())]),
        );
        ord_branches.insert(
            "two".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal("nd".to_string())]),
        );
        ord_branches.insert(
            "few".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal("rd".to_string())]),
        );
        ord_branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal("th".to_string())]),
        );
        let ord_msg = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "ordinal".to_string(),
            offset: 0.0,
            branches: ord_branches,
        })]);

        let mut messages = BTreeMap::new();
        messages.insert("rank$ordinal".to_string(), ord_msg);
        assert_eq!(
            resolve_and_format_message(
                &messages,
                "rank",
                &params_from(&[("count", "1"), ("ordinal", "true")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "1st"
        );
        assert_eq!(
            resolve_and_format_message(
                &messages,
                "rank",
                &params_from(&[("count", "2"), ("ordinal", "true")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "2nd"
        );
        assert_eq!(
            resolve_and_format_message(
                &messages,
                "rank",
                &params_from(&[("count", "3"), ("ordinal", "true")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "3rd"
        );
        assert_eq!(
            resolve_and_format_message(
                &messages,
                "rank",
                &params_from(&[("count", "11"), ("ordinal", "true")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "11th"
        );
        assert_eq!(
            resolve_and_format_message(
                &messages,
                "rank",
                &params_from(&[("count", "21"), ("ordinal", "true")]),
                "en",
                &FallbackI18nValueFormatter
            ),
            "21st"
        );
    }

    #[test]
    fn single_token_branch_inherits_isolation_from_outer_message() {
        // `Hello {gender, select, other {{name}}}!` — the branch has one token, but the
        // outer sequence has surrounding text, so `{name}` must still be isolated.
        let mut branches = BTreeMap::new();
        branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![I18nToken::Arg("name".to_string())]),
        );
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Hello ".to_string()),
            I18nToken::Plural(I18nPlural {
                name: "gender".to_string(),
                kind: "select".to_string(),
                offset: 0.0,
                branches,
            }),
            I18nToken::Literal("!".to_string()),
        ]);
        let params = params_from(&[("name", "إيان")]);
        assert_eq!(
            format_message(&msg, &params, "en", &FallbackI18nValueFormatter),
            "Hello \u{2068}إيان\u{2069}!"
        );

        // Both opt-out spellings disable isolation.
        for opt in ["useIsolating", "isolateBidi"] {
            let params = params_from(&[("name", "إيان"), (opt, "false")]);
            assert_eq!(
                format_message(&msg, &params, "en", &FallbackI18nValueFormatter),
                "Hello إيان!",
                "{opt}=false"
            );
        }
    }

    #[test]
    fn missing_params_render_as_braced_name() {
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Hi ".to_string()),
            I18nToken::Arg("name".to_string()),
            I18nToken::Literal(", total ".to_string()),
            I18nToken::FormattedArg(I18nFormattedArg {
                name: "total".to_string(),
                kind: "number".to_string(),
                preset: "currency:USD".to_string(),
            }),
            I18nToken::Literal(" on ".to_string()),
            I18nToken::FormattedArg(I18nFormattedArg {
                name: "when".to_string(),
                kind: "date".to_string(),
                preset: String::new(),
            }),
        ]);
        assert_eq!(
            format_message(&msg, &BTreeMap::new(), "en", &FallbackI18nValueFormatter),
            "Hi {name}, total {total} on {when}"
        );
    }

    #[test]
    fn pound_outside_plural_is_literal() {
        let msg =
            I18nMessage::new(vec![I18nToken::Literal("Item ".to_string()), I18nToken::Pound(true)]);
        assert_eq!(
            format_message(&msg, &BTreeMap::new(), "en", &FallbackI18nValueFormatter),
            "Item #"
        );
    }

    #[test]
    fn ns_option_only_applies_to_keys_without_explicit_namespace() {
        let mut messages = BTreeMap::new();
        messages.insert("common.save".to_string(), I18nMessage::literal("Save"));
        messages.insert("admin.save".to_string(), I18nMessage::literal("Save (admin)"));
        messages.insert("save".to_string(), I18nMessage::literal("Save (root)"));
        let fmt = |key: &str, ns: &str| {
            resolve_and_format_message(
                &messages,
                key,
                &params_from(&[("ns", ns)]),
                "en",
                &FallbackI18nValueFormatter,
            )
        };
        assert_eq!(fmt("save", "admin"), "Save (admin)");
        assert_eq!(fmt("common:save", "admin"), "Save");
        assert_eq!(fmt("translation:save", "admin"), "Save (root)");
        assert_eq!(fmt("save", "translation"), "Save (root)");
    }

    #[test]
    fn fallback_date_formatter_honors_presets_and_iso_strings() {
        let f = FallbackI18nValueFormatter;
        // 2025-01-15T14:05:09.000Z (a Wednesday).
        let ms = "1736949909000";
        assert_eq!(f.format_date(ms, "date", "en"), "Jan 15, 2025");
        assert_eq!(f.format_date(ms, "shortDate", "en"), "1/15/2025");
        assert_eq!(f.format_date(ms, "longDate", "en"), "January 15, 2025");
        assert_eq!(f.format_date(ms, "full", "en"), "Wednesday, January 15, 2025");
        assert_eq!(f.format_date(ms, "shortTime", "en"), "2:05 PM");
        assert_eq!(f.format_date(ms, "longTime", "en"), "2:05:09 PM");
        assert_eq!(f.format_date(ms, "dateTime", "en"), "Jan 15, 2025, 2:05 PM");
        assert_eq!(f.format_date(ms, "longDateTime", "en"), "January 15, 2025, 2:05 PM");
        assert_eq!(f.format_date(ms, "iso", "en"), "2025-01-15T14:05:09.000Z");
        assert_eq!(f.format_date(ms, "relative", "en"), "Jan 15, 2025");

        assert_eq!(f.format_date("2025-01-15T14:05:09Z", "shortTime", "en"), "2:05 PM");
        assert_eq!(f.format_date("2025-01-15T09:05:09.5-05:00", "longTime", "en"), "2:05:09 PM");
        assert_eq!(f.format_date("2025-01-15T19:35+0530", "shortTime", "en"), "2:05 PM");
        assert_eq!(f.format_date("2025-01-15", "date", "en"), "Jan 15, 2025");
        assert_eq!(f.format_date("1969-12-31T23:59:59Z", "iso", "en"), "1969-12-31T23:59:59.000Z");
        assert_eq!(f.format_date("1970-01-01", "full", "en"), "Thursday, January 1, 1970");
        // Unparseable input is passed through unchanged.
        assert_eq!(f.format_date("not a date", "date", "en"), "not a date");
        assert_eq!(f.format_date("2025-13-01", "date", "en"), "2025-13-01");
    }

    fn tag(name: &str, children: Vec<I18nToken>) -> I18nToken {
        I18nToken::Tag(I18nTag { name: name.to_string(), children: I18nMessage::new(children) })
    }

    #[test]
    fn format_message_rich_reports_nested_utf16_runs_and_line_breaks() {
        // "Read the <link><b>terms</b> now</link><br/>ok — {n} é"
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Read the ".to_string()),
            tag(
                "link",
                vec![
                    tag("b", vec![I18nToken::Literal("terms".to_string())]),
                    I18nToken::Literal(" now".to_string()),
                ],
            ),
            tag("br", vec![]),
            I18nToken::Literal("😀 ".to_string()),
            tag("em", vec![I18nToken::Arg("n".to_string())]),
        ]);
        let params = params_from(&[("n", "7"), ("useIsolating", "false")]);
        let (text, runs) = format_message_rich(&msg, &params, "en", &FallbackI18nValueFormatter);
        assert_eq!(text, "Read the terms now\n😀 7");
        assert_eq!(
            runs,
            vec![
                I18nRichRun { tag: "link".to_string(), start: 9, length: 9 },
                I18nRichRun { tag: "b".to_string(), start: 9, length: 5 },
                // The emoji is two UTF-16 code units.
                I18nRichRun { tag: "em".to_string(), start: 22, length: 1 },
            ]
        );
        // Plain formatting yields the same text without runs.
        assert_eq!(format_message(&msg, &params, "en", &FallbackI18nValueFormatter), text);
        assert_eq!(rich_runs_to_json(&runs[..1]), r#"[{"tag":"link","start":9,"length":9}]"#);
    }

    #[test]
    fn format_message_rich_skips_empty_tags_and_handles_plural_inside_tag() {
        let mut branches = BTreeMap::new();
        branches.insert(
            "one".to_string(),
            I18nMessage::new(vec![I18nToken::Pound(true), I18nToken::Literal(" file".to_string())]),
        );
        branches.insert(
            "other".to_string(),
            I18nMessage::new(vec![
                I18nToken::Pound(true),
                I18nToken::Literal(" files".to_string()),
            ]),
        );
        let msg = I18nMessage::new(vec![
            tag("b", vec![]),
            tag(
                "strong",
                vec![I18nToken::Plural(I18nPlural {
                    name: "count".to_string(),
                    kind: "cardinal".to_string(),
                    offset: 0.0,
                    branches,
                })],
            ),
        ]);
        let (text, runs) = format_message_rich(
            &msg,
            &params_from(&[("count", "3")]),
            "en",
            &FallbackI18nValueFormatter,
        );
        assert_eq!(text, "3 files");
        assert_eq!(runs, vec![I18nRichRun { tag: "strong".to_string(), start: 0, length: 7 }]);
    }
}
