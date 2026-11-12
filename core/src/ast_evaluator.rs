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

#[cfg(test)]
use crate::expr_rust_proto::expr::{
    create_struct::Entry as ProtoStructEntry, CreateStruct as ProtoStruct,
};
use crate::regex::Regex;
use crate::{
    encode_uri_component, ConstantKindOneof, ExprKindOneof, ProtoComprehensionView, ProtoExpr,
    ProtoExprView, ProtoListView, ProtoSelectView, StateStore,
};
#[cfg(test)]
use crate::{ProtoCall, ProtoComprehension, ProtoConstant, ProtoIdent, ProtoList, ProtoSelect};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum EvaluatedValue {
    String(String),
    Number(f64),
    Boolean(bool),
    Null,
    Object(HashMap<String, EvaluatedValue>),
    Array(Vec<EvaluatedValue>),
}

impl EvaluatedValue {
    pub fn from_json(val: &serde_json::Value) -> Self {
        match val {
            serde_json::Value::Null => EvaluatedValue::Null,
            serde_json::Value::Bool(b) => EvaluatedValue::Boolean(*b),
            serde_json::Value::Number(n) => EvaluatedValue::Number(n.as_f64().unwrap_or(0.0)),
            serde_json::Value::String(s) => EvaluatedValue::String(s.clone()),
            serde_json::Value::Array(arr) => {
                EvaluatedValue::Array(arr.iter().map(Self::from_json).collect())
            }
            serde_json::Value::Object(obj) => {
                let mut map = HashMap::new();
                for (k, v) in obj {
                    map.insert(k.clone(), Self::from_json(v));
                }
                EvaluatedValue::Object(map)
            }
        }
    }

    pub fn as_list(&self) -> Option<&[EvaluatedValue]> {
        match self {
            EvaluatedValue::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            EvaluatedValue::Boolean(b) => Some(*b),
            _ => None,
        }
    }

    pub fn to_json_value(&self) -> serde_json::Value {
        match self {
            EvaluatedValue::Null => serde_json::Value::Null,
            EvaluatedValue::Boolean(b) => serde_json::Value::Bool(*b),
            EvaluatedValue::Number(n) => {
                if n.is_finite()
                    && n.fract() == 0.0
                    && *n >= (i64::MIN as f64)
                    && *n < (i64::MAX as f64)
                {
                    serde_json::Value::Number((*n as i64).into())
                } else if let Some(num) = serde_json::Number::from_f64(*n) {
                    serde_json::Value::Number(num)
                } else {
                    serde_json::Value::Null
                }
            }
            EvaluatedValue::String(s) => serde_json::Value::String(s.clone()),
            EvaluatedValue::Array(arr) => {
                serde_json::Value::Array(arr.iter().map(|v| v.to_json_value()).collect())
            }
            EvaluatedValue::Object(obj) => {
                let mut keys: Vec<&String> = obj.keys().collect();
                keys.sort_unstable();
                let mut map = serde_json::Map::with_capacity(keys.len());
                for k in keys {
                    if let Some(v) = obj.get(k) {
                        map.insert(k.clone(), v.to_json_value());
                    }
                }
                serde_json::Value::Object(map)
            }
        }
    }
}

/// The segments of a dotted state path. A bracketed segment (`[pkg.ext]`, the
/// key a protobuf extension field is published under) is one segment even
/// when it holds dots. Allocates nothing.
pub(crate) fn path_segments(path: &str) -> PathSegments<'_> {
    PathSegments { rest: Some(path) }
}

/// Iterator returned by [`path_segments`].
pub(crate) struct PathSegments<'a> {
    rest: Option<&'a str>,
}

impl<'a> Iterator for PathSegments<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let rest = self.rest?;
        match first_separator(rest) {
            Some(i) => {
                self.rest = Some(&rest[i + 1..]);
                Some(&rest[..i])
            }
            None => {
                self.rest = None;
                Some(rest)
            }
        }
    }
}

/// Byte offset of the first dot in `path` outside brackets.
#[inline]
fn first_separator(path: &str) -> Option<usize> {
    let bytes = path.as_bytes();
    // The common case has no brackets: a plain byte search.
    if !bytes.contains(&b'[') {
        return bytes.iter().position(|&b| b == b'.');
    }
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'.' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// The first segment of a dotted state path (see [`path_segments`]).
#[inline]
pub(crate) fn first_path_segment(path: &str) -> &str {
    match first_separator(path) {
        Some(i) => &path[..i],
        None => path,
    }
}

/// Byte offsets of the dots in `path` that separate segments (see
/// [`path_segments`]), in order.
pub(crate) fn path_separator_offsets(path: &str) -> Vec<usize> {
    let mut depth = 0usize;
    let mut offsets = Vec::new();
    for (i, b) in path.bytes().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'.' if depth == 0 => offsets.push(i),
            _ => {}
        }
    }
    offsets
}

/// One step of a path walk: an object's field, or a list's element when the
/// segment is a decimal index.
#[inline]
pub(crate) fn step_into<'v>(
    value: &'v EvaluatedValue,
    segment: &str,
) -> Option<&'v EvaluatedValue> {
    match value {
        EvaluatedValue::Object(fields) => fields.get(segment),
        EvaluatedValue::Array(items) => {
            if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            items.get(segment.parse::<usize>().ok()?)
        }
        _ => None,
    }
}

/// The value at dotted `path` inside `root`, borrowed (nothing is copied);
/// `None` when a hop is missing or not an object or list.
pub(crate) fn walk_value<'v>(root: &'v EvaluatedValue, path: &str) -> Option<&'v EvaluatedValue> {
    let mut cur = root;
    for segment in path_segments(path) {
        cur = step_into(cur, segment)?;
    }
    Some(cur)
}

