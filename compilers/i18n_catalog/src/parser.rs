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

//! ICU MessageFormat 1 and i18next message syntax parser producing [`I18nMessage`].
//!
//! Supported syntax:
//! - Plain text with ICU `DOUBLE_OPTIONAL` apostrophe escaping (`''` -> `'`, `'{'` -> `{`, `'}'` ->
//!   `}`, `'#'` inside plural -> `#`, natural contractions like `"Don't"` preserved as literal
//!   `'`).
//! - ICU arguments: `{name}`, `{v, number}`, `{v, number,
//!   integer|percent|compact|currency:USD|::currency/USD}`, `{d, date, short|medium|long|full}`,
//!   `{t, time, short|medium|long|full}`.
//! - ICU plurals, ordinals, and selects: `{n, plural, offset:1 =0 {...} one {...} other {...}}`,
//!   `{n, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}`, `{gender, select, female
//!   {...} male {...} other {...}}`, and `#` pound tokens.
//! - i18next interpolations: `{{name}}`, `{{- name}}`, `{{v, number}}`, `{{v, currency(USD)}}`,
//!   `{{d, datetime}}`.
//! - i18next formatters `{{v, relativetime(day)}}`, `{{v, relativetime(range: hour; style: short)}}`,
//!   `{{v, list}}` and `{{v, list(type: disjunction)}}`.
//! - i18next compile-time nesting: `$t(key)`, `$t(ns:key)` and `$t(key, { ... })` with a literal
//!   options object. `{{outer}}` option values stay runtime parameters; literal values are bound
//!   when the catalog compiles. Dynamic keys (`$t($key)`) are not supported.

use std::collections::BTreeMap;
use std::fmt;

use aether_common::{I18nFormattedArg, I18nMessage, I18nPlural, I18nTag, I18nToken};

/// Maximum nesting depth of `plural` / `selectordinal` / `select` blocks and
/// `$t(key)` inlining chains.
pub const MAX_MESSAGE_NESTING_DEPTH: usize = 16;

/// Structured error returned when a message string fails ICU MF1 or i18next parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageParseError {
    /// An opening `{` or `{{` was not closed before the end of the message or branch.
    UnclosedPlaceholder { offset: usize },
    /// An unescaped `}` appeared without a matching `{`.
    UnexpectedClosingBrace { offset: usize },
    /// A placeholder `{}` or `{{}}` had an empty variable name.
    EmptyPlaceholder { offset: usize },
    /// A placeholder variable name contained invalid characters.
    InvalidArgumentName { name: String, offset: usize },
    /// An unsupported ICU format type was used (e.g. `spellout`, `duration`).
    UnsupportedFormatType { arg: String, format_type: String, offset: usize },
    /// An unsupported ICU or i18next format style/preset was used.
    UnsupportedFormatStyle { arg: String, format_type: String, style: String, offset: usize },
    /// An unsupported (custom) i18next formatter was used.
    UnsupportedFormatter { arg: String, formatter: String, offset: usize },
    /// A currency formatter specified a missing or non-ISO-4217 3-letter code.
    InvalidCurrencyCode { arg: String, code: String, offset: usize },
    /// An `offset:` header in a `plural`/`selectordinal` had a non-numeric value.
    InvalidPluralOffset { arg: String, value: String, offset: usize },
    /// An `offset:` header was used inside a `select` block.
    UnexpectedOffsetInSelect { arg: String, offset: usize },
    /// A branch selector in `plural` or `selectordinal` is neither `=<int>` nor a CLDR category.
    InvalidPluralSelector { arg: String, selector: String, offset: usize },
    /// A branch selector in `select` is empty or invalid.
    InvalidSelectSelector { arg: String, selector: String, offset: usize },
    /// A branch selector had no `{...}` body following it.
    MissingBranchBody { arg: String, selector: String, offset: usize },
    /// The same branch selector appeared twice in a single `plural`/`selectordinal`/`select`.
    DuplicateBranch { arg: String, selector: String, offset: usize },
    /// A `plural`, `selectordinal`, or `select` block is missing the required `other` branch.
    MissingOtherBranch { arg: String, offset: usize },
    /// An i18next `$t(...)` call was not closed with `)`.
    UnclosedNesting { offset: usize },
    /// An i18next `$t()` call had an empty key.
    EmptyNestedKey { offset: usize },
    /// An i18next `$t(key, { ... })` options argument was not a literal object.
    NestingWithOptions { key: String, offset: usize },
    /// An i18next `$t(key, { ... })` option can't be resolved at compile time.
    UnsupportedNestingOption { key: String, option: String, reason: String, offset: usize },
    /// An i18next `$t(key)` referenced a key that could not be found in the catalog.
    UnresolvedNestedKey { key: String, offset: usize },
    /// An i18next `$t(key)` cycle was detected (`a -> b -> a`).
    NestedKeyCycle { key: String, offset: usize },
    /// Nesting depth of `plural`/`select` branches exceeded [`MAX_MESSAGE_NESTING_DEPTH`].
    MaxNestingExceeded { offset: usize },
    /// A rich-text tag (`<b>`) was not closed by `</b>` in the same branch, or
    /// tags were closed out of order.
    UnclosedTag { name: String, offset: usize },
}

impl fmt::Display for MessageParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnclosedTag { name, offset } => {
                write!(f, "rich-text tag `<{name}>` at byte {offset} is not closed by `</{name}>`")
            }
            Self::UnclosedPlaceholder { offset } => {
                write!(f, "unclosed placeholder starting at byte {offset}")
            }
            Self::UnexpectedClosingBrace { offset } => {
                write!(f, "unexpected closing brace '}}' at byte {offset}")
            }
            Self::EmptyPlaceholder { offset } => {
                write!(f, "empty placeholder at byte {offset}")
            }
            Self::InvalidArgumentName { name, offset } => {
                write!(f, "invalid placeholder argument name '{name}' at byte {offset}")
            }
            Self::UnsupportedFormatType { arg, format_type, offset } => write!(
                f,
                "unsupported ICU format type '{format_type}' for argument '{arg}' at byte {offset}"
            ),
            Self::UnsupportedFormatStyle { arg, format_type, style, offset } => write!(
                f,
                "unsupported {format_type} style '{style}' for argument '{arg}' at byte {offset}"
            ),
            Self::UnsupportedFormatter { arg, formatter, offset } => write!(
                f,
                "unsupported i18next formatter '{formatter}' for argument '{arg}' at byte {offset}"
            ),
            Self::InvalidCurrencyCode { arg, code, offset } => write!(
                f,
                "invalid 3-letter ISO-4217 currency code '{code}' for argument '{arg}' at byte {offset}"
            ),
            Self::InvalidPluralOffset { arg, value, offset } => write!(
                f,
                "invalid plural offset '{value}' for argument '{arg}' at byte {offset}"
            ),
            Self::UnexpectedOffsetInSelect { arg, offset } => write!(
                f,
                "'offset:' is only valid in 'plural' or 'selectordinal', not 'select' (argument '{arg}' at byte {offset})"
            ),
            Self::InvalidPluralSelector { arg, selector, offset } => write!(
                f,
                "invalid plural selector '{selector}' for argument '{arg}' at byte {offset} (expected '=N', 'zero', 'one', 'two', 'few', 'many', or 'other')"
            ),
            Self::InvalidSelectSelector { arg, selector, offset } => write!(
                f,
                "invalid select branch key '{selector}' for argument '{arg}' at byte {offset}"
            ),
            Self::MissingBranchBody { arg, selector, offset } => write!(
                f,
                "missing '{{...}}' body for branch '{selector}' of argument '{arg}' at byte {offset}"
            ),
            Self::DuplicateBranch { arg, selector, offset } => write!(
                f,
                "duplicate branch '{selector}' for argument '{arg}' at byte {offset}"
            ),
            Self::MissingOtherBranch { arg, offset } => write!(
                f,
                "missing required 'other' branch for argument '{arg}' at byte {offset}"
            ),
            Self::UnclosedNesting { offset } => {
                write!(f, "unclosed '$t(' nesting call at byte {offset}")
            }
            Self::EmptyNestedKey { offset } => {
                write!(f, "empty key in '$t()' call at byte {offset}")
            }
            Self::NestingWithOptions { key, offset } => write!(
                f,
                "'$t({key}, ...)' options at byte {offset} must be a literal object such as {{ \"count\": \"{{{{n}}}}\", \"context\": \"male\" }}"
            ),
            Self::UnsupportedNestingOption { key, option, reason, offset } => write!(
                f,
                "'$t({key}, ...)' option '{option}' at byte {offset} {reason}"
            ),
            Self::UnresolvedNestedKey { key, offset } => write!(
                f,
                "unresolved '$t({key})' nested key at byte {offset}"
            ),
            Self::NestedKeyCycle { key, offset } => write!(
                f,
                "cyclic '$t({key})' reference detected at byte {offset}"
            ),
            Self::MaxNestingExceeded { offset } => write!(
                f,
                "maximum message nesting depth ({MAX_MESSAGE_NESTING_DEPTH}) exceeded at byte {offset}"
            ),
        }
    }
}

