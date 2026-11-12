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

//! Options and deterministic pure-Rust `en-US` fallbacks for
//! `formatRelativeTime` (ECMA-402 `Intl.RelativeTimeFormat`) and `formatList`
//! (ECMA-402 `Intl.ListFormat`), shared across `core`, `client/web/ssr` and the
//! message evaluator.
//!
//! Hosts format with CLDR data (`Intl` on the web, `android.icu` on Android,
//! Foundation on Apple platforms). The fallbacks here render what
//! `Intl.*('en-US', options)` renders, and are used for SSR first paint (the
//! client re-evaluates `ae-format` nodes after hydration), headless tests and
//! when no host formatter is registered.
//!
//! Unlike `Intl`, nothing here throws: a non-finite value or an unknown unit
//! renders the bare number (`"NaN"`, `"5"`) so a bad binding degrades instead of
//! blanking the screen.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::number_format::{format_number_fallback, NumberFormatOptions};

/// Options for `formatRelativeTime`, mirroring `Intl.RelativeTimeFormatOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelativeTimeFormatOptions {
    /// `"always"` (default, `"in 1 day"`) or `"auto"` (`"tomorrow"`).
    pub numeric: Option<String>,
    /// `"long"` (default), `"short"` or `"narrow"`.
    pub style: Option<String>,
    /// Explicit BCP-47 locale; `core` fills in `sys.deviceLocale` (or the nearest
    /// scoped `lang`) when absent.
    pub locale: Option<String>,
}

/// Options for `formatList`, mirroring `Intl.ListFormatOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListFormatOptions {
    /// `"conjunction"` (default, "and"), `"disjunction"` ("or") or `"unit"`.
    #[serde(rename = "type")]
    pub list_type: Option<String>,
    /// `"long"` (default), `"short"` or `"narrow"`.
    pub style: Option<String>,
    /// Explicit BCP-47 locale; `core` fills in `sys.deviceLocale` when absent.
    pub locale: Option<String>,
}

fn non_empty_str(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Parses a JSON options argument, which may be an object, a JSON-encoded
/// object string or a bare string handled by `on_string`.
fn parse_options_value<T: Default>(
    val: &Value,
    on_object: impl Fn(&serde_json::Map<String, Value>) -> T,
    on_string: impl Fn(&str) -> T,
) -> T {
    match val {
        Value::Object(map) => on_object(map),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with('{') {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
                    return on_object(&map);
                }
            }
            on_string(trimmed)
        }
        _ => T::default(),
    }
}

impl RelativeTimeFormatOptions {
    /// Parses options from an object (`{ preset, numeric, style, locale }`), a
    /// JSON-encoded object, or a bare style/numeric/locale string.
    pub fn from_json_value(val: &Value) -> Self {
        parse_options_value(
            val,
            |map| {
                let mut opts = non_empty_str(map, "preset")
                    .map(|p| Self::from_preset(&p))
                    .unwrap_or_default();
                opts.merge_from(&Self {
                    numeric: non_empty_str(map, "numeric"),
                    style: non_empty_str(map, "style"),
                    locale: non_empty_str(map, "locale"),
                });
                opts
            },
            Self::from_preset,
        )
    }

    /// Expands a shorthand preset: `"long"`, `"short"`, `"narrow"`, `"auto"`,
    /// `"always"`, or a locale tag.
    pub fn from_preset(preset: &str) -> Self {
        let mut opts = Self::default();
        for part in preset.split([':', ';', ',']).map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "long" | "short" | "narrow" => opts.style = Some(part.to_string()),
                "auto" | "always" => opts.numeric = Some(part.to_string()),
                other if opts.locale.is_none() => opts.locale = Some(other.to_string()),
                _ => {}
            }
        }
        opts
    }

    /// Merges any `Some` fields from `other` into `self`.
    pub fn merge_from(&mut self, other: &Self) {
        if other.numeric.is_some() {
            self.numeric = other.numeric.clone();
        }
        if other.style.is_some() {
            self.style = other.style.clone();
        }
        if other.locale.is_some() {
            self.locale = other.locale.clone();
        }
    }
}

impl ListFormatOptions {
    /// Parses options from an object (`{ preset, type, style, locale }`), a
    /// JSON-encoded object, or a bare type/style/locale string.
    pub fn from_json_value(val: &Value) -> Self {
        parse_options_value(
            val,
            |map| {
                let mut opts = non_empty_str(map, "preset")
                    .map(|p| Self::from_preset(&p))
                    .unwrap_or_default();
                opts.merge_from(&Self {
                    list_type: non_empty_str(map, "type"),
                    style: non_empty_str(map, "style"),
                    locale: non_empty_str(map, "locale"),
                });
                opts
            },
            Self::from_preset,
        )
    }