/// The typed reading of a state store entry's text: the store keeps strings,
/// so a number, boolean, `null`, list or object authored as `useState(...)`
/// is recognised from its spelling. (A string that spells a number reads as
/// the number; T1 in the refactor plan.)
pub fn decode_state_value(val: String) -> EvaluatedValue {
    if let Ok(n) = val.parse::<f64>() {
        return EvaluatedValue::Number(n);
    }
    if let Ok(b) = val.parse::<bool>() {
        return EvaluatedValue::Boolean(b);
    }
    if val == "null" {
        return EvaluatedValue::Null;
    }
    if (val.starts_with('[') && val.ends_with(']')) || (val.starts_with('{') && val.ends_with('}'))
    {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&val) {
            return EvaluatedValue::from_json(&parsed);
        }
    }
    EvaluatedValue::String(val)
}

impl EvaluatedValue {
    /// JavaScript's ToBoolean, which is what `&&`, `||`, `!`, `?:` and
    /// `Boolean()` see on the web: `0`, `NaN`, `""` and null are false;
    /// an object or a list is true whatever it holds (`[] && x` is `x`).
    pub fn is_truthy(&self) -> bool {
        match self {
            EvaluatedValue::Null => false,
            EvaluatedValue::Boolean(b) => *b,
            EvaluatedValue::Number(n) => *n != 0.0 && !n.is_nan(),
            EvaluatedValue::String(s) => !s.is_empty(),
            EvaluatedValue::Object(_) | EvaluatedValue::Array(_) => true,
        }
    }

    /// JavaScript's ToNumber, which is what the arithmetic operators,
    /// `Math.*` and `Number()` see on the web. It never fails: null is 0, a
    /// boolean is 0 or 1, text is read by the JavaScript numeric grammar
    /// (`js_string_to_number`), a list reads as its joined text and an
    /// object as `[object Object]`, so anything that is not a number is
    /// `NaN` rather than an error.
    pub fn to_number(&self) -> f64 {
        match self {
            EvaluatedValue::Null => 0.0,
            EvaluatedValue::Boolean(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            EvaluatedValue::Number(n) => *n,
            EvaluatedValue::String(s) => js_string_to_number(s),
            EvaluatedValue::Array(_) | EvaluatedValue::Object(_) => {
                js_string_to_number(&self.coerce_to_string())
            }
        }
    }

    pub fn as_f64(&self) -> Result<f64, String> {
        match self {
            EvaluatedValue::Number(n) => Ok(*n),
            EvaluatedValue::String(s) => {
                s.parse::<f64>().map_err(|e| format!("Cannot parse string as number: {}", e))
            }
            EvaluatedValue::Boolean(b) => Ok(if *b { 1.0 } else { 0.0 }),
            _ => Err(format!("Cannot convert {:?} to number", self)),
        }
    }

    /// JavaScript's ToString: numbers print as `Number.prototype.toString`
    /// prints them (`js_number_to_string`), a list joins its elements with
    /// commas and prints a null element as nothing, as `Array.prototype.join`
    /// does.
    pub fn coerce_to_string(&self) -> String {
        match self {
            EvaluatedValue::Null => "null".to_string(),
            EvaluatedValue::Boolean(b) => b.to_string(),
            EvaluatedValue::Number(n) => js_number_to_string(*n),
            EvaluatedValue::String(s) => s.clone(),
            EvaluatedValue::Object(_) => "[object Object]".to_string(),
            EvaluatedValue::Array(arr) => arr
                .iter()
                .map(|v| match v {
                    EvaluatedValue::Null => String::new(),
                    other => other.coerce_to_string(),
                })
                .collect::<Vec<String>>()
                .join(","),
        }
    }

    /// Formats an `EvaluatedValue` the way a string-keyed state store holds it:
    /// strings as-is, numbers and booleans in JS spelling, `Null` as empty string,
    /// and arrays and objects as JSON text.
    pub fn to_state_string(&self) -> String {
        match self {
            EvaluatedValue::Null => String::new(),
            EvaluatedValue::Boolean(b) => b.to_string(),
            EvaluatedValue::Number(n) => js_number_to_string(*n),
            EvaluatedValue::String(s) => s.clone(),
            EvaluatedValue::Array(_) | EvaluatedValue::Object(_) => {
                self.to_json_value().to_string()
            }
        }
    }
}

/// `Number.prototype.toString()` (ECMA-262 Number::toString, radix 10):
/// the shortest digits that round-trip, positional between `1e-7` and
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
    // Rust's `{:e}` prints the shortest round-trip digits as `d.ddde±x`.
    let sci = format!("{:e}", n.abs());
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    // The value is 0.<digits> x 10^point.
    let point = exponent + 1;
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

/// ECMA-262 StringToNumber: trimmed; empty is 0; an optionally signed
/// decimal literal or `Infinity`; an unsigned `0x`, `0o` or `0b` integer;
/// anything else `NaN`. Rust's `f64::from_str` is both wider (`inf`, `nan`,
/// `infinity`, any case) and narrower (no radix prefixes), so it only runs
/// on text the JavaScript grammar admits.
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
        // Unsigned: a radix prefix is allowed.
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

/// `digits[.digits][e[+-]digits]` or `.digits[e[+-]digits]`, nothing else.
pub(crate) fn is_js_decimal_literal(s: &str) -> bool {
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

/// ECMA-262 `parseFloat(string)`: trims leading whitespace, parses the longest
/// valid `StrDecimalLiteral` prefix (or `±Infinity`), and returns `NaN` when no
/// prefix matches.
pub fn js_parse_float(s: &str) -> f64 {
    let text = s.trim_start();
    if text.is_empty() {
        return f64::NAN;
    }
    let (sign, body) = match text.as_bytes()[0] {
        b'-' => (-1.0, &text[1..]),
        b'+' => (1.0, &text[1..]),
        _ => (1.0, text),
    };
    if body.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    let b = body.as_bytes();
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
        return f64::NAN;
    }
    let mantissa_end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut exp_i = i + 1;
        if exp_i < b.len() && (b[exp_i] == b'+' || b[exp_i] == b'-') {
            exp_i += 1;
        }
        let exp_start = exp_i;
        while exp_i < b.len() && b[exp_i].is_ascii_digit() {
            exp_i += 1;
        }
        if exp_i > exp_start {
            i = exp_i;
        } else {
            i = mantissa_end;
        }
    }
    body[..i].parse::<f64>().map(|v| sign * v).unwrap_or(f64::NAN)
}

