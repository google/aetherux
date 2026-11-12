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

//! Locale-aware number and date-time formatting options and deterministic
//! pure-Rust `en-US` fallback implementations shared across `core` and
//! `client/web/ssr`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Options for [`format_number_fallback`] and the host `AetherLocaleFormatter`
/// callback interface, mirroring the supported subset of ECMA-402
/// `Intl.NumberFormatOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NumberFormatOptions {
    pub style: Option<String>,
    pub currency: Option<String>,
    pub currency_display: Option<String>,
    pub unit: Option<String>,
    pub unit_display: Option<String>,
    pub notation: Option<String>,
    pub compact_display: Option<String>,
    pub sign_display: Option<String>,
    pub use_grouping: Option<bool>,
    pub minimum_integer_digits: Option<i32>,
    pub minimum_fraction_digits: Option<i32>,
    pub maximum_fraction_digits: Option<i32>,
    pub minimum_significant_digits: Option<i32>,
    pub maximum_significant_digits: Option<i32>,
    pub locale: Option<String>,
}

impl NumberFormatOptions {
    /// Expands a shorthand preset string (`"decimal"`, `"integer"`, `"percent"`,
    /// `"compact"`, or `"currency:<ISO-4217>"`) into [`NumberFormatOptions`].
    pub fn from_preset(preset: &str) -> Self {
        let mut opts = Self::default();
        opts.apply_preset(preset);
        opts
    }

    /// Applies a shorthand preset string onto this options struct without
    /// clobbering fields that were already explicitly set.
    pub fn apply_preset(&mut self, preset: &str) {
        let trimmed = preset.trim();
        if trimmed.len() >= 9 && trimmed[..9].eq_ignore_ascii_case("currency:") {
            let code = trimmed[9..].trim().to_ascii_uppercase();
            self.style = Some("currency".to_string());
            if self.currency.is_none() {
                self.currency = Some(if code.is_empty() { "USD".to_string() } else { code });
            }
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        match lower.as_str() {
            "" | "decimal" => {
                if self.style.is_none() {
                    self.style = Some("decimal".to_string());
                }
            }
            "integer" => {
                self.style = Some("decimal".to_string());
                if self.minimum_fraction_digits.is_none() {
                    self.minimum_fraction_digits = Some(0);
                }
                if self.maximum_fraction_digits.is_none() {
                    self.maximum_fraction_digits = Some(0);
                }
            }
            "percent" => {
                self.style = Some("percent".to_string());
            }
            "compact" => {
                if self.style.is_none() {
                    self.style = Some("decimal".to_string());
                }
                self.notation = Some("compact".to_string());
            }
            "currency" => {
                self.style = Some("currency".to_string());
                if self.currency.is_none() {
                    self.currency = Some("USD".to_string());
                }
            }
            "scientific" | "engineering" => {
                if self.style.is_none() {
                    self.style = Some("decimal".to_string());
                }
                self.notation = Some(lower);
            }
            _ => {
                if self.locale.is_none() && !trimmed.is_empty() {
                    self.locale = Some(trimmed.to_string());
                }
                if self.style.is_none() {
                    self.style = Some("decimal".to_string());
                }
            }
        }
    }

    /// Normalizes shorthand values that may have been passed inside `style`
    /// (such as `style: "integer"`, `style: "compact"`, or `style: "currency:EUR"`).
    pub fn normalize(&mut self) {
        if let Some(style) = self.style.clone() {
            let trimmed = style.trim();
            if trimmed.eq_ignore_ascii_case("integer")
                || trimmed.eq_ignore_ascii_case("compact")
                || (trimmed.len() >= 9 && trimmed[..9].eq_ignore_ascii_case("currency:"))
            {
                self.style = None;
                self.apply_preset(trimmed);
            }
        }
    }

    /// Merges any `Some` fields from `other` into `self`.
    pub fn merge_from(&mut self, other: &Self) {
        if other.style.is_some() {
            self.style = other.style.clone();
        }
        if other.currency.is_some() {
            self.currency = other.currency.clone();
        }
        if other.currency_display.is_some() {
            self.currency_display = other.currency_display.clone();
        }
        if other.unit.is_some() {
            self.unit = other.unit.clone();
        }
        if other.unit_display.is_some() {
            self.unit_display = other.unit_display.clone();
        }
        if other.notation.is_some() {
            self.notation = other.notation.clone();
        }
        if other.compact_display.is_some() {
            self.compact_display = other.compact_display.clone();
        }
        if other.sign_display.is_some() {
            self.sign_display = other.sign_display.clone();
        }
        if other.use_grouping.is_some() {
            self.use_grouping = other.use_grouping;
        }
        if other.minimum_integer_digits.is_some() {
            self.minimum_integer_digits = other.minimum_integer_digits;
        }
        if other.minimum_fraction_digits.is_some() {
            self.minimum_fraction_digits = other.minimum_fraction_digits;
        }
        if other.maximum_fraction_digits.is_some() {
            self.maximum_fraction_digits = other.maximum_fraction_digits;
        }
        if other.minimum_significant_digits.is_some() {
            self.minimum_significant_digits = other.minimum_significant_digits;
        }
        if other.maximum_significant_digits.is_some() {
            self.maximum_significant_digits = other.maximum_significant_digits;
        }
        if other.locale.is_some() {
            self.locale = other.locale.clone();
        }
        self.normalize();
    }

    /// Parses [`NumberFormatOptions`] from one or two JSON arguments (e.g.
    /// `(presetOrLocale, maybeOptions)` or `(options, None)`).
    pub fn from_json_args(first: Option<&Value>, second: Option<&Value>) -> Self {
        let mut opts = match first {
            Some(v) => Self::from_json_value(v),
            None => Self::default(),
        };
        if let Some(second_val) = second {
            if !second_val.is_null() {
                let extra = Self::from_json_value(second_val);
                opts.merge_from(&extra);
            }
        }
        opts
    }

    /// Parses [`NumberFormatOptions`] from a `serde_json::Value` (either a preset
    /// string, a JSON-encoded options string, or an options object).
    pub fn from_json_value(val: &Value) -> Self {
        match val {
            Value::String(s) => {
                let trimmed = s.trim();
                if trimmed.starts_with('{') {
                    if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                        if parsed.is_object() {
                            return Self::from_json_value(&parsed);
                        }
                    }
                }
                Self::from_preset(s)
            }
            Value::Object(map) => {
                let mut opts = Self::default();
                if let Some(preset) = map.get("preset").and_then(Value::as_str) {
                    opts.apply_preset(preset);
                }
                if let Some(v) = map.get("style").and_then(Value::as_str) {
                    opts.style = Some(v.to_string());
                }
                if let Some(v) = map.get("currency").and_then(Value::as_str) {
                    opts.currency = Some(v.to_string());
                }
                if let Some(v) = map
                    .get("currencyDisplay")
                    .or_else(|| map.get("currency_display"))
                    .and_then(Value::as_str)
                {
                    opts.currency_display = Some(v.to_string());
                }
                if let Some(v) = map.get("unit").and_then(Value::as_str) {
                    opts.unit = Some(v.to_string());
                }
                if let Some(v) = map
                    .get("unitDisplay")
                    .or_else(|| map.get("unit_display"))
                    .and_then(Value::as_str)
                {
                    opts.unit_display = Some(v.to_string());
                }
                if let Some(v) = map.get("notation").and_then(Value::as_str) {
                    opts.notation = Some(v.to_string());
                }
                if let Some(v) = map
                    .get("compactDisplay")
                    .or_else(|| map.get("compact_display"))
                    .and_then(Value::as_str)
                {
                    opts.compact_display = Some(v.to_string());
                }
                if let Some(v) = map
                    .get("signDisplay")
                    .or_else(|| map.get("sign_display"))
                    .and_then(Value::as_str)
                {
                    opts.sign_display = Some(v.to_string());
                }
                if let Some(v) = map.get("useGrouping").or_else(|| map.get("use_grouping")) {
                    if let Some(b) = v.as_bool() {
                        opts.use_grouping = Some(b);
                    } else if v.as_str() == Some("false") || v.as_str() == Some("never") {
                        opts.use_grouping = Some(false);
                    } else if v.as_str().is_some() {
                        opts.use_grouping = Some(true);
                    }
                }
                if let Some(v) = json_to_i32(
                    map.get("minimumIntegerDigits").or_else(|| map.get("minimum_integer_digits")),
                ) {
                    opts.minimum_integer_digits = Some(v);
                }
                if let Some(v) = json_to_i32(
                    map.get("minimumFractionDigits").or_else(|| map.get("minimum_fraction_digits")),
                ) {
                    opts.minimum_fraction_digits = Some(v);
                }
                if let Some(v) = json_to_i32(
                    map.get("maximumFractionDigits").or_else(|| map.get("maximum_fraction_digits")),
                ) {
                    opts.maximum_fraction_digits = Some(v);
                }
                if let Some(v) = json_to_i32(
                    map.get("minimumSignificantDigits")
                        .or_else(|| map.get("minimum_significant_digits")),
                ) {
                    opts.minimum_significant_digits = Some(v);
                }
                if let Some(v) = json_to_i32(
                    map.get("maximumSignificantDigits")
                        .or_else(|| map.get("maximum_significant_digits")),
                ) {
                    opts.maximum_significant_digits = Some(v);
                }
                if let Some(v) = map.get("locale").and_then(Value::as_str) {
                    if !v.is_empty() {
                        opts.locale = Some(v.to_string());
                    }
                }
                opts.normalize();
                opts
            }
            _ => Self::default(),
        }
    }
}