    /// Expands a shorthand preset: `"conjunction"`, `"disjunction"`, `"unit"`,
    /// `"long"`, `"short"`, `"narrow"`, or a locale tag (combinable with `:`, e.g.
    /// `"disjunction:short"`).
    pub fn from_preset(preset: &str) -> Self {
        let mut opts = Self::default();
        for part in preset.split([':', ';', ',']).map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "conjunction" | "disjunction" | "unit" => opts.list_type = Some(part.to_string()),
                "long" | "short" | "narrow" => opts.style = Some(part.to_string()),
                other if opts.locale.is_none() => opts.locale = Some(other.to_string()),
                _ => {}
            }
        }
        opts
    }

    /// Merges any `Some` fields from `other` into `self`.
    pub fn merge_from(&mut self, other: &Self) {
        if other.list_type.is_some() {
            self.list_type = other.list_type.clone();
        }
        if other.style.is_some() {
            self.style = other.style.clone();
        }
        if other.locale.is_some() {
            self.locale = other.locale.clone();
        }
    }
}

/// Normalizes an `Intl.RelativeTimeFormat` unit (`"days"` -> `"day"`).
/// Returns `None` for units `Intl` rejects with a `RangeError`.
pub fn normalize_relative_time_unit(unit: &str) -> Option<&'static str> {
    Some(match unit.trim() {
        "year" | "years" => "year",
        "quarter" | "quarters" => "quarter",
        "month" | "months" => "month",
        "week" | "weeks" => "week",
        "day" | "days" => "day",
        "hour" | "hours" => "hour",
        "minute" | "minutes" => "minute",
        "second" | "seconds" => "second",
        _ => return None,
    })
}

/// Unit labels for `(style, unit)`: `(singular, plural, numeric suffix is attached
/// without a space)`.
fn unit_labels(style: &str, unit: &str) -> (&'static str, &'static str, bool) {
    match (style, unit) {
        ("narrow", "year") => ("y", "y", true),
        ("narrow", "quarter") => ("q", "q", true),
        ("narrow", "month") => ("mo", "mo", true),
        ("narrow", "week") => ("w", "w", true),
        ("narrow", "day") => ("d", "d", true),
        ("narrow", "hour") => ("h", "h", true),
        ("narrow", "minute") => ("m", "m", true),
        ("narrow", "second") => ("s", "s", true),
        ("short", "year") => ("yr.", "yr.", false),
        ("short", "quarter") => ("qtr.", "qtrs.", false),
        ("short", "month") => ("mo.", "mo.", false),
        ("short", "week") => ("wk.", "wk.", false),
        ("short", "day") => ("day", "days", false),
        ("short", "hour") => ("hr.", "hr.", false),
        ("short", "minute") => ("min.", "min.", false),
        ("short", "second") => ("sec.", "sec.", false),
        (_, "year") => ("year", "years", false),
        (_, "quarter") => ("quarter", "quarters", false),
        (_, "month") => ("month", "months", false),
        (_, "week") => ("week", "weeks", false),
        (_, "day") => ("day", "days", false),
        (_, "hour") => ("hour", "hours", false),
        (_, "minute") => ("minute", "minutes", false),
        _ => ("second", "seconds", false),
    }
}

/// CLDR `en` `numeric: "auto"` phrases for -1 / 0 / +1.
fn auto_phrase(style: &str, unit: &str, value: f64) -> Option<&'static str> {
    let abbreviated = style != "long";
    let idx = if value == -1.0 {
        0
    } else if value == 0.0 {
        1
    } else if value == 1.0 {
        2
    } else {
        return None;
    };
    let table: [Option<&'static str>; 3] = match (unit, abbreviated) {
        ("year", false) => [Some("last year"), Some("this year"), Some("next year")],
        ("year", true) => [Some("last yr."), Some("this yr."), Some("next yr.")],
        ("quarter", false) => [Some("last quarter"), Some("this quarter"), Some("next quarter")],
        ("quarter", true) => [Some("last qtr."), Some("this qtr."), Some("next qtr.")],
        ("month", false) => [Some("last month"), Some("this month"), Some("next month")],
        ("month", true) => [Some("last mo."), Some("this mo."), Some("next mo.")],
        ("week", false) => [Some("last week"), Some("this week"), Some("next week")],
        ("week", true) => [Some("last wk."), Some("this wk."), Some("next wk.")],
        ("day", _) => [Some("yesterday"), Some("today"), Some("tomorrow")],
        ("hour", _) => [None, Some("this hour"), None],
        ("minute", _) => [None, Some("this minute"), None],
        ("second", _) => [None, Some("now"), None],
        _ => [None, None, None],
    };
    table[idx]
}