/// `Math.round`: halves round toward positive infinity (`-2.5` is `-2`),
/// where Rust's `f64::round` rounds them away from zero.
pub(crate) fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `Math.min` / `Math.max` over already-converted numbers: `NaN` wins, an
/// empty argument list is the identity (`Infinity` / `-Infinity`).
pub(crate) fn js_extremum(values: &[f64], min: bool) -> f64 {
    let mut acc = if min { f64::INFINITY } else { f64::NEG_INFINITY };
    for &v in values {
        if v.is_nan() {
            return f64::NAN;
        }
        acc = if min { acc.min(v) } else { acc.max(v) };
    }
    acc
}

/// SameValueZero, the equality `Array.prototype.includes` uses: strict,
/// except that `NaN` finds `NaN`.
pub(crate) fn same_value_zero(a: &EvaluatedValue, b: &EvaluatedValue) -> bool {
    match (a, b) {
        (EvaluatedValue::Number(x), EvaluatedValue::Number(y)) => {
            x == y || (x.is_nan() && y.is_nan())
        }
        _ => a == b,
    }
}

/// A key that reads as a non-negative integer position.
pub(crate) fn integer_index(key: &EvaluatedValue) -> Option<usize> {
    let n = key.to_number();
    if n.fract() == 0.0 && n >= 0.0 && n < u32::MAX as f64 {
        Some(n as usize)
    } else {
        None
    }
}

/// `target[key]` as JavaScript reads it, with the binding language's one
/// absent value: a list by position, an object by key text, a string by
/// UTF-16 position; anything missing (JavaScript's `undefined`) is null.
pub(crate) fn index_value(target: &EvaluatedValue, key: &EvaluatedValue) -> EvaluatedValue {
    match target {
        EvaluatedValue::Array(items) => {
            integer_index(key).and_then(|i| items.get(i).cloned()).unwrap_or(EvaluatedValue::Null)
        }
        EvaluatedValue::Object(map) => {
            map.get(&key.coerce_to_string()).cloned().unwrap_or(EvaluatedValue::Null)
        }
        EvaluatedValue::String(s) => integer_index(key)
            .and_then(|i| s.encode_utf16().nth(i))
            .map(|unit| EvaluatedValue::String(String::from_utf16_lossy(&[unit])))
            .unwrap_or(EvaluatedValue::Null),
        _ => EvaluatedValue::Null,
    }
}

/// `slice(start, end)` bounds over a length, as JavaScript clamps them:
/// negative counts from the end, the end defaults to the length, and an
/// end before the start is empty.
pub(crate) fn slice_bounds(len: usize, start: i64, end: Option<i64>) -> (usize, usize) {
    let len_i = len as i64;
    let clamp = |i: i64| (if i < 0 { (len_i + i).max(0) } else { i.min(len_i) }) as usize;
    let start = clamp(start);
    let end = end.map_or(len, clamp).max(start);
    (start, end)
}

pub(crate) fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let y = y + (if m <= 2 { 1 } else { 0 });
    (y, m, d)
}

/// Civil date-time to epoch milliseconds. Every operand can originate in a
/// layout or in state, so the arithmetic saturates instead of overflowing;
/// callers already treat out-of-range results as invalid dates.
pub(crate) fn civil_to_epoch_ms(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64, ms: i64) -> i64 {
    let y_adj = y.saturating_sub(if m <= 2 { 1 } else { 0 });
    let era = (if y_adj >= 0 { y_adj } else { y_adj.saturating_sub(399) }) / 400;
    let yoe = y_adj.saturating_sub(era.saturating_mul(400));
    let month_index = if m > 2 { m.saturating_sub(3) } else { m.saturating_add(9) };
    let doy =
        (month_index.saturating_mul(153).saturating_add(2) / 5).saturating_add(d).saturating_sub(1);
    let doe = yoe
        .saturating_mul(365)
        .saturating_add(yoe / 4)
        .saturating_sub(yoe / 100)
        .saturating_add(doy);
    let days = era.saturating_mul(146097).saturating_add(doe).saturating_sub(719468);
    let secs = days
        .saturating_mul(86400)
        .saturating_add(hh.saturating_mul(3600))
        .saturating_add(mm.saturating_mul(60))
        .saturating_add(ss);
    secs.saturating_mul(1000).saturating_add(ms)
}

/// ECMA-262 `MakeDay(year, month, date)`: the day number, or NaN. A month
/// past December (or before January) rolls the year.
pub(crate) fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !year.is_finite() || !month.is_finite() || !date.is_finite() {
        return f64::NAN;
    }
    let (y, m, dt) = (year.trunc(), month.trunc(), date.trunc());
    let ym = y + (m / 12.0).floor();
    // Past any time value `time_clip` keeps (a year is 3.15e10 ms, and the
    // ECMA-262 range is about +/-285,616 years), and comfortably inside
    // where the integer year arithmetic below cannot saturate.
    if ym.abs() > 2.7e8 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0);
    let first = civil_to_epoch_ms(ym as i64, mn as i64 + 1, 1, 0, 0, 0, 0) / 86_400_000;
    first as f64 + dt - 1.0
}

/// ECMA-262 `MakeTime(hour, min, sec, ms)`, in milliseconds, or NaN.
pub(crate) fn make_time(h: f64, m: f64, s: f64, ms: f64) -> f64 {
    if !h.is_finite() || !m.is_finite() || !s.is_finite() || !ms.is_finite() {
        return f64::NAN;
    }
    h.trunc() * 3_600_000.0 + m.trunc() * 60_000.0 + s.trunc() * 1000.0 + ms.trunc()
}