fn json_to_i32(val: Option<&Value>) -> Option<i32> {
    let v = val?;
    if let Some(i) = v.as_i64() {
        Some(i.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    } else if let Some(f) = v.as_f64() {
        if f.is_finite() {
            Some(f.trunc().clamp(i32::MIN as f64, i32::MAX as f64) as i32)
        } else {
            None
        }
    } else if let Some(s) = v.as_str() {
        s.trim().parse::<i32>().ok()
    } else {
        None
    }
}

/// Options for [`format_epoch_ms_fallback`] and `AetherLocaleFormatter::format_date_time`,
/// mirroring the supported subset of `Intl.DateTimeFormatOptions` and Aether presets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateTimeFormatOptions {
    pub preset: Option<String>,
    pub date_style: Option<String>,
    pub time_style: Option<String>,
    pub year: Option<String>,
    pub month: Option<String>,
    pub day: Option<String>,
    pub weekday: Option<String>,
    pub hour: Option<String>,
    pub minute: Option<String>,
    pub second: Option<String>,
    pub hour12: Option<bool>,
    pub time_zone: Option<String>,
    pub locale: Option<String>,
}

impl DateTimeFormatOptions {
    /// Returns `true` if `s` is one of the recognized Aether `formatDateTime` preset names.
    pub fn is_known_preset(s: &str) -> bool {
        matches!(
            s,
            "iso"
                | "date"
                | "time"
                | "short"
                | "medium"
                | "long"
                | "full"
                | "shortDate"
                | "short_date"
                | "longDate"
                | "long_date"
                | "shortTime"
                | "short_time"
                | "longTime"
                | "long_time"
                | "dateTime"
                | "datetime"
                | "shortDateTime"
                | "short_datetime"
                | "longDateTime"
                | "long_datetime"
                | "relative"
                | "relative_time"
                | "relativeTime"
        )
    }

    /// Creates [`DateTimeFormatOptions`] from a preset name (`"iso"`, `"date"`,
    /// `"time"`, `"shortDate"`, `"longDate"`, `"dateTime"`, `"relative"`,
    /// `"relativeTime"`) or a locale tag.
    pub fn from_preset(preset: &str) -> Self {
        let mut opts = Self::default();
        opts.apply_preset(preset);
        opts
    }

    /// Applies a preset or locale string onto `self`.
    pub fn apply_preset(&mut self, preset: &str) {
        let trimmed = preset.trim();
        if trimmed.is_empty() {
            return;
        }
        if Self::is_known_preset(trimmed) {
            self.preset = Some(trimmed.to_string());
        } else if self.locale.is_none() {
            self.locale = Some(trimmed.to_string());
        }
    }

    /// Merges any `Some` fields from `other` into `self`.
    pub fn merge_from(&mut self, other: &Self) {
        if other.preset.is_some() {
            self.preset = other.preset.clone();
        }
        if other.date_style.is_some() {
            self.date_style = other.date_style.clone();
        }
        if other.time_style.is_some() {
            self.time_style = other.time_style.clone();
        }
        if other.year.is_some() {
            self.year = other.year.clone();
        }
        if other.month.is_some() {
            self.month = other.month.clone();
        }
        if other.day.is_some() {
            self.day = other.day.clone();
        }
        if other.weekday.is_some() {
            self.weekday = other.weekday.clone();
        }
        if other.hour.is_some() {
            self.hour = other.hour.clone();
        }
        if other.minute.is_some() {
            self.minute = other.minute.clone();
        }
        if other.second.is_some() {
            self.second = other.second.clone();
        }
        if other.hour12.is_some() {
            self.hour12 = other.hour12;
        }
        if other.time_zone.is_some() {
            self.time_zone = other.time_zone.clone();
        }
        if other.locale.is_some() {
            self.locale = other.locale.clone();
        }
    }

    /// Parses [`DateTimeFormatOptions`] from one or two JSON arguments (e.g.
    /// `(presetOrLocale, maybeOptions)` or `(options, None)`).
    pub fn from_json_args(first: Option<&Value>, second: Option<&Value>) -> Self {
        let mut opts = match first {
            Some(v) => Self::from_json_value(v),
            None => Self::default(),
        };
        if let Some(second_val) = second {
            if !second_val.is_null() {
                let extra = Self::from_json_value(second_val);
                opts.merge_from(&extra);
            }
        }
        opts
    }

    /// Parses [`DateTimeFormatOptions`] from a `serde_json::Value`.
    pub fn from_json_value(val: &Value) -> Self {
        match val {
            Value::String(s) => {
                let trimmed = s.trim();
                if trimmed.starts_with('{') {
                    if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                        if parsed.is_object() {
                            return Self::from_json_value(&parsed);
                        }
                    }
                }
                Self::from_preset(s)
            }
            Value::Object(map) => {
                let mut opts = Self::default();
                if let Some(v) = map.get("preset").and_then(Value::as_str) {
                    opts.preset = Some(v.to_string());
                }
                if let Some(v) =
                    map.get("dateStyle").or_else(|| map.get("date_style")).and_then(Value::as_str)
                {
                    opts.date_style = Some(v.to_string());
                }
                if let Some(v) =
                    map.get("timeStyle").or_else(|| map.get("time_style")).and_then(Value::as_str)
                {
                    opts.time_style = Some(v.to_string());
                }
                if let Some(v) = map.get("year").and_then(Value::as_str) {
                    opts.year = Some(v.to_string());
                }
                if let Some(v) = map.get("month").and_then(Value::as_str) {
                    opts.month = Some(v.to_string());
                }
                if let Some(v) = map.get("day").and_then(Value::as_str) {
                    opts.day = Some(v.to_string());
                }
                if let Some(v) = map.get("weekday").and_then(Value::as_str) {
                    opts.weekday = Some(v.to_string());
                }
                if let Some(v) = map.get("hour").and_then(Value::as_str) {
                    opts.hour = Some(v.to_string());
                }
                if let Some(v) = map.get("minute").and_then(Value::as_str) {
                    opts.minute = Some(v.to_string());
                }
                if let Some(v) = map.get("second").and_then(Value::as_str) {
                    opts.second = Some(v.to_string());
                }
                if let Some(v) = map.get("hour12") {
                    if let Some(b) = v.as_bool() {
                        opts.hour12 = Some(b);
                    } else if v.as_str() == Some("true") {
                        opts.hour12 = Some(true);
                    } else if v.as_str() == Some("false") {
                        opts.hour12 = Some(false);
                    }
                }
                if let Some(v) =
                    map.get("timeZone").or_else(|| map.get("time_zone")).and_then(Value::as_str)
                {
                    opts.time_zone = Some(v.to_string());
                }
                if let Some(v) = map.get("locale").and_then(Value::as_str) {
                    if !v.is_empty() {
                        opts.locale = Some(v.to_string());
                    }
                }
                opts
            }
            _ => Self::default(),
        }
    }
}