/// Deterministic `en-US` rendering of
/// `new Intl.RelativeTimeFormat('en-US', options).format(value, unit)`.
pub fn format_relative_time_fallback(
    value: f64,
    unit: &str,
    options: &RelativeTimeFormatOptions,
) -> String {
    let number_opts = NumberFormatOptions::default();
    let Some(unit) = normalize_relative_time_unit(unit) else {
        return format_number_fallback(value, &number_opts);
    };
    if !value.is_finite() {
        return format_number_fallback(value, &number_opts);
    }
    let style = match options.style.as_deref() {
        Some("short") => "short",
        Some("narrow") => "narrow",
        _ => "long",
    };
    if options.numeric.as_deref() == Some("auto") {
        if let Some(phrase) = auto_phrase(style, unit, value) {
            return phrase.to_string();
        }
    }
    let magnitude = format_number_fallback(value.abs(), &number_opts);
    let (singular, plural, attached) = unit_labels(style, unit);
    // CLDR `en` cardinal `one` is exactly integer 1 with no visible fraction digits.
    let label = if value.abs() == 1.0 { singular } else { plural };
    let quantity =
        if attached { format!("{magnitude}{label}") } else { format!("{magnitude} {label}") };
    // `-0` is past ("0 days ago"), `+0` is future ("in 0 days"), matching `Intl`.
    if value.is_sign_negative() {
        format!("{quantity} ago")
    } else {
        format!("in {quantity}")
    }
}

/// Deterministic `en-US` rendering of
/// `new Intl.ListFormat('en-US', options).format(items)`.
pub fn format_list_fallback(items: &[String], options: &ListFormatOptions) -> String {
    let list_type = options.list_type.as_deref().unwrap_or("conjunction");
    let style = options.style.as_deref().unwrap_or("long");
    let (pair_sep, middle_sep, last_sep) = match (list_type, style) {
        ("disjunction", _) => (" or ", ", ", ", or "),
        ("unit", "narrow") => (" ", " ", " "),
        ("unit", _) => (", ", ", ", ", "),
        (_, "short") => (" & ", ", ", ", & "),
        (_, "narrow") => (", ", ", ", ", "),
        _ => (" and ", ", ", ", and "),
    };
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{}{pair_sep}{}", items[0], items[1]),
        n => {
            let mut out = String::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(if i == n - 1 { last_sep } else { middle_sep });
                }
                out.push_str(item);
            }
            out
        }
    }
}

