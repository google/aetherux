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

//! Finds the numeric style literals in a component: the fit's parameters.
//!
//! A parameter is a literal number written directly as the value of a style
//! property -- `fontSize: 18`, `gap: -4`, `width: '120px'`, or a JSX attribute
//! such as `gap={4}`. Anything else is left alone: a value computed from an
//! expression, a variable, a design token (`var(--space-2)`) or a multi-value
//! shorthand (`'8px 12px'`) is the author's decision, not a measurement.
//! Literals are located with the parser, so numbers in strings, comments and
//! text are never mistaken for styles.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Expression, Function, JSXAttribute, JSXAttributeName, JSXAttributeValue, JSXExpression,
    ObjectProperty, PropertyKey,
};
use oxc_ast_visit::{walk, Visit};
use oxc_parser::Parser;
use oxc_span::SourceType;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;

/// What kind of measurement a property is, which decides how it may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// `fontSize`.
    FontSize,
    /// `lineHeight`.
    LineHeight,
    /// Padding, margin, gaps and insets.
    Spacing,
    /// Tailwind `4dp`-unit spacing (`p-*`, `px-*`, `py-*`, `gap-*`, `m-*`, `leading-*`), stored in
    /// `dp`.
    TailwindSpacing,
    /// Widths and heights, including their minimums and maximums.
    Size,
    /// Tailwind `4dp`-unit sizing (`w-*`, `h-*`, `size-*`), stored in `dp`.
    TailwindSize,
    /// `borderRadius` and its corners.
    Radius,
    /// Named Tailwind corner-radius classes (`rounded-none` .. `rounded-3xl`), stored in `dp`.
    TailwindRadius,
}

impl Kind {
    /// The kind of the style property `key`, or `None` if it is not tuned.
    pub fn of(key: &str) -> Option<Kind> {
        Some(match key {
            "fontSize" => Kind::FontSize,
            "lineHeight" => Kind::LineHeight,
            "padding" | "paddingTop" | "paddingBottom" | "paddingLeft" | "paddingRight"
            | "paddingHorizontal" | "paddingVertical" | "paddingStart" | "paddingEnd"
            | "margin" | "marginTop" | "marginBottom" | "marginLeft" | "marginRight"
            | "marginHorizontal" | "marginVertical" | "marginStart" | "marginEnd" | "gap"
            | "rowGap" | "columnGap" | "top" | "left" | "right" | "bottom" => Kind::Spacing,
            "width" | "height" | "size" | "minWidth" | "minHeight" | "maxWidth" | "maxHeight" => {
                Kind::Size
            }
            "borderRadius"
            | "cornerRadius"
            | "borderTopLeftRadius"
            | "borderTopRightRadius"
            | "borderBottomLeftRadius"
            | "borderBottomRightRadius"
            | "topLeftRadius"
            | "topRightRadius"
            | "bottomLeftRadius"
            | "bottomRightRadius" => Kind::Radius,
            _ => return None,
        })
    }

    /// The steps tried for one single-literal polish move, smallest first.
    pub fn deltas(self) -> &'static [f64] {
        match self {
            Kind::FontSize => &[-0.5, 0.5, -1.0, 1.0, -2.0, 2.0, -3.0, 3.0, -4.0, 4.0],
            Kind::LineHeight => &[-1.0, 1.0, -2.0, 2.0, -4.0, 4.0],
            Kind::Radius => &[-1.0, 1.0, -2.0, 2.0, -4.0, 4.0, -6.0, 6.0],
            Kind::Spacing | Kind::TailwindSpacing => {
                &[-1.0, 1.0, -2.0, 2.0, -4.0, 4.0, -6.0, 6.0, -8.0, 8.0]
            }
            Kind::Size | Kind::TailwindSize => {
                &[-1.0, 1.0, -2.0, 2.0, -4.0, 4.0, -6.0, 6.0, -8.0, 8.0, -12.0, 12.0]
            }
            Kind::TailwindRadius => &[-2.0, 2.0, -4.0, 4.0, -6.0, 6.0, -8.0, 8.0],
        }
    }

    /// Coarse steps tried on the first pass so large padding, hero-font and bar-height
    /// offsets bridge in one step without burning the render budget on half-point probes.
    pub fn coarse_deltas(self, value: f64) -> &'static [f64] {
        match self {
            Kind::FontSize if value >= 22.0 => &[4.0, -4.0, 8.0, -6.0, 10.0, 2.0, -2.0],
            Kind::FontSize => &[2.0, -2.0, 3.0, 1.0, -1.0, 4.0],
            Kind::LineHeight => &[2.0, -2.0, 4.0, -4.0],
            Kind::Spacing | Kind::TailwindSpacing => &[4.0, -4.0, 2.0, -2.0, 6.0, -6.0, 8.0],
            Kind::Size | Kind::TailwindSize if value.abs() <= 40.0 => {
                &[4.0, -4.0, 6.0, 2.0, -2.0, 8.0]
            }
            Kind::Size | Kind::TailwindSize => &[4.0, -4.0, 8.0, -8.0, 12.0, -12.0],
            Kind::Radius => &[2.0, -2.0, 4.0, -4.0, 6.0],
            Kind::TailwindRadius => &[4.0, -4.0, 8.0, -8.0],
        }
    }

    /// The largest total move from the authored `value`.
    pub fn cap(self, value: f64) -> f64 {
        let v = value.abs();
        match self {
            Kind::FontSize => (0.35 * v).round().clamp(3.0, 12.0),
            Kind::LineHeight => (0.30 * v).round().clamp(4.0, 12.0),
            Kind::Spacing | Kind::TailwindSpacing => {
                if v <= 4.0 {
                    3.0
                } else if v <= 8.0 {
                    6.0
                } else {
                    (0.65 * v).round().clamp(8.0, 16.0)
                }
            }
            Kind::Size | Kind::TailwindSize => {
                if v <= 40.0 {
                    (0.45 * v).round().max(8.0)
                } else {
                    (0.20 * v).round().max(10.0)
                }
            }
            Kind::Radius | Kind::TailwindRadius => 8.0,
        }
    }

    /// Search order: spacing places containers and rows onto golden baselines first;
    /// then typography, line heights, sizes and corner radii refine within aligned bands.
    pub fn priority(self) -> u8 {
        match self {
            Kind::Spacing | Kind::TailwindSpacing => 0,
            Kind::FontSize => 1,
            Kind::LineHeight => 2,
            Kind::Size | Kind::TailwindSize => 3,
            Kind::Radius | Kind::TailwindRadius => 4,
        }
    }
}

/// The Tailwind border-radius class for `dp` (`0..=24` on the named scale).
pub fn tailwind_radius_class(dp: f64) -> Option<&'static str> {
    let r = dp.round() as i64;
    if (dp - r as f64).abs() > 1e-9 {
        return None;
    }
    Some(match r {
        0 => "rounded-none",
        2 => "rounded-sm",
        4 => "rounded",
        6 => "rounded-md",
        8 => "rounded-lg",
        12 => "rounded-xl",
        16 => "rounded-2xl",
        24 => "rounded-3xl",
        _ => return None,
    })
}

fn tailwind_radius_dp(tok: &str) -> Option<f64> {
    Some(match tok {
        "rounded-none" => 0.0,
        "rounded-sm" => 2.0,
        "rounded" => 4.0,
        "rounded-md" => 6.0,
        "rounded-lg" => 8.0,
        "rounded-xl" => 12.0,
        "rounded-2xl" => 16.0,
        "rounded-3xl" => 24.0,
        _ => return None,
    })
}

/// One numeric style literal in the source.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The style property, e.g. `fontSize`.
    pub key: String,
    /// How the property may move.
    pub kind: Kind,
    /// The authored value.
    pub value: f64,
    /// Byte range of the number in the source (including any leading `-`,
    /// excluding quotes and a `px` suffix).
    pub start: usize,
    /// End of the byte range.
    pub end: usize,
    /// 1-based line of the number.
    pub line: usize,
    /// Enclosing component/function scope id so helper components do not lock to root literals.
    pub scope: u32,
}

/// Whether `src` is an Aether Kotlin (`.kt`) component rather than TSX.
pub fn is_kotlin_source(src: &str) -> bool {
    src.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("package ")
            || t.starts_with("import androidx.compose")
            || t.starts_with("@Composable")
            || t.starts_with("fun ")
    })
}

/// Whether `src` is an Aether Dart / Flutter (`.dart`) component rather than TSX.
pub fn is_dart_source(src: &str) -> bool {
    src.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("import 'package:flutter/")
            || t.starts_with("import \"package:flutter/")
            || t.starts_with("import 'package:aether_flutter/")
            || t.starts_with("import \"package:aether_flutter/")
            || t.contains("extends StatelessWidget")
            || t.contains("extends StatefulWidget")
    })
}