/// ECMA-262 `TimeClip`: NaN past ±8.64e15 ms (±100,000,000 days), else
/// the integer.
pub(crate) fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > 8.64e15 {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

/// `Date.UTC(year, month, date, hours, minutes, seconds, ms)` as ECMA-262
/// has it: a year from 0 to 99 is 1900 + year; a non-finite argument or a
/// result the clip drops is NaN. Floating point throughout, so no argument
/// can overflow an integer.
pub(crate) fn js_date_utc(f: [f64; 7]) -> f64 {
    let year = f[0];
    let yr = if year.is_finite() && (0.0..=99.0).contains(&year.trunc()) {
        1900.0 + year.trunc()
    } else {
        year
    };
    let day = make_day(yr, f[1], f[2]);
    let time = make_time(f[3], f[4], f[5], f[6]);
    if !day.is_finite() || !time.is_finite() {
        return f64::NAN;
    }
    time_clip(day * 86_400_000.0 + time)
}

pub(crate) fn decompose_epoch_ms(ts_millis: i64) -> (i64, u8, u8, u8, u8, u8, u8, i64) {
    let secs = if ts_millis >= 0 { ts_millis / 1000 } else { (ts_millis - 999) / 1000 };
    let days = if secs >= 0 { secs / 86400 } else { (secs - 86399) / 86400 };
    let mut rem_secs = secs % 86400;
    if rem_secs < 0 {
        rem_secs += 86400;
    }
    let hours = (rem_secs / 3600) as u8;
    let minutes = ((rem_secs % 3600) / 60) as u8;
    let seconds = (rem_secs % 60) as u8;
    let millis = (((ts_millis % 1000) + 1000) % 1000) as i64;
    let (year, month, day) = civil_from_days(days);
    let day_of_week = (((days + 4) % 7 + 7) % 7) as u8;
    (year as i64, (month - 1) as u8, day as u8, day_of_week, hours, minutes, seconds, millis)
}

lazy_static::lazy_static! {
    // The date-time string format of ECMA-262 `Date.parse`: a date, an
    // optional time with optional fractional seconds, an optional `Z` or
    // `±HH:MM` offset. Anchored, so trailing text is not a date.
    static ref ISO_DATE_REGEX: Option<Regex> = Regex::new(
        r"^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?)?(Z|[+-]\d{2}:?\d{2})?$"
    ).ok();
    static ref COMPILED_REGEX_CACHE: std::sync::RwLock<std::collections::HashMap<String, Regex>> =
        std::sync::RwLock::new(std::collections::HashMap::new());
}

/// Clears all cached compiled regex-lite NFAs to reclaim memory on OS pressure events.
pub fn clear_regex_cache() {
    if let Ok(mut cache) = COMPILED_REGEX_CACHE.write() {
        cache.clear();
    }
}

pub(crate) fn parse_iso_date_to_epoch_ms(s: &str) -> Option<i64> {
    let caps = ISO_DATE_REGEX.as_ref()?.captures(s)?;
    let y: i64 = caps.get(1)?.as_str().parse().ok()?;
    let m: i64 = caps.get(2)?.as_str().parse().ok()?;
    let d: i64 = caps.get(3)?.as_str().parse().ok()?;
    let hh: i64 = caps.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let mm: i64 = caps.get(5).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let ss: i64 = caps.get(6).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    // Milliseconds: the first three fraction digits, right-padded.
    let ms: i64 = caps
        .get(7)
        .map(|m| format!("{:0<3}", &m.as_str()[..m.as_str().len().min(3)]))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    // A local time with an offset is that many minutes ahead of UTC. A
    // time without one is read as UTC: this evaluator has no zone, where
    // `Date.parse` would read the host's.
    let offset_ms: i64 = match caps.get(8).map(|m| m.as_str()) {
        Some(z) if z != "Z" => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let digits: String = z[1..].chars().filter(|c| c.is_ascii_digit()).collect();
            let oh: i64 = digits.get(..2).and_then(|t| t.parse().ok()).unwrap_or(0);
            let om: i64 = digits.get(2..4).and_then(|t| t.parse().ok()).unwrap_or(0);
            sign * (oh * 60 + om) * 60_000
        }
        _ => 0,
    };

    Some(civil_to_epoch_ms(y, m, d, hh, mm, ss, ms) - offset_ms)
}

pub fn format_epoch_ms(ts_millis: i64, preset_or_options: Option<&EvaluatedValue>) -> String {
    let options = match preset_or_options {
        Some(val) => aether_common::number_format::DateTimeFormatOptions::from_json_value(
            &val.to_json_value(),
        ),
        None => aether_common::number_format::DateTimeFormatOptions::default(),
    };
    format_epoch_ms_with_options(ts_millis, &options)
}