/// `Number.prototype.toString()` (ECMA-262 `Number::toString`, radix 10):
/// the shortest digits that round-trip, positional between `1e-6` and
/// `1e21`, exponent form outside. `-0` prints as `0`.
pub fn js_number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let (digits_bytes, point) = shortest_decimal_digits(n.abs());
    let digits = String::from_utf8_lossy(&digits_bytes);
    let k = digits.len() as i32;
    let body = if k <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let e = point - 1;
        let sign = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    if n < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}

/// ECMA-262 `StringToNumber`: trimmed; empty is 0; an optionally signed
/// decimal literal or `Infinity`; an unsigned `0x`, `0o` or `0b` integer;
/// anything else `NaN`.
pub fn js_string_to_number(s: &str) -> f64 {
    let text = s.trim();
    if text.is_empty() {
        return 0.0;
    }
    let (sign, body) = match text.as_bytes()[0] {
        b'-' => (-1.0, &text[1..]),
        b'+' => (1.0, &text[1..]),
        _ => (1.0, text),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if body.len() == text.len() {
        let radix = match text.get(..2) {
            Some("0x") | Some("0X") => Some(16),
            Some("0o") | Some("0O") => Some(8),
            Some("0b") | Some("0B") => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            return u64::from_str_radix(&text[2..], radix).map(|v| v as f64).unwrap_or(f64::NAN);
        }
    }
    if is_js_decimal_literal(body) {
        sign * body.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

fn is_js_decimal_literal(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    let mut int_digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        int_digits += 1;
    }
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            frac_digits += 1;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let mut exp_digits = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            exp_digits += 1;
        }
        if exp_digits == 0 {
            return false;
        }
    }
    i == b.len()
}

/// Extracts the shortest round-trip decimal digits `(digits, point)` of a
/// positive finite `f64`, such that the value is `0.<digits> * 10^point`.
fn shortest_decimal_digits(abs_n: f64) -> (Vec<u8>, i32) {
    if abs_n == 0.0 || !abs_n.is_finite() {
        return (vec![b'0'], 1);
    }
    let sci = format!("{:e}", abs_n);
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: Vec<u8> = mantissa.bytes().filter(|&c| c != b'.').collect();
    (digits, exponent + 1)
}

/// ECMA-262 `ToInt32`: converts a finite `f64` to a signed 32-bit integer
/// via modulo $2^{32}$ truncation (`NaN`, `±0`, and `±Infinity` map to `0`).
fn js_to_int32(n: f64) -> i32 {
    if !n.is_finite() || n == 0.0 {
        return 0;
    }
    let int = n.trunc().rem_euclid(4_294_967_296.0);
    (int as u32) as i32
}

/// ECMA-262 `parseInt(string, radix)`: trims leading whitespace, extracts an
/// optional `+` or `-` sign, normalizes `radix` via `ToInt32` (defaulting `0`
/// or omitted to `10`, or `16` when the input begins with `0x`/`0X`), and
/// parses the longest leading prefix of valid base-`radix` ASCII digits.
pub fn js_parse_int(s: &str, radix: Option<f64>) -> f64 {
    let trimmed = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
    let (sign, mut rest) = match trimmed.as_bytes().first() {
        Some(b'-') => (-1.0, &trimmed[1..]),
        Some(b'+') => (1.0, &trimmed[1..]),
        _ => (1.0, trimmed),
    };

    let mut r = radix.map_or(0, js_to_int32);
    let mut strip_prefix = true;
    if r != 0 {
        if !(2..=36).contains(&r) {
            return f64::NAN;
        }
        if r != 16 {
            strip_prefix = false;
        }
    } else {
        r = 10;
    }

    if strip_prefix {
        if let Some(after) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            rest = after;
            r = 16;
        }
    }

    let radix_u32 = r as u32;
    let mut end = 0;
    for b in rest.bytes() {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'a'..=b'z' => (b - b'a' + 10) as u32,
            b'A'..=b'Z' => (b - b'A' + 10) as u32,
            _ => break,
        };
        if d >= radix_u32 {
            break;
        }
        end += 1;
    }
    if end == 0 {
        return f64::NAN;
    }

    let z = &rest[..end];
    let math_int = if r == 10 {
        z.parse::<f64>().unwrap_or(f64::INFINITY)
    } else if let Ok(v) = u64::from_str_radix(z, radix_u32) {
        v as f64
    } else {
        let mut acc = 0.0f64;
        for b in z.bytes() {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as f64,
                b'a'..=b'z' => (b - b'a' + 10) as f64,
                b'A'..=b'Z' => (b - b'A' + 10) as f64,
                _ => 0.0,
            };
            acc = acc * (radix_u32 as f64) + d;
        }
        acc
    };
    sign * math_int
}

/// ECMA-262 `Number.prototype.toExponential(fractionDigits)` (locale-independent).
///
/// When `digits` is `None`, formats the shortest round-trip decimal digits in
/// exponential form. When `digits` is `Some(f)`, clamps `trunc(f)` to `0..=100`
/// and rounds the exact IEEE-754 binary64 value of `n` (with half-away-from-zero
/// on exact ties) to `f + 1` significant digits.
pub fn format_to_exponential(n: f64, digits: Option<f64>) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let negative = n < 0.0;
    let abs_x = if negative { -n } else { n };

    let body = match digits {
        None => {
            if abs_x == 0.0 {
                return "0e+0".to_string();
            }
            let (digits_bytes, point) = shortest_decimal_digits(abs_x);
            let e = point - 1;
            let exp_sign = if e < 0 { '-' } else { '+' };
            let digits_str = String::from_utf8_lossy(&digits_bytes);
            if digits_str.len() == 1 {
                format!("{digits_str}e{exp_sign}{}", e.abs())
            } else {
                format!("{}.{}e{exp_sign}{}", &digits_str[..1], &digits_str[1..], e.abs())
            }
        }
        Some(f_raw) => {
            let f = if f_raw.is_nan() { 0usize } else { f_raw.trunc().clamp(0.0, 100.0) as usize };
            if abs_x == 0.0 {
                return if f == 0 { "0e+0".to_string() } else { format!("0.{}e+0", "0".repeat(f)) };
            }
            let (sig_digits, e) = round_to_exponential_digits(abs_x, f);
            format_exponential_from_digits(&sig_digits, e)
        }
    };

    if negative {
        format!("-{body}")
    } else {
        body
    }
}