impl std::error::Error for MessageParseError {}

/// Parses an ICU MessageFormat 1 / i18next message string into an [`I18nMessage`] AST.
///
/// Any `$t(key)` reference without a resolver returns [`MessageParseError::UnresolvedNestedKey`].
/// Use [`parse_message_with_resolver`] to inline `$t(key)` references against a catalog.
pub fn parse_message(input: &str) -> Result<I18nMessage, MessageParseError> {
    let mut no_resolver =
        |_key: &str| -> Result<Option<I18nMessage>, MessageParseError> { Ok(None) };
    parse_message_with_resolver(input, &mut no_resolver)
}

/// Parses an ICU MessageFormat 1 / i18next message string into an [`I18nMessage`] AST,
/// resolving `$t(key)` compile-time nesting via `resolver`.
pub fn parse_message_with_resolver<F>(
    input: &str,
    resolver: &mut F,
) -> Result<I18nMessage, MessageParseError>
where
    F: FnMut(&str) -> Result<Option<I18nMessage>, MessageParseError>,
{
    parse_message_for_locale(input, "", false, resolver)
}

/// Parses the body of an i18next plural or ordinal suffix entry (e.g. `key_one`, `key_other`),
/// where unescaped `#` is treated as [`I18nToken::Pound`] just like inside an ICU plural branch.
pub fn parse_plural_branch_message_with_resolver<F>(
    input: &str,
    resolver: &mut F,
) -> Result<I18nMessage, MessageParseError>
where
    F: FnMut(&str) -> Result<Option<I18nMessage>, MessageParseError>,
{
    parse_message_for_locale(input, "", true, resolver)
}

/// Parses a message for a specific catalog `locale` (used to statically resolve
/// plurals in `$t(key, { count: 2 })`). `in_plural` treats `#` as a pound token,
/// as in an i18next `_one` / `_other` entry.
pub fn parse_message_for_locale<F>(
    input: &str,
    locale: &str,
    in_plural: bool,
    resolver: &mut F,
) -> Result<I18nMessage, MessageParseError>
where
    F: FnMut(&str) -> Result<Option<I18nMessage>, MessageParseError>,
{
    let mut parser =
        Parser { input, bytes: input.as_bytes(), pos: 0, locale, resolver, open_tags: Vec::new() };
    parser.parse_sequence(false, in_plural, 0)
}

/// Suffix appended to a key when `$t(key, { context: "{{param}}" })` asks the
/// resolver for a `select` over every `key_<context>` variant (with the bare key as
/// `other`). Resolvers that don't support it return `None`, and the bare key is used.
pub const NESTED_CONTEXT_SELECT_SUFFIX: &str = "\u{0}context-select";

/// A value in a `$t(key, { ... })` options object.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NestingValue {
    /// A string, number or boolean literal, bound at compile time.
    Literal(String),
    /// `{{name}}`: a reference to an outer message parameter.
    Param(String),
}

struct Parser<'a, F> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    locale: &'a str,
    resolver: &'a mut F,
    /// Rich-text tags currently open, innermost last.
    open_tags: Vec<String>,
}