/// Coerces a JSON value into list items the way `Intl.ListFormat.format`
/// iterates its argument: arrays map each element through `String()`, a
/// JSON-encoded array string is decoded, any other string is a one-item list,
/// and `null` is empty.
pub fn list_items_from_json(val: &Value) -> Vec<String> {
    fn item_to_string(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Null => "null".to_string(),
            Value::Number(n) => {
                n.as_f64().map(crate::number_format::js_number_to_string).unwrap_or_default()
            }
            other => other.to_string(),
        }
    }
    match val {
        Value::Array(arr) => arr.iter().map(item_to_string).collect(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with('[') {
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(trimmed) {
                    return arr.iter().map(item_to_string).collect();
                }
            }
            if s.is_empty() {
                Vec::new()
            } else {
                vec![s.clone()]
            }
        }
        Value::Null => Vec::new(),
        other => vec![item_to_string(other)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(value: f64, unit: &str, style: &str, numeric: &str) -> String {
        format_relative_time_fallback(
            value,
            unit,
            &RelativeTimeFormatOptions {
                style: Some(style.to_string()),
                numeric: Some(numeric.to_string()),
                locale: None,
            },
        )
    }

    // Expected strings were captured from Node 22 (ICU 77.1 / CLDR 47).
    #[test]
    fn relative_time_matches_intl_en() {
        assert_eq!(rt(-1.0, "day", "long", "always"), "1 day ago");
        assert_eq!(rt(2.0, "days", "long", "always"), "in 2 days");
        assert_eq!(rt(0.0, "day", "long", "always"), "in 0 days");
        assert_eq!(rt(-0.0, "day", "long", "always"), "0 days ago");
        assert_eq!(rt(1.5, "day", "long", "always"), "in 1.5 days");
        assert_eq!(rt(1000.0, "day", "long", "always"), "in 1,000 days");
        assert_eq!(rt(-1.0, "day", "long", "auto"), "yesterday");
        assert_eq!(rt(-0.0, "day", "short", "auto"), "today");
        assert_eq!(rt(1.0, "day", "narrow", "auto"), "tomorrow");
        assert_eq!(rt(-2.0, "day", "long", "auto"), "2 days ago");
        assert_eq!(rt(-1.0, "hour", "long", "auto"), "1 hour ago");
        assert_eq!(rt(0.0, "second", "long", "auto"), "now");
        assert_eq!(rt(0.0, "hour", "short", "auto"), "this hour");
        assert_eq!(rt(-1.0, "year", "long", "auto"), "last year");
        assert_eq!(rt(-1.0, "year", "short", "auto"), "last yr.");
        assert_eq!(rt(1.0, "quarter", "narrow", "auto"), "next qtr.");
        assert_eq!(rt(2.0, "quarter", "short", "always"), "in 2 qtrs.");
        assert_eq!(rt(1.0, "quarter", "short", "always"), "in 1 qtr.");
        assert_eq!(rt(-2.0, "hour", "short", "always"), "2 hr. ago");
        assert_eq!(rt(2.0, "day", "narrow", "always"), "in 2d");
        assert_eq!(rt(-1.0, "hour", "narrow", "always"), "1h ago");
        assert_eq!(rt(2.0, "month", "narrow", "always"), "in 2mo");
        assert_eq!(rt(-2.0, "minute", "narrow", "always"), "2m ago");
    }

    #[test]
    fn relative_time_never_panics_on_bad_input() {
        let opts = RelativeTimeFormatOptions::default();
        assert_eq!(format_relative_time_fallback(f64::NAN, "day", &opts), "NaN");
        assert_eq!(format_relative_time_fallback(f64::INFINITY, "day", &opts), "∞");
        assert_eq!(format_relative_time_fallback(5.0, "fortnight", &opts), "5");
    }

    #[test]
    fn list_matches_intl_en() {
        let abc: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let ab = &abc[..2];
        let cases = [
            ("conjunction", "long", "a, b, and c", "a and b"),
            ("conjunction", "short", "a, b, & c", "a & b"),
            ("conjunction", "narrow", "a, b, c", "a, b"),
            ("disjunction", "long", "a, b, or c", "a or b"),
            ("disjunction", "narrow", "a, b, or c", "a or b"),
            ("unit", "long", "a, b, c", "a, b"),
            ("unit", "narrow", "a b c", "a b"),
        ];
        for (t, s, three, two) in cases {
            let opts = ListFormatOptions {
                list_type: Some(t.to_string()),
                style: Some(s.to_string()),
                locale: None,
            };
            assert_eq!(format_list_fallback(&abc, &opts), three, "{t}/{s}");
            assert_eq!(format_list_fallback(ab, &opts), two, "{t}/{s}");
        }
        assert_eq!(format_list_fallback(&[], &ListFormatOptions::default()), "");
        assert_eq!(format_list_fallback(&abc[..1], &ListFormatOptions::default()), "a");
    }

    #[test]
    fn options_and_items_parse_from_json() {
        let o = RelativeTimeFormatOptions::from_json_value(
            &serde_json::json!({"numeric": "auto", "style": "short", "locale": "de"}),
        );
        assert_eq!(o.numeric.as_deref(), Some("auto"));
        assert_eq!(o.style.as_deref(), Some("short"));
        assert_eq!(o.locale.as_deref(), Some("de"));
        let p = RelativeTimeFormatOptions::from_preset("short:auto");
        assert_eq!((p.style.as_deref(), p.numeric.as_deref()), (Some("short"), Some("auto")));

        let l = ListFormatOptions::from_json_value(&serde_json::json!("disjunction:short"));
        assert_eq!(l.list_type.as_deref(), Some("disjunction"));
        assert_eq!(l.style.as_deref(), Some("short"));
        let l2 = ListFormatOptions::from_json_value(&serde_json::json!({"type": "unit"}));
        assert_eq!(l2.list_type.as_deref(), Some("unit"));

        assert_eq!(list_items_from_json(&serde_json::json!(["x", 2, null])), ["x", "2", "null"]);
        assert_eq!(list_items_from_json(&serde_json::json!("[\"a\",\"b\"]")), ["a", "b"]);
        assert_eq!(list_items_from_json(&serde_json::json!("solo")), ["solo"]);
        assert!(list_items_from_json(&Value::Null).is_empty());
    }
}