/// ECMA-262 `Number.prototype.toPrecision(precision)` (locale-independent).
///
/// When `precision` is `None`, delegates to [`js_number_to_string`]. When
/// `precision` is `Some(p)`, clamps `trunc(p)` to `1..=100` and formats `n` to
/// `p` significant digits in exponential notation when `e < -6 || e >= p` and
/// fixed notation otherwise.
pub fn format_to_precision(n: f64, precision: Option<f64>) -> String {
    let Some(p_raw) = precision else {
        return js_number_to_string(n);
    };
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let p = if p_raw.is_nan() { 1usize } else { p_raw.trunc().clamp(1.0, 100.0) as usize };
    let negative = n < 0.0;
    let abs_x = if negative { -n } else { n };

    if abs_x == 0.0 {
        return if p == 1 { "0".to_string() } else { format!("0.{}", "0".repeat(p - 1)) };
    }

    let (sig_digits, e) = round_to_exponential_digits(abs_x, p - 1);
    let body = if e < -6 || e >= p as i32 {
        format_exponential_from_digits(&sig_digits, e)
    } else {
        let digits_str = String::from_utf8_lossy(&sig_digits);
        if e == p as i32 - 1 {
            digits_str.into_owned()
        } else if e >= 0 {
            let split = (e + 1) as usize;
            format!("{}.{}", &digits_str[..split], &digits_str[split..])
        } else {
            let zeros = (-e - 1) as usize;
            format!("0.{}{digits_str}", "0".repeat(zeros))
        }
    };

    if negative {
        format!("-{body}")
    } else {
        body
    }
}

/// Rounds a positive finite `abs_x` to `f + 1` significant ASCII decimal digits
/// with ECMA-262 half-away-from-zero tie-breaking, returning `(digits, exponent)`.
fn round_to_exponential_digits(abs_x: f64, f: usize) -> (Vec<u8>, i32) {
    let (_, point0) = shortest_decimal_digits(abs_x);
    let e0 = point0 - 1;
    if dyadic_denominator_exp(abs_x) == Some(f as i32 - e0 + 1) {
        let sci_exact = format!("{:.*e}", f + 1, abs_x);
        let (mant_exact, exp_exact_str) =
            sci_exact.split_once('e').unwrap_or((sci_exact.as_str(), "0"));
        let mut e = exp_exact_str.parse::<i32>().unwrap_or(e0);
        if mant_exact.ends_with('5') {
            let mut digits: Vec<u8> = mant_exact.bytes().filter(|&b| b.is_ascii_digit()).collect();
            digits.pop();
            if increment_digits(&mut digits) {
                digits[0] = b'1';
                e += 1;
            }
            return (digits, e);
        }
    }
    let sci = format!("{:.*e}", f, abs_x);
    let (mant, exp_str) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let e = exp_str.parse::<i32>().unwrap_or(e0);
    let digits: Vec<u8> = mant.bytes().filter(|&b| b.is_ascii_digit()).collect();
    (digits, e)
}

fn format_exponential_from_digits(sig_digits: &[u8], e: i32) -> String {
    let exp_sign = if e < 0 { '-' } else { '+' };
    let digits_str = String::from_utf8_lossy(sig_digits);
    if digits_str.len() <= 1 {
        format!("{digits_str}e{exp_sign}{}", e.abs())
    } else {
        format!("{}.{}e{exp_sign}{}", &digits_str[..1], &digits_str[1..], e.abs())
    }
}

/// ECMA-262 `Number.prototype.toFixed(fractionDigits)` (locale-independent).
///
/// Rounds the exact IEEE-754 binary64 value of `n` (with half-away-from-zero
/// on exact ties `k + 0.5 * 10^-f`), so `(1.005).toFixed(2)` produces `"1.00"`
/// while `(1.25).toFixed(1)` produces `"1.3"` and `(2.5).toFixed(0)` produces
/// `"3"`. Fraction digits are clamped to `0..=100` so a binding never throws.
pub fn format_to_fixed(n: f64, digits: Option<f64>) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let f_raw = digits.unwrap_or(0.0);
    let f = if f_raw.is_nan() { 0usize } else { f_raw.trunc().clamp(0.0, 100.0) as usize };

    // ECMA-262 step 6: If x < 0, set s = "-" and x = -x (note: -0.0 is not < 0).
    let negative = n < 0.0;
    let abs_x = if negative { -n } else { n };
    if abs_x >= 1e21 {
        return js_number_to_string(n);
    }
    if abs_x == 0.0 {
        return if f == 0 { "0".to_string() } else { format!("0.{}", "0".repeat(f)) };
    }

    // A binary64 float `M / 2^p` (with M odd) is an exact decimal tie
    // `(2k + 1) / (2 * 10^f)` if and only if `p == f + 1`. In that case,
    // `abs_x` is an exact decimal with `f + 1` fractional digits ending in '5',
    // and ECMA-262 rounds up whereas Rust's `{:.*}` rounds ties to even.
    let body = if dyadic_denominator_exp(abs_x) == Some(f as i32 + 1) {
        let exact = format!("{:.*}", f + 1, abs_x);
        round_up_trailing_five(&exact, f)
    } else {
        format!("{:.*}", f, abs_x)
    };

    if negative {
        format!("-{body}")
    } else {
        body
    }
}

/// Returns `p` when `abs_x > 0` written in lowest terms is `M / 2^p` with `M` odd.
fn dyadic_denominator_exp(abs_x: f64) -> Option<i32> {
    if abs_x <= 0.0 || !abs_x.is_finite() {
        return None;
    }
    let bits = abs_x.to_bits();
    let biased_exp = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = bits & ((1u64 << 52) - 1);
    let (sig, exp2) = if biased_exp == 0 {
        (mantissa, -1074)
    } else {
        ((1u64 << 52) | mantissa, biased_exp - 1075)
    };
    let tz = sig.trailing_zeros() as i32;
    Some(-(exp2 + tz))
}

/// Given an exact decimal string with `f + 1` fractional digits ending in `'5'`,
/// drops the last digit and increments at position `f` with carry propagation.
fn round_up_trailing_five(exact: &str, f: usize) -> String {
    let mut digits: Vec<u8> = exact.bytes().filter(|&b| b.is_ascii_digit()).collect();
    if !digits.is_empty() {
        digits.pop();
    }
    let mut carry = true;
    for d in digits.iter_mut().rev() {
        if !carry {
            break;
        }
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            carry = false;
        }
    }
    if carry {
        digits.insert(0, b'1');
    }
    let int_len = digits.len().saturating_sub(f);
    let int_part = String::from_utf8_lossy(&digits[..int_len]);
    if f == 0 {
        int_part.into_owned()
    } else {
        let frac_part = String::from_utf8_lossy(&digits[int_len..]);
        format!("{int_part}.{frac_part}")
    }
}