/// Recognized rich-text tag syntax at a `<`.
enum TagSyntax<'s> {
    /// `<name>` (byte length of the whole opening tag).
    Open(&'s str, usize),
    /// `</name>`.
    Close(&'s str, usize),
    /// `<name/>` or `<name />`.
    SelfClosing(&'s str, usize),
}

/// Parses the tag at the start of `rest` (which begins with `<`). Tag names are
/// ASCII letters, digits and `_` (i18next numbered tags like `<0>` included).
/// Anything else, such as `a < b`, is not a tag and stays literal text.
fn scan_tag(rest: &str) -> Option<TagSyntax<'_>> {
    let body = rest.strip_prefix('<')?;
    let (closing, body) = match body.strip_prefix('/') {
        Some(b) => (true, b),
        None => (false, body),
    };
    let name_len =
        body.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
    if name_len == 0 || name_len > 32 {
        return None;
    }
    let name = &body[..name_len];
    let after = &body[name_len..];
    let prefix = 1 + usize::from(closing) + name_len;
    if after.starts_with('>') {
        return Some(if closing {
            TagSyntax::Close(name, prefix + 1)
        } else {
            TagSyntax::Open(name, prefix + 1)
        });
    }
    if !closing {
        if after.starts_with("/>") {
            return Some(TagSyntax::SelfClosing(name, prefix + 2));
        }
        if after.starts_with(" />") {
            return Some(TagSyntax::SelfClosing(name, prefix + 3));
        }
    }
    None
}

impl<'a, F> Parser<'a, F>
where
    F: FnMut(&str) -> Result<Option<I18nMessage>, MessageParseError>,
{
    fn parse_sequence(
        &mut self,
        in_branch: bool,
        in_plural: bool,
        depth: usize,
    ) -> Result<I18nMessage, MessageParseError> {
        if depth > MAX_MESSAGE_NESTING_DEPTH {
            return Err(MessageParseError::MaxNestingExceeded { offset: self.pos });
        }
        let mut msg = I18nMessage::default();
        let mut literal_buf = String::new();

        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\'' {
                self.parse_apostrophe(&mut literal_buf, in_plural);
            } else if b == b'{' {
                if !literal_buf.is_empty() {
                    msg.push_literal(&literal_buf);
                    literal_buf.clear();
                }
                if self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] == b'{' {
                    let tok = self.parse_i18next_interpolation()?;
                    msg.tokens.push(tok);
                } else {
                    let tok = self.parse_icu_placeholder(depth)?;
                    msg.tokens.push(tok);
                }
            } else if b == b'}' {
                if in_branch {
                    break;
                }
                return Err(MessageParseError::UnexpectedClosingBrace { offset: self.pos });
            } else if b == b'#' && in_plural {
                if !literal_buf.is_empty() {
                    msg.push_literal(&literal_buf);
                    literal_buf.clear();
                }
                self.pos += 1;
                msg.tokens.push(I18nToken::Pound(true));
            } else if b == b'<' && scan_tag(&self.input[self.pos..]).is_some() {
                let Some(tag) = scan_tag(&self.input[self.pos..]) else {
                    continue;
                };
                match tag {
                    TagSyntax::Close(name, _) => {
                        if self.open_tags.last().is_some_and(|open| open == name) {
                            // The caller that opened the tag consumes the close.
                            break;
                        }
                        literal_buf.push('<');
                        self.pos += 1;
                    }
                    TagSyntax::SelfClosing(name, len) => {
                        if !literal_buf.is_empty() {
                            msg.push_literal(&literal_buf);
                            literal_buf.clear();
                        }
                        self.pos += len;
                        msg.tokens.push(I18nToken::Tag(I18nTag {
                            name: name.to_string(),
                            children: I18nMessage::default(),
                        }));
                    }
                    TagSyntax::Open(name, len) => {
                        let close = format!("</{name}>");
                        if !self.input[self.pos + len..].contains(&close) {
                            // `<b>` with no `</b>` anywhere is literal text
                            // (`aether i18n lint` flags it).
                            literal_buf.push('<');
                            self.pos += 1;
                            continue;
                        }
                        if !literal_buf.is_empty() {
                            msg.push_literal(&literal_buf);
                            literal_buf.clear();
                        }
                        let open_offset = self.pos;
                        let name = name.to_string();
                        self.pos += len;
                        self.open_tags.push(name.clone());
                        let children = self.parse_sequence(in_branch, in_plural, depth + 1);
                        self.open_tags.pop();
                        let children = children?;
                        if !self.input[self.pos..].starts_with(&close) {
                            return Err(MessageParseError::UnclosedTag {
                                name,
                                offset: open_offset,
                            });
                        }
                        self.pos += close.len();
                        msg.tokens.push(I18nToken::Tag(I18nTag { name, children }));
                    }
                }
            } else if b == b'$' && self.input[self.pos..].starts_with("$t(") {
                if !literal_buf.is_empty() {
                    msg.push_literal(&literal_buf);
                    literal_buf.clear();
                }
                let inlined = self.parse_dollar_t()?;
                msg.append_message(&inlined);
            } else {
                let ch = self.next_char();
                literal_buf.push(ch);
            }
        }

        if !literal_buf.is_empty() {
            msg.push_literal(&literal_buf);
        }
        Ok(msg)
    }

    fn next_char(&mut self) -> char {
        let s = &self.input[self.pos..];
        let ch = s.chars().next().unwrap_or('\0');
        self.pos += ch.len_utf8().max(1);
        ch
    }

    /// ICU 4.8+ `DOUBLE_OPTIONAL` apostrophe mode:
    /// - `''` always produces a single `'`.
    /// - `'` before `{`, `}`, or (when `in_plural`) `#` starts a quoted literal span until the next
    ///   single `'`.
    /// - Any other `'` is a literal apostrophe (e.g. `"Don't"`).
    fn parse_apostrophe(&mut self, literal_buf: &mut String, in_plural: bool) {
        self.pos += 1; // consume first '\''
        if self.pos >= self.bytes.len() {
            literal_buf.push('\'');
            return;
        }
        let next = self.bytes[self.pos];
        if next == b'\'' {
            self.pos += 1;
            literal_buf.push('\'');
            return;
        }
        // `'{{name}}'` is i18next interpolation wrapped in prose quotes
        // (`"Delete '{{name}}'?"`), not an ICU quoted literal.
        let starts_i18next_interp =
            next == b'{' && self.bytes.get(self.pos + 1).copied() == Some(b'{');
        let starts_quoted =
            !starts_i18next_interp && (next == b'{' || next == b'}' || (in_plural && next == b'#'));
        if !starts_quoted {
            literal_buf.push('\'');
            return;
        }
        while self.pos < self.bytes.len() {
            if self.bytes[self.pos] == b'\'' {
                self.pos += 1;
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\'' {
                    self.pos += 1;
                    literal_buf.push('\'');
                } else {
                    break;
                }
            } else {
                let ch = self.next_char();
                literal_buf.push(ch);
            }
        }
    }

    fn parse_dollar_t(&mut self) -> Result<I18nMessage, MessageParseError> {
        let start = self.pos;
        self.pos += 3; // consume "$t("
        let content_start = self.pos;
        let mut paren_depth = 1usize;
        let mut in_quote: Option<u8> = None;

        while self.pos < self.bytes.len() && paren_depth > 0 {
            let b = self.bytes[self.pos];
            if let Some(q) = in_quote {
                if b == b'\\' && self.pos + 1 < self.bytes.len() {
                    self.pos += 2;
                    continue;
                }
                if b == q {
                    in_quote = None;
                }
                self.pos += 1;
            } else {
                if b == b'\'' || b == b'"' {
                    in_quote = Some(b);
                } else if b == b'(' {
                    paren_depth += 1;
                } else if b == b')' {
                    paren_depth -= 1;
                    if paren_depth == 0 {
                        break;
                    }
                }
                let _ = self.next_char();
            }
        }

        if paren_depth != 0 || self.pos >= self.bytes.len() {
            return Err(MessageParseError::UnclosedNesting { offset: start });
        }
        let inner = self.input[content_start..self.pos].trim();
        self.pos += 1; // consume ')'

        if inner.is_empty() {
            return Err(MessageParseError::EmptyNestedKey { offset: start });
        }

        if let Some((raw_key, raw_opts)) = split_top_level_comma(inner) {
            let clean_key = unquote_and_normalize_key(raw_key.trim());
            if clean_key.is_empty() {
                return Err(MessageParseError::EmptyNestedKey { offset: start });
            }
            let Some(options) = parse_nesting_options(raw_opts.trim()) else {
                return Err(MessageParseError::NestingWithOptions { key: clean_key, offset: start });
            };
            return self.resolve_nested_with_options(&clean_key, options, start);
        }

        let clean_key = unquote_and_normalize_key(inner);
        if clean_key.is_empty() {
            return Err(MessageParseError::EmptyNestedKey { offset: start });
        }

        match (self.resolver)(&clean_key)? {
            Some(resolved) => Ok(resolved),
            None => Err(MessageParseError::UnresolvedNestedKey { key: clean_key, offset: start }),
        }
    }

    /// Resolves `$t(key, { ... })` at compile time.
    ///
    /// * `ns` prefixes the key and `defaultValue` is used when the key is missing.
    /// * `context: "male"` prefers `key_male`; `context: "{{g}}"` inlines a `select`
    ///   over every `key_<context>` variant driven by the outer `g` parameter.
    /// * `name: "{{outer}}"` renames the nested parameter to the outer one, so it stays
    ///   a runtime parameter (this is how `count` drives a nested plural).
    /// * `name: "literal"` / `name: 3` binds the parameter at compile time; a nested
    ///   plural or select on it is resolved statically for this catalog's locale.
    fn resolve_nested_with_options(
        &mut self,
        key: &str,
        mut options: Vec<(String, NestingValue)>,
        start: usize,
    ) -> Result<I18nMessage, MessageParseError> {
        let take = |opts: &mut Vec<(String, NestingValue)>, name: &str| {
            opts.iter().position(|(k, _)| k == name).map(|i| opts.remove(i).1)
        };
        let unsupported = |option: &str, reason: &str| MessageParseError::UnsupportedNestingOption {
            key: key.to_string(),
            option: option.to_string(),
            reason: reason.to_string(),
            offset: start,
        };
        for reserved in ["lng", "lngs", "ordinal", "returnObjects", "interpolation"] {
            if options.iter().any(|(k, _)| k == reserved) {
                return Err(unsupported(reserved, "is not supported inside a catalog message"));
            }
        }

        let mut full_key = key.to_string();
        match take(&mut options, "ns") {
            Some(NestingValue::Literal(ns)) if !ns.is_empty() && ns != "translation" => {
                let prefix = format!("{ns}.");
                if !full_key.starts_with(&prefix) {
                    full_key = format!("{prefix}{full_key}");
                }
            }
            Some(NestingValue::Param(_)) => {
                return Err(unsupported("ns", "must be a literal namespace"));
            }
            _ => {}
        }
        let default_value = match take(&mut options, "defaultValue") {
            Some(NestingValue::Literal(text)) => Some(text),
            Some(NestingValue::Param(_)) => {
                return Err(unsupported("defaultValue", "must be a literal string"));
            }
            None => None,
        };

        let resolved = match take(&mut options, "context") {
            Some(NestingValue::Literal(ctx)) => {
                let ctx_key = format!("{full_key}_{ctx}");
                match (self.resolver)(&ctx_key)? {
                    Some(msg) => Some(msg),
                    None => (self.resolver)(&full_key)?,
                }
            }
            Some(NestingValue::Param(outer)) => {
                let select_key = format!("{full_key}{NESTED_CONTEXT_SELECT_SUFFIX}");
                let msg = match (self.resolver)(&select_key)? {
                    Some(msg) => Some(msg),
                    None => (self.resolver)(&full_key)?,
                };
                msg.map(|m| rename_message_param(&m, "context", &outer))
            }
            None => (self.resolver)(&full_key)?,
        };
        let mut msg = match (resolved, default_value) {
            (Some(msg), _) => msg,
            (None, Some(text)) => parse_message(&text)?,
            (None, None) => {
                return Err(MessageParseError::UnresolvedNestedKey { key: full_key, offset: start });
            }
        };

        let locale = if self.locale.trim().is_empty() { "en" } else { self.locale.trim() };
        for (name, value) in options {
            msg = match value {
                NestingValue::Param(outer) => rename_message_param(&msg, &name, &outer),
                NestingValue::Literal(text) => bind_message_param(&msg, &name, &text, locale)
                    .map_err(|reason| unsupported(&name, reason))?,
            };
        }
        Ok(msg)
    }

    fn parse_i18next_interpolation(&mut self) -> Result<I18nToken, MessageParseError> {
        let start = self.pos;
        self.pos += 2; // consume "{{"
        let content_start = self.pos;
        let Some(rel_end) = self.input[content_start..].find("}}") else {
            return Err(MessageParseError::UnclosedPlaceholder { offset: start });
        };
        let raw_inner = &self.input[content_start..content_start + rel_end];
        self.pos = content_start + rel_end + 2;

        let trimmed = raw_inner.trim();
        let after_unescape = trimmed.strip_prefix('-').map(str::trim).unwrap_or(trimmed);
        if after_unescape.is_empty() {
            return Err(MessageParseError::EmptyPlaceholder { offset: start });
        }

        if let Some((raw_name, raw_format)) = after_unescape.split_once(',') {
            let name = validate_arg_name(raw_name.trim(), start)?;
            let formatter = raw_format.trim();
            parse_i18next_formatter(&name, formatter, start)
        } else {
            let name = validate_arg_name(after_unescape, start)?;
            Ok(I18nToken::Arg(name))
        }
    }

    fn parse_icu_placeholder(&mut self, depth: usize) -> Result<I18nToken, MessageParseError> {
        let start = self.pos;
        self.pos += 1; // consume '{'
        self.skip_whitespace();

        let name_start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b',' || b == b'}' || b.is_ascii_whitespace() {
                break;
            }
            if b == b'{' {
                return Err(MessageParseError::InvalidArgumentName {
                    name: self.input[name_start..=self.pos].to_string(),
                    offset: start,
                });
            }
            let _ = self.next_char();
        }

        let raw_name = self.input[name_start..self.pos].trim();
        self.skip_whitespace();

        if self.pos >= self.bytes.len() {
            return Err(MessageParseError::UnclosedPlaceholder { offset: start });
        }

        if self.bytes[self.pos] == b'}' {
            self.pos += 1;
            if raw_name.is_empty() {
                return Err(MessageParseError::EmptyPlaceholder { offset: start });
            }
            let name = validate_arg_name(raw_name, start)?;
            return Ok(I18nToken::Arg(name));
        }

        if self.bytes[self.pos] != b',' {
            let rest_start = name_start;
            while self.pos < self.bytes.len()
                && self.bytes[self.pos] != b','
                && self.bytes[self.pos] != b'}'
            {
                let _ = self.next_char();
            }
            return Err(MessageParseError::InvalidArgumentName {
                name: self.input[rest_start..self.pos].trim().to_string(),
                offset: start,
            });
        }

        let name = validate_arg_name(raw_name, start)?;
        self.pos += 1; // consume ','
        self.skip_whitespace();

        let type_start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b',' || b == b'}' || b.is_ascii_whitespace() {
                break;
            }
            let _ = self.next_char();
        }
        let format_type = self.input[type_start..self.pos].trim();
        self.skip_whitespace();

        if self.pos >= self.bytes.len() {
            return Err(MessageParseError::UnclosedPlaceholder { offset: start });
        }

        match format_type {
            "number" | "date" | "time" | "datetime" | "dateTime" => {
                self.parse_icu_formatted_arg(name, format_type, start)
            }
            "plural" | "selectordinal" | "select" => {
                self.parse_icu_plural_or_select(name, format_type, start, depth)
            }
            _ => Err(MessageParseError::UnsupportedFormatType {
                arg: name,
                format_type: format_type.to_string(),
                offset: type_start,
            }),
        }
    }

    fn parse_icu_formatted_arg(
        &mut self,
        name: String,
        format_type: &str,
        start: usize,
    ) -> Result<I18nToken, MessageParseError> {
        let style = if self.bytes[self.pos] == b'}' {
            self.pos += 1;
            ""
        } else if self.bytes[self.pos] == b',' {
            self.pos += 1;
            let style_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos] != b'}' {
                if self.bytes[self.pos] == b'{' {
                    return Err(MessageParseError::UnsupportedFormatStyle {
                        arg: name,
                        format_type: format_type.to_string(),
                        style: self.input[style_start..].trim().to_string(),
                        offset: style_start,
                    });
                }
                let _ = self.next_char();
            }
            if self.pos >= self.bytes.len() {
                return Err(MessageParseError::UnclosedPlaceholder { offset: start });
            }
            let s = self.input[style_start..self.pos].trim();
            self.pos += 1; // consume '}'
            s
        } else {
            return Err(MessageParseError::UnclosedPlaceholder { offset: start });
        };

        let (kind, preset) = normalize_icu_format_style(&name, format_type, style, start)?;
        Ok(I18nToken::FormattedArg(I18nFormattedArg { name, kind, preset }))
    }

    fn parse_icu_plural_or_select(
        &mut self,
        name: String,
        format_type: &str,
        start: usize,
        depth: usize,
    ) -> Result<I18nToken, MessageParseError> {
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b',' {
            return Err(MessageParseError::MissingOtherBranch { arg: name, offset: start });
        }
        self.pos += 1; // consume ','
        self.skip_whitespace();

        let kind = match format_type {
            "plural" => "cardinal",
            "selectordinal" => "ordinal",
            _ => "select",
        };
        let is_plural = kind != "select";

        let mut offset = 0.0;
        if self.input[self.pos..].starts_with("offset:") {
            let offset_pos = self.pos;
            if !is_plural {
                return Err(MessageParseError::UnexpectedOffsetInSelect {
                    arg: name,
                    offset: offset_pos,
                });
            }
            self.pos += "offset:".len();
            self.skip_whitespace();
            let val_start = self.pos;
            while self.pos < self.bytes.len()
                && !self.bytes[self.pos].is_ascii_whitespace()
                && self.bytes[self.pos] != b'{'
                && self.bytes[self.pos] != b'}'
            {
                let _ = self.next_char();
            }
            let raw_val = &self.input[val_start..self.pos];
            let parsed_offset = raw_val.parse::<f64>().ok().filter(|v| v.is_finite());
            let Some(v) = parsed_offset else {
                return Err(MessageParseError::InvalidPluralOffset {
                    arg: name,
                    value: raw_val.to_string(),
                    offset: offset_pos,
                });
            };
            offset = v;
            self.skip_whitespace();
        }

        let mut branches = BTreeMap::new();
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'}' {
            let sel_start = self.pos;
            while self.pos < self.bytes.len()
                && !self.bytes[self.pos].is_ascii_whitespace()
                && self.bytes[self.pos] != b'{'
                && self.bytes[self.pos] != b'}'
            {
                let _ = self.next_char();
            }
            let selector = self.input[sel_start..self.pos].trim().to_string();
            if selector.is_empty() {
                return Err(MessageParseError::MissingBranchBody {
                    arg: name,
                    selector,
                    offset: sel_start,
                });
            }
            validate_branch_selector(&name, is_plural, &selector, sel_start)?;
            if branches.contains_key(&selector) {
                return Err(MessageParseError::DuplicateBranch {
                    arg: name,
                    selector,
                    offset: sel_start,
                });
            }

            self.skip_whitespace();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'{' {
                return Err(MessageParseError::MissingBranchBody {
                    arg: name,
                    selector,
                    offset: self.pos,
                });
            }
            let branch_open = self.pos;
            self.pos += 1; // consume '{'
            let sub_msg = self.parse_sequence(true, is_plural, depth + 1)?;
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'}' {
                return Err(MessageParseError::UnclosedPlaceholder { offset: branch_open });
            }
            self.pos += 1; // consume '}' of branch
            branches.insert(selector, sub_msg);
            self.skip_whitespace();
        }

        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'}' {
            return Err(MessageParseError::UnclosedPlaceholder { offset: start });
        }
        self.pos += 1; // consume closing '}' of plural/select

        if !branches.contains_key("other") {
            return Err(MessageParseError::MissingOtherBranch { arg: name, offset: start });
        }

        Ok(I18nToken::Plural(I18nPlural { name, kind: kind.to_string(), offset, branches }))
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
}

