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

//! Length and dimension parsing, including `calc()`/`min()`/`max()`/`clamp()`.

use super::*;

/// Stack-allocated representation of a `DimensionValue` to avoid allocating and
/// fusing a separate `upb_Arena` per dimension during style lowering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Dim<'a> {
    Dp(f32),
    Percentage(f32),
    Vw(f32),
    Vh(f32),
    Token(&'a str),
    /// The `auto` keyword (`width`, `height`, `flex-basis`, and `margin` edges).
    Auto,
}

impl<'a> Dim<'a> {
    #[inline]
    pub(crate) fn matches_view(self, view: layout_rust_proto::DimensionValueView<'_>) -> bool {
        match self {
            Self::Dp(v) => view.has_dp() && view.dp() == v,
            Self::Percentage(v) => view.has_percentage() && view.percentage() == v,
            Self::Vw(v) => view.has_vw() && view.vw() == v,
            Self::Vh(v) => view.has_vh() && view.vh() == v,
            Self::Auto => view.has_auto() && view.auto(),
            Self::Token(_) => false,
        }
    }

    #[inline]
    pub(super) fn write_to(self, mut out: DimensionValueMut<'_>) {
        match self {
            Self::Dp(v) => out.set_dp(v),
            Self::Percentage(v) => out.set_percentage(v),
            Self::Vw(v) => out.set_vw(v),
            Self::Vh(v) => out.set_vh(v),
            Self::Token(k) => out.set_token_key(k),
            Self::Auto => out.set_auto(true),
        }
    }

    #[inline]
    pub(super) fn to_proto(self) -> DimensionValue {
        let mut d = DimensionValue::new();
        self.write_to(d.as_mut());
        d
    }

    /// Which arm of `DimensionValue` is set: 1 dp, 2 percentage, 3 vw, 4 vh,
    /// 0 token or `auto` (which nothing can fold at compile time).
    #[inline]
    fn unit(self) -> u8 {
        match self {
            Self::Dp(_) => 1,
            Self::Percentage(_) => 2,
            Self::Vw(_) => 3,
            Self::Vh(_) => 4,
            Self::Token(_) | Self::Auto => 0,
        }
    }

    #[inline]
    pub(super) fn value(self) -> f32 {
        match self {
            Self::Dp(v) | Self::Percentage(v) | Self::Vw(v) | Self::Vh(v) => v,
            Self::Token(_) | Self::Auto => 0.0,
        }
    }