/// Whether `src` is an Aether SwiftUI (`.swift`) component rather than TSX.
pub fn is_swift_source(src: &str) -> bool {
    src.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("import SwiftUI")
            || t.starts_with("import Aether")
            || t.contains(": View")
            || t.contains("var body: some View")
    })
}

/// Every numeric style literal in `src` (a `.tsx`, `.kt`, `.swift`, or `.dart` component),
/// in source order, or an error if `src` does not parse.
pub fn find_params(src: &str) -> Result<Vec<Param>, String> {
    if is_kotlin_source(src) {
        return find_params_kt(src);
    }
    if is_swift_source(src) {
        return find_params_swift(src);
    }
    if is_dart_source(src) {
        return find_params_dart(src);
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, src, SourceType::tsx()).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "the component does not parse ({} error(s))",
            parsed.diagnostics.len().max(1)
        ));
    }
    let mut finder = Finder { src, params: Vec::new(), current_scope: 0, next_scope: 1 };
    finder.visit_program(&parsed.program);
    let mut params = finder.params;
    params.sort_by_key(|p| p.start);
    params.dedup_by_key(|p| p.start);
    for p in &mut params {
        p.line = src.get(..p.start).map_or(0, |s| s.matches('\n').count()) + 1;
    }
    Ok(params)
}

/// `src` with each parameter's number replaced by its value in `values`
/// where that differs from the authored value.
pub fn rewrite(src: &str, params: &[Param], values: &[f64]) -> String {
    let mut out = String::with_capacity(src.len() + 16);
    let mut last = 0;
    for (p, v) in params.iter().zip(values) {
        // Untouched literals keep their authored spelling (`16.0`, `.5`).
        if (v - p.value).abs() < 1e-9 || p.start < last || p.end > src.len() {
            continue;
        }
        out.push_str(&src[last..p.start]);
        match p.kind {
            Kind::TailwindSpacing | Kind::TailwindSize => {
                out.push_str(&format_number(*v / 4.0));
            }
            Kind::TailwindRadius => {
                if let Some(cls) = tailwind_radius_class(*v) {
                    out.push_str(cls);
                } else {
                    out.push_str(&src[p.start..p.end]);
                }
            }
            _ => out.push_str(&format_number(*v)),
        }
        last = p.end;
    }
    out.push_str(&src[last..]);
    out
}