fn validate_arg_name(raw: &str, offset: usize) -> Result<String, MessageParseError> {
    if raw.is_empty() {
        return Err(MessageParseError::EmptyPlaceholder { offset });
    }
    let valid =
        raw.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '$' || c == '-');
    if !valid {
        return Err(MessageParseError::InvalidArgumentName { name: raw.to_string(), offset });
    }
    Ok(raw.to_string())
}

fn validate_branch_selector(
    arg: &str,
    is_plural: bool,
    selector: &str,
    offset: usize,
) -> Result<(), MessageParseError> {
    if is_plural {
        if let Some(num_part) = selector.strip_prefix('=') {
            if !num_part.is_empty() && num_part.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(());
            }
            return Err(MessageParseError::InvalidPluralSelector {
                arg: arg.to_string(),
                selector: selector.to_string(),
                offset,
            });
        }
        if matches!(selector, "zero" | "one" | "two" | "few" | "many" | "other") {
            return Ok(());
        }
        Err(MessageParseError::InvalidPluralSelector {
            arg: arg.to_string(),
            selector: selector.to_string(),
            offset,
        })
    } else {
        let valid = !selector.is_empty()
            && selector.chars().all(|c| !c.is_whitespace() && c != '{' && c != '}' && c != ',');
        if valid {
            Ok(())
        } else {
            Err(MessageParseError::InvalidSelectSelector {
                arg: arg.to_string(),
                selector: selector.to_string(),
                offset,
            })
        }
    }
}