/// Deterministic pure-Rust `en-US` number formatter matching ECMA-402
/// `Intl.NumberFormat('en-US', options)`.
///
/// Used when no host `AetherLocaleFormatter` is installed, during SSR first
/// paint (before client hydration replaces `ae-format` bindings), and in
/// cross-platform conformance tests with `locale: "en-US"`.
pub fn format_number_fallback(value: f64, raw_options: &NumberFormatOptions) -> String {
    let mut options = raw_options.clone();
    options.normalize();

    let style = options.style.as_deref().unwrap_or("decimal");
    let notation = options.notation.as_deref().unwrap_or("standard");
    let sign_display = options.sign_display.as_deref().unwrap_or("auto");

    if value.is_nan() {
        return "NaN".to_string();
    }

    let is_negative = value.is_sign_negative();
    let normalized_currency_code = options
        .currency
        .as_deref()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "USD".to_string());
    let (currency_prefix, currency_suffix) = if style == "currency" {
        currency_affixes_en_us(
            &normalized_currency_code,
            options.currency_display.as_deref().unwrap_or("symbol"),
        )
    } else {
        (String::new(), String::new())
    };
    let unit_suffix = if style == "unit" {
        unit_suffix_en_us(
            options.unit.as_deref().unwrap_or(""),
            options.unit_display.as_deref().unwrap_or("short"),
        )
    } else {
        String::new()
    };
    let percent_suffix = if style == "percent" { "%" } else { "" };

    if value.is_infinite() {
        let sign = match sign_display {
            "never" => "",
            "always" | "exceptZero" => {
                if is_negative {
                    "-"
                } else {
                    "+"
                }
            }
            _ => {
                if is_negative {
                    "-"
                } else {
                    ""
                }
            }
        };
        return format!("{sign}{currency_prefix}∞{currency_suffix}{percent_suffix}{unit_suffix}");
    }

    let abs_val = value.abs();
    let (mut digits, mut point) =
        if abs_val == 0.0 { (vec![b'0'], 1) } else { shortest_decimal_digits(abs_val) };

    if style == "percent" && abs_val != 0.0 {
        point += 2;
    }

    // Compact notation scaling (`K`, `M`, `B`, `T` in en-US).
    let mut compact_shift: i32 = 0;
    if notation == "compact" && abs_val != 0.0 {
        let exp10 = point - 1;
        compact_shift = if exp10 >= 12 {
            12
        } else if exp10 >= 9 {
            9
        } else if exp10 >= 6 {
            6
        } else if exp10 >= 3 {
            3
        } else {
            0
        };
        point -= compact_shift;
    }

    let has_explicit_sig = options.minimum_significant_digits.is_some()
        || options.maximum_significant_digits.is_some();
    let has_explicit_frac =
        options.minimum_fraction_digits.is_some() || options.maximum_fraction_digits.is_some();

    let (mut int_digits, frac_digits) = if has_explicit_sig {
        let min_sig = options.minimum_significant_digits.unwrap_or(1).clamp(1, 21) as usize;
        let max_sig =
            options.maximum_significant_digits.unwrap_or(21).clamp(min_sig as i32, 21) as usize;
        round_to_significant_digits(&mut digits, &mut point, min_sig, max_sig);
        if notation == "compact" && compact_shift < 12 && point > 3 {
            compact_shift += 3;
            point -= 3;
        }
        split_integer_and_fraction(&digits, point, 0, 100, Some(min_sig))
    } else if notation == "compact"
        && !has_explicit_frac
        && compact_shift == 0
        && point <= 1
        && abs_val > 0.0
    {
        // ECMA-402 compact notation uses `morePrecision` of 0 fraction digits
        // and 2 significant digits, so magnitudes < 10 retain up to 2
        // significant digits (e.g. 1.234 -> "1.2", 0.01234 -> "0.012").
        round_to_significant_digits(&mut digits, &mut point, 1, 2);
        split_integer_and_fraction(&digits, point, 0, 100, Some(1))
    } else {
        let (default_min_frac, default_max_frac) = if notation == "compact" && !has_explicit_frac {
            if compact_shift > 0 && point == 1 {
                (0, 1)
            } else {
                (0, 0)
            }
        } else {
            match style {
                "currency" => {
                    let d = currency_default_digits(&normalized_currency_code);
                    (d, d)
                }
                "percent" => (0, 0),
                _ => (0, 3),
            }
        };
        let effective_default_min = match options.maximum_fraction_digits {
            Some(explicit_max) => default_min_frac.min(explicit_max),
            None => default_min_frac,
        };
        let min_frac =
            options.minimum_fraction_digits.unwrap_or(effective_default_min).clamp(0, 100) as usize;
        let max_frac = options
            .maximum_fraction_digits
            .unwrap_or(default_max_frac.max(min_frac as i32))
            .clamp(min_frac as i32, 100) as usize;

        round_to_fraction_digits(&mut digits, &mut point, max_frac);
        if notation == "compact" && compact_shift < 12 && point > 3 {
            compact_shift += 3;
            point -= 3;
            if !has_explicit_frac && point == 1 {
                // Re-round when 999,500 rolled from 1000K into 1M.
                round_to_fraction_digits(&mut digits, &mut point, 1);
            }
        }
        split_integer_and_fraction(&digits, point, min_frac, max_frac, None)
    };

    let min_int = options.minimum_integer_digits.unwrap_or(1).clamp(1, 21) as usize;
    if int_digits.len() < min_int {
        let mut padded = vec![b'0'; min_int - int_digits.len()];
        padded.extend_from_slice(&int_digits);
        int_digits = padded;
    }

    let is_zero = int_digits.iter().all(|&b| b == b'0') && frac_digits.iter().all(|&b| b == b'0');

    let use_grouping = options.use_grouping.unwrap_or(true);
    let min_group_digits =
        if notation == "compact" && options.use_grouping.is_none() { 5 } else { 4 };
    let grouped_int = if use_grouping && int_digits.len() >= min_group_digits {
        let mut out = String::with_capacity(int_digits.len() + int_digits.len() / 3);
        for (i, &b) in int_digits.iter().enumerate() {
            if i > 0 && (int_digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(b as char);
        }
        out
    } else {
        String::from_utf8_lossy(&int_digits).into_owned()
    };

    let number_body = if frac_digits.is_empty() {
        grouped_int
    } else {
        let frac_str = String::from_utf8_lossy(&frac_digits);
        format!("{grouped_int}.{frac_str}")
    };

    let compact_suffix = if notation == "compact" && compact_shift > 0 {
        let is_long = options.compact_display.as_deref() == Some("long");
        match (compact_shift, is_long) {
            (3, false) => "K",
            (6, false) => "M",
            (9, false) => "B",
            (12, false) => "T",
            (3, true) => " thousand",
            (6, true) => " million",
            (9, true) => " billion",
            (12, true) => " trillion",
            _ => "",
        }
    } else {
        ""
    };

    let sign = match sign_display {
        "never" => "",
        "always" => {
            if is_negative {
                "-"
            } else {
                "+"
            }
        }
        "exceptZero" => {
            if is_zero {
                ""
            } else if is_negative {
                "-"
            } else {
                "+"
            }
        }
        _ => {
            // "auto": negative sign for negative non-zero numbers (including negative
            // values that round to zero like -0.001 -> "-0"), while normalizing -0.0 -> "0".
            if is_negative && value != 0.0 {
                "-"
            } else {
                ""
            }
        }
    };

    format!(
        "{sign}{currency_prefix}{number_body}{compact_suffix}{currency_suffix}{percent_suffix}{unit_suffix}"
    )
}

fn round_to_significant_digits(
    digits: &mut Vec<u8>,
    point: &mut i32,
    min_sig: usize,
    max_sig: usize,
) {
    if digits.len() == 1 && digits[0] == b'0' {
        digits.resize(min_sig, b'0');
        return;
    }
    if digits.len() > max_sig {
        let round_up = digits[max_sig] >= b'5';
        digits.truncate(max_sig);
        if round_up && increment_digits(digits) {
            digits.insert(0, b'1');
            digits.pop();
            *point += 1;
        }
    }
    while digits.len() > min_sig && digits.last() == Some(&b'0') {
        digits.pop();
    }
    while digits.len() < min_sig {
        digits.push(b'0');
    }
}

fn round_to_fraction_digits(digits: &mut Vec<u8>, point: &mut i32, max_frac: usize) {
    if digits.len() == 1 && digits[0] == b'0' {
        return;
    }
    let keep = *point + (max_frac as i32);
    if keep < 0 {
        digits.clear();
        digits.push(b'0');
        *point = 1;
        return;
    }
    let keep_usize = keep as usize;
    if keep_usize == 0 {
        let round_up = digits.first().copied().unwrap_or(b'0') >= b'5';
        digits.clear();
        if round_up {
            digits.push(b'1');
            *point = -(max_frac as i32) + 1;
        } else {
            digits.push(b'0');
            *point = 1;
        }
        return;
    }
    if digits.len() > keep_usize {
        let round_up = digits[keep_usize] >= b'5';
        digits.truncate(keep_usize);
        if round_up && increment_digits(digits) {
            digits.insert(0, b'1');
            *point += 1;
        }
    }
}

/// Increments a slice of ASCII decimal digits in place; returns `true` on carry-out.
fn increment_digits(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return false;
        }
    }
    true
}

