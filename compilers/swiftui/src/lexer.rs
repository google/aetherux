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

//! Hand-written Swift tokenizer supporting nested block comments, single-line
//! and multiline (`"""..."""`) strings, extended string delimiters (`#"..."#`),
//! nested `\(...)` string interpolations, `\u{...}` Unicode escapes, `$ident`
//! bindings and `$0` closure shorthands, `#Preview` / `#colorLiteral` pound
//! directives, key-path `\`, hex/binary/octal/float literals, and whitespace /
//! newline metadata for Swift operator disambiguation.

use crate::diag::{Span, SwiftDiagnosticSink};

/// Raw segment inside a Swift interpolated string literal (`"Count: \(count + 1)"`).
#[derive(Clone, Debug, PartialEq)]
pub enum RawStringSegment {
    Literal(String),
    ExprSource { source: String, span: Span },
}

/// Token kind produced by the Swift lexer.
#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    /// `$query` binding or `$0` closure shorthand (stored without leading `$`).
    DollarIdent(String),
    /// `#Preview`, `#colorLiteral`, `#available`, `#if`, `#else`, `#endif` (without `#`).
    PoundIdent(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    StringLit(String),
    StringTemplate(Vec<RawStringSegment>),
    At,
    Backslash,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semi,
    Dot,
    DotDotLt,
    DotDotDot,
    Question,
    QuestionDot,
    QuestionQuestion,
    Arrow,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    EqEq,
    NotEq,
    EqEqEq,
    NotEqEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Shl,
    Shr,
    AndAnd,
    OrOr,
    BitAnd,
    BitOr,
    BitXor,
    Tilde,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eof,
}

/// A token with source span and preceding whitespace/newline flags.
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub had_newline_before: bool,
    pub had_space_before: bool,
}