fn normalize_icu_format_style(
    arg: &str,
    format_type: &str,
    style: &str,
    offset: usize,
) -> Result<(String, String), MessageParseError> {
    match format_type {
        "number" => {
            let preset = normalize_number_style(arg, style, offset)?;
            Ok(("number".to_string(), preset))
        }
        "date" => {
            let preset = match style {
                "" | "medium" | "date" | "mediumDate" => "date",
                "short" | "shortDate" | "short_date" => "shortDate",
                "long" | "longDate" | "long_date" => "longDate",
                "full" | "fullDate" => "full",
                "iso" => "iso",
                "relative" => "relative",
                _ => {
                    return Err(MessageParseError::UnsupportedFormatStyle {
                        arg: arg.to_string(),
                        format_type: format_type.to_string(),
                        style: style.to_string(),
                        offset,
                    });
                }
            };
            Ok(("date".to_string(), preset.to_string()))
        }
        "time" => {
            let preset = match style {
                "" | "short" | "time" | "shortTime" | "short_time" => "shortTime",
                "medium" | "long" | "full" | "longTime" | "long_time" => "longTime",
                _ => {
                    return Err(MessageParseError::UnsupportedFormatStyle {
                        arg: arg.to_string(),
                        format_type: format_type.to_string(),
                        style: style.to_string(),
                        offset,
                    });
                }
            };
            Ok(("date".to_string(), preset.to_string()))
        }
        "datetime" | "dateTime" => {
            let preset = match style {
                "" | "medium" | "short" | "datetime" | "dateTime" | "shortDateTime"
                | "short_datetime" => "dateTime",
                "long" | "full" | "longDateTime" | "long_datetime" => "longDateTime",
                "iso" => "iso",
                "relative" | "relative_time" | "relativeTime" => "relative",
                _ => {
                    return Err(MessageParseError::UnsupportedFormatStyle {
                        arg: arg.to_string(),
                        format_type: format_type.to_string(),
                        style: style.to_string(),
                        offset,
                    });
                }
            };
            Ok(("date".to_string(), preset.to_string()))
        }
        _ => Err(MessageParseError::UnsupportedFormatType {
            arg: arg.to_string(),
            format_type: format_type.to_string(),
            offset,
        }),
    }
}

fn normalize_number_style(
    arg: &str,
    style: &str,
    offset: usize,
) -> Result<String, MessageParseError> {
    let trimmed = style.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("decimal") {
        return Ok("decimal".to_string());
    }
    if trimmed.eq_ignore_ascii_case("integer") {
        return Ok("integer".to_string());
    }
    if trimmed.eq_ignore_ascii_case("percent") || trimmed == "::percent" {
        return Ok("percent".to_string());
    }
    if trimmed.eq_ignore_ascii_case("compact")
        || trimmed.eq_ignore_ascii_case("compact-short")
        || trimmed.eq_ignore_ascii_case("::compact-short")
    {
        return Ok("compact".to_string());
    }

    let currency_code = trimmed
        .strip_prefix("::currency/")
        .or_else(|| trimmed.strip_prefix("currency/"))
        .or_else(|| trimmed.strip_prefix("currency:"))
        .or_else(|| trimmed.strip_prefix("currency(").and_then(|s| s.strip_suffix(')')));
    if let Some(raw_code) = currency_code {
        let code = validate_currency_code(arg, raw_code.trim(), offset)?;
        return Ok(format!("currency:{code}"));
    }

    Err(MessageParseError::UnsupportedFormatStyle {
        arg: arg.to_string(),
        format_type: "number".to_string(),
        style: trimmed.to_string(),
        offset,
    })
}

fn parse_i18next_formatter(
    arg: &str,
    formatter: &str,
    offset: usize,
) -> Result<I18nToken, MessageParseError> {
    if formatter.is_empty() {
        return Err(MessageParseError::UnsupportedFormatter {
            arg: arg.to_string(),
            formatter: String::new(),
            offset,
        });
    }

    let (fn_name, paren_arg) = if let Some(open_idx) = formatter.find('(') {
        let Some(close_idx) = formatter.rfind(')') else {
            return Err(MessageParseError::UnsupportedFormatter {
                arg: arg.to_string(),
                formatter: formatter.to_string(),
                offset,
            });
        };
        if close_idx != formatter.len() - 1 {
            return Err(MessageParseError::UnsupportedFormatter {
                arg: arg.to_string(),
                formatter: formatter.to_string(),
                offset,
            });
        }
        (formatter[..open_idx].trim(), Some(formatter[open_idx + 1..close_idx].trim()))
    } else {
        (formatter.trim(), None)
    };

    match fn_name {
        "number" => {
            let preset = match paren_arg {
                None | Some("") | Some("decimal") => "decimal".to_string(),
                Some(inner) => normalize_number_style(arg, inner, offset)?,
            };
            Ok(I18nToken::FormattedArg(I18nFormattedArg {
                name: arg.to_string(),
                kind: "number".to_string(),
                preset,
            }))
        }
        "integer" if paren_arg.is_none() => Ok(I18nToken::FormattedArg(I18nFormattedArg {
            name: arg.to_string(),
            kind: "number".to_string(),
            preset: "integer".to_string(),
        })),
        "percent" if paren_arg.is_none() => Ok(I18nToken::FormattedArg(I18nFormattedArg {
            name: arg.to_string(),
            kind: "number".to_string(),
            preset: "percent".to_string(),
        })),
        "compact" if paren_arg.is_none() => Ok(I18nToken::FormattedArg(I18nFormattedArg {
            name: arg.to_string(),
            kind: "number".to_string(),
            preset: "compact".to_string(),
        })),
        "currency" => {
            let raw_code = paren_arg.unwrap_or("");
            let code = validate_currency_code(arg, raw_code, offset)?;
            Ok(I18nToken::FormattedArg(I18nFormattedArg {
                name: arg.to_string(),
                kind: "number".to_string(),
                preset: format!("currency:{code}"),
            }))
        }
        _ if fn_name.starts_with("currency:") => {
            let raw_code = &fn_name["currency:".len()..];
            let code = validate_currency_code(arg, raw_code, offset)?;
            Ok(I18nToken::FormattedArg(I18nFormattedArg {
                name: arg.to_string(),
                kind: "number".to_string(),
                preset: format!("currency:{code}"),
            }))
        }
        "datetime" | "dateTime" | "date" | "time" => {
            let style = paren_arg.unwrap_or("");
            let (kind, preset) = normalize_icu_format_style(arg, fn_name, style, offset)?;
            Ok(I18nToken::FormattedArg(I18nFormattedArg { name: arg.to_string(), kind, preset }))
        }
        "relativetime" | "relativeTime" => {
            let preset = normalize_relative_time_formatter(arg, paren_arg.unwrap_or(""), offset)?;
            Ok(I18nToken::FormattedArg(I18nFormattedArg {
                name: arg.to_string(),
                kind: "relativetime".to_string(),
                preset,
            }))
        }
        "list" => {
            let preset = normalize_list_formatter(arg, paren_arg.unwrap_or(""), offset)?;
            Ok(I18nToken::FormattedArg(I18nFormattedArg {
                name: arg.to_string(),
                kind: "list".to_string(),
                preset,
            }))
        }
        _ => Err(MessageParseError::UnsupportedFormatter {
            arg: arg.to_string(),
            formatter: formatter.to_string(),
            offset,
        }),
    }
}