fn split_integer_and_fraction(
    digits: &[u8],
    point: i32,
    min_frac: usize,
    max_frac: usize,
    sig_min: Option<usize>,
) -> (Vec<u8>, Vec<u8>) {
    if digits.len() == 1 && digits[0] == b'0' {
        let frac_len = if let Some(min_s) = sig_min { min_s.saturating_sub(1) } else { min_frac };
        return (vec![b'0'], vec![b'0'; frac_len]);
    }

    let mut int_digits = Vec::new();
    let mut frac_digits = Vec::new();

    if point <= 0 {
        int_digits.push(b'0');
        let leading_zeros = (-point) as usize;
        frac_digits.extend(std::iter::repeat(b'0').take(leading_zeros));
        frac_digits.extend_from_slice(digits);
    } else {
        let p = point as usize;
        if p >= digits.len() {
            int_digits.extend_from_slice(digits);
            int_digits.extend(std::iter::repeat(b'0').take(p - digits.len()));
        } else {
            int_digits.extend_from_slice(&digits[..p]);
            frac_digits.extend_from_slice(&digits[p..]);
        }
    }

    if sig_min.is_none() {
        if frac_digits.len() > max_frac {
            frac_digits.truncate(max_frac);
        }
        while frac_digits.len() > min_frac && frac_digits.last() == Some(&b'0') {
            frac_digits.pop();
        }
        while frac_digits.len() < min_frac {
            frac_digits.push(b'0');
        }
    }

    (int_digits, frac_digits)
}

fn currency_default_digits(code: &str) -> i32 {
    match code {
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        _ => 2,
    }
}

fn currency_affixes_en_us(code: &str, display: &str) -> (String, String) {
    match display {
        "code" => (format!("{code}\u{00A0}"), String::new()),
        "name" => {
            let name = match code {
                "USD" => "US dollars",
                "EUR" => "euros",
                "GBP" => "British pounds",
                "JPY" => "Japanese yen",
                "CAD" => "Canadian dollars",
                "AUD" => "Australian dollars",
                "CHF" => "Swiss francs",
                "CNY" => "Chinese yuan",
                "INR" => "Indian rupees",
                "KRW" => "South Korean won",
                _ => code,
            };
            (String::new(), format!(" {name}"))
        }
        "narrowSymbol" => {
            let sym = match code {
                "USD" | "CAD" | "AUD" | "NZD" | "HKD" | "SGD" | "TWD" | "MXN" | "ARS" | "CLP"
                | "COP" => "$",
                "EUR" => "€",
                "GBP" => "£",
                "JPY" | "CNY" => "¥",
                "INR" => "₹",
                "KRW" => "₩",
                "BRL" => "R$",
                "ILS" => "₪",
                "VND" => "₫",
                "RUB" => "₽",
                "TRY" => "₺",
                "THB" => "฿",
                "PHP" => "₱",
                _ => return (format!("{code}\u{00A0}"), String::new()),
            };
            (sym.to_string(), String::new())
        }
        _ => {
            let sym = match code {
                "USD" => "$",
                "EUR" => "€",
                "GBP" => "£",
                "JPY" => "¥",
                "CNY" => "CN¥",
                "INR" => "₹",
                "KRW" => "₩",
                "CAD" => "CA$",
                "AUD" => "A$",
                "NZD" => "NZ$",
                "HKD" => "HK$",
                "TWD" => "NT$",
                "BRL" => "R$",
                "MXN" => "MX$",
                "ILS" => "₪",
                "VND" => "₫",
                _ => return (format!("{code}\u{00A0}"), String::new()),
            };
            (sym.to_string(), String::new())
        }
    }
}

fn unit_suffix_en_us(unit: &str, display: &str) -> String {
    if unit.is_empty() {
        return String::new();
    }
    let narrow = display == "narrow";
    match unit {
        "percent" => "%".to_string(),
        "celsius" => "°C".to_string(),
        "fahrenheit" => "°F".to_string(),
        "kilometer-per-hour" => {
            if narrow {
                "km/h".to_string()
            } else {
                " km/h".to_string()
            }
        }
        "mile-per-hour" => {
            if narrow {
                "mph".to_string()
            } else {
                " mph".to_string()
            }
        }
        "kilometer" => {
            if narrow {
                "km".to_string()
            } else {
                " km".to_string()
            }
        }
        "meter" => {
            if narrow {
                "m".to_string()
            } else {
                " m".to_string()
            }
        }
        "centimeter" => {
            if narrow {
                "cm".to_string()
            } else {
                " cm".to_string()
            }
        }
        "millimeter" => {
            if narrow {
                "mm".to_string()
            } else {
                " mm".to_string()
            }
        }
        "mile" => {
            if narrow {
                "mi".to_string()
            } else {
                " mi".to_string()
            }
        }
        "kilogram" => {
            if narrow {
                "kg".to_string()
            } else {
                " kg".to_string()
            }
        }
        "gram" => {
            if narrow {
                "g".to_string()
            } else {
                " g".to_string()
            }
        }
        "pound" => {
            if narrow {
                "lb".to_string()
            } else {
                " lb".to_string()
            }
        }
        "byte" => " byte".to_string(),
        "kilobyte" => {
            if narrow {
                "kB".to_string()
            } else {
                " kB".to_string()
            }
        }
        "megabyte" => {
            if narrow {
                "MB".to_string()
            } else {
                " MB".to_string()
            }
        }
        "gigabyte" => {
            if narrow {
                "GB".to_string()
            } else {
                " GB".to_string()
            }
        }
        "terabyte" => {
            if narrow {
                "TB".to_string()
            } else {
                " TB".to_string()
            }
        }
        "second" => {
            if narrow {
                "s".to_string()
            } else {
                " sec".to_string()
            }
        }
        "millisecond" => {
            if narrow {
                "ms".to_string()
            } else {
                " ms".to_string()
            }
        }
        "minute" => {
            if narrow {
                "m".to_string()
            } else {
                " min".to_string()
            }
        }
        "hour" => {
            if narrow {
                "h".to_string()
            } else {
                " hr".to_string()
            }
        }
        "day" => {
            if narrow {
                "d".to_string()
            } else {
                " days".to_string()
            }
        }
        other => format!(" {other}"),
    }
}

/// The options that format the separator probe for [`parse_number_localized`]:
/// `1234.5` as a grouped decimal with one fraction digit, in `options`' locale.
pub fn parse_separator_probe_options(options: &NumberFormatOptions) -> NumberFormatOptions {
    NumberFormatOptions {
        style: Some("decimal".to_string()),
        use_grouping: Some(true),
        minimum_fraction_digits: Some(1),
        maximum_fraction_digits: Some(1),
        locale: options.locale.clone(),
        ..Default::default()
    }
}

/// Parses `text` as a plain number the way Swift's `Double(String)` and Dart's
/// `double.tryParse` do: an optional sign, digits with at most one `.`, and an
/// optional exponent, with nothing else (not even surrounding whitespace).
/// Returns `None` for anything else, including `""`.
pub fn parse_number_strict(text: &str) -> Option<f64> {
    let body = text.strip_prefix(['-', '+']).unwrap_or(text);
    if body.is_empty() || !is_js_decimal_literal(body) {
        return None;
    }
    text.parse::<f64>().ok()
}

/// The value of a decimal digit in any common numbering system (ASCII,
/// Arabic-Indic, Extended Arabic-Indic, Devanagari, Bengali, full-width).
fn decimal_digit_value(c: char) -> Option<u32> {
    const ZEROS: [u32; 6] = [0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xFF10];
    let cp = c as u32;
    ZEROS.iter().find(|&&z| cp >= z && cp < z + 10).map(|&z| cp - z)
}

fn is_parse_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{00A0}' | '\u{202F}' | '\u{200F}' | '\u{200E}' | '\u{061C}')
}