pub fn format_epoch_ms_with_options(
    ts_millis: i64,
    options: &aether_common::number_format::DateTimeFormatOptions,
) -> String {
    let (year, month_idx, day, _dow, hours, minutes, seconds, millis) =
        decompose_epoch_ms(ts_millis);
    let month = month_idx + 1;

    pub(crate) const MONTHS: [&str; 12] = [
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
    pub(crate) const SHORT_MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

    let (h12, ampm) = if hours == 0 {
        (12, "AM")
    } else if hours < 12 {
        (hours, "AM")
    } else if hours == 12 {
        (12, "PM")
    } else {
        (hours - 12, "PM")
    };
    let time_12h = format!("{}:{:02} {}", h12, minutes, ampm);
    let m_idx = (month.max(1).min(12) - 1) as usize;

    if let Some(ds) = options.date_style.as_deref() {
        let date_part = match ds {
            "short" => format!("{}/{}/{}", month, day, year),
            "long" | "full" => format!("{} {}, {}", MONTHS[m_idx], day, year),
            _ => format!("{} {}, {}", SHORT_MONTHS[m_idx], day, year),
        };
        if options.time_style.is_some() {
            return format!("{}, {}", date_part, time_12h);
        }
        return date_part;
    }
    if options.time_style.is_some() {
        return time_12h;
    }

    let has_time = options.hour.is_some() || options.minute.is_some() || options.second.is_some();
    let has_date = options.month.is_some() || options.day.is_some() || options.year.is_some();
    if has_time && !has_date {
        return time_12h;
    } else if has_date && !has_time {
        return format!("{} {}", SHORT_MONTHS[m_idx], day);
    } else if has_date && has_time {
        return format!("{} {}, {}", SHORT_MONTHS[m_idx], day, time_12h);
    }

    let preset = options.preset.as_deref().unwrap_or("dateTime");

    match preset {
        "iso" => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            year, month, day, hours, minutes, seconds, millis
        ),
        "date" => format!("{:04}-{:02}-{:02}", year, month, day),
        "time" | "shortTime" | "short_time" | "longTime" | "long_time" => {
            format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
        }
        "shortDate" | "short_date" => format!("{}/{}/{}", month, day, year),
        "longDate" | "long_date" => {
            format!("{} {}, {}", MONTHS[(month.max(1).min(12) - 1) as usize], day, year)
        }
        "relative_time" | "relativeTime" => {
            let now_millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let diff_ms = now_millis - ts_millis;
            let diff_days = diff_ms / 86_400_000;
            let m_idx = (month.max(1).min(12) - 1) as usize;
            if diff_days <= 0 {
                format!("Today, {}", time_12h)
            } else if diff_days == 1 {
                format!("Yesterday, {}", time_12h)
            } else {
                format!("{} {}, {}", SHORT_MONTHS[m_idx], day, time_12h)
            }
        }
        "relative" => {
            let now_millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let diff_ms = (now_millis - ts_millis).max(0);
            let diff_sec = diff_ms / 1000;
            if diff_sec < 60 {
                "just now".to_string()
            } else if diff_sec < 3600 {
                let m = diff_sec / 60;
                format!("{} minute{} ago", m, if m == 1 { "" } else { "s" })
            } else if diff_sec < 86400 {
                let h = diff_sec / 3600;
                format!("{} hour{} ago", h, if h == 1 { "" } else { "s" })
            } else {
                let d = diff_sec / 86400;
                format!("{} day{} ago", d, if d == 1 { "" } else { "s" })
            }
        }
        _ => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            year, month, day, hours, minutes, seconds
        ),
    }
}

/// Transient per-frame parameters (`t`, `dt`, `pointer.*`) injected into 120Hz
/// `<svg animate>` and `<canvas>` evaluations without mutating `StateStore`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CelFrameContext {
    pub t: f64,
    pub dt: f64,
    pub pointer_x: f64,
    pub pointer_y: f64,
    pub pointer_down: bool,
    pub pointer_vx: f64,
    pub pointer_vy: f64,
}