/// Splits i18next formatter options (`quarter`, `range: quarter; style: narrow;`,
/// `type: disjunction, style: short`) into `(key, value)` pairs; bare values get an
/// empty key.
fn split_formatter_options(raw: &str) -> Vec<(String, String)> {
    raw.split([';', ','])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|part| match part.split_once(':') {
            Some((k, v)) => (
                k.trim().to_string(),
                v.trim().trim_matches(|c| c == '\'' || c == '"').trim().to_string(),
            ),
            None => (String::new(), part.trim_matches(|c| c == '\'' || c == '"').to_string()),
        })
        .collect()
}

fn unsupported_style(arg: &str, format_type: &str, style: &str, offset: usize) -> MessageParseError {
    MessageParseError::UnsupportedFormatStyle {
        arg: arg.to_string(),
        format_type: format_type.to_string(),
        style: style.to_string(),
        offset,
    }
}

/// Normalizes i18next `relativetime(...)` options into the message preset
/// `<unit>[:<style>][:<numeric>]` (unit defaults to `day`, as in i18next).
fn normalize_relative_time_formatter(
    arg: &str,
    raw: &str,
    offset: usize,
) -> Result<String, MessageParseError> {
    let (mut unit, mut style, mut numeric) = ("day", None::<&'static str>, None::<&'static str>);
    for (key, value) in split_formatter_options(raw) {
        let v = value.as_str();
        match (key.as_str(), v) {
            ("" | "style", "long" | "short" | "narrow") => {
                style = Some(match v {
                    "short" => "short",
                    "narrow" => "narrow",
                    _ => "long",
                })
            }
            ("" | "numeric", "auto" | "always") => {
                numeric = Some(if v == "auto" { "auto" } else { "always" })
            }
            ("" | "range" | "unit", _) => {
                unit = aether_common::relative_list_format::normalize_relative_time_unit(v)
                    .ok_or_else(|| unsupported_style(arg, "relativetime", v, offset))?;
            }
            _ => return Err(unsupported_style(arg, "relativetime", &format!("{key}: {v}"), offset)),
        }
    }
    let mut preset = unit.to_string();
    if style.is_some() || numeric.is_some() {
        preset.push(':');
        preset.push_str(style.unwrap_or("long"));
    }
    if let Some(n) = numeric {
        preset.push(':');
        preset.push_str(n);
    }
    Ok(preset)
}

/// Normalizes i18next `list(...)` options into the message preset `[<type>][:<style>]`.
fn normalize_list_formatter(
    arg: &str,
    raw: &str,
    offset: usize,
) -> Result<String, MessageParseError> {
    let (mut list_type, mut style) = (None::<String>, None::<String>);
    for (key, value) in split_formatter_options(raw) {
        match (key.as_str(), value.as_str()) {
            ("" | "type", "conjunction" | "disjunction" | "unit") => list_type = Some(value),
            ("" | "style", "long" | "short" | "narrow") => style = Some(value),
            (k, v) => {
                let shown = if k.is_empty() { v.to_string() } else { format!("{k}: {v}") };
                return Err(unsupported_style(arg, "list", &shown, offset));
            }
        }
    }
    Ok(match (list_type, style) {
        (None, None) => String::new(),
        (Some(t), None) => t,
        (t, Some(s)) => format!("{}:{s}", t.unwrap_or_else(|| "conjunction".to_string())),
    })
}

/// Parses a `$t(key, { ... })` options object. Keys may be bare or quoted; values
/// are string, number or boolean literals, or `{{param}}` (bare or quoted).
/// Returns `None` for anything else (nested objects, arrays, expressions).
fn parse_nesting_options(raw: &str) -> Option<Vec<(String, NestingValue)>> {
    let body = raw.strip_prefix('{')?.strip_suffix('}')?.trim();
    let mut out = Vec::new();
    if body.is_empty() {
        return Some(out);
    }
    let mut rest = body;
    loop {
        let (entry, tail) = match split_top_level_comma(rest) {
            Some((entry, tail)) => (entry, Some(tail)),
            None => (rest, None),
        };
        let entry = entry.trim();
        if !entry.is_empty() {
            let (raw_key, raw_value) = split_top_level_colon(entry)?;
            let key = unquote(raw_key.trim())?;
            if key.is_empty() {
                return None;
            }
            out.push((key, parse_nesting_value(raw_value.trim())?));
        }
        match tail {
            Some(t) => rest = t,
            None => break,
        }
    }
    Some(out)
}

fn split_top_level_colon(s: &str) -> Option<(&str, &str)> {
    let mut in_quote: Option<u8> = None;
    for (i, b) in s.bytes().enumerate() {
        match in_quote {
            Some(q) if b == q => in_quote = None,
            Some(_) => {}
            None if b == b'\'' || b == b'"' => in_quote = Some(b),
            None if b == b':' => return Some((&s[..i], &s[i + 1..])),
            None => {}
        }
    }
    None
}

/// Strips matching quotes (handling `\"` / `\'` / `\\` escapes), or returns a bare
/// identifier unchanged.
fn unquote(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[bytes.len() - 1] == bytes[0]
    {
        let inner = &raw[1..raw.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                out.push(chars.next()?);
            } else {
                out.push(c);
            }
        }
        return Some(out);
    }
    if raw.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$') {
        Some(raw.to_string())
    } else {
        None
    }
}

fn parse_nesting_value(raw: &str) -> Option<NestingValue> {
    let param_ref = |s: &str| -> Option<String> {
        let inner = s.strip_prefix("{{")?.strip_suffix("}}")?.trim();
        let inner = inner.strip_prefix('-').map(str::trim).unwrap_or(inner);
        validate_arg_name(inner, 0).ok()
    };
    if let Some(name) = param_ref(raw) {
        return Some(NestingValue::Param(name));
    }
    if raw.starts_with('"') || raw.starts_with('\'') {
        let text = unquote(raw)?;
        return Some(match param_ref(text.trim()) {
            Some(name) => NestingValue::Param(name),
            None => NestingValue::Literal(text),
        });
    }
    if raw == "true" || raw == "false" {
        return Some(NestingValue::Literal(raw.to_string()));
    }
    let n = raw.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some(NestingValue::Literal(aether_common::number_format::js_number_to_string(n)))
}

/// Renames every reference to parameter `from` (plain, formatted, and plural/select
/// selectors) to `to`.
fn rename_message_param(msg: &I18nMessage, from: &str, to: &str) -> I18nMessage {
    let tokens = msg
        .tokens
        .iter()
        .map(|tok| match tok {
            I18nToken::Arg(name) if name == from => I18nToken::Arg(to.to_string()),
            I18nToken::FormattedArg(f) if f.name == from => {
                I18nToken::FormattedArg(I18nFormattedArg { name: to.to_string(), ..f.clone() })
            }
            I18nToken::Plural(p) => I18nToken::Plural(I18nPlural {
                name: if p.name == from { to.to_string() } else { p.name.clone() },
                kind: p.kind.clone(),
                offset: p.offset,
                branches: p
                    .branches
                    .iter()
                    .map(|(k, b)| (k.clone(), rename_message_param(b, from, to)))
                    .collect(),
            }),
            other => other.clone(),
        })
        .collect();
    I18nMessage::new(tokens)
}

/// Binds parameter `name` to the literal `value`: plain references become text, and
/// a `select` / `plural` on `name` is resolved to its branch for `locale`.
fn bind_message_param(
    msg: &I18nMessage,
    name: &str,
    value: &str,
    locale: &str,
) -> Result<I18nMessage, &'static str> {
    bind_message_param_inner(msg, name, value, locale, None)
}