    #[inline]
    fn from_unit(value: f32, unit: u8) -> Self {
        match unit {
            1 => Self::Dp(value),
            2 => Self::Percentage(value),
            3 => Self::Vw(value),
            _ => Self::Vh(value),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ParsedDim<'a> {
    Exact(Dim<'a>),
    Approximate(Dim<'a>, &'static str),
}

impl<'a> ParsedDim<'a> {
    #[inline]
    pub(super) fn dim(self) -> Dim<'a> {
        match self {
            Self::Exact(d) | Self::Approximate(d, _) => d,
        }
    }

    #[inline]
    pub(super) fn lost(self) -> Option<&'static str> {
        match self {
            Self::Exact(_) => None,
            Self::Approximate(_, why) => Some(why),
        }
    }

    #[inline]
    pub(super) fn map(self, f: impl FnOnce(Dim<'a>) -> Option<Dim<'a>>) -> Option<Self> {
        match self {
            Self::Exact(d) => f(d).map(Self::Exact),
            Self::Approximate(d, why) => f(d).map(|d| Self::Approximate(d, why)),
        }
    }

    #[inline]
    fn into_parsed_length(self) -> ParsedLength {
        match self {
            Self::Exact(d) => ParsedLength::Exact(d.to_proto()),
            Self::Approximate(d, why) => ParsedLength::Approximate(d.to_proto(), why),
        }
    }
}

/// A parsed length and whether it is what the author wrote.
#[derive(Debug, Clone)]
pub enum ParsedLength {
    /// The value as authored.
    Exact(DimensionValue),
    /// A value the typed field can hold that stands in for the authored one;
    /// the text names what was lost (`clamp()` reduced to its preferred value,
    /// a `calc()` mixing units reduced to its percentage).
    Approximate(DimensionValue, &'static str),
}

impl ParsedLength {
    pub fn into_dimension(self) -> DimensionValue {
        match self {
            Self::Exact(d) | Self::Approximate(d, _) => d,
        }
    }

    pub fn dimension(&self) -> &DimensionValue {
        match self {
            Self::Exact(d) | Self::Approximate(d, _) => d,
        }
    }

    /// What mobile does not get, when this is an approximation.
    pub fn lost(&self) -> Option<&'static str> {
        match self {
            Self::Exact(_) => None,
            Self::Approximate(_, why) => Some(why),
        }
    }
}

/// `name(` … `)`, case-insensitively; the inner text keeps its case.
pub(super) fn strip_function<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let n = name.len();
    if s.len() > n + 1
        && s.is_char_boundary(n)
        && s[..n].eq_ignore_ascii_case(name)
        && s.as_bytes()[n] == b'('
        && s.ends_with(')')
    {
        Some(&s[n + 1..s.len() - 1])
    } else {
        None
    }
}

/// Splits `s` at every `sep` outside parentheses, so `var(--x, 8px)` stays
/// whole. Pieces are trimmed; empty pieces are kept so arity checks see them.
pub(super) fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                out.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// Splits `s` on whitespace outside parentheses, so `var(--x, 8px)` and
/// `rgba(0, 0, 0, 0.2)` each stay one token.
pub(super) fn for_each_ws_outside_parens<'a>(s: &'a str, mut f: impl FnMut(&'a str)) {
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        match c {
            '(' => {
                depth += 1;
                start.get_or_insert(i);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                start.get_or_insert(i);
            }
            c if c.is_whitespace() && depth == 0 => {
                if let Some(st) = start.take() {
                    f(&s[st..i]);
                }
            }
            _ => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(st) = start {
        f(&s[st..]);
    }
}

pub(super) fn split_ws_outside_parens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for_each_ws_outside_parens(s, |tok| out.push(tok));
    out
}

/// The last occurrence of any of `ops` outside parentheses: the split point
/// of a left-associative expression.
fn find_last_top_level(s: &str, ops: &[&'static str]) -> Option<(usize, &'static str)> {
    let mut depth = 0usize;
    let mut found = None;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => {
                for op in ops {
                    if s[i..].starts_with(op) {
                        found = Some((i, *op));
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// One side of a `calc()` operator.
enum Operand<'a> {
    Len(ParsedDim<'a>),
    Num(f32),
}

impl<'a> Operand<'a> {
    fn into_length(self) -> Option<ParsedDim<'a>> {
        match self {
            Self::Len(l) => Some(l),
            // A bare number inside `calc()` is a `dp` length, as it is outside.
            Self::Num(n) => Some(ParsedDim::Exact(Dim::Dp(n))),
        }
    }
}

fn scale_dim(l: ParsedDim<'_>, k: f32) -> Option<ParsedDim<'_>> {
    l.map(|d| {
        let unit = d.unit();
        if unit == 0 {
            None
        } else {
            Some(Dim::from_unit(d.value() * k, unit))
        }
    })
}

/// The body of a `calc()`: `A + B`, `A - B`, `A * N`, `A / N`, nested and
/// parenthesised. Two lengths in one unit fold exactly; a percentage combined
/// with anything else stands in for the whole (`calc(50% - 8px)` → `50%`,
/// approximate); a length times or over a number scales; a token cannot be
/// folded at all.
fn parse_calc_expr(s: &str) -> Option<Operand<'_>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with('(') && s.ends_with(')') {
        // A whole parenthesised group -- as opposed to `(a) * (b)`, whose
        // inner text goes negative in depth partway through.
        let inner = &s[1..s.len() - 1];
        let mut depth = 0i32;
        let balanced = inner.chars().all(|c| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth >= 0
        }) && depth == 0;
        if balanced {
            return parse_calc_expr(inner);
        }
    }
    if let Some((i, op)) = find_last_top_level(s, &[" + ", " - "]) {
        let lhs = parse_calc_expr(&s[..i])?;
        let rhs = parse_calc_expr(&s[i + op.len()..])?;
        return fold_additive(lhs, op == " + ", rhs);
    }
    if let Some((i, op)) = find_last_top_level(s, &["*", "/"]) {
        let lhs = parse_calc_expr(&s[..i])?;
        let rhs = parse_calc_expr(&s[i + op.len()..])?;
        return fold_multiplicative(lhs, op == "*", rhs);
    }
    if let Ok(n) = s.parse::<f32>() {
        return n.is_finite().then_some(Operand::Num(n));
    }
    parse_dim(s).map(Operand::Len)
}

fn fold_additive<'a>(a: Operand<'a>, plus: bool, b: Operand<'a>) -> Option<Operand<'a>> {
    let (la, lb) = match (a, b) {
        (Operand::Num(x), Operand::Num(y)) => {
            return Some(Operand::Num(if plus { x + y } else { x - y }))
        }
        (a, b) => (a.into_length()?, b.into_length()?),
    };
    let lost = la.lost().or(lb.lost());
    let (da, db) = (la.dim(), lb.dim());
    let (ua, ub) = (da.unit(), db.unit());
    if ua != 0 && ua == ub {
        let (x, y) = (da.value(), db.value());
        let d = Dim::from_unit(if plus { x + y } else { x - y }, ua);
        return Some(Operand::Len(match lost {
            Some(why) => ParsedDim::Approximate(d, why),
            None => ParsedDim::Exact(d),
        }));
    }
    if ua == 2 {
        return Some(Operand::Len(ParsedDim::Approximate(da, CALC_MIXED)));
    }
    if plus && ub == 2 {
        return Some(Operand::Len(ParsedDim::Approximate(db, CALC_MIXED)));
    }
    None
}

fn fold_multiplicative<'a>(a: Operand<'a>, times: bool, b: Operand<'a>) -> Option<Operand<'a>> {
    match (a, b) {
        (Operand::Num(x), Operand::Num(y)) => {
            if times {
                Some(Operand::Num(x * y))
            } else if y != 0.0 {
                Some(Operand::Num(x / y))
            } else {
                None
            }
        }
        (Operand::Len(l), Operand::Num(n)) => {
            if times {
                scale_dim(l, n).map(Operand::Len)
            } else if n != 0.0 {
                scale_dim(l, 1.0 / n).map(Operand::Len)
            } else {
                None
            }
        }
        (Operand::Num(n), Operand::Len(l)) if times => scale_dim(l, n).map(Operand::Len),
        _ => None,
    }
}

/// `min()` / `max()`: exact when every argument parses and shares one unit,
/// otherwise the `dp` arguments stand in for the whole.
fn fold_min_max(inner: &str, prefer_min: bool) -> Option<ParsedDim<'_>> {
    let parsed: Vec<Option<ParsedDim<'_>>> =
        split_top_level(inner, ',').iter().map(|a| parse_dim(a)).collect();
    let pick = |a: f32, b: f32| if prefer_min { a.min(b) } else { a.max(b) };
    let dims: Vec<ParsedDim<'_>> = parsed.iter().copied().flatten().collect();
    if dims.is_empty() {
        return None;
    }
    let unit = dims[0].dim().unit();
    let uniform = dims.len() == parsed.len()
        && unit != 0
        && dims.iter().all(|l| l.dim().unit() == unit && l.lost().is_none());
    if uniform {
        let best = dims.iter().map(|l| l.dim().value()).reduce(pick)?;
        return Some(ParsedDim::Exact(Dim::from_unit(best, unit)));
    }
    let best = dims
        .iter()
        .filter_map(|l| match l.dim() {
            Dim::Dp(v) => Some(v),
            _ => None,
        })
        .reduce(pick)?;
    Some(ParsedDim::Approximate(Dim::Dp(best), MIN_MAX))
}

pub(super) fn parse_dim(s: &str) -> Option<ParsedDim<'_>> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("var(") || trimmed.starts_with("--") {
        return Some(ParsedDim::Exact(Dim::Token(clean_token_key(trimmed))));
    }
    if let Some(inner) = strip_function(trimmed, "calc") {
        return parse_calc_expr(inner).and_then(Operand::into_length);
    }
    if let Some(inner) = strip_function(trimmed, "clamp") {
        let args = split_top_level(inner, ',');
        if args.len() != 3 {
            return None;
        }
        let picked =
            parse_dim(args[1]).or_else(|| parse_dim(args[0])).or_else(|| parse_dim(args[2]))?;
        return Some(ParsedDim::Approximate(picked.dim(), CLAMP));
    }
    if let Some(inner) = strip_function(trimmed, "min") {
        return fold_min_max(inner, true);
    }
    if let Some(inner) = strip_function(trimmed, "max") {
        return fold_min_max(inner, false);
    }
    if let Some(stripped) = trimmed.strip_suffix('%') {
        if let Ok(f) = stripped.trim().parse::<f32>() {
            return Some(ParsedDim::Exact(Dim::Percentage(f / 100.0)));
        }
        return None;
    }
    let bytes = trimmed.as_bytes();
    let len = bytes.len();
    if len >= 2 && bytes[len - 2..].eq_ignore_ascii_case(b"vw") {
        if let Ok(f) = trimmed[..len - 2].trim().parse::<f32>() {
            return Some(ParsedDim::Exact(Dim::Vw(f / 100.0)));
        }
        return None;
    }
    if len >= 2 && bytes[len - 2..].eq_ignore_ascii_case(b"vh") {
        if let Ok(f) = trimmed[..len - 2].trim().parse::<f32>() {
            return Some(ParsedDim::Exact(Dim::Vh(f / 100.0)));
        }
        return None;
    }
    if len >= 3 && bytes[len - 3..].eq_ignore_ascii_case(b"rem") {
        if let Ok(f) = trimmed[..len - 3].trim().parse::<f32>() {
            return Some(ParsedDim::Exact(Dim::Dp(f * 16.0)));
        }
        return None;
    }
    if len >= 2 && bytes[len - 2..].eq_ignore_ascii_case(b"em") {
        if let Ok(f) = trimmed[..len - 2].trim().parse::<f32>() {
            return Some(ParsedDim::Exact(Dim::Dp(f * 16.0)));
        }
        return None;
    }
    let cleaned = if len >= 2
        && (bytes[len - 2..].eq_ignore_ascii_case(b"px")
            || bytes[len - 2..].eq_ignore_ascii_case(b"dp")
            || bytes[len - 2..].eq_ignore_ascii_case(b"sp")
            || bytes[len - 2..].eq_ignore_ascii_case(b"pt"))
    {
        trimmed[..len - 2].trim()
    } else {
        trimmed
    };
    if let Ok(f) = cleaned.parse::<f32>() {
        if f.is_finite() {
            return Some(ParsedDim::Exact(Dim::Dp(f)));
        }
    }
    None
}

