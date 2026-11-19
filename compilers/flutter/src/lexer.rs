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

//! Hand-written Dart tokenizer supporting annotations, single/double/triple-quoted
//! strings, raw strings, string interpolations, numbers, keywords, and punctuation.

use crate::diag::{DartDiagnosticSink, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Annotation(String),
    StringLit(String),
    IntLit(i64),
    FloatLit(f64),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semicolon,
    Dot,
    Cascade,
    Spread,
    NullSafeSpread,
    Arrow,
    Question,
    QuestionDot,
    NullCoalesce,
    Eq,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
    PlusEq,
    Minus,
    MinusEq,
    Star,
    Slash,
    TildeSlash,
    Tilde,
    Percent,
    AmpAmp,
    PipePipe,
    Bang,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Tokenizes a `.dart` source buffer into a stream of [`Token`]s.
pub fn tokenize(src: &str, file_name: &str, sink: &mut DartDiagnosticSink) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;

    let advance = |i: &mut usize, line: &mut usize, col: &mut usize, count: usize| {
        for _ in 0..count {
            if *i < len {
                if bytes[*i] == b'\n' {
                    *line += 1;
                    *col = 1;
                } else {
                    *col += 1;
                }
                *i += 1;
            }
        }
    };

    while i < len {
        let ch = bytes[i];
        // Whitespace
        if ch.is_ascii_whitespace() {
            advance(&mut i, &mut line, &mut col, 1);
            continue;
        }
        // Line comment
        if ch == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                advance(&mut i, &mut line, &mut col, 1);
            }
            continue;
        }
        // Block comment
        if ch == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start_line = line;
            let start_col = col;
            let start_offset = i;
            advance(&mut i, &mut line, &mut col, 2);
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    advance(&mut i, &mut line, &mut col, 2);
                    closed = true;
                    break;
                }
                advance(&mut i, &mut line, &mut col, 1);
            }
            if !closed {
                sink.error(
                    "AE2001",
                    file_name,
                    Span::new(start_line, start_col, start_offset, i - start_offset),
                    "Unterminated block comment in Dart source",
                );
                break;
            }
            continue;
        }

        let start_line = line;
        let start_col = col;
        let start_offset = i;

        // Regex literal `/^.../[gimsuy]*`
        if ch == b'/' && i + 1 < len && bytes[i + 1] == b'^' {
            advance(&mut i, &mut line, &mut col, 2);
            while i < len && bytes[i] != b'/' && bytes[i] != b'\n' {
                if bytes[i] == b'\\' && i + 1 < len {
                    advance(&mut i, &mut line, &mut col, 2);
                } else {
                    advance(&mut i, &mut line, &mut col, 1);
                }
            }
            if i < len && bytes[i] == b'/' {
                advance(&mut i, &mut line, &mut col, 1);
                while i < len && bytes[i].is_ascii_alphabetic() {
                    advance(&mut i, &mut line, &mut col, 1);
                }
            }
            tokens.push(Token {
                kind: TokenKind::Ident(src[start_offset..i].to_string()),
                span: Span::new(start_line, start_col, start_offset, i - start_offset),
            });
            continue;
        }

        // Raw string literal: r'...' or r"..."
        if ch == b'r' && i + 1 < len && (bytes[i + 1] == b'\'' || bytes[i + 1] == b'"') {
            let quote = bytes[i + 1];
            advance(&mut i, &mut line, &mut col, 2);
            let content_start = i;
            let mut closed = false;
            while i < len {
                if bytes[i] == quote {
                    let value = src[content_start..i].to_string();
                    advance(&mut i, &mut line, &mut col, 1);
                    tokens.push(Token {
                        kind: TokenKind::StringLit(value),
                        span: Span::new(start_line, start_col, start_offset, i - start_offset),
                    });
                    closed = true;
                    break;
                }
                advance(&mut i, &mut line, &mut col, 1);
            }
            if !closed {
                sink.error(
                    "AE2001",
                    file_name,
                    Span::new(start_line, start_col, start_offset, i - start_offset),
                    "Unterminated raw string literal",
                );
            }
            continue;
        }

        // Single, double, backtick, or triple-quoted string literal
        if ch == b'\'' || ch == b'"' || ch == b'`' {
            let is_triple = ch != b'`' && i + 2 < len && bytes[i + 1] == ch && bytes[i + 2] == ch;
            if is_triple {
                advance(&mut i, &mut line, &mut col, 3);
                let mut val = String::new();
                let mut closed = false;
                while i + 2 < len {
                    if bytes[i] == b'\\' && i + 1 < len {
                        let next_c = src[i + 1..].chars().next().unwrap_or(' ');
                        val.push('\\');
                        val.push(next_c);
                        advance(&mut i, &mut line, &mut col, 1 + next_c.len_utf8());
                        continue;
                    }
                    if bytes[i] == ch && bytes[i + 1] == ch && bytes[i + 2] == ch {
                        advance(&mut i, &mut line, &mut col, 3);
                        closed = true;
                        break;
                    }
                    let c = src[i..].chars().next().unwrap_or(' ');
                    val.push(c);
                    advance(&mut i, &mut line, &mut col, c.len_utf8());
                }
                if !closed {
                    sink.error(
                        "AE2001",
                        file_name,
                        Span::new(start_line, start_col, start_offset, i - start_offset),
                        "Unterminated triple-quoted string literal",
                    );
                }
                tokens.push(Token {
                    kind: TokenKind::StringLit(val),
                    span: Span::new(start_line, start_col, start_offset, i - start_offset),
                });
                continue;
            }

            advance(&mut i, &mut line, &mut col, 1);
            let mut val = String::new();
            let mut closed = false;
            let mut brace_depth = 0usize;
            let mut nested_quote: Option<u8> = None;
            while i < len {
                let b = bytes[i];
                if b == b'\\' && i + 1 < len {
                    let next_b = bytes[i + 1];
                    match next_b {
                        b'n' => val.push('\n'),
                        b'r' => val.push('\r'),
                        b't' => val.push('\t'),
                        b'$' => {
                            val.push('\\');
                            val.push('$');
                        }
                        other => val.push(other as char),
                    }
                    advance(&mut i, &mut line, &mut col, 2);
                    continue;
                }
                if brace_depth > 0 {
                    if let Some(nq) = nested_quote {
                        if b == nq {
                            nested_quote = None;
                        }
                    } else if matches!(b, b'\'' | b'"' | b'`') {
                        nested_quote = Some(b);
                    } else if b == b'{' {
                        brace_depth += 1;
                    } else if b == b'}' {
                        brace_depth -= 1;
                    }
                    let c = src[i..].chars().next().unwrap_or(' ');
                    val.push(c);
                    advance(&mut i, &mut line, &mut col, c.len_utf8());
                    continue;
                }
                if b == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    brace_depth += 1;
                    val.push('$');
                    val.push('{');
                    advance(&mut i, &mut line, &mut col, 2);
                    continue;
                }
                if b == ch {
                    advance(&mut i, &mut line, &mut col, 1);
                    closed = true;
                    break;
                }
                if b == b'\n' && ch != b'`' {
                    break;
                }
                let c = src[i..].chars().next().unwrap_or(' ');
                val.push(c);
                advance(&mut i, &mut line, &mut col, c.len_utf8());
            }
            if !closed {
                sink.error(
                    "AE2001",
                    file_name,
                    Span::new(start_line, start_col, start_offset, i - start_offset),
                    "Unterminated string literal in Dart source",
                );
            }
            tokens.push(Token {
                kind: TokenKind::StringLit(val),
                span: Span::new(start_line, start_col, start_offset, i - start_offset),
            });
            continue;
        }

        // Annotation: @Screen, @override, etc.
        if ch == b'@' {
            advance(&mut i, &mut line, &mut col, 1);
            let ident_start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                advance(&mut i, &mut line, &mut col, 1);
            }
            let name = src[ident_start..i].to_string();
            tokens.push(Token {
                kind: TokenKind::Annotation(name),
                span: Span::new(start_line, start_col, start_offset, i - start_offset),
            });
            continue;
        }

        // Number literal (decimal or hex 0x...)
        if ch.is_ascii_digit() {
            if ch == b'0' && i + 1 < len && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                advance(&mut i, &mut line, &mut col, 2);
                let hex_start = i;
                while i < len && bytes[i].is_ascii_hexdigit() {
                    advance(&mut i, &mut line, &mut col, 1);
                }
                let hex_val = i64::from_str_radix(&src[hex_start..i], 16).unwrap_or(0);
                tokens.push(Token {
                    kind: TokenKind::IntLit(hex_val),
                    span: Span::new(start_line, start_col, start_offset, i - start_offset),
                });
                continue;
            }
            let mut is_float = false;
            while i < len && bytes[i].is_ascii_digit() {
                advance(&mut i, &mut line, &mut col, 1);
            }
            if i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                is_float = true;
                advance(&mut i, &mut line, &mut col, 1);
                while i < len && bytes[i].is_ascii_digit() {
                    advance(&mut i, &mut line, &mut col, 1);
                }
            }
            let num_str = &src[start_offset..i];
            let kind = if is_float {
                TokenKind::FloatLit(num_str.parse::<f64>().unwrap_or(0.0))
            } else {
                TokenKind::IntLit(num_str.parse::<i64>().unwrap_or(0))
            };
            tokens.push(Token {
                kind,
                span: Span::new(start_line, start_col, start_offset, i - start_offset),
            });
            continue;
        }

        // Identifier or keyword (including Dart 3 record access `$1`, `$2`)
        if ch.is_ascii_alphabetic() || ch == b'_' || ch == b'$' {
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                advance(&mut i, &mut line, &mut col, 1);
            }
            let ident = src[start_offset..i].to_string();
            tokens.push(Token {
                kind: TokenKind::Ident(ident),
                span: Span::new(start_line, start_col, start_offset, i - start_offset),
            });
            continue;
        }

        // Multi-character operators
        if i + 3 < len && &bytes[i..i + 4] == b"...?" {
            advance(&mut i, &mut line, &mut col, 4);
            tokens.push(Token {
                kind: TokenKind::NullSafeSpread,
                span: Span::new(start_line, start_col, start_offset, 4),
            });
            continue;
        }
        if i + 2 < len && &bytes[i..i + 3] == b"..." {
            advance(&mut i, &mut line, &mut col, 3);
            tokens.push(Token {
                kind: TokenKind::Spread,
                span: Span::new(start_line, start_col, start_offset, 3),
            });
            continue;
        }
        if i + 2 < len && &bytes[i..i + 3] == b"===" {
            advance(&mut i, &mut line, &mut col, 3);
            tokens.push(Token {
                kind: TokenKind::EqEq,
                span: Span::new(start_line, start_col, start_offset, 3),
            });
            continue;
        }
        if i + 2 < len && &bytes[i..i + 3] == b"!==" {
            advance(&mut i, &mut line, &mut col, 3);
            tokens.push(Token {
                kind: TokenKind::NotEq,
                span: Span::new(start_line, start_col, start_offset, 3),
            });
            continue;
        }
        if i + 1 < len {
            let two = &bytes[i..i + 2];
            let two_kind = match two {
                b".." => Some(TokenKind::Cascade),
                b"=>" => Some(TokenKind::Arrow),
                b"?." => Some(TokenKind::QuestionDot),
                b"??" => Some(TokenKind::NullCoalesce),
                b"==" => Some(TokenKind::EqEq),
                b"!=" => Some(TokenKind::NotEq),
                b"<=" => Some(TokenKind::LtEq),
                b">=" => Some(TokenKind::GtEq),
                b"+=" => Some(TokenKind::PlusEq),
                b"-=" => Some(TokenKind::MinusEq),
                b"~/" => Some(TokenKind::TildeSlash),
                b"&&" => Some(TokenKind::AmpAmp),
                b"||" => Some(TokenKind::PipePipe),
                _ => None,
            };
            if let Some(kind) = two_kind {
                advance(&mut i, &mut line, &mut col, 2);
                tokens
                    .push(Token { kind, span: Span::new(start_line, start_col, start_offset, 2) });
                continue;
            }
        }

        // Single-character punctuation
        let single_kind = match ch {
            b'(' => Some(TokenKind::LParen),
            b')' => Some(TokenKind::RParen),
            b'{' => Some(TokenKind::LBrace),
            b'}' => Some(TokenKind::RBrace),
            b'[' => Some(TokenKind::LBracket),
            b']' => Some(TokenKind::RBracket),
            b',' => Some(TokenKind::Comma),
            b':' => Some(TokenKind::Colon),
            b';' => Some(TokenKind::Semicolon),
            b'.' => Some(TokenKind::Dot),
            b'?' => Some(TokenKind::Question),
            b'=' => Some(TokenKind::Eq),
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'/' => Some(TokenKind::Slash),
            b'~' => Some(TokenKind::Tilde),
            b'%' => Some(TokenKind::Percent),
            b'!' => Some(TokenKind::Bang),
            _ => None,
        };
        if let Some(kind) = single_kind {
            advance(&mut i, &mut line, &mut col, 1);
            tokens.push(Token { kind, span: Span::new(start_line, start_col, start_offset, 1) });
        } else {
            let c = src[i..].chars().next().unwrap_or('?');
            advance(&mut i, &mut line, &mut col, c.len_utf8());
        }
    }

    tokens.push(Token { kind: TokenKind::Eof, span: Span::new(line, col, len, 0) });
    tokens
}