fn bind_message_param_inner(
    msg: &I18nMessage,
    name: &str,
    value: &str,
    locale: &str,
    pound_value: Option<f64>,
) -> Result<I18nMessage, &'static str> {
    let mut out = I18nMessage::default();
    for tok in &msg.tokens {
        match tok {
            I18nToken::Arg(arg) if arg == name => out.push_literal(value),
            I18nToken::FormattedArg(f) if f.name == name => {
                return Err("binds a formatted argument to a literal; pass \"{{param}}\" instead");
            }
            I18nToken::Pound(_) if pound_value.is_some() => {
                let n = pound_value.unwrap_or_default();
                if n.fract() != 0.0 || n.abs() >= 1000.0 {
                    return Err("needs locale number formatting for '#'; pass \"{{param}}\" instead");
                }
                out.push_literal(&aether_common::number_format::js_number_to_string(n));
            }
            I18nToken::Plural(p) if p.name == name => {
                let branch = if p.kind == "select" {
                    p.branches.get(value).or_else(|| p.branches.get("other"))
                } else {
                    let n = value.trim().parse::<f64>().map_err(|_| "must be a number for a plural")?;
                    let adjusted = n - p.offset;
                    let exact = (n.fract() == 0.0).then(|| format!("={}", n as i64));
                    exact.and_then(|k| p.branches.get(&k)).or_else(|| {
                        let cat = aether_common::i18n_message::select_plural_category(
                            locale,
                            adjusted,
                            p.kind == "ordinal",
                        );
                        p.branches.get(cat).or_else(|| p.branches.get("other"))
                    })
                };
                if let Some(branch) = branch {
                    let pound = if p.kind == "select" {
                        pound_value
                    } else {
                        value.trim().parse::<f64>().ok().map(|n| n - p.offset)
                    };
                    let bound = bind_message_param_inner(branch, name, value, locale, pound)?;
                    out.append_message(&bound);
                }
            }
            I18nToken::Plural(p) => {
                let mut branches = BTreeMap::new();
                for (k, b) in &p.branches {
                    // `#` inside an unrelated plural belongs to that plural.
                    let inner_pound = if p.kind == "select" { pound_value } else { None };
                    branches.insert(
                        k.clone(),
                        bind_message_param_inner(b, name, value, locale, inner_pound)?,
                    );
                }
                out.tokens.push(I18nToken::Plural(I18nPlural { branches, ..p.clone() }));
            }
            other => match other {
                I18nToken::Literal(text) => out.push_literal(text),
                tok => out.tokens.push(tok.clone()),
            },
        }
    }
    Ok(out)
}

fn validate_currency_code(
    arg: &str,
    raw_code: &str,
    offset: usize,
) -> Result<String, MessageParseError> {
    let trimmed = raw_code.trim().trim_matches(|c| c == '\'' || c == '"').trim();
    if trimmed.len() == 3 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(trimmed.to_ascii_uppercase())
    } else {
        Err(MessageParseError::InvalidCurrencyCode {
            arg: arg.to_string(),
            code: raw_code.to_string(),
            offset,
        })
    }
}

fn split_top_level_comma(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            in_quote = Some(b);
        } else if b == b',' {
            return Some((&s[..i], &s[i + 1..]));
        }
        i += 1;
    }
    None
}