/// Parses a length. `var(--space-2)`/`--space-2` → token, `50%` → percentage
/// (stored 0.0–1.0), `12`/`12px`/`12dp`/`12sp`/`12pt`/`1rem` → dp (`rem`/`em`
/// at 16), `100vw`/`100vh` → viewport fractions, plus the CSS math functions
/// `calc()`, `min()`, `max()` and `clamp()`, which fold when they can and
/// otherwise report what stood in ([`ParsedLength::Approximate`]). `None`
/// for anything else (`auto`, `fit-content`, `inherit`, a word).
pub fn parse_length(s: &str) -> Option<ParsedLength> {
    parse_dim(s).map(ParsedDim::into_parsed_length)
}

/// [`parse_length`] without the approximation flag, for callers that only
/// need a value (attribute lowering in the JSX compiler).
pub fn parse_dimension_value(s: &str) -> Option<DimensionValue> {
    parse_dim(s).map(|d| d.dim().to_proto())
}

/// Parses `s` and, if valid, invokes `get_out` to obtain the destination
/// `DimensionValueMut` in the parent's arena and writes into it in place.
pub fn write_dimension_value<'a>(s: &str, get_out: impl FnOnce() -> DimensionValueMut<'a>) -> bool {
    if let Some(d) = parse_dim(s) {
        d.dim().write_to(get_out());
        true
    } else {
        false
    }
}

/// `true` for the CSS-wide keywords, which name the cascade rather than a
/// value and so have no typed form on mobile.
pub fn is_css_wide_keyword(v: &str) -> bool {
    let t = v.trim();
    t.eq_ignore_ascii_case("inherit")
        || t.eq_ignore_ascii_case("initial")
        || t.eq_ignore_ascii_case("unset")
        || t.eq_ignore_ascii_case("revert")
        || t.eq_ignore_ascii_case("revert-layer")
}

/// A bare design-token name: `primary`, `color-primary`, `shadow-2`.
pub(super) fn is_token_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}