/// `v` as it is written in source: `16`, `13.5`, `-4`.
pub fn format_number(v: f64) -> String {
    let r = v.round();
    if (v - r).abs() < 1e-9 {
        format!("{}", r as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Finder<'s> {
    src: &'s str,
    params: Vec<Param>,
    current_scope: u32,
    next_scope: u32,
}

impl Finder<'_> {
    fn push(&mut self, key: &str, value: f64, start: u32, end: u32) {
        let Some(kind) = Kind::of(key) else {
            return;
        };
        self.params.push(Param {
            key: key.to_string(),
            kind,
            value,
            start: start as usize,
            end: end as usize,
            line: 0,
            scope: self.current_scope,
        });
    }

    /// Records `expr` as the value of `key` if it is a literal number.
    fn literal(&mut self, key: &str, expr: &Expression<'_>) {
        match expr {
            Expression::NumericLiteral(n) => self.push(key, n.value, n.span.start, n.span.end),
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::UnaryNegation => {
                if let Expression::NumericLiteral(n) = &u.argument {
                    self.push(key, -n.value, u.span.start, n.span.end);
                }
            }
            Expression::StringLiteral(s) => {
                // `'12px'` or `'12'`: the number inside the quotes.
                let inner_start = s.span.start as usize + 1;
                let text = s.value.as_str();
                let number = text.strip_suffix("px").unwrap_or(text);
                let well_formed = !number.is_empty()
                    && number.trim() == number
                    && number.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-')
                    && self.src.get(inner_start..inner_start + number.len()) == Some(number);
                if let (true, Ok(value)) = (well_formed, number.parse::<f64>()) {
                    let end = inner_start + number.len();
                    self.push(key, value, inner_start as u32, end as u32);
                }
            }
            _ => {}
        }
    }

    fn scan_tailwind_class_slice(&mut self, base_offset: usize, text: &str) {
        let mut idx = 0;
        while idx < text.len() {
            while idx < text.len() && text.as_bytes()[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= text.len() {
                break;
            }
            let start = idx;
            while idx < text.len() && !text.as_bytes()[idx].is_ascii_whitespace() {
                idx += 1;
            }
            let tok = &text[start..idx];
            if let Some(dp) = tailwind_radius_dp(tok) {
                let tok_start = base_offset + start;
                let tok_end = base_offset + idx;
                if self.src.get(tok_start..tok_end) == Some(tok) {
                    self.params.push(Param {
                        key: "borderRadius".to_string(),
                        kind: Kind::TailwindRadius,
                        value: dp,
                        start: tok_start,
                        end: tok_end,
                        line: 0,
                        scope: self.current_scope,
                    });
                }
                continue;
            }
            let prefixes: &[(&str, &str, Kind)] = &[
                ("gap-x-", "columnGap", Kind::TailwindSpacing),
                ("gap-y-", "rowGap", Kind::TailwindSpacing),
                ("gap-", "gap", Kind::TailwindSpacing),
                ("px-", "paddingHorizontal", Kind::TailwindSpacing),
                ("py-", "paddingVertical", Kind::TailwindSpacing),
                ("pt-", "paddingTop", Kind::TailwindSpacing),
                ("pb-", "paddingBottom", Kind::TailwindSpacing),
                ("pl-", "paddingLeft", Kind::TailwindSpacing),
                ("pr-", "paddingRight", Kind::TailwindSpacing),
                ("p-", "padding", Kind::TailwindSpacing),
                ("mx-", "marginHorizontal", Kind::TailwindSpacing),
                ("my-", "marginVertical", Kind::TailwindSpacing),
                ("mt-", "marginTop", Kind::TailwindSpacing),
                ("mb-", "marginBottom", Kind::TailwindSpacing),
                ("ml-", "marginLeft", Kind::TailwindSpacing),
                ("mr-", "marginRight", Kind::TailwindSpacing),
                ("m-", "margin", Kind::TailwindSpacing),
                ("leading-", "lineHeight", Kind::TailwindSpacing),
                ("size-", "size", Kind::TailwindSize),
                ("w-", "width", Kind::TailwindSize),
                ("h-", "height", Kind::TailwindSize),
            ];
            for &(prefix, canonical_key, kind) in prefixes {
                if let Some(num_str) = tok.strip_prefix(prefix) {
                    if !num_str.is_empty()
                        && num_str.chars().all(|c| c.is_ascii_digit() || c == '.')
                        && num_str.matches('.').count() <= 1
                    {
                        if let Ok(val) = num_str.parse::<f64>() {
                            let dp = val * 4.0;
                            if val <= 24.0 && (dp - dp.round()).abs() < 1e-9 {
                                let num_start = base_offset + start + prefix.len();
                                let num_end = num_start + num_str.len();
                                if self.src.get(num_start..num_end) == Some(num_str) {
                                    self.params.push(Param {
                                        key: canonical_key.to_string(),
                                        kind,
                                        value: dp,
                                        start: num_start,
                                        end: num_end,
                                        line: 0,
                                        scope: self.current_scope,
                                    });
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }
    }

    fn scan_tailwind_expr(&mut self, expr: &Expression<'_>) {
        match expr {
            Expression::StringLiteral(s) => {
                self.scan_tailwind_class_slice(s.span.start as usize + 1, s.value.as_str());
            }
            Expression::ConditionalExpression(c) => {
                self.scan_tailwind_expr(&c.consequent);
                self.scan_tailwind_expr(&c.alternate);
            }
            Expression::BinaryExpression(b) => {
                self.scan_tailwind_expr(&b.left);
                self.scan_tailwind_expr(&b.right);
            }
            Expression::LogicalExpression(l) => {
                self.scan_tailwind_expr(&l.left);
                self.scan_tailwind_expr(&l.right);
            }
            Expression::TemplateLiteral(t) => {
                for q in &t.quasis {
                    self.scan_tailwind_class_slice(q.span.start as usize, q.value.raw.as_str());
                }
                for e in &t.expressions {
                    self.scan_tailwind_expr(e);
                }
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let prev = self.current_scope;
        self.current_scope = self.next_scope;
        self.next_scope += 1;
        walk::walk_function(self, it, flags);
        self.current_scope = prev;
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if !it.computed && !it.method && !it.shorthand {
            let key = match &it.key {
                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                _ => None,
            };
            if let Some(key) = key {
                self.literal(key, &it.value);
            }
        }
        walk::walk_object_property(self, it);
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        if let JSXAttributeName::Identifier(name) = &it.name {
            let key = name.name.as_str();
            if key == "className" || key == "class" {
                match &it.value {
                    Some(JSXAttributeValue::StringLiteral(s)) => {
                        self.scan_tailwind_class_slice(s.span.start as usize + 1, s.value.as_str());
                    }
                    Some(JSXAttributeValue::ExpressionContainer(c)) => {
                        if let Some(expr) = c.expression.as_expression() {
                            self.scan_tailwind_expr(expr);
                        }
                    }
                    _ => {}
                }
            } else if let Some(JSXAttributeValue::ExpressionContainer(c)) = &it.value {
                match &c.expression {
                    JSXExpression::NumericLiteral(n) => {
                        self.push(key, n.value, n.span.start, n.span.end)
                    }
                    JSXExpression::UnaryExpression(u)
                        if u.operator == UnaryOperator::UnaryNegation =>
                    {
                        if let Expression::NumericLiteral(n) = &u.argument {
                            self.push(key, -n.value, u.span.start, n.span.end);
                        }
                    }
                    _ => {}
                }
            }
        }
        walk::walk_jsx_attribute(self, it);
    }
}

/// Every numeric style literal (`.dp` / `.sp`) in an Aether Kotlin (`.kt`)
/// component, in source order, or an error if `src` has unbalanced delimiters
/// or unterminated strings/comments.
pub fn find_params_kt(src: &str) -> Result<Vec<Param>, String> {
    let tokens = lex_kt(src)?;
    let mut params = Vec::new();
    let mut next_scope = 1u32;
    collect_kt_params(&tokens, 0, &mut next_scope, false, &mut params);
    params.sort_by_key(|p| p.start);
    params.dedup_by_key(|p| p.start);
    for p in &mut params {
        p.line = src.get(..p.start).map_or(0, |s| s.matches('\n').count()) + 1;
    }
    Ok(params)
}

#[derive(Clone, Debug)]
enum KtTok<'a> {
    Ident(&'a str),
    Number { start: usize, end: usize, value: f64 },
    Dot,
    Eq,
    Comma,
    Minus { start: usize },
    LParen(Vec<KtTok<'a>>),
    LBrace(Vec<KtTok<'a>>),
    LBracket(Vec<KtTok<'a>>),
    Other,
}

fn lex_kt(src: &str) -> Result<Vec<KtTok<'_>>, String> {
    let bytes = src.as_bytes();
    let mut pos = 0;
    let mut stack: Vec<(u8, Vec<KtTok<'_>>)> = vec![(0, Vec::new())];

    while pos < bytes.len() {
        let b = bytes[pos];
        if b.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'/') {
            pos += 2;
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'*') {
            pos += 2;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'/' && bytes.get(pos + 1) == Some(&b'*') {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes.get(pos + 1) == Some(&b'/') {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err("the component does not parse (unterminated block comment)".to_string());
            }
            continue;
        }
        if b == b'"' {
            pos = skip_kt_string(bytes, pos)?;
            stack.last_mut().unwrap().1.push(KtTok::Other);
            continue;
        }
        if b == b'\'' {
            pos += 1;
            while pos < bytes.len() && bytes[pos] != b'\'' {
                if bytes[pos] == b'\\' {
                    pos += 1;
                }
                if bytes.get(pos) == Some(&b'\n') {
                    return Err(
                        "the component does not parse (unterminated char literal)".to_string()
                    );
                }
                pos += 1;
            }
            if pos >= bytes.len() {
                return Err("the component does not parse (unterminated char literal)".to_string());
            }
            pos += 1;
            stack.last_mut().unwrap().1.push(KtTok::Other);
            continue;
        }
        if matches!(b, b'(' | b'{' | b'[') {
            let expected = match b {
                b'(' => b')',
                b'{' => b'}',
                _ => b']',
            };
            stack.push((expected, Vec::new()));
            pos += 1;
            continue;
        }
        if matches!(b, b')' | b'}' | b']') {
            let (expected, inner) = stack.pop().unwrap();
            if expected != b || stack.is_empty() {
                return Err("the component does not parse (unbalanced delimiter)".to_string());
            }
            let group = match b {
                b')' => KtTok::LParen(inner),
                b'}' => KtTok::LBrace(inner),
                _ => KtTok::LBracket(inner),
            };
            stack.last_mut().unwrap().1.push(group);
            pos += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = pos;
            pos += 1;
            while pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                pos += 1;
            }
            stack.last_mut().unwrap().1.push(KtTok::Ident(&src[start..pos]));
            continue;
        }
        if b.is_ascii_digit() {
            let start = pos;
            if b == b'0' && matches!(bytes.get(pos + 1), Some(b'x' | b'X' | b'b' | b'B')) {
                pos += 2;
                while pos < bytes.len()
                    && (bytes[pos].is_ascii_hexdigit()
                        || matches!(bytes[pos], b'_' | b'u' | b'U' | b'L' | b'l'))
                {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(KtTok::Other);
                continue;
            }
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if bytes.get(pos) == Some(&b'.') && bytes.get(pos + 1).is_some_and(u8::is_ascii_digit) {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            let end = pos;
            if pos < bytes.len() && (bytes[pos].is_ascii_alphabetic() || bytes[pos] == b'_') {
                while pos < bytes.len()
                    && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_')
                {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(KtTok::Other);
                continue;
            }
            if let Ok(value) = src[start..end].parse::<f64>() {
                stack.last_mut().unwrap().1.push(KtTok::Number { start, end, value });
            } else {
                stack.last_mut().unwrap().1.push(KtTok::Other);
            }
            continue;
        }
        if b == b'.' {
            stack.last_mut().unwrap().1.push(KtTok::Dot);
            pos += 1;
            continue;
        }
        if b == b',' {
            stack.last_mut().unwrap().1.push(KtTok::Comma);
            pos += 1;
            continue;
        }
        if b == b'=' {
            let prev = pos.checked_sub(1).and_then(|p| bytes.get(p)).copied().unwrap_or(0);
            let next = bytes.get(pos + 1).copied().unwrap_or(0);
            if next == b'=' || matches!(prev, b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/')
            {
                if next == b'=' {
                    pos += 2;
                } else {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(KtTok::Other);
            } else {
                stack.last_mut().unwrap().1.push(KtTok::Eq);
                pos += 1;
            }
            continue;
        }
        if b == b'-' {
            let next = bytes.get(pos + 1).copied().unwrap_or(0);
            if matches!(next, b'>' | b'-' | b'=') {
                pos += 2;
                stack.last_mut().unwrap().1.push(KtTok::Other);
            } else {
                stack.last_mut().unwrap().1.push(KtTok::Minus { start: pos });
                pos += 1;
            }
            continue;
        }
        stack.last_mut().unwrap().1.push(KtTok::Other);
        pos += 1;
    }

    if stack.len() != 1 {
        return Err("the component does not parse (unclosed delimiter)".to_string());
    }
    Ok(stack.pop().unwrap().1)
}

fn skip_kt_string(bytes: &[u8], start: usize) -> Result<usize, String> {
    let raw = bytes.get(start..start + 3) == Some(b"\"\"\"");
    let mut pos = if raw { start + 3 } else { start + 1 };
    while pos < bytes.len() {
        if !raw && bytes[pos] == b'\\' {
            pos += 2;
            continue;
        }
        if bytes[pos] == b'$' && bytes.get(pos + 1) == Some(&b'{') {
            pos += 2;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'"' {
                    pos = skip_kt_string(bytes, pos)?;
                } else if bytes[pos] == b'{' {
                    depth += 1;
                    pos += 1;
                } else if bytes[pos] == b'}' {
                    depth -= 1;
                    pos += 1;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err(
                    "the component does not parse (unclosed string interpolation)".to_string()
                );
            }
            continue;
        }
        if raw {
            if bytes.get(pos..pos + 3) == Some(b"\"\"\"") {
                pos += 3;
                while bytes.get(pos) == Some(&b'"') {
                    pos += 1;
                }
                return Ok(pos);
            }
        } else if bytes[pos] == b'"' {
            return Ok(pos + 1);
        } else if bytes[pos] == b'\n' {
            return Err("the component does not parse (unterminated string literal)".to_string());
        }
        pos += 1;
    }
    Err("the component does not parse (unterminated string literal)".to_string())
}

fn collect_kt_params(
    tokens: &[KtTok<'_>],
    scope: u32,
    next_scope: &mut u32,
    in_spacer: bool,
    out: &mut Vec<Param>,
) {
    let mut pending_fn_scope: Option<u32> = None;
    for (i, tok) in tokens.iter().enumerate() {
        if matches!(tok, KtTok::Ident("fun")) {
            let assigned = *next_scope;
            *next_scope += 1;
            pending_fn_scope = Some(assigned);
        }
        if let (KtTok::Ident(callee), Some(KtTok::LParen(inner))) = (tok, tokens.get(i + 1)) {
            let mut args: Vec<&[KtTok<'_>]> = inner.split(|t| matches!(t, KtTok::Comma)).collect();
            if args.last().is_some_and(|a| a.is_empty()) {
                args.pop();
            }
            let num_args = args.len();
            for (arg_idx, arg) in args.into_iter().enumerate() {
                let (arg_name, val_toks) = match arg {
                    [KtTok::Ident(name), KtTok::Eq, rest @ ..] => (Some(*name), rest),
                    rest => (None, rest),
                };
                let literal = match val_toks {
                    [KtTok::Number { start, end, value }, KtTok::Dot, KtTok::Ident(unit @ ("dp" | "sp"))] => {
                        Some((*value, *start, *end, *unit))
                    }
                    [KtTok::Minus { start }, KtTok::Number { end, value, .. }, KtTok::Dot, KtTok::Ident(unit @ ("dp" | "sp"))] => {
                        Some((-*value, *start, *end, *unit))
                    }
                    _ => None,
                };
                if let Some((value, start, end, _unit)) = literal {
                    if let Some(raw_key) = kt_param_key(callee, arg_name, arg_idx, num_args) {
                        let key = if in_spacer {
                            match raw_key {
                                "height" => "rowGap",
                                "width" => "columnGap",
                                "size" => "gap",
                                other => other,
                            }
                        } else {
                            raw_key
                        };
                        if let Some(kind) = Kind::of(key) {
                            out.push(Param {
                                key: key.to_string(),
                                kind,
                                value,
                                start,
                                end,
                                line: 0,
                                scope,
                            });
                        }
                    }
                }
            }
        }
        match tok {
            KtTok::LParen(inner) => {
                let child_spacer = in_spacer
                    || (i > 0 && matches!(tokens.get(i - 1), Some(KtTok::Ident("Spacer"))));
                collect_kt_params(inner, scope, next_scope, child_spacer, out);
            }
            KtTok::LBrace(inner) => {
                let body_scope = pending_fn_scope.take().unwrap_or(scope);
                collect_kt_params(inner, body_scope, next_scope, false, out);
            }
            KtTok::LBracket(inner) => {
                collect_kt_params(inner, scope, next_scope, in_spacer, out);
            }
            _ => {}
        }
    }
}

fn kt_param_key(
    callee: &str,
    arg_name: Option<&str>,
    arg_idx: usize,
    num_args: usize,
) -> Option<&'static str> {
    if let Some(name) = arg_name {
        return match (callee, name) {
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "all") => Some("padding"),
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "horizontal") => {
                Some("paddingHorizontal")
            }
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "vertical") => {
                Some("paddingVertical")
            }
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "top") => Some("paddingTop"),
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "bottom") => {
                Some("paddingBottom")
            }
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "left") => Some("paddingLeft"),
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "right") => {
                Some("paddingRight")
            }
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "start") => {
                Some("paddingStart")
            }
            ("padding" | "pd" | "absolutePadding" | "PaddingValues", "end") => Some("paddingEnd"),
            ("margin" | "mg", "all") => Some("margin"),
            ("margin" | "mg", "horizontal") => Some("marginHorizontal"),
            ("margin" | "mg", "vertical") => Some("marginVertical"),
            ("margin" | "mg", "top") => Some("marginTop"),
            ("margin" | "mg", "bottom") => Some("marginBottom"),
            ("margin" | "mg", "left") => Some("marginLeft"),
            ("margin" | "mg", "right") => Some("marginRight"),
            ("margin" | "mg", "start") => Some("marginStart"),
            ("margin" | "mg", "end") => Some("marginEnd"),
            ("offset" | "translate", "x") => Some("left"),
            ("offset" | "translate", "y") => Some("top"),
            (
                "RoundedCornerShape" | "cornerRadius" | "borderRadius" | "radius",
                "size" | "radius" | "all",
            ) => Some("cornerRadius"),
            (
                "RoundedCornerShape" | "cornerRadius" | "borderRadius" | "radius",
                "topStart" | "topLeft",
            ) => Some("topLeftRadius"),
            (
                "RoundedCornerShape" | "cornerRadius" | "borderRadius" | "radius",
                "topEnd" | "topRight",
            ) => Some("topRightRadius"),
            (
                "RoundedCornerShape" | "cornerRadius" | "borderRadius" | "radius",
                "bottomStart" | "bottomLeft",
            ) => Some("bottomLeftRadius"),
            (
                "RoundedCornerShape" | "cornerRadius" | "borderRadius" | "radius",
                "bottomEnd" | "bottomRight",
            ) => Some("bottomRightRadius"),
            (_, "fontSize") => Some("fontSize"),
            (_, "lineHeight") => Some("lineHeight"),
            (_, "width") => Some("width"),
            (_, "height") => Some("height"),
            (_, "size") => Some("size"),
            (_, "minWidth") => Some("minWidth"),
            (_, "maxWidth") => Some("maxWidth"),
            (_, "minHeight") => Some("minHeight"),
            (_, "maxHeight") => Some("maxHeight"),
            (_, "gap" | "spacing" | "spacedBy") => Some("gap"),
            (_, "rowGap") => Some("rowGap"),
            (_, "columnGap") => Some("columnGap"),
            (_, "cornerRadius" | "borderRadius" | "radius") => Some("cornerRadius"),
            _ => None,
        };
    }

    match callee {
        "padding" | "pd" | "PaddingValues" if num_args == 1 && arg_idx == 0 => Some("padding"),
        "padding" | "pd" | "PaddingValues" if num_args == 2 => {
            if arg_idx == 0 {
                Some("paddingHorizontal")
            } else {
                Some("paddingVertical")
            }
        }
        "padding" | "pd" | "PaddingValues" if num_args == 4 => match arg_idx {
            0 => Some("paddingStart"),
            1 => Some("paddingTop"),
            2 => Some("paddingEnd"),
            3 => Some("paddingBottom"),
            _ => None,
        },
        "offset" | "translate" => match arg_idx {
            0 => Some("left"),
            1 => Some("top"),
            _ => None,
        },
        _ if num_args == 1 && arg_idx == 0 => match callee {
            "width" | "w" => Some("width"),
            "height" | "h" => Some("height"),
            "size" => Some("size"),
            "minWidth" | "min_width" => Some("minWidth"),
            "maxWidth" | "max_width" => Some("maxWidth"),
            "minHeight" | "min_height" => Some("minHeight"),
            "maxHeight" | "max_height" => Some("maxHeight"),
            "paddingHorizontal" | "hPadding" | "paddingH" | "horizontalPadding" => {
                Some("paddingHorizontal")
            }
            "paddingVertical" | "vPadding" | "paddingV" | "verticalPadding" => {
                Some("paddingVertical")
            }
            "paddingTop" => Some("paddingTop"),
            "paddingBottom" => Some("paddingBottom"),
            "paddingLeft" => Some("paddingLeft"),
            "paddingRight" => Some("paddingRight"),
            "paddingStart" | "paddingInlineStart" => Some("paddingStart"),
            "paddingEnd" | "paddingInlineEnd" => Some("paddingEnd"),
            "margin" | "mg" => Some("margin"),
            "marginHorizontal" => Some("marginHorizontal"),
            "marginVertical" => Some("marginVertical"),
            "marginTop" => Some("marginTop"),
            "marginBottom" => Some("marginBottom"),
            "marginLeft" => Some("marginLeft"),
            "marginRight" => Some("marginRight"),
            "marginStart" | "marginInlineStart" => Some("marginStart"),
            "marginEnd" | "marginInlineEnd" => Some("marginEnd"),
            "spacedBy" | "gap" | "spacing" => Some("gap"),
            "rowGap" => Some("rowGap"),
            "columnGap" => Some("columnGap"),
            "top" | "inset" => Some("top"),
            "bottom" => Some("bottom"),
            "left" => Some("left"),
            "right" => Some("right"),
            "start" => Some("paddingStart"),
            "end" => Some("paddingEnd"),
            "cornerRadius" | "borderRadius" | "radius" | "roundedCorner" | "RoundedCornerShape" => {
                Some("cornerRadius")
            }
            "topLeftRadius" | "topStartRadius" => Some("topLeftRadius"),
            "topRightRadius" | "topEndRadius" => Some("topRightRadius"),
            "bottomLeftRadius" | "bottomStartRadius" => Some("bottomLeftRadius"),
            "bottomRightRadius" | "bottomEndRadius" => Some("bottomRightRadius"),
            "fontSize" => Some("fontSize"),
            "lineHeight" => Some("lineHeight"),
            _ => None,
        },
        _ => None,
    }
}

/// Every numeric style literal in an Aether Dart / Flutter (`.dart`) component,
/// in source order, or an error if `src` has unbalanced delimiters or
/// unterminated strings/comments.
pub fn find_params_dart(src: &str) -> Result<Vec<Param>, String> {
    let tokens = lex_dart(src)?;
    let mut params = Vec::new();
    let mut next_scope = 1u32;
    collect_dart_params(&tokens, 0, &mut next_scope, &mut params);
    params.sort_by_key(|p| p.start);
    params.dedup_by_key(|p| p.start);
    for p in &mut params {
        p.line = src.get(..p.start).map_or(0, |s| s.matches('\n').count()) + 1;
    }
    Ok(params)
}

#[derive(Clone, Debug)]
enum DartTok<'a> {
    Ident(&'a str),
    Number { start: usize, end: usize, value: f64 },
    Dot,
    Colon,
    Comma,
    Minus { start: usize },
    LParen(Vec<DartTok<'a>>),
    LBrace(Vec<DartTok<'a>>),
    LBracket(Vec<DartTok<'a>>),
    Other,
}

fn lex_dart(src: &str) -> Result<Vec<DartTok<'_>>, String> {
    let bytes = src.as_bytes();
    let mut pos = 0;
    let mut stack: Vec<(u8, Vec<DartTok<'_>>)> = vec![(0, Vec::new())];

    while pos < bytes.len() {
        let b = bytes[pos];
        if b.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'/') {
            pos += 2;
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'*') {
            pos += 2;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'/' && bytes.get(pos + 1) == Some(&b'*') {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes.get(pos + 1) == Some(&b'/') {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err("the component does not parse (unterminated block comment)".to_string());
            }
            continue;
        }
        // Raw Dart strings `r'...'`, `r"..."`, `r'''...'''`, `r"""..."""`
        if b == b'r' && matches!(bytes.get(pos + 1), Some(b'\'' | b'"')) {
            pos = skip_dart_string(bytes, pos + 1, true)?;
            stack.last_mut().unwrap().1.push(DartTok::Other);
            continue;
        }
        if b == b'\'' || b == b'"' {
            pos = skip_dart_string(bytes, pos, false)?;
            stack.last_mut().unwrap().1.push(DartTok::Other);
            continue;
        }
        if matches!(b, b'(' | b'{' | b'[') {
            let expected = match b {
                b'(' => b')',
                b'{' => b'}',
                _ => b']',
            };
            stack.push((expected, Vec::new()));
            pos += 1;
            continue;
        }
        if matches!(b, b')' | b'}' | b']') {
            let (expected, inner) = stack.pop().unwrap();
            if expected != b || stack.is_empty() {
                return Err("the component does not parse (unbalanced delimiter)".to_string());
            }
            let group = match b {
                b')' => DartTok::LParen(inner),
                b'}' => DartTok::LBrace(inner),
                _ => DartTok::LBracket(inner),
            };
            stack.last_mut().unwrap().1.push(group);
            pos += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = pos;
            pos += 1;
            while pos < bytes.len()
                && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_' || bytes[pos] == b'$')
            {
                pos += 1;
            }
            stack.last_mut().unwrap().1.push(DartTok::Ident(&src[start..pos]));
            continue;
        }
        if b.is_ascii_digit() {
            let start = pos;
            if b == b'0' && matches!(bytes.get(pos + 1), Some(b'x' | b'X')) {
                pos += 2;
                while pos < bytes.len() && (bytes[pos].is_ascii_hexdigit() || bytes[pos] == b'_') {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(DartTok::Other);
                continue;
            }
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if bytes.get(pos) == Some(&b'.') && bytes.get(pos + 1).is_some_and(u8::is_ascii_digit) {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            let end = pos;
            if pos < bytes.len() && (bytes[pos].is_ascii_alphabetic() || bytes[pos] == b'_') {
                while pos < bytes.len()
                    && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_')
                {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(DartTok::Other);
                continue;
            }
            if let Ok(value) = src[start..end].parse::<f64>() {
                stack.last_mut().unwrap().1.push(DartTok::Number { start, end, value });
            } else {
                stack.last_mut().unwrap().1.push(DartTok::Other);
            }
            continue;
        }
        if b == b'.' {
            stack.last_mut().unwrap().1.push(DartTok::Dot);
            pos += 1;
            continue;
        }
        if b == b':' {
            stack.last_mut().unwrap().1.push(DartTok::Colon);
            pos += 1;
            continue;
        }
        if b == b',' {
            stack.last_mut().unwrap().1.push(DartTok::Comma);
            pos += 1;
            continue;
        }
        if b == b'-' {
            let next = bytes.get(pos + 1).copied().unwrap_or(0);
            if matches!(next, b'-' | b'=') {
                pos += 2;
                stack.last_mut().unwrap().1.push(DartTok::Other);
            } else {
                stack.last_mut().unwrap().1.push(DartTok::Minus { start: pos });
                pos += 1;
            }
            continue;
        }
        stack.last_mut().unwrap().1.push(DartTok::Other);
        pos += 1;
    }

    if stack.len() != 1 {
        return Err("the component does not parse (unclosed delimiter)".to_string());
    }
    Ok(stack.pop().unwrap().1)
}

fn skip_dart_string(bytes: &[u8], start: usize, raw: bool) -> Result<usize, String> {
    let q = bytes[start];
    let triple = bytes.get(start + 1) == Some(&q) && bytes.get(start + 2) == Some(&q);
    let mut pos = if triple { start + 3 } else { start + 1 };
    while pos < bytes.len() {
        if !raw && bytes[pos] == b'\\' {
            pos += 2;
            continue;
        }
        if !raw && bytes[pos] == b'$' && bytes.get(pos + 1) == Some(&b'{') {
            pos += 2;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'r' && matches!(bytes.get(pos + 1), Some(b'\'' | b'"')) {
                    pos = skip_dart_string(bytes, pos + 1, true)?;
                } else if bytes[pos] == b'\'' || bytes[pos] == b'"' {
                    pos = skip_dart_string(bytes, pos, false)?;
                } else if bytes[pos] == b'{' {
                    depth += 1;
                    pos += 1;
                } else if bytes[pos] == b'}' {
                    depth -= 1;
                    pos += 1;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err(
                    "the component does not parse (unclosed string interpolation)".to_string()
                );
            }
            continue;
        }
        if triple {
            if bytes.get(pos) == Some(&q)
                && bytes.get(pos + 1) == Some(&q)
                && bytes.get(pos + 2) == Some(&q)
            {
                pos += 3;
                return Ok(pos);
            }
        } else if bytes[pos] == q {
            return Ok(pos + 1);
        } else if bytes[pos] == b'\n' {
            return Err("the component does not parse (unterminated string literal)".to_string());
        }
        pos += 1;
    }
    Err("the component does not parse (unterminated string literal)".to_string())
}

fn collect_dart_params(
    tokens: &[DartTok<'_>],
    scope: u32,
    next_scope: &mut u32,
    out: &mut Vec<Param>,
) {
    let mut pending_decl_scope: Option<u32> = None;
    let mut i = 0usize;
    while i < tokens.len() {
        if matches!(tokens[i], DartTok::Ident("class" | "Widget")) {
            let assigned = *next_scope;
            *next_scope += 1;
            pending_decl_scope = Some(assigned);
        }
        if let DartTok::Ident(first_id) = tokens[i] {
            let already_qualified = i >= 2
                && matches!(tokens[i - 1], DartTok::Dot)
                && matches!(tokens[i - 2], DartTok::Ident(_));
            let (callee, paren_idx) = match (tokens.get(i + 1), tokens.get(i + 2)) {
                (Some(DartTok::Dot), Some(DartTok::Ident(second_id)))
                    if matches!(tokens.get(i + 3), Some(DartTok::LParen(_))) =>
                {
                    (format!("{first_id}.{second_id}"), Some(i + 3))
                }
                (Some(DartTok::LParen(_)), _) if !already_qualified => {
                    (first_id.to_string(), Some(i + 1))
                }
                _ => (String::new(), None),
            };
            if let Some(p_idx) = paren_idx {
                if let DartTok::LParen(inner) = &tokens[p_idx] {
                    let mut args: Vec<&[DartTok<'_>]> =
                        inner.split(|t| matches!(t, DartTok::Comma)).collect();
                    if args.last().is_some_and(|a| a.is_empty()) {
                        args.pop();
                    }
                    let has_child = args
                        .iter()
                        .any(|a| matches!(a, [DartTok::Ident("child"), DartTok::Colon, ..]));
                    let is_spacer_box = callee == "SizedBox" && !has_child;
                    let num_args = args.len();
                    for (arg_idx, arg) in args.into_iter().enumerate() {
                        let (arg_name, val_toks) = match arg {
                            [DartTok::Ident(name), DartTok::Colon, rest @ ..] => {
                                (Some(*name), rest)
                            }
                            rest => (None, rest),
                        };
                        let val_clean = match val_toks {
                            [DartTok::Ident("const"), rest @ ..] => rest,
                            other => other,
                        };
                        let literal = match val_clean {
                            [DartTok::Number { start, end, value }] => Some((*value, *start, *end)),
                            [DartTok::Minus { start }, DartTok::Number { end, value, .. }] => {
                                Some((-*value, *start, *end))
                            }
                            _ => None,
                        };
                        if let Some((value, start, end)) = literal {
                            if let Some(raw_key) =
                                dart_param_key(&callee, arg_name, arg_idx, num_args)
                            {
                                let key = if is_spacer_box {
                                    match raw_key {
                                        "height" => "rowGap",
                                        "width" => "columnGap",
                                        other => other,
                                    }
                                } else {
                                    raw_key
                                };
                                if let Some(kind) = Kind::of(key) {
                                    out.push(Param {
                                        key: key.to_string(),
                                        kind,
                                        value,
                                        start,
                                        end,
                                        line: 0,
                                        scope,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        match &tokens[i] {
            DartTok::LBrace(inner) => {
                let body_scope = pending_decl_scope.take().unwrap_or(scope);
                collect_dart_params(inner, body_scope, next_scope, out);
            }
            DartTok::LParen(inner) | DartTok::LBracket(inner) => {
                collect_dart_params(inner, scope, next_scope, out);
            }
            _ => {}
        }
        i += 1;
    }
}

fn dart_param_key(
    callee: &str,
    arg_name: Option<&str>,
    arg_idx: usize,
    num_args: usize,
) -> Option<&'static str> {
    if let Some(name) = arg_name {
        // Skip stroke widths on `Border.*(width: 1)` / `BorderSide(width: 1)` and
        // unitless line-height multipliers on `TextStyle(height: 1.4)` / `.copyWith(height: 1.4)`.
        if (callee.starts_with("Border.") || callee == "BorderSide") && name == "width" {
            return None;
        }
        if (callee == "TextStyle" || callee == "copyWith" || callee.ends_with(".copyWith"))
            && name == "height"
        {
            return None;
        }
        return match (callee, name) {
            ("EdgeInsets.symmetric", "horizontal") => Some("paddingHorizontal"),
            ("EdgeInsets.symmetric", "vertical") => Some("paddingVertical"),
            ("EdgeInsets.only", "top") => Some("paddingTop"),
            ("EdgeInsets.only", "bottom") => Some("paddingBottom"),
            ("EdgeInsets.only", "left" | "start") => Some("paddingLeft"),
            ("EdgeInsets.only", "right" | "end") => Some("paddingRight"),
            ("Positioned", "top") => Some("top"),
            ("Positioned", "bottom") => Some("bottom"),
            ("Positioned", "left") => Some("left"),
            ("Positioned", "right") => Some("right"),
            ("CircleAvatar", "radius") => Some("size"),
            (_, "fontSize") => Some("fontSize"),
            (_, "width") => Some("width"),
            (_, "height") => Some("height"),
            (_, "size") => Some("size"),
            (_, "minWidth") => Some("minWidth"),
            (_, "maxWidth") => Some("maxWidth"),
            (_, "minHeight") => Some("minHeight"),
            (_, "maxHeight") => Some("maxHeight"),
            (_, "spacing" | "horizontalTitleGap") => Some("gap"),
            (_, "runSpacing") => Some("rowGap"),
            _ => None,
        };
    }

    match callee {
        "EdgeInsets.all" if num_args == 1 && arg_idx == 0 => Some("padding"),
        "EdgeInsets.fromLTRB" if num_args == 4 => match arg_idx {
            0 => Some("paddingLeft"),
            1 => Some("paddingTop"),
            2 => Some("paddingRight"),
            3 => Some("paddingBottom"),
            _ => None,
        },
        "BorderRadius.circular" | "Radius.circular" if num_args == 1 && arg_idx == 0 => {
            Some("cornerRadius")
        }
        "Size" if num_args == 2 => match arg_idx {
            0 => Some("width"),
            1 => Some("height"),
            _ => None,
        },
        "Size.square" if num_args == 1 && arg_idx == 0 => Some("size"),
        "Size.fromHeight" if num_args == 1 && arg_idx == 0 => Some("height"),
        "Size.fromWidth" if num_args == 1 && arg_idx == 0 => Some("width"),
        _ => None,
    }
}

/// Every numeric style literal in an Aether SwiftUI (`.swift`) component,
/// in source order, or an error if `src` has unbalanced delimiters or
/// unterminated strings/comments.
pub fn find_params_swift(src: &str) -> Result<Vec<Param>, String> {
    let tokens = lex_swift(src)?;
    let mut params = Vec::new();
    let mut next_scope = 1u32;
    collect_swift_params(&tokens, 0, &mut next_scope, &mut params);
    params.sort_by_key(|p| p.start);
    params.dedup_by_key(|p| p.start);
    for p in &mut params {
        p.line = src.get(..p.start).map_or(0, |s| s.matches('\n').count()) + 1;
    }
    Ok(params)
}

fn lex_swift(src: &str) -> Result<Vec<DartTok<'_>>, String> {
    let bytes = src.as_bytes();
    let mut pos = 0;
    let mut stack: Vec<(u8, Vec<DartTok<'_>>)> = vec![(0, Vec::new())];

    while pos < bytes.len() {
        let b = bytes[pos];
        if b.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'/') {
            pos += 2;
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(pos + 1) == Some(&b'*') {
            pos += 2;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                if bytes[pos] == b'/' && bytes.get(pos + 1) == Some(&b'*') {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes.get(pos + 1) == Some(&b'/') {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            if depth != 0 {
                return Err("the component does not parse (unterminated block comment)".to_string());
            }
            continue;
        }
        if b == b'"' {
            pos = skip_swift_string(bytes, pos)?;
            stack.last_mut().unwrap().1.push(DartTok::Other);
            continue;
        }
        if matches!(b, b'(' | b'{' | b'[') {
            let expected = match b {
                b'(' => b')',
                b'{' => b'}',
                _ => b']',
            };
            stack.push((expected, Vec::new()));
            pos += 1;
            continue;
        }
        if matches!(b, b')' | b'}' | b']') {
            let (expected, inner) = stack.pop().unwrap();
            if expected != b || stack.is_empty() {
                return Err("the component does not parse (unbalanced delimiter)".to_string());
            }
            let group = match b {
                b')' => DartTok::LParen(inner),
                b'}' => DartTok::LBrace(inner),
                _ => DartTok::LBracket(inner),
            };
            stack.last_mut().unwrap().1.push(group);
            pos += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = pos;
            pos += 1;
            while pos < bytes.len()
                && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_' || bytes[pos] == b'$')
            {
                pos += 1;
            }
            stack.last_mut().unwrap().1.push(DartTok::Ident(&src[start..pos]));
            continue;
        }
        if b.is_ascii_digit() {
            let start = pos;
            if b == b'0' && matches!(bytes.get(pos + 1), Some(b'x' | b'X')) {
                pos += 2;
                while pos < bytes.len() && (bytes[pos].is_ascii_hexdigit() || bytes[pos] == b'_') {
                    pos += 1;
                }
                stack.last_mut().unwrap().1.push(DartTok::Other);
                continue;
            }
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if bytes.get(pos) == Some(&b'.') && bytes.get(pos + 1).is_some_and(u8::is_ascii_digit) {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            let end = pos;
            if let Ok(value) = src[start..end].parse::<f64>() {
                stack.last_mut().unwrap().1.push(DartTok::Number { start, end, value });
            } else {
                stack.last_mut().unwrap().1.push(DartTok::Other);
            }
            continue;
        }
        if b == b'.' {
            stack.last_mut().unwrap().1.push(DartTok::Dot);
            pos += 1;
            continue;
        }
        if b == b':' {
            stack.last_mut().unwrap().1.push(DartTok::Colon);
            pos += 1;
            continue;
        }
        if b == b',' {
            stack.last_mut().unwrap().1.push(DartTok::Comma);
            pos += 1;
            continue;
        }
        if b == b'-' {
            let next = bytes.get(pos + 1).copied().unwrap_or(0);
            if matches!(next, b'>' | b'-' | b'=') {
                pos += 2;
                stack.last_mut().unwrap().1.push(DartTok::Other);
            } else {
                stack.last_mut().unwrap().1.push(DartTok::Minus { start: pos });
                pos += 1;
            }
            continue;
        }
        stack.last_mut().unwrap().1.push(DartTok::Other);
        pos += 1;
    }

    if stack.len() != 1 {
        return Err("the component does not parse (unclosed delimiter)".to_string());
    }
    Ok(stack.pop().unwrap().1)
}

fn skip_swift_string(bytes: &[u8], start: usize) -> Result<usize, String> {
    let triple = bytes.get(start + 1) == Some(&b'"') && bytes.get(start + 2) == Some(&b'"');
    let mut pos = if triple { start + 3 } else { start + 1 };
    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            if bytes.get(pos + 1) == Some(&b'(') {
                pos += 2;
                let mut depth = 1usize;
                while pos < bytes.len() && depth > 0 {
                    if bytes[pos] == b'"' {
                        pos = skip_swift_string(bytes, pos)?;
                    } else if bytes[pos] == b'(' {
                        depth += 1;
                        pos += 1;
                    } else if bytes[pos] == b')' {
                        depth -= 1;
                        pos += 1;
                    } else {
                        pos += 1;
                    }
                }
                if depth != 0 {
                    return Err(
                        "the component does not parse (unclosed string interpolation)".to_string()
                    );
                }
                continue;
            }
            pos += 2;
            continue;
        }
        if triple {
            if bytes.get(pos) == Some(&b'"')
                && bytes.get(pos + 1) == Some(&b'"')
                && bytes.get(pos + 2) == Some(&b'"')
            {
                return Ok(pos + 3);
            }
        } else if bytes[pos] == b'"' {
            return Ok(pos + 1);
        } else if bytes[pos] == b'\n' {
            return Err("the component does not parse (unterminated string literal)".to_string());
        }
        pos += 1;
    }
    Err("the component does not parse (unterminated string literal)".to_string())
}

fn collect_swift_params(
    tokens: &[DartTok<'_>],
    scope: u32,
    next_scope: &mut u32,
    out: &mut Vec<Param>,
) {
    let mut pending_decl_scope: Option<u32> = None;
    for (i, tok) in tokens.iter().enumerate() {
        if matches!(tok, DartTok::Ident("struct" | "func")) {
            let assigned = *next_scope;
            *next_scope += 1;
            pending_decl_scope = Some(assigned);
        }
        if let DartTok::Ident(callee) = tok {
            if let Some(DartTok::LParen(inner)) = tokens.get(i + 1) {
                let mut args: Vec<&[DartTok<'_>]> =
                    inner.split(|t| matches!(t, DartTok::Comma)).collect();
                if args.last().is_some_and(|a| a.is_empty()) {
                    args.pop();
                }
                let num_args = args.len();
                let first_leading_dot = args.first().and_then(|a| match a {
                    [DartTok::Dot, DartTok::Ident(edge)] => Some(*edge),
                    _ => None,
                });
                for (arg_idx, arg) in args.into_iter().enumerate() {
                    let (arg_name, val_toks) = match arg {
                        [DartTok::Ident(name), DartTok::Colon, rest @ ..] => (Some(*name), rest),
                        rest => (None, rest),
                    };
                    let literal = match val_toks {
                        [DartTok::Number { start, end, value }] => Some((*value, *start, *end)),
                        [DartTok::Minus { start }, DartTok::Number { end, value, .. }] => {
                            Some((-*value, *start, *end))
                        }
                        _ => None,
                    };
                    if let Some((value, start, end)) = literal {
                        if let Some(key) =
                            swift_param_key(callee, arg_name, arg_idx, num_args, first_leading_dot)
                        {
                            if let Some(kind) = Kind::of(key) {
                                out.push(Param {
                                    key: key.to_string(),
                                    kind,
                                    value,
                                    start,
                                    end,
                                    line: 0,
                                    scope,
                                });
                            }
                        }
                    }
                }
            }
        }
        match tok {
            DartTok::LBrace(inner) => {
                let body_scope = pending_decl_scope.take().unwrap_or(scope);
                collect_swift_params(inner, body_scope, next_scope, out);
            }
            DartTok::LParen(inner) | DartTok::LBracket(inner) => {
                collect_swift_params(inner, scope, next_scope, out);
            }
            _ => {}
        }
    }
}

fn swift_param_key(
    callee: &str,
    arg_name: Option<&str>,
    arg_idx: usize,
    num_args: usize,
    first_leading_dot: Option<&str>,
) -> Option<&'static str> {
    if let Some(name) = arg_name {
        if matches!(callee, "stroke" | "strokeBorder" | "StrokeStyle") && name == "lineWidth" {
            return None;
        }
        return match (callee, name) {
            ("system", "size") => Some("fontSize"),
            ("frame", "width" | "idealWidth") => Some("width"),
            ("frame", "height" | "idealHeight") => Some("height"),
            ("frame", "minWidth") => Some("minWidth"),
            ("frame", "maxWidth") => Some("maxWidth"),
            ("frame", "minHeight") => Some("minHeight"),
            ("frame", "maxHeight") => Some("maxHeight"),
            ("EdgeInsets", "top") => Some("paddingTop"),
            ("EdgeInsets", "bottom") => Some("paddingBottom"),
            ("EdgeInsets", "leading" | "left") => Some("paddingLeft"),
            ("EdgeInsets", "trailing" | "right") => Some("paddingRight"),
            ("RoundedRectangle", "cornerRadius") => Some("cornerRadius"),
            ("UnevenRoundedRectangle", "topLeadingRadius") => Some("topLeftRadius"),
            ("UnevenRoundedRectangle", "topTrailingRadius") => Some("topRightRadius"),
            ("UnevenRoundedRectangle", "bottomLeadingRadius") => Some("bottomLeftRadius"),
            ("UnevenRoundedRectangle", "bottomTrailingRadius") => Some("bottomRightRadius"),
            ("offset", "x") => Some("left"),
            ("offset", "y") => Some("top"),
            ("Image" | "Icon", "size") => Some("size"),
            ("Spacer", "minLength") => Some("gap"),
            (_, "spacing") => Some("gap"),
            (_, "cornerRadius") => Some("cornerRadius"),
            (_, "fontSize") => Some("fontSize"),
            _ => None,
        };
    }

    match callee {
        "padding" if num_args == 1 && arg_idx == 0 => Some("padding"),
        "padding" if num_args == 2 && arg_idx == 1 => match first_leading_dot {
            Some("horizontal") => Some("paddingHorizontal"),
            Some("vertical") => Some("paddingVertical"),
            Some("top") => Some("paddingTop"),
            Some("bottom") => Some("paddingBottom"),
            Some("leading" | "left") => Some("paddingLeft"),
            Some("trailing" | "right") => Some("paddingRight"),
            Some("all") => Some("padding"),
            _ => None,
        },
        "cornerRadius" if num_args == 1 && arg_idx == 0 => Some("cornerRadius"),
        "lineSpacing" if num_args == 1 && arg_idx == 0 => Some("lineHeight"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
const styles = {
  title: { fontSize: 18, lineHeight: 24, color: '#111' },
  row: { gap: 6, padding: '8px', margin: '8px 12px', width: 'var(--w)' },
};
export default function EvalComponent() {
  const n = 3; // fontSize: 99 in a comment is not a style
  return (
    <Box style={{ marginTop: -4, height: n * 2, top: '10' }} gap={4}>
      <Text style={styles.title}>fontSize: 12</Text>
    </Box>
  );
}
"#;

    #[test]
    fn finds_only_literal_style_numbers() {
        let params = find_params(SRC).expect("parses");
        let found: Vec<(&str, f64, usize)> =
            params.iter().map(|p| (p.key.as_str(), p.value, p.line)).collect();
        assert_eq!(
            found,
            vec![
                ("fontSize", 18.0, 3),
                ("lineHeight", 24.0, 3),
                ("gap", 6.0, 4),
                ("padding", 8.0, 4),
                ("marginTop", -4.0, 9),
                ("top", 10.0, 9),
                ("gap", 4.0, 9),
            ]
        );
    }

    #[test]
    fn rewrites_numbers_in_place() {
        let params = find_params(SRC).expect("parses");
        let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
        values[0] = 16.0;
        values[3] = 10.5;
        values[4] = -2.0;
        values[5] = 12.0;
        let out = rewrite(SRC, &params, &values);
        assert!(out.contains("fontSize: 16, lineHeight: 24"));
        assert!(out.contains("padding: '10.5px'"));
        assert!(out.contains("marginTop: -2,"));
        assert!(out.contains("top: '12'"));
        assert!(out.contains("fontSize: 99 in a comment"));
        assert_eq!(find_params(&out).expect("still parses").len(), params.len());
    }

    #[test]
    fn unchanged_values_round_trip() {
        let params = find_params(SRC).expect("parses");
        let values: Vec<f64> = params.iter().map(|p| p.value).collect();
        assert_eq!(rewrite(SRC, &params, &values), SRC);
    }

    #[test]
    fn formats_numbers_like_source() {
        assert_eq!(format_number(16.0), "16");
        assert_eq!(format_number(13.5), "13.5");
        assert_eq!(format_number(-4.0), "-4");
        assert_eq!(format_number(0.25), "0.25");
    }

    #[test]
    fn refuses_unparsable_source() {
        assert!(find_params("const x = {").is_err());
        assert!(find_params("@Composable\nfun EvalComponent() {\n  Column(").is_err());
    }

    const KT_SRC: &str = r#"package com.example.aether.evals

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun EvalComponent() {
  val n = 3 // fontSize = 99.sp in a comment is not a style
  Column(
    verticalArrangement = Arrangement.spacedBy(8.dp),
    modifier = Modifier
      .width(320.dp)
      .height((n * 100).dp)
      .padding(horizontal = 16.dp, vertical = 12.dp)
      .cornerRadius(10.dp)
      .marginTop(-4.dp),
  ) {
    Text(
      text = "fontSize = 99.sp",
      fontSize = 18.sp,
      lineHeight = 24.sp,
      modifier = Modifier.size(20.dp),
    )
  }
}
"#;

    #[test]
    fn finds_and_rewrites_kotlin_style_numbers() {
        let params = find_params(KT_SRC).expect("parses kotlin");
        let found: Vec<(&str, f64, usize)> =
            params.iter().map(|p| (p.key.as_str(), p.value, p.line)).collect();
        assert_eq!(
            found,
            vec![
                ("gap", 8.0, 12),
                ("width", 320.0, 14),
                ("paddingHorizontal", 16.0, 16),
                ("paddingVertical", 12.0, 16),
                ("cornerRadius", 10.0, 17),
                ("marginTop", -4.0, 18),
                ("fontSize", 18.0, 22),
                ("lineHeight", 24.0, 23),
                ("size", 20.0, 24),
            ]
        );
        let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
        values[0] = 6.0;
        values[2] = 14.0;
        values[5] = -2.0;
        values[6] = 16.5;
        let out = rewrite(KT_SRC, &params, &values);
        assert!(out.contains("Arrangement.spacedBy(6.dp)"));
        assert!(out.contains(".padding(horizontal = 14.dp, vertical = 12.dp)"));
        assert!(out.contains(".marginTop(-2.dp)"));
        assert!(out.contains("fontSize = 16.5.sp,"));
        assert!(out.contains("text = \"fontSize = 99.sp\""));
        assert_eq!(find_params(&out).expect("still parses").len(), params.len());
    }

    #[test]
    fn finds_and_rewrites_tailwind_dp_and_radius_params() {
        let src = r#"
export default function EvalComponent() {
  return (
    <Box className="flex items-center p-3 gap-2.5 w-8 rounded-lg" style={{ padding: 12 }}>
      <Text>Hello</Text>
    </Box>
  );
}
"#;
        let params = find_params(src).expect("parses tailwind tsx");
        let found: Vec<(&str, Kind, f64)> =
            params.iter().map(|p| (p.key.as_str(), p.kind, p.value)).collect();
        assert_eq!(
            found,
            vec![
                ("padding", Kind::TailwindSpacing, 12.0),
                ("gap", Kind::TailwindSpacing, 10.0),
                ("width", Kind::TailwindSize, 32.0),
                ("borderRadius", Kind::TailwindRadius, 8.0),
                ("padding", Kind::Spacing, 12.0),
            ]
        );
        let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
        values[0] = 11.0; // 11dp -> p-2.75
        values[1] = 12.0; // 12dp -> gap-3
        values[2] = 30.0; // 30dp -> w-7.5
        values[3] = 12.0; // 12dp -> rounded-xl
        values[4] = 11.0; // 11dp -> padding: 11
        let out = rewrite(src, &params, &values);
        assert!(out.contains("p-2.75 gap-3 w-7.5 rounded-xl"), "{out}");
        assert!(out.contains("style={{ padding: 11 }}"), "{out}");
        assert_eq!(find_params(&out).expect("still parses").len(), params.len());
    }

    const DART_SRC: &str = r#"import 'package:flutter/material.dart';

class EvalComponent extends StatelessWidget {
  const EvalComponent({super.key});

  @override
  Widget build(BuildContext context) {
    final count = 3; // fontSize: 99 in a comment is not a style
    return Container(
      width: 320,
      height: count * 40.0,
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      decoration: BoxDecoration(
        color: const Color(0xFFFFFFFF),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(width: 1, color: const Color(0xFFE5E7EB)),
      ),
      child: Row(
        spacing: 8,
        children: [
          const Icon(Icons.star, size: 20),
          const Text(
            'fontSize: 99',
            style: TextStyle(fontSize: 18, height: 1.4),
          ),
        ],
      ),
    );
  }
}
"#;

    #[test]
    fn finds_and_rewrites_dart_style_numbers() {
        let params = find_params(DART_SRC).expect("parses dart");
        let found: Vec<(&str, f64, usize)> =
            params.iter().map(|p| (p.key.as_str(), p.value, p.line)).collect();
        assert_eq!(
            found,
            vec![
                ("width", 320.0, 10),
                ("paddingHorizontal", 16.0, 12),
                ("paddingVertical", 12.0, 12),
                ("cornerRadius", 10.0, 15),
                ("gap", 8.0, 19),
                ("size", 20.0, 21),
                ("fontSize", 18.0, 24),
            ]
        );
        let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
        values[1] = 14.0;
        values[4] = 6.0;
        values[6] = 16.5;
        let out = rewrite(DART_SRC, &params, &values);
        assert!(out.contains("EdgeInsets.symmetric(horizontal: 14, vertical: 12)"));
        assert!(out.contains("spacing: 6,"));
        assert!(out.contains("TextStyle(fontSize: 16.5, height: 1.4)"));
        assert!(out.contains("Border.all(width: 1,"));
        assert!(out.contains("'fontSize: 99'"));
        assert_eq!(find_params(&out).expect("still parses").len(), params.len());
    }

    const SWIFT_SRC: &str = r#"import SwiftUI

struct EvalComponent: View {
    var body: some View {
        let count = 3 // .padding(99) in a comment is not a style
        VStack(alignment: .leading, spacing: 8) {
            Text("Score: \(count * 10)")
                .font(.system(size: 18, weight: .bold))
                .lineSpacing(4)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(width: 320, height: Double(count * 40))
        .background(Color(hex: 0xFFFFFFFF))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color(hex: 0xFFE5E7EB), lineWidth: 1))
    }
}
"#;

    #[test]
    fn finds_and_rewrites_swift_style_numbers() {
        let params = find_params(SWIFT_SRC).expect("parses swift");
        let found: Vec<(&str, f64, usize)> =
            params.iter().map(|p| (p.key.as_str(), p.value, p.line)).collect();
        assert_eq!(
            found,
            vec![
                ("gap", 8.0, 6),
                ("fontSize", 18.0, 8),
                ("lineHeight", 4.0, 9),
                ("paddingHorizontal", 16.0, 11),
                ("paddingVertical", 12.0, 12),
                ("width", 320.0, 13),
                ("cornerRadius", 10.0, 15),
                ("cornerRadius", 10.0, 16),
            ]
        );
        let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
        values[0] = 6.0;
        values[1] = 16.5;
        values[3] = 14.0;
        let out = rewrite(SWIFT_SRC, &params, &values);
        assert!(out.contains("VStack(alignment: .leading, spacing: 6)"));
        assert!(out.contains(".font(.system(size: 16.5, weight: .bold))"));
        assert!(out.contains(".padding(.horizontal, 14)"));
        assert!(out.contains("lineWidth: 1"));
        assert!(out.contains("\"Score: \\(count * 10)\""));
        assert_eq!(find_params(&out).expect("still parses").len(), params.len());
    }

    #[test]
    fn isolates_component_scopes_and_classifies_spacers_as_spacing() {
        let kt = r#"package com.example
import androidx.compose.runtime.Composable
@Composable
fun CardRoot() {
  Spacer(Modifier.height(12.dp))
  Box(Modifier.padding(PaddingValues(horizontal = 10.dp, vertical = 6.dp)).cornerRadius(6.dp))
}
@Composable
private fun Tile() {
  Box(Modifier.cornerRadius(6.dp))
}
"#;
        let kt_params = find_params(kt).expect("parses kt");
        assert_eq!(kt_params[0].kind, Kind::Spacing);
        assert_eq!(kt_params[0].key, "rowGap");
        assert_eq!(kt_params[1].key, "paddingHorizontal");
        assert_eq!(kt_params[2].key, "paddingVertical");
        assert_ne!(
            kt_params[3].scope, kt_params[4].scope,
            "separate composables have distinct scopes"
        );

        let dart = r#"import 'package:flutter/material.dart';
class A extends StatelessWidget {
  Widget build(BuildContext context) {
    return Column(children: [SizedBox(height: 12), SizedBox(height: 64, child: Text('x'))]);
  }
}
"#;
        let dart_params = find_params(dart).expect("parses dart");
        assert_eq!((dart_params[0].kind, dart_params[0].key.as_str()), (Kind::Spacing, "rowGap"));
        assert_eq!((dart_params[1].kind, dart_params[1].key.as_str()), (Kind::Size, "height"));
    }
}