fn unquote_and_normalize_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = if (trimmed.starts_with('\'') && trimmed.ends_with('\''))
        || (trimmed.starts_with('"') && trimmed.ends_with('"'))
    {
        if trimmed.len() >= 2 {
            &trimmed[1..trimmed.len() - 1]
        } else {
            ""
        }
    } else {
        trimmed
    };
    let clean = unquoted.trim();
    if let Some((ns, rest)) = clean.split_once(':') {
        let ns = ns.trim();
        let rest = rest.trim();
        if ns.is_empty() || ns == "translation" {
            rest.to_string()
        } else {
            format!("{ns}.{rest}")
        }
    } else {
        clean.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_text_and_icu_apostrophe_escaping() {
        let msg = parse_message("Hello, world!").expect("valid");
        assert_eq!(msg.tokens, vec![I18nToken::Literal("Hello, world!".to_string())]);

        // Natural English contractions stay literal under ICU DOUBLE_OPTIONAL rules.
        let contraction = parse_message("Don't worry, {name}'s items are safe!").expect("valid");
        assert_eq!(
            contraction.tokens,
            vec![
                I18nToken::Literal("Don't worry, ".to_string()),
                I18nToken::Arg("name".to_string()),
                I18nToken::Literal("'s items are safe!".to_string()),
            ]
        );

        // Escaped braces and doubled apostrophes.
        let escaped = parse_message("Use '{name}' for ''{name}''").expect("valid");
        assert_eq!(
            escaped.tokens,
            vec![
                I18nToken::Literal("Use {name} for '".to_string()),
                I18nToken::Arg("name".to_string()),
                I18nToken::Literal("'".to_string()),
            ]
        );
    }

    #[test]
    fn parses_icu_and_i18next_simple_and_formatted_args() {
        let icu = parse_message(
            "Total: {price, number, ::currency/usd} ({ratio, number, percent}) on {ts, date, short}",
        )
        .expect("valid icu");
        assert_eq!(
            icu.tokens,
            vec![
                I18nToken::Literal("Total: ".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "price".to_string(),
                    kind: "number".to_string(),
                    preset: "currency:USD".to_string(),
                }),
                I18nToken::Literal(" (".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "ratio".to_string(),
                    kind: "number".to_string(),
                    preset: "percent".to_string(),
                }),
                I18nToken::Literal(") on ".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "ts".to_string(),
                    kind: "date".to_string(),
                    preset: "shortDate".to_string(),
                }),
            ]
        );

        let i18next = parse_message(
            "Hello {{- user}}, balance {{ price, currency(EUR) }} ({{count, number}}) at {{ts, datetime}}",
        )
        .expect("valid i18next");
        assert_eq!(
            i18next.tokens,
            vec![
                I18nToken::Literal("Hello ".to_string()),
                I18nToken::Arg("user".to_string()),
                I18nToken::Literal(", balance ".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "price".to_string(),
                    kind: "number".to_string(),
                    preset: "currency:EUR".to_string(),
                }),
                I18nToken::Literal(" (".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "count".to_string(),
                    kind: "number".to_string(),
                    preset: "decimal".to_string(),
                }),
                I18nToken::Literal(") at ".to_string()),
                I18nToken::FormattedArg(I18nFormattedArg {
                    name: "ts".to_string(),
                    kind: "date".to_string(),
                    preset: "dateTime".to_string(),
                }),
            ]
        );
    }

    #[test]
    fn parses_plural_selectordinal_select_and_pound_escaping() {
        let msg = parse_message(
            "{count, plural, offset:1 =0 {Nobody liked this} =1 {{actor} liked this} one {{actor} and # other person liked '#1'} other {{actor} and # others liked this}}",
        )
        .expect("valid plural");

        assert_eq!(msg.tokens.len(), 1);
        let I18nToken::Plural(p) = &msg.tokens[0] else {
            panic!("expected plural token");
        };
        assert_eq!(p.name, "count");
        assert_eq!(p.kind, "cardinal");
        assert_eq!(p.offset, 1.0);
        assert_eq!(p.branches.len(), 4);
        assert_eq!(
            p.branches.get("one").map(|m| &m.tokens[..]),
            Some(
                &[
                    I18nToken::Arg("actor".to_string()),
                    I18nToken::Literal(" and ".to_string()),
                    I18nToken::Pound(true),
                    I18nToken::Literal(" other person liked #1".to_string()),
                ][..]
            )
        );

        let ordinal =
            parse_message("{pos, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}")
                .expect("valid selectordinal");
        let I18nToken::Plural(ord) = &ordinal.tokens[0] else {
            panic!("expected selectordinal token");
        };
        assert_eq!(ord.kind, "ordinal");

        let select = parse_message(
            "{gender, select, female {{name} her #1 book} male {{name} his #1 book} other {{name} their #1 book}}",
        )
        .expect("valid select");
        let I18nToken::Plural(sel) = &select.tokens[0] else {
            panic!("expected select token");
        };
        assert_eq!(sel.kind, "select");
        // '#' inside select (not plural) is literal '#'.
        assert_eq!(
            sel.branches.get("female").map(|m| &m.tokens[..]),
            Some(
                &[
                    I18nToken::Arg("name".to_string()),
                    I18nToken::Literal(" her #1 book".to_string()),
                ][..]
            )
        );
    }

    #[test]
    fn inlines_dollar_t_and_rejects_nesting_with_options() {
        let mut resolver = |key: &str| -> Result<Option<I18nMessage>, MessageParseError> {
            match key {
                "app.name" => Ok(Some(I18nMessage::literal("Aether"))),
                "common.greeting" => Ok(Some(I18nMessage::new(vec![
                    I18nToken::Literal("Welcome to Aether, ".to_string()),
                    I18nToken::Arg("user".to_string()),
                ]))),
                _ => Ok(None),
            }
        };

        let inlined = parse_message_with_resolver(
            "Header: $t(common:greeting)! Powered by $t('app.name').",
            &mut resolver,
        )
        .expect("valid inlining");
        assert_eq!(
            inlined.tokens,
            vec![
                I18nToken::Literal("Header: Welcome to Aether, ".to_string()),
                I18nToken::Arg("user".to_string()),
                I18nToken::Literal("! Powered by Aether.".to_string()),
            ]
        );

        let err = parse_message_with_resolver("Hello $t(app.name, { count: [1] })", &mut resolver)
            .expect_err("non-literal options must fail");
        assert!(matches!(err, MessageParseError::NestingWithOptions { .. }));
        let err = parse_message_with_resolver("Hello $t(app.name, { lng: 'de' })", &mut resolver)
            .expect_err("lng must fail");
        assert!(matches!(err, MessageParseError::UnsupportedNestingOption { .. }));
    }

    #[test]
    fn nesting_options_rename_bind_and_resolve_statically() {
        let items = I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
            name: "count".to_string(),
            kind: "cardinal".to_string(),
            offset: 0.0,
            branches: [
                ("one".to_string(), parse_plural_branch_message_with_resolver("# item", &mut |_: &str| Ok(None)).expect("one")),
                ("other".to_string(), parse_plural_branch_message_with_resolver("# items", &mut |_: &str| Ok(None)).expect("other")),
            ]
            .into_iter()
            .collect(),
        })]);
        let greeting = parse_message("Hi {{name}}").expect("greeting");
        let mut resolver = |key: &str| -> Result<Option<I18nMessage>, MessageParseError> {
            Ok(match key {
                "cart.items" => Some(items.clone()),
                "greeting" => Some(greeting.clone()),
                "friend_male" => Some(I18nMessage::literal("him")),
                "friend" => Some(I18nMessage::literal("them")),
                _ => None,
            })
        };

        // `{{n}}` keeps a runtime plural, renamed to the outer parameter.
        let renamed = parse_message_with_resolver(
            "You have $t(cart.items, { \"count\": {{n}} }).",
            &mut resolver,
        )
        .expect("rename");
        let I18nToken::Plural(p) = &renamed.tokens[1] else { panic!("expected plural") };
        assert_eq!(p.name, "n");

        // A literal count resolves the plural and `#` statically.
        let bound = parse_message_for_locale(
            "$t(cart.items, { count: 1 }) / $t(cart.items, {'count': '3'})",
            "en",
            false,
            &mut resolver,
        )
        .expect("bind");
        assert_eq!(bound.tokens, vec![I18nToken::Literal("1 item / 3 items".to_string())]);

        // Literal string params, quoted `{{param}}`, literal context, defaultValue and ns.
        let misc = parse_message_with_resolver(
            "$t(greeting, { name: 'Ada' }); $t(greeting, { \"name\": \"{{who}}\" }); \
             $t(friend, { context: 'male' }); $t(missing, { defaultValue: 'fallback' })",
            &mut resolver,
        )
        .expect("misc");
        assert_eq!(
            misc.tokens,
            vec![
                I18nToken::Literal("Hi Ada; Hi ".to_string()),
                I18nToken::Arg("who".to_string()),
                I18nToken::Literal("; him; fallback".to_string()),
            ]
        );

        let err = parse_message_with_resolver("$t(missing, { count: 2 })", &mut resolver)
            .expect_err("unresolved");
        assert!(matches!(err, MessageParseError::UnresolvedNestedKey { .. }));
    }

    #[test]
    fn parses_relativetime_and_list_formatters() {
        let cases = [
            ("{{v, relativetime}}", "relativetime", "day"),
            ("{{v, relativetime(quarter)}}", "relativetime", "quarter"),
            ("{{v, relativetime(hours)}}", "relativetime", "hour"),
            ("{{v, relativetime(range: hour; style: short;)}}", "relativetime", "hour:short"),
            ("{{v, relativetime(day, numeric: auto)}}", "relativetime", "day:long:auto"),
            ("{{v, list}}", "list", ""),
            ("{{v, list(disjunction)}}", "list", "disjunction"),
            ("{{v, list(type: unit; style: narrow)}}", "list", "unit:narrow"),
            ("{{v, list(style: short)}}", "list", "conjunction:short"),
        ];
        for (input, kind, preset) in cases {
            let msg = parse_message(input).unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(
                msg.tokens,
                vec![I18nToken::FormattedArg(I18nFormattedArg {
                    name: "v".to_string(),
                    kind: kind.to_string(),
                    preset: preset.to_string(),
                })],
                "{input}"
            );
        }
        for bad in ["{{v, relativetime(fortnight)}}", "{{v, list(type: both)}}", "{{v, plural}}"] {
            assert!(parse_message(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn rejects_malformed_and_unsupported_inputs() {
        assert!(matches!(
            parse_message("Unclosed {name"),
            Err(MessageParseError::UnclosedPlaceholder { .. })
        ));
        assert!(matches!(
            parse_message("Unclosed {{name"),
            Err(MessageParseError::UnclosedPlaceholder { .. })
        ));
        assert!(matches!(
            parse_message("Stray } brace"),
            Err(MessageParseError::UnexpectedClosingBrace { .. })
        ));
        assert!(matches!(
            parse_message("{count, plural, one {# item}}"),
            Err(MessageParseError::MissingOtherBranch { .. })
        ));
        assert!(matches!(
            parse_message("{count, plural, invalid {#} other {#}}"),
            Err(MessageParseError::InvalidPluralSelector { .. })
        ));
        assert!(matches!(
            parse_message("{{val, spellout}}"),
            Err(MessageParseError::UnsupportedFormatter { .. })
        ));
        assert!(matches!(
            parse_message("{{price, currency(US)}}"),
            Err(MessageParseError::InvalidCurrencyCode { .. })
        ));
    }

    #[test]
    fn apostrophe_before_i18next_interpolation_is_literal() {
        let msg = parse_message("Delete '{{name}}'?").expect("valid i18next");
        assert_eq!(
            msg.tokens,
            vec![
                I18nToken::Literal("Delete '".to_string()),
                I18nToken::Arg("name".to_string()),
                I18nToken::Literal("'?".to_string()),
            ]
        );
        // ICU quoting of a single brace is unchanged.
        let icu = parse_message("Use '{' and '}'").expect("valid ICU");
        assert_eq!(icu.tokens, vec![I18nToken::Literal("Use { and }".to_string())]);
    }

    #[test]
    fn parses_rich_text_tags_self_closing_and_literal_angle_brackets() {
        let msg = parse_message("Read <link>the <b>{name}</b></link><br/>now").expect("valid");
        assert_eq!(
            msg.tokens,
            vec![
                I18nToken::Literal("Read ".to_string()),
                I18nToken::Tag(I18nTag {
                    name: "link".to_string(),
                    children: I18nMessage::new(vec![
                        I18nToken::Literal("the ".to_string()),
                        I18nToken::Tag(I18nTag {
                            name: "b".to_string(),
                            children: I18nMessage::new(vec![I18nToken::Arg("name".to_string())]),
                        }),
                    ]),
                }),
                I18nToken::Tag(I18nTag { name: "br".to_string(), children: I18nMessage::default() }),
                I18nToken::Literal("now".to_string()),
            ]
        );
        // A `<` without a matching close tag stays literal text.
        let plain = parse_message("a < b and <b alone").expect("valid");
        assert_eq!(plain.tokens, vec![I18nToken::Literal("a < b and <b alone".to_string())]);
    }

    #[test]
    fn tags_inside_plural_branches_parse() {
        let msg = parse_message("{count, plural, one {<b>#</b> item} other {<b>#</b> items}}").expect("valid");
        let I18nToken::Plural(p) = &msg.tokens[0] else { panic!("expected plural: {msg:?}") };
        let one = &p.branches["one"].tokens;
        assert!(matches!(&one[0], I18nToken::Tag(t) if t.name == "b"), "{one:?}");
    }

}