/// Evaluates an optional borrowed `ProtoExprView` against `state_store` and an
/// optional transient `CelFrameContext`.
pub fn eval_expr_with_frame(
    expr: Option<ProtoExprView<'_>>,
    state_store: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> EvaluatedValue {
    let Some(node) = expr else {
        return EvaluatedValue::Null;
    };
    let mut evaluator = AstEvaluator::new(Arc::clone(state_store));
    if let Some(f) = frame {
        evaluator.set_frame_context(f);
    }
    evaluator.evaluate_view(node).unwrap_or(EvaluatedValue::Null)
}

pub struct AstEvaluator {
    pub(crate) state_store: Arc<StateStore>,
    pub(crate) local_variables: HashMap<String, EvaluatedValue>,
    pub(crate) shared_local_variables: Option<Arc<HashMap<String, EvaluatedValue>>>,
    /// State keys read during the most recent top-level evaluation.
    pub(crate) read_keys: Vec<String>,
    /// Expression nodes visited by the current top-level evaluation.
    pub(crate) steps: u64,
    /// Whether an outer `evaluate_view` frame is active on this evaluator.
    pub(crate) in_eval: bool,
    /// Wall-clock cut-off for the current top-level evaluation, initialized lazily.
    pub(crate) deadline: Option<std::time::Instant>,
}

impl AstEvaluator {
    pub fn new(state_store: Arc<StateStore>) -> Self {
        Self {
            state_store,
            local_variables: HashMap::new(),
            shared_local_variables: None,
            read_keys: Vec::new(),
            steps: 0,
            in_eval: false,
            deadline: None,
        }
    }

    /// The state keys read during the most recent top-level evaluation,
    /// including keys computed at runtime by `stateValue(...)`.
    pub fn last_read_keys(&self) -> &[String] {
        &self.read_keys
    }

    pub(crate) fn record_read_key(&mut self, key: &str) {
        if !key.is_empty() && !self.read_keys.iter().any(|k| k == key) {
            self.read_keys.push(key.to_string());
        }
    }

    /// Charges one expression node against the evaluation budget.
    ///
    /// ASTs are server data. A step ceiling bounds pathological trees
    /// outright, and a wall-clock deadline (checked every 256 steps so the
    /// common path stays a counter increment) bounds expensive built-ins such
    /// as regex matching on large inputs.
    #[inline]
    pub(crate) fn charge_step(&mut self) -> Result<(), String> {
        self.steps = self.steps.saturating_add(1);
        if self.steps > crate::constants::SECURITY_AST_EVAL_MAX_STEPS {
            return Err(format!(
                "Expression exceeded the evaluation budget of {} steps",
                crate::constants::SECURITY_AST_EVAL_MAX_STEPS
            ));
        }
        if self.steps % 256 == 0 {
            let now = std::time::Instant::now();
            let deadline = *self.deadline.get_or_insert_with(|| {
                now + std::time::Duration::from_millis(
                    crate::constants::SECURITY_AST_EVAL_DEADLINE_MS,
                )
            });
            if now > deadline {
                return Err(format!(
                    "Expression exceeded the evaluation deadline of {} ms",
                    crate::constants::SECURITY_AST_EVAL_DEADLINE_MS
                ));
            }
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn lookup_local(&self, name: &str) -> Option<&EvaluatedValue> {
        self.local_variables
            .get(name)
            .or_else(|| self.shared_local_variables.as_ref().and_then(|m| m.get(name)))
    }

    pub fn set_local_variable(&mut self, name: String, val: EvaluatedValue) {
        self.local_variables.insert(name, val);
    }

    pub fn get_local_variable(&self, name: &str) -> Option<EvaluatedValue> {
        self.lookup_local(name).cloned()
    }

    pub fn clear_local_variable(&mut self, name: &str) {
        self.local_variables.remove(name);
    }

    pub fn clear_local_variables(&mut self) {
        self.local_variables.clear();
        self.shared_local_variables = None;
    }

    pub fn set_local_variables_from(&mut self, vars: &HashMap<String, EvaluatedValue>) {
        self.shared_local_variables = None;
        self.local_variables.clear();
        for (k, v) in vars {
            self.local_variables.insert(k.clone(), v.clone());
        }
    }

    pub fn set_shared_local_variables(
        &mut self,
        vars: Option<Arc<HashMap<String, EvaluatedValue>>>,
    ) {
        self.local_variables.clear();
        self.shared_local_variables = vars;
    }

    /// Injects transient 120Hz frame variables (`t`, `dt`, `pointer.*`) into the
    /// evaluator's local variable table without mutating `StateStore`.
    pub fn set_frame_context(&mut self, frame: &CelFrameContext) {
        self.local_variables.insert("t".to_string(), EvaluatedValue::Number(frame.t));
        self.local_variables.insert("dt".to_string(), EvaluatedValue::Number(frame.dt));
        self.local_variables
            .insert("pointer.x".to_string(), EvaluatedValue::Number(frame.pointer_x));
        self.local_variables
            .insert("pointer.y".to_string(), EvaluatedValue::Number(frame.pointer_y));
        self.local_variables
            .insert("pointer.down".to_string(), EvaluatedValue::Boolean(frame.pointer_down));
        self.local_variables
            .insert("pointer.vx".to_string(), EvaluatedValue::Number(frame.pointer_vx));
        self.local_variables
            .insert("pointer.vy".to_string(), EvaluatedValue::Number(frame.pointer_vy));
        let mut ptr_map = HashMap::with_capacity(5);
        ptr_map.insert("x".to_string(), EvaluatedValue::Number(frame.pointer_x));
        ptr_map.insert("y".to_string(), EvaluatedValue::Number(frame.pointer_y));
        ptr_map.insert("down".to_string(), EvaluatedValue::Boolean(frame.pointer_down));
        ptr_map.insert("vx".to_string(), EvaluatedValue::Number(frame.pointer_vx));
        ptr_map.insert("vy".to_string(), EvaluatedValue::Number(frame.pointer_vy));
        self.local_variables.insert("pointer".to_string(), EvaluatedValue::Object(ptr_map));
    }

    pub fn evaluate(&mut self, node: &ProtoExpr) -> Result<EvaluatedValue, String> {
        self.evaluate_view(node.as_view())
    }

    /// Evaluates a borrowed expression. Each call from outside the evaluator
    /// starts a fresh step budget and deadline; recursive calls share them.
    pub fn evaluate_view(&mut self, node: ProtoExprView<'_>) -> Result<EvaluatedValue, String> {
        if !self.in_eval {
            self.read_keys.clear();
            self.steps = 0;
            self.in_eval = true;
            self.deadline = None;
            let result = self.evaluate_node(node);
            self.in_eval = false;
            self.deadline = None;
            return result;
        }
        self.evaluate_node(node)
    }

    pub(crate) fn evaluate_node(
        &mut self,
        node: ProtoExprView<'_>,
    ) -> Result<EvaluatedValue, String> {
        self.charge_step()?;
        match node.expr_kind() {
            ExprKindOneof::ConstExpr(lit) => self.eval_literal(lit),
            ExprKindOneof::IdentExpr(id) => self.eval_identifier(id),
            ExprKindOneof::CallExpr(call) => self.eval_call(call),
            ExprKindOneof::ListExpr(list) => self.eval_list(list),
            ExprKindOneof::SelectExpr(select) => self.eval_select(select),
            ExprKindOneof::ComprehensionExpr(comp) => self.eval_comprehension(comp),
            ExprKindOneof::StructExpr(object) => self.eval_struct(object),
            _ => Err("CEL Expr node is empty or unsupported in AetherUX".to_string()),
        }
    }

    /// An object literal: `{ k: v }` lowers to a struct whose entries carry
    /// the key as text (`field_key`) or as an expression (`map_key`).
    pub(crate) fn eval_struct(
        &mut self,
        node: expr_rust_proto::expr::CreateStructView<'_>,
    ) -> Result<EvaluatedValue, String> {
        let mut map = HashMap::new();
        for entry in node.entries() {
            let key = if entry.has_map_key() {
                self.evaluate_view(entry.map_key())?.coerce_to_string()
            } else {
                entry.field_key().to_str().map_err(|e| e.to_string())?.to_string()
            };
            let value = if entry.has_value() {
                self.evaluate_view(entry.value())?
            } else {
                EvaluatedValue::Null
            };
            if key == "_ae_base" {
                if let EvaluatedValue::Object(base_map) = value {
                    for (bk, bv) in base_map {
                        map.insert(bk, bv);
                    }
                }
                continue;
            }
            map.insert(key, value);
        }
        Ok(EvaluatedValue::Object(map))
    }

    pub(crate) fn eval_literal(
        &self,
        node: crate::ProtoConstantView<'_>,
    ) -> Result<EvaluatedValue, String> {
        match node.constant_kind() {
            ConstantKindOneof::StringValue(s) => Ok(EvaluatedValue::String(s.to_string())),
            ConstantKindOneof::DoubleValue(d) => Ok(EvaluatedValue::Number(d)),
            ConstantKindOneof::BoolValue(b) => Ok(EvaluatedValue::Boolean(b)),
            ConstantKindOneof::NullValue(_) => Ok(EvaluatedValue::Null),
            ConstantKindOneof::Int64Value(i) => Ok(EvaluatedValue::Number(i as f64)),
            ConstantKindOneof::Uint64Value(u) => Ok(EvaluatedValue::Number(u as f64)),
            _ => Ok(EvaluatedValue::Null),
        }
    }

    pub(crate) fn eval_list(&mut self, node: ProtoListView<'_>) -> Result<EvaluatedValue, String> {
        let mut elements = Vec::new();
        for elem in node.elements() {
            elements.push(self.evaluate_view(elem)?);
        }
        Ok(EvaluatedValue::Array(elements))
    }

    pub(crate) fn eval_select(
        &mut self,
        node: ProtoSelectView<'_>,
    ) -> Result<EvaluatedValue, String> {
        let operand = self.evaluate_view(node.operand())?;
        let field_str = node.field().to_str().map_err(|e| e.to_string())?;
        match operand {
            EvaluatedValue::Object(obj) => {
                Ok(obj.get(field_str).cloned().unwrap_or(EvaluatedValue::Null))
            }
            _ => Ok(EvaluatedValue::Null),
        }
    }

    pub(crate) fn eval_comprehension(
        &mut self,
        comp: ProtoComprehensionView<'_>,
    ) -> Result<EvaluatedValue, String> {
        let range_val = self.evaluate_view(comp.iter_range())?;
        let items = match range_val {
            EvaluatedValue::Array(arr) => arr,
            EvaluatedValue::String(s) => s
                .encode_utf16()
                .map(|u| EvaluatedValue::String(String::from_utf16_lossy(&[u])))
                .collect(),
            _ => return Err("Comprehension iter_range did not evaluate to a list".to_string()),
        };

        let iter_var = comp.iter_var().to_str().map_err(|e| e.to_string())?.to_string();
        let accu_var = comp.accu_var().to_str().map_err(|e| e.to_string())?.to_string();

        let mut accu = self.evaluate_view(comp.accu_init())?;

        const MAX_COMPREHENSION_ITERATIONS: usize = 10_000;
        let iteration_count = items.len().min(MAX_COMPREHENSION_ITERATIONS);

        let prev_iter = self.local_variables.get(&iter_var).cloned();
        let prev_accu = self.local_variables.get(&accu_var).cloned();

        for item in items.into_iter().take(iteration_count) {
            self.set_local_variable(accu_var.clone(), accu.clone());
            self.set_local_variable(iter_var.clone(), item);

            let condition = self.evaluate_view(comp.loop_condition())?;
            if !condition.is_truthy() {
                break;
            }

            accu = self.evaluate_view(comp.loop_step())?;
        }

        self.set_local_variable(accu_var.clone(), accu.clone());
        let final_res = self.evaluate_view(comp.result())?;

        if let Some(prev) = prev_iter {
            self.set_local_variable(iter_var, prev);
        } else {
            self.clear_local_variable(&iter_var);
        }
        if let Some(prev) = prev_accu {
            self.set_local_variable(accu_var, prev);
        } else {
            self.clear_local_variable(&accu_var);
        }

        Ok(final_res)
    }

    pub(crate) fn eval_identifier(
        &mut self,
        node: crate::ProtoIdentView<'_>,
    ) -> Result<EvaluatedValue, String> {
        let name =
            node.name().to_str().map_err(|_| "Invalid UTF-8 in identifier name".to_string())?;
        self.resolve_identifier_name(name)
    }

    /// [`Self::resolve_identifier_name`] as a top-level read: the recorded
    /// read keys are cleared first, so [`Self::last_read_keys`] afterwards
    /// lists exactly the keys this read depends on.
    pub(crate) fn resolve_identifier_fresh(
        &mut self,
        name: &str,
    ) -> Result<EvaluatedValue, String> {
        if !self.in_eval {
            self.read_keys.clear();
        }
        self.resolve_identifier_name(name)
    }

    /// Resolves an identifier name against locals and state. Shared by
    /// identifier expressions and `stateValue(key)`, whose key is computed at
    /// runtime.
    pub(crate) fn resolve_identifier_name(&mut self, name: &str) -> Result<EvaluatedValue, String> {
        // `Aether.state.x` and `state.x` name the same value and must resolve
        // the same way. They did not: this cascade knew `Aether.sys.` and bare
        // `state.`, but not `Aether.state.`, so the documented namespace
        // spelling fell through to a local-variable lookup, missed, and
        // evaluated to empty -- on mobile only, since the web closure resolves
        // `Aether` as a real object. `Aether.state.` is checked before bare
        // `state.` because the bare prefix cannot match a string that starts
        // with `Aether.`, and putting the longer pattern first keeps that
        // independence obvious.
        let clean_cow: std::borrow::Cow<'_, str> =
            if matches!(name, "Platform.OS" | "Aether.Platform.OS") {
                std::borrow::Cow::Borrowed("sys.platform")
            } else if let Some(env_field) = name.strip_prefix("Aether.sys.") {
                std::borrow::Cow::Owned(format!("sys.{}", env_field))
            } else {
                std::borrow::Cow::Borrowed(
                    name.strip_prefix("Aether.state.")
                        .or_else(|| name.strip_prefix("state."))
                        .unwrap_or(name),
                )
            };
        let clean_var: &str = clean_cow.as_ref();

        // A local named exactly like the cleaned identifier shadows the state
        // key of that name, dotted or not. This is how a caller evaluates an
        // expression against a candidate value for `state.form.email` without
        // writing the store first.
        if let Some(val) = self.lookup_local(clean_var) {
            return Ok(val.clone());
        }

        // A dotted name may address a field of a local (`item.title`), or an
        // element of a local list (`item.tags.0`).
        let mut split_iter = path_segments(clean_var);
        let root_name = split_iter.next().unwrap_or(clean_var);
        if root_name.len() != clean_var.len() {
            let root_val = self.lookup_local(root_name).or_else(|| self.lookup_local("item"));
            if let Some(mut current_val) = root_val {
                let mut found = true;
                for part in split_iter {
                    match step_into(current_val, part) {
                        Some(next_val) => current_val = next_val,
                        None => {
                            found = false;
                            break;
                        }
                    }
                }
                if found {
                    return Ok(current_val.clone());
                }
            }
        }

        // State reads record the key read. A dotted read also depends on the
        // key holding the structured value it walks into (`form` for
        // `form.email`); it subscribes to that whole key unless the store
        // watches the path itself (`StateStore::watch_path`), which then wakes
        // it only when the field's value changes.
        let tracks_state = self.lookup_local(root_name).is_none();
        let coarse_key: Option<&str> = if !tracks_state {
            None
        } else if clean_var != root_name
            && !matches!(root_name, "storage" | "session" | "sys" | "entity_sets" | "mcp")
        {
            Some(root_name)
        } else if let Some(after_prefix) = clean_var
            .strip_prefix("storage.")
            .or_else(|| clean_var.strip_prefix("session."))
            .or_else(|| clean_var.strip_prefix("sys.auth."))
            .or_else(|| clean_var.strip_prefix("mcp."))
        {
            after_prefix.split_once('.').map(|(sub_root, _)| {
                let prefix_len = clean_var.len() - after_prefix.len();
                &clean_var[..prefix_len + sub_root.len()]
            })
        } else {
            None
        };
        if tracks_state {
            self.record_read_key(clean_var);
        }
        let (value, watched) =
            self.resolve_state_identifier(name, clean_var, root_name, tracks_state);
        if let (false, Some(key)) = (watched, coarse_key) {
            self.record_read_key(key);
        }
        Ok(value)
    }

    /// The state half of [`Self::resolve_identifier_name`]: the value of
    /// `clean_var`, and whether the store now watches it as a dotted path
    /// (so its readers need not subscribe to the key it walked into).
    fn resolve_state_identifier(
        &mut self,
        name: &str,
        clean_var: &str,
        root_name: &str,
        tracks_state: bool,
    ) -> (EvaluatedValue, bool) {
        // Query state store
        if let Some(mapped) = self.state_store.expression_read_key(clean_var) {
            if let Some((arc, walked)) = self.state_store.resolve_state_path(&mapped) {
                let watched = tracks_state && walked && self.state_store.watch_path(&mapped, &arc);
                return (Arc::unwrap_or_clone(arc), watched);
            }
        }
        if let Some(val) = self.state_value(clean_var) {
            return (val, false);
        }
        if clean_var == "sys.theme" {
            self.record_read_key("sys.colorScheme");
            if let Some(val) = self.state_value("sys.colorScheme") {
                return (val, false);
            }
        } else if clean_var == "sys.colorScheme" {
            self.record_read_key("sys.theme");
            if let Some(val) = self.state_value("sys.theme") {
                return (val, false);
            }
        }
        if name.starts_with("state.") || name.starts_with("Aether.state.") {
            let prefixed = format!("state.{clean_var}");
            self.record_read_key(&prefixed);
            if let Some(val) = self.state_value(&prefixed) {
                return (val, false);
            }
        }

        // A dotted name that is neither a local nor a flat key: `o.a`
        // lowers to the identifier `o.a`, and `o` may be a state key holding
        // an object (`useState({a: 1})` seeds it as JSON text). Read the
        // longest prefix that is a key and walk the rest -- object fields and
        // list indices -- borrowing the stored value and copying only the
        // leaf; a hop that is not an object or list -- `o.a.b` with `o.a`
        // null -- is the language's null, the one absent value, rather than
        // JavaScript's TypeError.
        if clean_var.contains('.') {
            for dot_idx in path_separator_offsets(clean_var).into_iter().rev() {
                let prefix = &clean_var[..dot_idx];
                let rest = &clean_var[dot_idx + 1..];
                if let Some((root, stored_key)) = self.state_value_arc_tracked(prefix) {
                    let value = walk_value(&root, rest).cloned().unwrap_or(EvaluatedValue::Null);
                    let watched = tracks_state
                        && stored_key.is_some_and(|key| {
                            self.state_store.watch_path(&format!("{key}.{rest}"), &value)
                        });
                    if tracks_state && !watched && prefix != root_name {
                        self.record_read_key(prefix);
                    }
                    return (value, watched);
                }
            }
        }

        (EvaluatedValue::Null, false)
    }

    /// [`Self::state_value_arc`], with the store key the value was read under
    /// (after `expression_read_key`) when it came from the store rather than
    /// the entity arena.
    fn state_value_arc_tracked(&self, key: &str) -> Option<(Arc<EvaluatedValue>, Option<String>)> {
        let mapped = self.state_store.expression_read_key(key)?;
        if let Some(arc) = self.state_store.get_evaluated_state(&mapped) {
            return Some((arc, Some(mapped.into_owned())));
        }
        self.state_value_arc(key).map(|arc| (arc, None))
    }

    /// A state key's value read directly from `StateStore::get_evaluated_state`
    /// without re-parsing JSON on every AST evaluation, or materialized from
    /// `GLOBAL_ENTITY_ARENA` when `key` names an `EntitySet` (or `entity_sets.<id>`).
    ///
    /// Every expression read of the store comes through here, so this is where
    /// an untrusted route's `storage.` / `session.` reads are moved into its
    /// sandbox (`StateStore::expression_read_key`).
    pub(crate) fn state_value(&self, key: &str) -> Option<EvaluatedValue> {
        self.state_value_arc(key).map(Arc::unwrap_or_clone)
    }

    /// [`Self::state_value`] without copying the stored value.
    pub(crate) fn state_value_arc(&self, key: &str) -> Option<Arc<EvaluatedValue>> {
        let key = self.state_store.expression_read_key(key)?;
        let key: &str = &key;
        if let Some(arc) = self.state_store.get_evaluated_state(key) {
            return Some(arc);
        }
        let set_key = key.strip_prefix("entity_sets.").unwrap_or(key);
        let arena = crate::RwLockRecover::read_recover(&*crate::entity_arena::GLOBAL_ENTITY_ARENA);
        let set = arena.get_set(set_key)?;
        let items: Vec<EvaluatedValue> = set
            .item_ids
            .iter()
            .filter_map(|id| arena.get_entity(id).map(crate::upb_parser::entity_repeater_item))
            .collect();
        Some(Arc::new(EvaluatedValue::Array(items)))
    }
}

#[path = "ast_evaluator_calls.rs"]
mod ast_evaluator_calls;
#[cfg(test)]
#[path = "ast_evaluator_tests.rs"]
mod ast_evaluator_tests;
#[cfg(test)]
pub use ast_evaluator_tests::json_to_proto_ast;
