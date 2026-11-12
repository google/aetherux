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

//! Hand-written Kotlin tokenizer supporting comments (including nested block
//! comments), raw triple-quoted strings (`"""..."""`), string templates
//! (`"Hello $name ${x + 1}"`), hex/float/long literals, annotations, and
//! newline tracking for semicolon-free Kotlin statement termination.

use crate::diag::{ComposeDiagnosticSink, Span};

/// A raw segment inside a Kotlin string literal or string template.
#[derive(Clone, Debug, PartialEq)]
pub enum RawStringSegment {
    Literal(String),
    ExprSource { source: String, span: Span },
}

/// Token kind produced by the Kotlin lexer.
#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    StringLit(String),
    StringTemplate(Vec<RawStringSegment>),
    /// `@Name` or `@target:Name`
    At,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    DotDot,
    DotDotLt,
    QuestionDot,
    Elvis,
    Question,
    Colon,
    ColonColon,
    Semi,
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
    AndAnd,
    OrOr,
    Bang,
    BangBang,
    Plus,
    PlusPlus,
    Minus,
    MinusMinus,
    Star,
    Slash,
    Percent,
    Eof,
}

/// A token with source span and whether a newline preceded it.
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub had_newline_before: bool,
}

/// Tokenize a Kotlin source string into a `Vec<Token>`, ending with `TokenKind::Eof`.
pub fn tokenize(source: &str, file: &str, sink: &mut ComposeDiagnosticSink) -> Vec<Token> {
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
        if self.pos < self.bytes.len() {
            self.bytes[self.pos]
        } else {
            0
        }
    }

    fn peek_at(&self, offset: usize) -> u8 {
        let idx = self.pos + offset;
        if idx < self.bytes.len() {
            self.bytes[idx]
        } else {
            0
        }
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
        let len = ch.len_utf8();
        self.pos += len;
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn skip_whitespace_and_comments(&mut self, sink: &mut ComposeDiagnosticSink) -> bool {
        let mut saw_newline = false;
        loop {
            while !self.is_eof() {
                let b = self.peek();
                if b == b' ' || b == b'\t' || b == b'\r' {
                    self.advance();
                } else if b == b'\n' {
                    saw_newline = true;
                    self.advance();
                } else {
                    break;
                }
            }
            if self.peek() == b'/' && self.peek_at(1) == b'/' {
                while !self.is_eof() && self.peek() != b'\n' {
                    self.advance();
                }
                continue;
            }
            if self.peek() == b'/' && self.peek_at(1) == b'*' {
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
            // Skip shebang `#!...` at start of file
            if self.pos == 0 && self.peek() == b'#' && self.peek_at(1) == b'!' {
                while !self.is_eof() && self.peek() != b'\n' {
                    self.advance();
                }
                continue;
            }
            break;
        }
        saw_newline
    }

    fn tokenize_all(&mut self, sink: &mut ComposeDiagnosticSink) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            let had_newline = self.skip_whitespace_and_comments(sink);
            if self.is_eof() {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: Span::new(self.line, self.col, self.pos, 0),
                    had_newline_before: had_newline,
                });
                break;
            }
            let start_line = self.line;
            let start_col = self.col;
            let start_pos = self.pos;
            let b = self.peek();

            // Raw string or regular string
            if b == b'"' {
                let tok_kind = if self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                    self.lex_raw_string(start_line, start_col, start_pos, sink)
                } else {
                    self.lex_string(start_line, start_col, start_pos, sink)
                };
                tokens.push(Token {
                    kind: tok_kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                });
                continue;
            }

            // Character literal `'x'` -> treat as 1-char string literal
            if b == b'\'' {
                let tok_kind = self.lex_char_lit(start_line, start_col, start_pos, sink);
                tokens.push(Token {
                    kind: tok_kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                });
                continue;
            }

            // Backticked identifier `` `name` ``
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
                });
                continue;
            }

            // Number literal
            if b.is_ascii_digit() {
                let tok_kind = self.lex_number();
                tokens.push(Token {
                    kind: tok_kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                });
                continue;
            }

            // Identifier or keyword
            if b.is_ascii_alphabetic() || b == b'_' {
                while !self.is_eof() {
                    let c = self.peek();
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let word = &self.src[start_pos..self.pos];
                let kind = match word {
                    "true" => TokenKind::Bool(true),
                    "false" => TokenKind::Bool(false),
                    "null" => TokenKind::Null,
                    _ => TokenKind::Ident(word.to_string()),
                };
                tokens.push(Token {
                    kind,
                    span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                    had_newline_before: had_newline,
                });
                continue;
            }

            // Operators & punctuation
            let kind = match b {
                b'@' => {
                    self.advance();
                    TokenKind::At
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
                b';' => {
                    self.advance();
                    TokenKind::Semi
                }
                b'.' => {
                    self.advance();
                    if self.peek() == b'.' {
                        self.advance();
                        if self.peek() == b'<' {
                            self.advance();
                            TokenKind::DotDotLt
                        } else {
                            TokenKind::DotDot
                        }
                    } else {
                        TokenKind::Dot
                    }
                }
                b'?' => {
                    self.advance();
                    if self.peek() == b'.' {
                        self.advance();
                        TokenKind::QuestionDot
                    } else if self.peek() == b':' {
                        self.advance();
                        TokenKind::Elvis
                    } else {
                        TokenKind::Question
                    }
                }
                b':' => {
                    self.advance();
                    if self.peek() == b':' {
                        self.advance();
                        TokenKind::ColonColon
                    } else {
                        TokenKind::Colon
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
                    } else if self.peek() == b'!' {
                        self.advance();
                        TokenKind::BangBang
                    } else {
                        TokenKind::Bang
                    }
                }
                b'<' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::LtEq
                    } else {
                        TokenKind::Lt
                    }
                }
                b'>' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::GtEq
                    } else {
                        TokenKind::Gt
                    }
                }
                b'&' if self.peek_at(1) == b'&' => {
                    self.advance();
                    self.advance();
                    TokenKind::AndAnd
                }
                b'|' if self.peek_at(1) == b'|' => {
                    self.advance();
                    self.advance();
                    TokenKind::OrOr
                }
                b'+' => {
                    self.advance();
                    if self.peek() == b'=' {
                        self.advance();
                        TokenKind::PlusAssign
                    } else if self.peek() == b'+' {
                        self.advance();
                        TokenKind::PlusPlus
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
                    } else if self.peek() == b'-' {
                        self.advance();
                        TokenKind::MinusMinus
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
                _ => {
                    let bad_ch = self.advance_char().unwrap_or('?');
                    sink.error(
                        "AE2001",
                        self.file,
                        Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                        format!("Unexpected character `{bad_ch}` in Kotlin source."),
                    );
                    continue;
                }
            };

            tokens.push(Token {
                kind,
                span: Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                had_newline_before: had_newline,
            });
        }
        tokens
    }

    fn lex_number(&mut self) -> TokenKind {
        let start = self.pos;
        if self.peek() == b'0' && (self.peek_at(1) == b'x' || self.peek_at(1) == b'X') {
            self.advance();
            self.advance();
            let hex_start = self.pos;
            while !self.is_eof() {
                let c = self.peek();
                if c.is_ascii_hexdigit() || c == b'_' {
                    self.advance();
                } else {
                    break;
                }
            }
            let cleaned: String =
                self.src[hex_start..self.pos].chars().filter(|&c| c != '_').collect();
            if self.peek() == b'L'
                || self.peek() == b'l'
                || self.peek() == b'u'
                || self.peek() == b'U'
            {
                self.advance();
                if self.peek() == b'L' || self.peek() == b'l' {
                    self.advance();
                }
            }
            let val = u64::from_str_radix(&cleaned, 16).unwrap_or(0) as i64;
            return TokenKind::Int(val);
        }

        let mut is_float = false;
        while !self.is_eof() && (self.peek().is_ascii_digit() || self.peek() == b'_') {
            self.advance();
        }
        // Only consume `.digits` as float if followed by an ASCII digit (so `16.dp` stays `Int(16)`
        // + `.` + `Ident("dp")`)
        if self.peek() == b'.' && self.peek_at(1).is_ascii_digit() {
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
        let num_end = self.pos;
        if self.peek() == b'f' || self.peek() == b'F' {
            is_float = true;
            self.advance();
        } else if self.peek() == b'L' || self.peek() == b'l' {
            self.advance();
        }
        let cleaned: String = self.src[start..num_end].chars().filter(|&c| c != '_').collect();
        if is_float {
            let v = cleaned.parse::<f64>().unwrap_or(0.0);
            TokenKind::Float(v)
        } else {
            let v = cleaned.parse::<i64>().unwrap_or(0);
            TokenKind::Int(v)
        }
    }

    fn lex_char_lit(
        &mut self,
        start_line: usize,
        start_col: usize,
        start_pos: usize,
        sink: &mut ComposeDiagnosticSink,
    ) -> TokenKind {
        self.advance(); // consume `'`
        let mut out = String::new();
        while !self.is_eof() && self.peek() != b'\'' && self.peek() != b'\n' {
            if self.peek() == b'\\' {
                self.advance();
                out.push(self.read_escape_char());
            } else if let Some(ch) = self.advance_char() {
                out.push(ch);
            }
        }
        if self.peek() == b'\'' {
            self.advance();
        } else {
            sink.error(
                "AE2001",
                self.file,
                Span::new(start_line, start_col, start_pos, self.pos - start_pos),
                "Unterminated character literal.",
            );
        }
        TokenKind::StringLit(out)
    }

    fn read_escape_char(&mut self) -> char {
        match self.advance_char().unwrap_or('\0') {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            '$' => '$',
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    if self.peek().is_ascii_hexdigit() {
                        hex.push(self.advance() as char);
                    }
                }
                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?')
            }
            other => other,
        }
    }

    fn lex_string(
        &mut self,
        start_line: usize,
        start_col: usize,
        start_pos: usize,
        sink: &mut ComposeDiagnosticSink,
    ) -> TokenKind {
        self.advance(); // consume opening `"`
        let mut segments: Vec<RawStringSegment> = Vec::new();
        let mut cur_lit = String::new();
        let mut terminated = false;

        while !self.is_eof() {
            let b = self.peek();
            if b == b'"' {
                self.advance();
                terminated = true;
                break;
            }
            if b == b'\n' {
                break;
            }
            if b == b'\\' {
                self.advance();
                cur_lit.push(self.read_escape_char());
                continue;
            }
            if b == b'$' {
                if self.peek_at(1) == b'{' {
                    if !cur_lit.is_empty() {
                        segments.push(RawStringSegment::Literal(std::mem::take(&mut cur_lit)));
                    }
                    self.advance(); // `$`
                    self.advance(); // `{`
                    let expr_line = self.line;
                    let expr_col = self.col;
                    let expr_start = self.pos;
                    let expr_src = self.read_balanced_braces(sink);
                    segments.push(RawStringSegment::ExprSource {
                        source: expr_src,
                        span: Span::new(
                            expr_line,
                            expr_col,
                            expr_start,
                            self.pos.saturating_sub(expr_start + 1),
                        ),
                    });
                    continue;
                } else if self.peek_at(1).is_ascii_alphabetic() || self.peek_at(1) == b'_' {
                    if !cur_lit.is_empty() {
                        segments.push(RawStringSegment::Literal(std::mem::take(&mut cur_lit)));
                    }
                    self.advance(); // `$`
                    let expr_line = self.line;
                    let expr_col = self.col;
                    let expr_start = self.pos;
                    while !self.is_eof()
                        && (self.peek().is_ascii_alphanumeric() || self.peek() == b'_')
                    {
                        self.advance();
                    }
                    let ident_src = self.src[expr_start..self.pos].to_string();
                    segments.push(RawStringSegment::ExprSource {
                        source: ident_src,
                        span: Span::new(expr_line, expr_col, expr_start, self.pos - expr_start),
                    });
                    continue;
                }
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

        if segments.is_empty() {
            TokenKind::StringLit(cur_lit)
        } else {
            if !cur_lit.is_empty() {
                segments.push(RawStringSegment::Literal(cur_lit));
            }
            TokenKind::StringTemplate(segments)
        }
    }

    fn lex_raw_string(
        &mut self,
        start_line: usize,
        start_col: usize,
        start_pos: usize,
        sink: &mut ComposeDiagnosticSink,
    ) -> TokenKind {
        self.advance();
        self.advance();
        self.advance();
        let mut segments: Vec<RawStringSegment> = Vec::new();
        let mut cur_lit = String::new();
        let mut terminated = false;

        while !self.is_eof() {
            if self.peek() == b'"' && self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                // Consume additional quotes if `""""` at the end of a raw string
                while self.peek_at(3) == b'"' {
                    cur_lit.push('"');
                    self.advance();
                }
                self.advance();
                self.advance();
                self.advance();
                terminated = true;
                break;
            }
            if self.peek() == b'$' {
                if self.peek_at(1) == b'{' {
                    if !cur_lit.is_empty() {
                        segments.push(RawStringSegment::Literal(std::mem::take(&mut cur_lit)));
                    }
                    self.advance();
                    self.advance();
                    let expr_line = self.line;
                    let expr_col = self.col;
                    let expr_start = self.pos;
                    let expr_src = self.read_balanced_braces(sink);
                    segments.push(RawStringSegment::ExprSource {
                        source: expr_src,
                        span: Span::new(
                            expr_line,
                            expr_col,
                            expr_start,
                            self.pos.saturating_sub(expr_start + 1),
                        ),
                    });
                    continue;
                } else if self.peek_at(1).is_ascii_alphabetic() || self.peek_at(1) == b'_' {
                    if !cur_lit.is_empty() {
                        segments.push(RawStringSegment::Literal(std::mem::take(&mut cur_lit)));
                    }
                    self.advance();
                    let expr_line = self.line;
                    let expr_col = self.col;
                    let expr_start = self.pos;
                    while !self.is_eof()
                        && (self.peek().is_ascii_alphanumeric() || self.peek() == b'_')
                    {
                        self.advance();
                    }
                    let ident_src = self.src[expr_start..self.pos].to_string();
                    segments.push(RawStringSegment::ExprSource {
                        source: ident_src,
                        span: Span::new(expr_line, expr_col, expr_start, self.pos - expr_start),
                    });
                    continue;
                }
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
                "Unterminated triple-quoted raw string literal.",
            );
        }

        if segments.is_empty() {
            TokenKind::StringLit(cur_lit)
        } else {
            if !cur_lit.is_empty() {
                segments.push(RawStringSegment::Literal(cur_lit));
            }
            TokenKind::StringTemplate(segments)
        }
    }

    fn read_balanced_braces(&mut self, sink: &mut ComposeDiagnosticSink) -> String {
        let start = self.pos;
        let start_line = self.line;
        let start_col = self.col;
        let mut depth = 1usize;
        while !self.is_eof() && depth > 0 {
            let b = self.peek();
            if b == b'{' {
                depth += 1;
                self.advance();
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    let result = self.src[start..self.pos].to_string();
                    self.advance(); // consume closing `}`
                    return result;
                }
                self.advance();
            } else if b == b'"' {
                // Skip string inside `${...}`
                if self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                    self.advance();
                    self.advance();
                    self.advance();
                    while !self.is_eof()
                        && !(self.peek() == b'"'
                            && self.peek_at(1) == b'"'
                            && self.peek_at(2) == b'"')
                    {
                        self.advance_char();
                    }
                    if !self.is_eof() {
                        self.advance();
                        self.advance();
                        self.advance();
                    }
                } else {
                    self.advance();
                    while !self.is_eof() && self.peek() != b'"' {
                        if self.peek() == b'\\' {
                            self.advance();
                            self.advance_char();
                        } else {
                            self.advance_char();
                        }
                    }
                    if self.peek() == b'"' {
                        self.advance();
                    }
                }
            } else if b == b'\'' {
                self.advance();
                while !self.is_eof() && self.peek() != b'\'' {
                    if self.peek() == b'\\' {
                        self.advance();
                        self.advance_char();
                    } else {
                        self.advance_char();
                    }
                }
                if self.peek() == b'\'' {
                    self.advance();
                }
            } else {
                self.advance_char();
            }
        }
        sink.error(
            "AE2001",
            self.file,
            Span::new(start_line, start_col, start, self.pos - start),
            "Unterminated string interpolation `${...}`.",
        );
        self.src[start..self.pos].to_string()
    }
}