/// Parses `text` written in the format that produced the two probes, the
/// inverse of `formatNumber` with the same options:
///
/// - `separator_probe` is `1234.5` formatted as a plain decimal in the target locale with one
///   fraction digit and grouping (`"1,234.5"`, `"1.234,5"`, `"١٬٢٣٤٫٥"`). It gives the decimal and
///   grouping separators.
/// - `affix_probe` is `0` formatted with the caller's full options (`"$0.00"`, `"0 €"`, `"0%"`).
///   The text around its digits is the prefix and suffix (currency symbol, percent sign) that the
///   input may carry.
///
/// Grouping separators are dropped, digits in any common numbering system are
/// accepted, and `percent` divides the result by 100. Returns `None` when
/// anything is left over: `parseNumber("12abc", …)` is `null`, not `12`.
pub fn parse_number_localized(
    text: &str,
    separator_probe: &str,
    affix_probe: &str,
    percent: bool,
) -> Option<f64> {
    let probe: Vec<char> = separator_probe.chars().collect();
    let digit_positions: Vec<usize> =
        (0..probe.len()).filter(|&i| decimal_digit_value(probe[i]).is_some()).collect();
    let (&last, rest) = digit_positions.split_last()?;
    let decimal = rest.last().and_then(|&prev| (last > prev + 1).then(|| probe[prev + 1]));
    let group = (digit_positions.len() >= 2 && digit_positions[1] > digit_positions[0] + 1)
        .then(|| probe[digit_positions[0] + 1]);

    let affix: Vec<char> = affix_probe.chars().collect();
    let first_digit = affix.iter().position(|&c| decimal_digit_value(c).is_some());
    let last_digit = affix.iter().rposition(|&c| decimal_digit_value(c).is_some());
    let (prefix, suffix): (String, String) = match (first_digit, last_digit) {
        (Some(f), Some(l)) => (
            affix[..f].iter().filter(|c| !is_parse_space(**c)).collect(),
            affix[l + 1..].iter().filter(|c| !is_parse_space(**c)).collect(),
        ),
        _ => (String::new(), String::new()),
    };

    let mut body: String = text.chars().filter(|c| !is_parse_space(*c)).collect();
    let mut negative = false;
    let strip_sign = |s: &mut String, negative: &mut bool| {
        for sign in ['-', '\u{2212}', '+'] {
            if let Some(rest) = s.strip_prefix(sign) {
                *negative = sign != '+';
                *s = rest.to_string();
                return;
            }
        }
    };
    strip_sign(&mut body, &mut negative);
    if !prefix.is_empty() {
        if let Some(rest) = body.strip_prefix(prefix.as_str()) {
            body = rest.to_string();
        }
    }
    if !negative {
        strip_sign(&mut body, &mut negative);
    }
    if !suffix.is_empty() {
        if let Some(rest) = body.strip_suffix(suffix.as_str()) {
            body = rest.to_string();
        }
    }

    let mut ascii = String::with_capacity(body.len());
    let mut seen_decimal = false;
    for c in body.chars() {
        if let Some(d) = decimal_digit_value(c) {
            ascii.push(char::from_digit(d, 10)?);
        } else if Some(c) == decimal && !seen_decimal {
            seen_decimal = true;
            ascii.push('.');
        } else if Some(c) == group && !seen_decimal {
            continue;
        } else {
            return None;
        }
    }
    if !ascii.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: f64 = ascii.parse().ok()?;
    let value = if negative { -value } else { value };
    Some(if percent { value / 100.0 } else { value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_format_to_fixed_matches_ecmascript() {
        assert_eq!(format_to_fixed(123.456, Some(2.0)), "123.46");
        assert_eq!(format_to_fixed(1.005, Some(2.0)), "1.00");
        assert_eq!(format_to_fixed(1.25, Some(1.0)), "1.3");
        assert_eq!(format_to_fixed(2.5, Some(0.0)), "3");
        assert_eq!(format_to_fixed(-2.5, Some(0.0)), "-3");
        assert_eq!(format_to_fixed(2.345, Some(2.0)), "2.35");
        assert_eq!(format_to_fixed(42.0, None), "42");
        assert_eq!(format_to_fixed(42.0, Some(3.0)), "42.000");
        assert_eq!(format_to_fixed(0.0, Some(2.0)), "0.00");
        assert_eq!(format_to_fixed(-0.0, Some(2.0)), "0.00");
        assert_eq!(format_to_fixed(-0.0001, Some(2.0)), "-0.00");
        assert_eq!(format_to_fixed(f64::NAN, Some(2.0)), "NaN");
        assert_eq!(format_to_fixed(f64::INFINITY, Some(2.0)), "Infinity");
        assert_eq!(format_to_fixed(f64::NEG_INFINITY, Some(2.0)), "-Infinity");
        assert_eq!(format_to_fixed(1e21, Some(2.0)), "1e+21");
    }

    #[test]
    fn test_js_parse_int_matches_ecmascript() {
        assert_eq!(js_parse_int("42", None), 42.0);
        assert_eq!(js_parse_int("  -42px", Some(10.0)), -42.0);
        assert_eq!(js_parse_int("+077", None), 77.0);
        assert_eq!(js_parse_int("0xff", None), 255.0);
        assert_eq!(js_parse_int("-0X10", None), -16.0);
        assert_eq!(js_parse_int("0x10", Some(16.0)), 16.0);
        assert_eq!(js_parse_int("0x10", Some(10.0)), 0.0);
        assert_eq!(js_parse_int("0x10", Some(0.0)), 16.0);
        assert_eq!(js_parse_int("0x10", Some(f64::NAN)), 16.0);
        assert_eq!(js_parse_int("0x10", Some(f64::INFINITY)), 16.0);
        assert_eq!(js_parse_int("101", Some(2.0)), 5.0);
        assert_eq!(js_parse_int("zz", Some(36.0)), 1295.0);
        assert!(js_parse_int("10", Some(1.0)).is_nan());
        assert!(js_parse_int("10", Some(37.0)).is_nan());
        assert!(js_parse_int("abc", Some(10.0)).is_nan());
        assert!(js_parse_int("", None).is_nan());
        assert!(js_parse_int("   ", None).is_nan());
    }

    #[test]
    fn test_format_to_exponential_matches_ecmascript() {
        assert_eq!(format_to_exponential(123.456, None), "1.23456e+2");
        assert_eq!(format_to_exponential(100.0, None), "1e+2");
        assert_eq!(format_to_exponential(0.0, None), "0e+0");
        assert_eq!(format_to_exponential(-0.0, None), "0e+0");
        assert_eq!(format_to_exponential(-0.0, Some(2.0)), "0.00e+0");
        assert_eq!(format_to_exponential(123.456, Some(2.0)), "1.23e+2");
        assert_eq!(format_to_exponential(123.456, Some(0.0)), "1e+2");
        assert_eq!(format_to_exponential(1.25, Some(1.0)), "1.3e+0");
        assert_eq!(format_to_exponential(25.0, Some(0.0)), "3e+1");
        assert_eq!(format_to_exponential(9.5, Some(0.0)), "1e+1");
        assert_eq!(format_to_exponential(-0.005, Some(2.0)), "-5.00e-3");
        assert_eq!(format_to_exponential(f64::NAN, Some(2.0)), "NaN");
        assert_eq!(format_to_exponential(f64::INFINITY, Some(2.0)), "Infinity");
        assert_eq!(format_to_exponential(f64::NEG_INFINITY, Some(2.0)), "-Infinity");
    }

    #[test]
    fn test_format_to_precision_matches_ecmascript() {
        assert_eq!(format_to_precision(123.456, None), "123.456");
        assert_eq!(format_to_precision(123.456, Some(4.0)), "123.5");
        assert_eq!(format_to_precision(123.456, Some(2.0)), "1.2e+2");
        assert_eq!(format_to_precision(123.4, Some(3.0)), "123");
        assert_eq!(format_to_precision(0.00123, Some(2.0)), "0.0012");
        assert_eq!(format_to_precision(0.000000123, Some(2.0)), "1.2e-7");
        assert_eq!(format_to_precision(1.25, Some(2.0)), "1.3");
        assert_eq!(format_to_precision(0.0, Some(1.0)), "0");
        assert_eq!(format_to_precision(0.0, Some(3.0)), "0.00");
        assert_eq!(format_to_precision(-0.0, Some(3.0)), "0.00");
        assert_eq!(format_to_precision(f64::NAN, Some(2.0)), "NaN");
        assert_eq!(format_to_precision(f64::INFINITY, Some(2.0)), "Infinity");
        assert_eq!(format_to_precision(f64::NEG_INFINITY, Some(2.0)), "-Infinity");
    }

    #[test]
    fn test_format_number_fallback_presets_and_options() {
        // Default decimal
        assert_eq!(format_number_fallback(1234.5, &NumberFormatOptions::default()), "1,234.5");
        assert_eq!(
            format_number_fallback(1234567.8912, &NumberFormatOptions::from_preset("decimal")),
            "1,234,567.891"
        );

        // Integer preset
        assert_eq!(
            format_number_fallback(1234.5, &NumberFormatOptions::from_preset("integer")),
            "1,235"
        );

        // Percent preset
        assert_eq!(
            format_number_fallback(0.256, &NumberFormatOptions::from_preset("percent")),
            "26%"
        );

        // Half-expand rounding on shortest decimal representation (unlike toFixed)
        let frac2 = NumberFormatOptions::from_json_value(&json!({
            "maximumFractionDigits": 2
        }));
        assert_eq!(format_number_fallback(2.345, &frac2), "2.35");
        assert_eq!(format_number_fallback(1.005, &frac2), "1.01");

        // Compact preset
        assert_eq!(
            format_number_fallback(1234567.0, &NumberFormatOptions::from_preset("compact")),
            "1.2M"
        );
        assert_eq!(
            format_number_fallback(1500.0, &NumberFormatOptions::from_preset("compact")),
            "1.5K"
        );
        assert_eq!(
            format_number_fallback(12345.0, &NumberFormatOptions::from_preset("compact")),
            "12K"
        );
        assert_eq!(
            format_number_fallback(999.0, &NumberFormatOptions::from_preset("compact")),
            "999"
        );

        // Currency presets
        assert_eq!(
            format_number_fallback(-1234.5, &NumberFormatOptions::from_preset("currency:USD")),
            "-$1,234.50"
        );
        assert_eq!(
            format_number_fallback(1234.5, &NumberFormatOptions::from_preset("currency:EUR")),
            "€1,234.50"
        );
        assert_eq!(
            format_number_fallback(1234.5, &NumberFormatOptions::from_preset("currency:JPY")),
            "¥1,235"
        );
        assert_eq!(
            format_number_fallback(1234.5, &NumberFormatOptions::from_preset("currency:CHF")),
            "CHF\u{00A0}1,234.50"
        );

        // Sign display
        let sign_always = NumberFormatOptions::from_json_value(&json!({
            "signDisplay": "always"
        }));
        assert_eq!(format_number_fallback(42.0, &sign_always), "+42");
        assert_eq!(format_number_fallback(0.0, &sign_always), "+0");

        let sign_except_zero = NumberFormatOptions::from_json_value(&json!({
            "signDisplay": "exceptZero"
        }));
        assert_eq!(format_number_fallback(42.0, &sign_except_zero), "+42");
        assert_eq!(format_number_fallback(0.0, &sign_except_zero), "0");

        // Grouping disabled
        let no_group = NumberFormatOptions::from_json_value(&json!({
            "useGrouping": false
        }));
        assert_eq!(format_number_fallback(1234567.5, &no_group), "1234567.5");

        // Significant digits
        let sig3 = NumberFormatOptions::from_json_value(&json!({
            "maximumSignificantDigits": 3
        }));
        assert_eq!(format_number_fallback(123456.0, &sig3), "123,000");

        // Special values and large numbers
        assert_eq!(format_number_fallback(f64::NAN, &NumberFormatOptions::default()), "NaN");
        assert_eq!(format_number_fallback(f64::INFINITY, &NumberFormatOptions::default()), "∞");
        assert_eq!(
            format_number_fallback(f64::NEG_INFINITY, &NumberFormatOptions::default()),
            "-∞"
        );
        assert_eq!(
            format_number_fallback(1e21, &NumberFormatOptions::default()),
            "1,000,000,000,000,000,000,000"
        );

        // Edge cases from audit:
        // 1. Currency with explicit maximumFractionDigits < default_min_frac
        let usd_mxfd0 = NumberFormatOptions::from_json_value(&json!({
            "style": "currency",
            "currency": "USD",
            "maximumFractionDigits": 0
        }));
        assert_eq!(format_number_fallback(1234.5, &usd_mxfd0), "$1,235");

        // 2. Compact < 100 uses 2 significant digits
        assert_eq!(
            format_number_fallback(1.234, &NumberFormatOptions::from_preset("compact")),
            "1.2"
        );
        assert_eq!(
            format_number_fallback(0.01234, &NumberFormatOptions::from_preset("compact")),
            "0.012"
        );

        // 3. Negative values rounding to zero preserve '-' sign (while -0.0 -> "0")
        assert_eq!(format_number_fallback(-0.0001, &NumberFormatOptions::default()), "-0");
        assert_eq!(format_number_fallback(-0.0, &NumberFormatOptions::default()), "0");

        // 4. Compact min2 grouping (1e15 -> "1000T") and sig-digits rollover (999.9 maxSig 2 ->
        //    "1K")
        assert_eq!(
            format_number_fallback(1e15, &NumberFormatOptions::from_preset("compact")),
            "1000T"
        );
        let compact_sig2 = NumberFormatOptions::from_json_value(&json!({
            "notation": "compact",
            "maximumSignificantDigits": 2
        }));
        assert_eq!(format_number_fallback(999.9, &compact_sig2), "1K");

        // 5. Case-insensitive currency preset
        assert_eq!(
            format_number_fallback(5.0, &NumberFormatOptions::from_preset("Currency:eur")),
            "€5.00"
        );
    }

    #[test]
    fn parse_number_strict_matches_swift_double_init() {
        assert_eq!(parse_number_strict("79.99"), Some(79.99));
        assert_eq!(parse_number_strict("-1e3"), Some(-1000.0));
        assert_eq!(parse_number_strict(".5"), Some(0.5));
        assert_eq!(parse_number_strict("12abc"), None);
        assert_eq!(parse_number_strict(" 1"), None);
        assert_eq!(parse_number_strict(""), None);
        assert_eq!(parse_number_strict("$1"), None);
    }

    #[test]
    fn parse_number_localized_inverts_the_probe_format() {
        // en-US currency.
        assert_eq!(parse_number_localized("$1,234.50", "1,234.5", "$0.00", false), Some(1234.5));
        assert_eq!(parse_number_localized("-$79.99", "1,234.5", "$0.00", false), Some(-79.99));
        assert_eq!(parse_number_localized("79.99", "1,234.5", "$0.00", false), Some(79.99));
        // de-DE currency with a suffix and a narrow no-break space.
        assert_eq!(
            parse_number_localized("1.234,56\u{00A0}€", "1.234,5", "0,00\u{00A0}€", false),
            Some(1234.56)
        );
        // Arabic-Indic digits and separators.
        assert_eq!(parse_number_localized("١٬٢٣٤٫٥", "١٬٢٣٤٫٥", "٠", false), Some(1234.5));
        // Percent divides by 100.
        assert_eq!(parse_number_localized("25%", "1,234.5", "0%", true), Some(0.25));
        // Leftovers fail instead of being dropped.
        assert_eq!(parse_number_localized("12abc", "1,234.5", "$0.00", false), None);
        assert_eq!(parse_number_localized("1.2.3", "1,234.5", "0", false), None);
        assert_eq!(parse_number_localized("$", "1,234.5", "$0.00", false), None);
    }
}