/// Tokenizes a Swift source string into a `Vec<Token>`, ending with `TokenKind::Eof`.
pub fn tokenize(source: &str, file: &str, sink: &mut SwiftDiagnosticSink) -> Vec<Token> {
    let mut lexer = Lexer::new(source, file);
    lexer.tokenize_all(sink)
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    file: &'a str,
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str, file: &'a str) -> Self {
        Self { src, bytes: src.as_bytes(), file, pos: 0, line: 1, col: 1 }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> u8 {
        self.bytes.get(self.pos).copied().unwrap_or(0)
    }

    fn peek_at(&self, offset: usize) -> u8 {
        self.bytes.get(self.pos + offset).copied().unwrap_or(0)
    }

    fn advance(&mut self) -> u8 {
        if self.pos >= self.bytes.len() {
            return 0;
        }
        let b = self.bytes[self.pos];
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        b
    }

    fn advance_char(&mut self) -> Option<char> {
        if self.pos >= self.bytes.len() {
            return None;
        }
        let ch = self.src[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    /// Skips whitespace and comments, returning `(had_newline, had_space)`.
    fn skip_whitespace_and_comments(&mut self, sink: &mut SwiftDiagnosticSink) -> (bool, bool) {
        let mut saw_newline = false;
        let mut saw_space = false;
        loop {
            while !self.is_eof() {
                let b = self.peek();
                if b == b' ' || b == b'\t' || b == b'\r' {
                    saw_space = true;
                    self.advance();
                } else if b == b'\n' {
                    saw_newline = true;
                    saw_space = true;
                    self.advance();
                } else {
                    break;
                }
            }
            // Line comment `//...`
            if self.peek() == b'/' && self.peek_at(1) == b'/' {
                saw_space = true;
                while !self.is_eof() && self.peek() != b'\n' {
                    self.advance();
                }
                continue;
            }
            // Nested block comment `/* ... */`
            if self.peek() == b'/' && self.peek_at(1) == b'*' {
                saw_space = true;
                let start_line = self.line;
                let start_col = self.col;
                let start_pos = self.pos;
                self.advance();
                self.advance();
                let mut depth = 1usize;
                while !self.is_eof() && depth > 0 {
                    if self.peek() == b'/' && self.peek_at(1) == b'*' {
                        self.advance();
                        self.advance();
                        depth += 1;
                    } else if self.peek() == b'*' && self.peek_at(1) == b'/' {
                        self.advance();
                        self.advance();
                        depth -= 1;
                    } else {
                        if self.peek() == b'\n' {
                            saw_newline = true;
                        }
                        self.advance_char();
                    }
                }
                if depth > 0 {
                    sink.error(
                        "AE2001",
                        self.file,
                        Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        "Unterminated block comment `/* ... */`.",
                    );
                }
                continue;
            }
            // Shebang `#!...` at start of file
            if self.pos == 0 && self.peek() == b'#' && self.peek_at(1) == b'!' {
                while !self.is_eof() && self.peek() != b'\n' {
                    self.advance();
                }
                continue;
            }
            break;
        }
        (saw_newline, saw_space)
    }

    fn count_extended_string_pounds(&self) -> Option<(usize, bool)> {
        if self.peek() != b'#' {
            return None;
        }
        let mut hashes = 0usize;
        while self.peek_at(hashes) == b'#' {
            hashes += 1;
        }
        if self.peek_at(hashes) == b'"' {
            let is_multiline = self.peek_at(hashes + 1) == b'"' && self.peek_at(hashes + 2) == b'"';
            Some((hashes, is_multiline))
        } else {
            None
        }
    }

    fn tokenize_all(&mut self, sink: &mut SwiftDiagnosticSink) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            let (had_newline, had_space) = self.skip_whitespace_and_comments(sink);
            if self.is_eof() {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: Span::new(self.line, self.col, self.pos, 0),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                break;
            }
            let start_line = self.line;
            let start_col = self.col;
            let start_pos = self.pos;
            let b = self.peek();

            // Extended string literal `#"..."#` or `#"""..."""#`
            if let Some((hashes, is_multiline)) = self.count_extended_string_pounds() {
                let kind = if is_multiline {
                    self.lex_multiline_string(hashes, start_line, start_col, start_pos, sink)
                } else {
                    self.lex_single_line_string(hashes, start_line, start_col, start_pos, sink)
                };
                tokens.push(Token {
                    kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                continue;
            }

            // Standard single-line or multiline string
            if b == b'"' {
                let kind = if self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                    self.lex_multiline_string(0, start_line, start_col, start_pos, sink)
                } else {
                    self.lex_single_line_string(0, start_line, start_col, start_pos, sink)
                };
                tokens.push(Token {
                    kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                continue;
            }

            // Backticked escaped identifier `` `default` ``
            if b == b'`' {
                self.advance();
                let ident_start = self.pos;
                while !self.is_eof() && self.peek() != b'`' && self.peek() != b'\n' {
                    self.advance_char();
                }
                let name = self.src[ident_start..self.pos].to_string();
                if self.peek() == b'`' {
                    self.advance();
                } else {
                    sink.error(
                        "AE2001",
                        self.file,
                        Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        "Unterminated backticked identifier.",
                    );
                }
                tokens.push(Token {
                    kind: TokenKind::Ident(name),
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                continue;
            }

            // `$ident` binding or `$0` closure shorthand
            if b == b'$' {
                let next = self.peek_at(1);
                if next.is_ascii_alphanumeric() || next == b'_' {
                    self.advance();
                    let ident_start = self.pos;
                    while !self.is_eof() {
                        let c = self.peek();
                        if c.is_ascii_alphanumeric() || c == b'_' {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    let name = self.src[ident_start..self.pos].to_string();
                    tokens.push(Token {
                        kind: TokenKind::DollarIdent(name),
                        span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        had_newline_before: had_newline,
                        had_space_before: had_space,
                    });
                    continue;
                }
            }

            // `#Preview`, `#colorLiteral`, `#available`, `#if`, `#elseif`, `#else`, `#endif`
            if b == b'#' {
                let next = self.peek_at(1);
                if next.is_ascii_alphabetic() || next == b'_' {
                    self.advance();
                    let ident_start = self.pos;
                    while !self.is_eof() {
                        let c = self.peek();
                        if c.is_ascii_alphanumeric() || c == b'_' {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    let name = self.src[ident_start..self.pos].to_string();
                    tokens.push(Token {
                        kind: TokenKind::PoundIdent(name),
                        span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        had_newline_before: had_newline,
                        had_space_before: had_space,
                    });
                    continue;
                }
            }

            // Numeric literal (disable float `.` consumption immediately after `.` / `?.` so
            // nested tuple access `tuple.0.1` tokenizes as `Dot, Int(0), Dot, Int(1)`).
            if b.is_ascii_digit() {
                let after_dot = tokens
                    .last()
                    .is_some_and(|t| matches!(t.kind, TokenKind::Dot | TokenKind::QuestionDot));
                let kind = self.lex_number(!after_dot);
                tokens.push(Token {
                    kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                continue;
            }

            // Identifier or keyword (ASCII + UTF-8 alphabetic start)
            if b.is_ascii_alphabetic()
                || b == b'_'
                || (!b.is_ascii()
                    && self.src[self.pos..].chars().next().is_some_and(char::is_alphabetic))
            {
                while !self.is_eof() {
                    let c = self.peek();
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        self.advance();
                    } else if !c.is_ascii() {
                        if let Some(ch) = self.src[self.pos..].chars().next() {
                            if ch.is_alphanumeric() || ch == '_' {
                                self.advance_char();
                                continue;
                            }
                        }
                        break;
                    } else {
                        break;
                    }
                }
                let word = &self.src[start_pos..self.pos];
                let kind = match word {
                    "true" => TokenKind::Bool(true),
                    "false" => TokenKind::Bool(false),
                    "nil" => TokenKind::Nil,
                    _ => TokenKind::Ident(word.to_string()),
                };
                tokens.push(Token {
                    kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                    had_space_before: had_space,
                });
                continue;
            }

            // Punctuation & operators
            let kind = match b {
                b'@' => {
                    self.advance();
                    TokenKind::At
                }
                b'\\' => {
                    self.advance();
                    TokenKind::Backslash
                }
                b'(' => {
                    self.advance();
                    TokenKind::LParen
                }
                b')' => {
                    self.advance();
                    TokenKind::RParen
                }
                b'{' => {
                    self.advance();
                    TokenKind::LBrace
                }
                b'}' => {
                    self.advance();
                    TokenKind::RBrace
                }
                b'[' => {
                    self.advance();
                    TokenKind::LBracket
                }
                b']' => {
                    self.advance();
                    TokenKind::RBracket
                }
                b',' => {
                    self.advance();
                    TokenKind::Comma
                }
                b':' => {
                    self.advance();
                    TokenKind::Colon
                }
                b';' => {
                    self.advance();
                    TokenKind::Semi
                }
                b'.' => {
                    self.advance();
                    if self.peek() == b'.' && self.peek_at(1) == b'.' {
                        self.advance();
                        self.advance();
                        TokenKind::DotDotDot
                    } else if self.peek() == b'.' && self.peek_at(1) == b'<' {
                        self.advance();
                        self.advance();
                        TokenKind::DotDotLt
                    } else {
                        TokenKind::Dot
                    }
                }
                b'?' => {
                    self.advance();
                    if self.peek() == b'.' {
                        self.advance();
                        TokenKind::QuestionDot
                    } else if self.peek() == b'?' {
                        self.advance();
                        TokenKind::QuestionQuestion
                    } else {
                        TokenKind::Question
                    }
                }
                b'=' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        if self.peek() == b'=' {
                            self.advance();
                            TokenKind::EqEqEq
                        } else {
                            TokenKind::EqEq
                        }
                    } else {
                        TokenKind::Assign
                    }
                }
                b'!' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        if self.peek() == b'=' {
                            self.advance();
                            TokenKind::NotEqEq
                        } else {
                            TokenKind::NotEq
                        }
                    } else {
                        TokenKind::Bang
                    }
                }
                b'+' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::PlusAssign
                    } else {
                        TokenKind::Plus
                    }
                }
                b'-' => {
                    self.advance();
                    if self.peek() == b'>' {
                        self.advance();
                        TokenKind::Arrow
                    } else if self.peek() == b'=' {
                        self.advance();
                        TokenKind::MinusAssign
                    } else {
                        TokenKind::Minus
                    }
                }
                b'*' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::StarAssign
                    } else {
                        TokenKind::Star
                    }
                }
                b'/' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::SlashAssign
                    } else {
                        TokenKind::Slash
                    }
                }
                b'%' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::PercentAssign
                    } else {
                        TokenKind::Percent
                    }
                }
                b'<' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::LtEq
                    } else if self.peek() == b'<' {
                        self.advance();
                        TokenKind::Shl
                    } else {
                        TokenKind::Lt
                    }
                }
                b'>' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::GtEq
                    } else if self.peek() == b'>' {
                        self.advance();
                        TokenKind::Shr
                    } else {
                        TokenKind::Gt
                    }
                }
                b'&' => {
                    self.advance();
                    if self.peek() == b'&' {
                        self.advance();
                        TokenKind::AndAnd
                    } else {
                        TokenKind::BitAnd
                    }
                }
                b'|' => {
                    self.advance();
                    if self.peek() == b'|' {
                        self.advance();
                        TokenKind::OrOr
                    } else {
                        TokenKind::BitOr
                    }
                }
                b'^' => {
                    self.advance();
                    TokenKind::BitXor
                }
                b'~' => {
                    self.advance();
                    TokenKind::Tilde
                }
                _ => {
                    let bad = self.advance_char().unwrap_or('?');
                    sink.error(
                        "AE2001",
                        self.file,
                        Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        format!("Unexpected character `{bad}` in Swift source."),
                    );
                    continue;
                }
            };

            tokens.push(Token {
                kind,
                span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                had_newline_before: had_newline,
                had_space_before: had_space,
            });
        }
        tokens
    }

    fn matches_escape_pounds(&self, hashes: usize) -> bool {
        if self.peek() != b'\\' {
            return false;
        }
        for i in 0..hashes {
            if self.peek_at(1 + i) != b'#' {
                return false;
            }
        }
        true
    }

    fn matches_closing_quote(&self, hashes: usize, multiline: bool) -> bool {
        if multiline {
            if self.peek() != b'"' || self.peek_at(1) != b'"' || self.peek_at(2) != b'"' {
                return false;
            }
            for i in 0..hashes {
                if self.peek_at(3 + i) != b'#' {
                    return false;
                }
            }
            true
        } else {
            if self.peek() != b'"' {
                return false;
            }
            for i in 0..hashes {
                if self.peek_at(1 + i) != b'#' {
                    return false;
                }
            }
            true
        }
    }

    fn lex_escape_or_interpolation(
        &mut self,
        hashes: usize,
        multiline: bool,
        cur_lit: &mut String,
        segments: &mut Vec<RawStringSegment>,
        sink: &mut SwiftDiagnosticSink,
    ) {
        // Consume `\` + `#` * hashes
        self.advance();
        for _ in 0..hashes {
            self.advance();
        }
        let esc = self.peek();
        if esc == b'(' {
            if !cur_lit.is_empty() {
                segments.push(RawStringSegment::Literal(std::mem::take(cur_lit)));
            }
            self.advance(); // consume `(`
            let expr_line = self.line;
            let expr_col = self.col;
            let expr_start = self.pos;
            self.consume_balanced_interpolation(sink);
            let expr_end = self.pos.saturating_sub(1);
            let expr_src = if expr_end >= expr_start {
                self.src[expr_start..expr_end].to_string()
            } else {
                String::new()
            };
            segments.push(RawStringSegment::ExprSource {
                source: expr_src,
                span: Span::new(
                    expr_line,
                    expr_col,
                    expr_start,
                    expr_end.saturating_sub(expr_start),
                ),
            });
            return;
        }

        // Multiline trailing `\` line continuation suppresses the newline
        if multiline && (esc == b'\n' || esc == b'\r' || esc == b' ' || esc == b'\t') {
            let saved_pos = self.pos;
            let saved_line = self.line;
            let saved_col = self.col;
            while !self.is_eof() && (self.peek() == b' ' || self.peek() == b'\t') {
                self.advance();
            }
            if self.peek() == b'\r' {
                self.advance();
            }
            if self.peek() == b'\n' {
                self.advance();
                return;
            }
            self.pos = saved_pos;
            self.line = saved_line;
            self.col = saved_col;
        }

        match esc {
            b'n' => {
                self.advance();
                cur_lit.push('\n');
            }
            b'r' => {
                self.advance();
                cur_lit.push('\r');
            }
            b't' => {
                self.advance();
                cur_lit.push('\t');
            }
            b'0' => {
                self.advance();
                cur_lit.push('\0');
            }
            b'\\' => {
                self.advance();
                cur_lit.push('\\');
            }
            b'"' => {
                self.advance();
                cur_lit.push('"');
            }
            b'\'' => {
                self.advance();
                cur_lit.push('\'');
            }
            b'u' if self.peek_at(1) == b'{' => {
                let esc_line = self.line;
                let esc_col = self.col;
                let esc_pos = self.pos;
                self.advance(); // `u`
                self.advance(); // `{`
                let hex_start = self.pos;
                while !self.is_eof() && self.peek() != b'}' && self.peek().is_ascii_hexdigit() {
                    self.advance();
                }
                let hex_str = &self.src[hex_start..self.pos];
                if self.peek() == b'}' && (1..=8).contains(&hex_str.len()) {
                    self.advance();
                    if let Ok(cp) = u32::from_str_radix(hex_str, 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            cur_lit.push(ch);
                            return;
                        }
                    }
                }
                sink.error(
                    "AE2001",
                    self.file,
                    Span::new(esc_line, esc_col, esc_pos, self.pos - esc_pos),
                    "Invalid Swift Unicode scalar escape `\\u{...}`.",
                );
            }
            _ => {
                if let Some(ch) = self.advance_char() {
                    cur_lit.push(ch);
                }
            }
        }
    }

    /// Advances past a balanced `\(...)` expression, respecting nested strings and comments,
    /// consuming the matching `)`.
    fn consume_balanced_interpolation(&mut self, sink: &mut SwiftDiagnosticSink) {
        let start_line = self.line;
        let start_col = self.col;
        let start_pos = self.pos;
        let mut paren_depth = 1usize;
        while !self.is_eof() && paren_depth > 0 {
            let b = self.peek();
            if b == b'/' && self.peek_at(1) == b'/' {
                while !self.is_eof() && self.peek() != b'\n' {
                    self.advance();
                }
                continue;
            }
            if b == b'/' && self.peek_at(1) == b'*' {
                self.advance();
                self.advance();
                let mut cdepth = 1usize;
                while !self.is_eof() && cdepth > 0 {
                    if self.peek() == b'/' && self.peek_at(1) == b'*' {
                        self.advance();
                        self.advance();
                        cdepth += 1;
                    } else if self.peek() == b'*' && self.peek_at(1) == b'/' {
                        self.advance();
                        self.advance();
                        cdepth -= 1;
                    } else {
                        self.advance_char();
                    }
                }
                continue;
            }
            if let Some((nested_hashes, nested_multi)) = self.count_extended_string_pounds() {
                if nested_multi {
                    let _ = self.lex_multiline_string(
                        nested_hashes,
                        self.line,
                        self.col,
                        self.pos,
                        sink,
                    );
                } else {
                    let _ = self.lex_single_line_string(
                        nested_hashes,
                        self.line,
                        self.col,
                        self.pos,
                        sink,
                    );
                }
                continue;
            }
            if b == b'"' {
                if self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                    let _ = self.lex_multiline_string(0, self.line, self.col, self.pos, sink);
                } else {
                    let _ = self.lex_single_line_string(0, self.line, self.col, self.pos, sink);
                }
                continue;
            }
            if b == b'(' {
                paren_depth += 1;
                self.advance();
            } else if b == b')' {
                paren_depth -= 1;
                self.advance();
            } else {
                self.advance_char();
            }
        }
        if paren_depth > 0 {
            sink.error(
                "AE2001",
                self.file,
                Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                "Unterminated string interpolation `\\(...)`.",
            );
        }
    }

    fn lex_single_line_string(
        &mut self,
        hashes: usize,
        start_line: usize,
        start_col: usize,
        start_pos: usize,
        sink: &mut SwiftDiagnosticSink,
    ) -> TokenKind {
        for _ in 0..hashes {
            self.advance();
        }
        self.advance(); // opening `"`

        let mut segments: Vec<RawStringSegment> = Vec::new();
        let mut cur_lit = String::new();
        let mut terminated = false;

        while !self.is_eof() {
            if self.matches_closing_quote(hashes, false) {
                self.advance();
                for _ in 0..hashes {
                    self.advance();
                }
                terminated = true;
                break;
            }
            if self.peek() == b'\n' {
                break;
            }
            if self.matches_escape_pounds(hashes) {
                self.lex_escape_or_interpolation(hashes, false, &mut cur_lit, &mut segments, sink);
                continue;
            }
            if let Some(ch) = self.advance_char() {
                cur_lit.push(ch);
            }
        }

        if !terminated {
            sink.error(
                "AE2001",
                self.file,
                Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                "Unterminated string literal.",
            );
        }

        finalize_string_segments(segments, cur_lit)
    }

    fn lex_multiline_string(
        &mut self,
        hashes: usize,
        start_line: usize,
        start_col: usize,
        start_pos: usize,
        sink: &mut SwiftDiagnosticSink,
    ) -> TokenKind {
        for _ in 0..hashes {
            self.advance();
        }
        // Consume opening `"""`
        self.advance();
        self.advance();
        self.advance();
        // Swift multiline strings require an immediate newline after opening `"""`
        if self.peek() == b'\r' {
            self.advance();
        }
        if self.peek() == b'\n' {
            self.advance();
        }

        let mut segments: Vec<RawStringSegment> = Vec::new();
        let mut cur_lit = String::new();
        let mut terminated = false;

        while !self.is_eof() {
            if self.matches_closing_quote(hashes, true) {
                // Allow `""""` inside multiline when 4+ quotes appear: consume extra leading quotes
                // as literal content so `"Say \"\"\""` or `""""` works properly.
                if self.peek_at(3) == b'"' && hashes == 0 {
                    cur_lit.push('"');
                    self.advance();
                    continue;
                }
                self.advance();
                self.advance();
                self.advance();
                for _ in 0..hashes {
                    self.advance();
                }
                terminated = true;
                break;
            }
            if self.matches_escape_pounds(hashes) {
                self.lex_escape_or_interpolation(hashes, true, &mut cur_lit, &mut segments, sink);
                continue;
            }
            if let Some(ch) = self.advance_char() {
                cur_lit.push(ch);
            }
        }

        if !terminated {
            sink.error(
                "AE2001",
                self.file,
                Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                "Unterminated multiline string literal `\"\"\"`.",
            );
            return finalize_string_segments(segments, cur_lit);
        }

        // Strip trailing newline + closing-delimiter indentation per Swift multiline string rules.
        strip_multiline_indentation(&mut segments, &mut cur_lit);
        finalize_string_segments(segments, cur_lit)
    }

    fn has_hex_float_exponent_after_dot(&self) -> bool {
        if self.peek() != b'.' || !self.peek_at(1).is_ascii_hexdigit() {
            return false;
        }
        let mut idx = 1usize;
        while self.peek_at(idx).is_ascii_hexdigit() || self.peek_at(idx) == b'_' {
            idx += 1;
        }
        matches!(self.peek_at(idx), b'p' | b'P')
    }

    fn lex_number(&mut self, allow_float: bool) -> TokenKind {
        let start = self.pos;
        if self.peek() == b'0' {
            let next = self.peek_at(1);
            if next == b'x' || next == b'X' {
                self.advance();
                self.advance();
                let digits_start = self.pos;
                while !self.is_eof() && (self.peek().is_ascii_hexdigit() || self.peek() == b'_') {
                    self.advance();
                }
                // In Swift, hexadecimal floats (`0x1.fp2`) MUST end with a `p`/`P` binary exponent;
                // without `p`/`P`, `0xFF.description` or `0x10.addingReportingOverflow` is an
                // integer receiver followed by `.member`.
                let is_hex_float = allow_float
                    && (self.has_hex_float_exponent_after_dot()
                        || self.peek() == b'p'
                        || self.peek() == b'P');
                if is_hex_float {
                    if self.peek() == b'.' {
                        self.advance();
                        while !self.is_eof()
                            && (self.peek().is_ascii_hexdigit() || self.peek() == b'_')
                        {
                            self.advance();
                        }
                    }
                    let mantissa_raw: String =
                        self.src[digits_start..self.pos].chars().filter(|&c| c != '_').collect();
                    let mut exp_val: i32 = 0;
                    if self.peek() == b'p' || self.peek() == b'P' {
                        self.advance();
                        let mut sign = 1i32;
                        if self.peek() == b'-' {
                            sign = -1;
                            self.advance();
                        } else if self.peek() == b'+' {
                            self.advance();
                        }
                        let exp_start = self.pos;
                        while !self.is_eof()
                            && (self.peek().is_ascii_digit() || self.peek() == b'_')
                        {
                            self.advance();
                        }
                        let exp_str: String =
                            self.src[exp_start..self.pos].chars().filter(|&c| c != '_').collect();
                        exp_val = exp_str.parse::<i32>().unwrap_or(0) * sign;
                    }
                    let val = parse_hex_mantissa(&mantissa_raw) * 2f64.powi(exp_val);
                    return TokenKind::Float(val);
                }
                let clean: String =
                    self.src[digits_start..self.pos].chars().filter(|&c| c != '_').collect();
                let parsed = u64::from_str_radix(&clean, 16).unwrap_or(0) as i64;
                return TokenKind::Int(parsed);
            }
            if next == b'b' || next == b'B' {
                self.advance();
                self.advance();
                let digits_start = self.pos;
                while !self.is_eof()
                    && (self.peek() == b'0' || self.peek() == b'1' || self.peek() == b'_')
                {
                    self.advance();
                }
                let clean: String =
                    self.src[digits_start..self.pos].chars().filter(|&c| c != '_').collect();
                let parsed = u64::from_str_radix(&clean, 2).unwrap_or(0) as i64;
                return TokenKind::Int(parsed);
            }
            if next == b'o' || next == b'O' {
                self.advance();
                self.advance();
                let digits_start = self.pos;
                while !self.is_eof()
                    && ((b'0'..=b'7').contains(&self.peek()) || self.peek() == b'_')
                {
                    self.advance();
                }
                let clean: String =
                    self.src[digits_start..self.pos].chars().filter(|&c| c != '_').collect();
                let parsed = u64::from_str_radix(&clean, 8).unwrap_or(0) as i64;
                return TokenKind::Int(parsed);
            }
        }

        let mut is_float = false;
        while !self.is_eof() && (self.peek().is_ascii_digit() || self.peek() == b'_') {
            self.advance();
        }
        // Only consume `.` when `allow_float` is true and `.` is immediately followed by an ASCII
        // digit so `0...10`, `0..<10`, `17.rounded()`, and `tuple.0.1` never swallow `.`.
        if allow_float && self.peek() == b'.' && self.peek_at(1).is_ascii_digit() {
            is_float = true;
            self.advance();
            while !self.is_eof() && (self.peek().is_ascii_digit() || self.peek() == b'_') {
                self.advance();
            }
        }
        if self.peek() == b'e' || self.peek() == b'E' {
            is_float = true;
            self.advance();
            if self.peek() == b'+' || self.peek() == b'-' {
                self.advance();
            }
            while !self.is_eof() && (self.peek().is_ascii_digit() || self.peek() == b'_') {
                self.advance();
            }
        }

        let clean: String = self.src[start..self.pos].chars().filter(|&c| c != '_').collect();
        if is_float {
            TokenKind::Float(clean.parse::<f64>().unwrap_or(0.0))
        } else if let Ok(v) = clean.parse::<i64>() {
            TokenKind::Int(v)
        } else {
            // Integer literals beyond `i64` (`99_999_999_999_999_999_999`) become JS numbers, which
            // are doubles anyway, rather than silently collapsing to `0`.
            TokenKind::Float(clean.parse::<f64>().unwrap_or(f64::INFINITY))
        }
    }
}

fn parse_hex_mantissa(s: &str) -> f64 {
    let mut parts = s.split('.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next().unwrap_or("");
    let int_val = u64::from_str_radix(int_part, 16).unwrap_or(0) as f64;
    if frac_part.is_empty() {
        return int_val;
    }
    let mut frac_val = 0.0f64;
    let mut scale = 1.0f64 / 16.0f64;
    for ch in frac_part.chars() {
        if let Some(d) = ch.to_digit(16) {
            frac_val += (d as f64) * scale;
            scale /= 16.0;
        }
    }
    int_val + frac_val
}

fn finalize_string_segments(mut segments: Vec<RawStringSegment>, tail_lit: String) -> TokenKind {
    if segments.is_empty() {
        TokenKind::StringLit(tail_lit)
    } else {
        if !tail_lit.is_empty() {
            segments.push(RawStringSegment::Literal(tail_lit));
        }
        TokenKind::StringTemplate(segments)
    }
}

fn strip_multiline_indentation(segments: &mut [RawStringSegment], cur_lit: &mut String) {
    // Identify the whitespace on the closing line (after the final `\n` in `cur_lit`).
    let indent_prefix = if let Some(last_nl) = cur_lit.rfind('\n') {
        let trailing = &cur_lit[last_nl + 1..];
        if trailing.chars().all(|c| c == ' ' || c == '\t') {
            let indent = trailing.to_string();
            cur_lit.truncate(last_nl);
            if cur_lit.ends_with('\r') {
                cur_lit.pop();
            }
            indent
        } else {
            String::new()
        }
    } else if segments.is_empty() && cur_lit.chars().all(|c| c == ' ' || c == '\t') {
        cur_lit.clear();
        return;
    } else {
        String::new()
    };

    if indent_prefix.is_empty() {
        return;
    }

    let strip_from_chunk = |chunk: &str, at_line_start: bool| -> String {
        let mut out = String::with_capacity(chunk.len());
        for (idx, part) in chunk.split('\n').enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            if idx > 0 || at_line_start {
                if let Some(stripped) = part.strip_prefix(&indent_prefix) {
                    out.push_str(stripped);
                } else {
                    out.push_str(part);
                }
            } else {
                out.push_str(part);
            }
        }
        out
    };

    if segments.is_empty() {
        *cur_lit = strip_from_chunk(cur_lit, true);
        return;
    }

    let mut at_line_start = true;
    for seg in segments.iter_mut() {
        match seg {
            RawStringSegment::Literal(lit) => {
                *lit = strip_from_chunk(lit, at_line_start);
                at_line_start = lit.ends_with('\n');
            }
            RawStringSegment::ExprSource { .. } => {
                at_line_start = false;
            }
        }
    }
    if !cur_lit.is_empty() {
        *cur_lit = strip_from_chunk(cur_lit, at_line_start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_interpolations_bindings_ranges_and_hex_literals() {
        let src = r#"
@State private var count: Int = 0
let msg = "Total: \(items.isEmpty ? "none" : "\(items.count) items")"
let color = 0xFF1E_293B
for i in 0..<10 { }
let closed = 0...100
TextField("Query", text: $query)
items.filter { $0.done }
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let toks = tokenize(src, "test.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());

        assert!(toks.iter().any(|t| t.kind == TokenKind::At));
        assert!(toks.iter().any(|t| t.kind == TokenKind::Int(0xFF1E_293B)));
        assert!(toks.iter().any(|t| t.kind == TokenKind::DotDotLt));
        assert!(toks.iter().any(|t| t.kind == TokenKind::DotDotDot));
        assert!(toks.iter().any(|t| t.kind == TokenKind::DollarIdent("query".to_string())));
        assert!(toks.iter().any(|t| t.kind == TokenKind::DollarIdent("0".to_string())));
        assert!(toks.iter().any(|t| matches!(
            &t.kind,
            TokenKind::StringTemplate(segs)
                if segs.len() == 2
                    && matches!(&segs[1], RawStringSegment::ExprSource { source, .. } if source.contains("items.count"))
        )));
    }

    #[test]
    fn lexes_multiline_and_extended_strings_and_unicode_escapes() {
        let src = r##"
let multi = """
    Line 1
    Line 2: \(1 + 2)
    """
let raw = #" raw "quoted" with \#(42) and \n literal "#
let heart = "\u{2764}"
"##;
        let mut sink = SwiftDiagnosticSink::new();
        let toks = tokenize(src, "strings.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());

        assert!(toks.iter().any(|t| matches!(
            &t.kind,
            TokenKind::StringTemplate(segs)
                if matches!(&segs[0], RawStringSegment::Literal(s) if s == "Line 1\nLine 2: ")
        )));
        assert!(toks.iter().any(|t| matches!(
            &t.kind,
            TokenKind::StringTemplate(segs)
                if matches!(&segs[0], RawStringSegment::Literal(s) if s.contains(r#"raw "quoted" with "#))
        )));
        assert!(toks.iter().any(|t| t.kind == TokenKind::StringLit("❤".to_string())));
    }

    #[test]
    fn lexes_nested_block_comments_and_reports_unterminated() {
        let mut ok_sink = SwiftDiagnosticSink::new();
        let ok_toks =
            tokenize("/* outer /* inner */ still outer */ let x = 1", "ok.swift", &mut ok_sink);
        assert!(ok_sink.is_empty());
        assert!(ok_toks.iter().any(|t| t.kind == TokenKind::Ident("let".to_string())));

        let mut bad_sink = SwiftDiagnosticSink::new();
        let _ = tokenize("/* outer /* unclosed ", "bad.swift", &mut bad_sink);
        assert!(bad_sink.diagnostics().iter().any(|d| d.code == "AE2001"));
    }
}
