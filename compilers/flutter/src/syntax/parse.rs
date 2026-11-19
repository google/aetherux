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

//! The parser behind [`super::DartCode::tree`]: statements and expressions by precedence
//! climbing, over the compiler's own tokens. It never fails: a token it cannot place becomes a
//! [`Kind::Raw`] node and parsing resumes after it, so the tree always covers the source.

use super::{Kind, Node, StrPart};
use crate::diag::DartDiagnosticSink;
use crate::lexer::{tokenize, Token, TokenKind as T};

/// Parses `src[range]` while keeping all node byte ranges in `src`'s coordinate space.
pub(super) fn parse_range(src: &str, range: std::ops::Range<usize>) -> Node {
    let slice = src.get(range.clone()).unwrap_or("");
    let mut sink = DartDiagnosticSink::new();
    let mut toks = tokenize(slice, "<code>", &mut sink);
    for t in &mut toks {
        t.span.offset += range.start;
    }
    parse_tokens(src, &toks, range)
}

/// Parses an existing token stream covering `range`.
pub(super) fn parse_tokens(src: &str, raw_toks: &[Token], range: std::ops::Range<usize>) -> Node {
    let mut end = raw_toks.len();
    while end > 0 && matches!(raw_toks[end - 1].kind, T::Eof) {
        end -= 1;
    }
    let toks = &raw_toks[..end];
    let mut p = P { src, t: toks, i: 0, close: matching(toks) };
    let children = p.items(toks.len());
    Node { range, kind: Kind::Group { tag: "code", children } }
}

struct P<'a> {
    src: &'a str,
    t: &'a [Token],
    i: usize,
    /// The matching bracket of every opening bracket.
    close: Vec<Option<usize>>,
}

fn matching(toks: &[Token]) -> Vec<Option<usize>> {
    let mut close = vec![None; toks.len()];
    let mut stack = Vec::new();
    for (j, t) in toks.iter().enumerate() {
        match t.kind {
            T::LParen | T::LBrace | T::LBracket => stack.push(j),
            T::RParen | T::RBrace | T::RBracket => {
                if let Some(o) = stack.pop() {
                    close[o] = Some(j);
                }
            }
            _ => {}
        }
    }
    close
}

const KEYWORD_STMTS: &[&str] =
    &["if", "for", "while", "do", "return", "break", "continue", "try", "switch", "yield"];

impl P<'_> {
    fn kind(&self, i: usize) -> Option<&T> {
        self.t.get(i).map(|t| &t.kind)
    }

    fn is(&self, i: usize, k: &T) -> bool {
        self.kind(i) == Some(k)
    }

    fn ident(&self, i: usize) -> Option<&str> {
        match self.kind(i) {
            Some(T::Ident(s)) => Some(s),
            _ => None,
        }
    }

    fn start(&self, i: usize) -> usize {
        self.t[i].span.offset
    }

    fn end_of(&self, i: usize) -> usize {
        self.t[i].span.offset + self.t[i].span.len
    }

    fn node(&self, first: usize, last: usize, kind: Kind) -> Node {
        Node { range: self.start(first)..self.end_of(last), kind }
    }

    /// The bracket matching the one at `open`.
    fn close_of(&self, open: usize) -> Option<usize> {
        self.close.get(open).copied().flatten()
    }

    /// One raw token, so parsing always advances.
    fn raw(&mut self) -> Node {
        let n = self.node(self.i, self.i, Kind::Raw);
        self.i += 1;
        n
    }

    // -----------------------------------------------------------------------
    // Statements
    // -----------------------------------------------------------------------

    /// Statements until `end` (exclusive).
    fn items(&mut self, end: usize) -> Vec<Node> {
        let mut out = Vec::new();
        while self.i < end {
            if matches!(self.kind(self.i), Some(T::Semicolon | T::Comma)) {
                self.i += 1;
                continue;
            }
            let before = self.i;
            out.push(self.stmt(end));
            if self.i == before {
                out.push(self.raw());
            }
        }
        out
    }

    fn stmt(&mut self, end: usize) -> Node {
        let first = self.i;
        if let Some(T::Annotation(name)) = self.kind(first) {
            let name = name.clone();
            self.i += 1;
            let args = if self.i < end && self.is(self.i, &T::LParen) {
                self.args(end).unwrap_or_default()
            } else {
                Vec::new()
            };
            let last = self.i - 1;
            return self.node(first, last, Kind::Annotation { name, args });
        }
        if let Some(kw @ ("import" | "export")) = self.ident(first) {
            if !matches!(self.kind(first + 1), Some(T::LParen | T::Dot | T::Eq)) {
                let tag = if kw == "export" { "export" } else { "import" };
                self.i += 1;
                let mut children = Vec::new();
                if let Some(T::StringLit(uri)) = self.kind(self.i).cloned() {
                    let parts = self.str_parts(self.i, self.i);
                    children.push(self.node(self.i, self.i, Kind::Str(uri, parts)));
                    self.i += 1;
                    while self.i < end
                        && !self.is(self.i, &T::Semicolon)
                        && !matches!(
                            self.ident(self.i),
                            Some("import" | "export" | "class" | "enum" | "const" | "final")
                        )
                        && !matches!(self.kind(self.i), Some(T::Annotation(_)))
                    {
                        self.i += 1;
                    }
                    if self.i < end && self.is(self.i, &T::Semicolon) {
                        children.push(self.node(self.i, self.i, Kind::Raw));
                        self.i += 1;
                    }
                }
                let last = self.i.saturating_sub(1).max(first);
                return self.node(first, last, Kind::Group { tag, children });
            }
        }
        if let Some(c) = self.class_decl(end) {
            return c;
        }
        if self.is(first, &T::LBrace) && !self.looks_like_map_literal(first, end) {
            return self.block(end);
        }
        if let Some(kw) = self.ident(first).filter(|k| KEYWORD_STMTS.contains(k)) {
            let kw = kw.to_string();
            return self.keyword_stmt(&kw, end);
        }
        if self.is_local_decl(first, end) {
            return self.local_decl(end);
        }
        if let Some(f) = self.local_function(end) {
            return f;
        }
        let Some(e) = self.expr(end) else { return self.raw() };
        if self.i < end && self.is(self.i, &T::Semicolon) {
            self.i += 1;
        }
        e
    }

    /// `{ ... }` at statement position (`{` followed by a statement, not `key: val`).
    fn looks_like_map_literal(&self, open: usize, end: usize) -> bool {
        if matches!(
            self.ident(open + 1),
            Some(
                "case"
                    | "default"
                    | "if"
                    | "for"
                    | "while"
                    | "do"
                    | "return"
                    | "switch"
                    | "try"
                    | "final"
                    | "var"
                    | "late"
                    | "break"
                    | "continue"
            )
        ) {
            return false;
        }
        if matches!(self.kind(open + 1), Some(T::StringLit(_) | T::IntLit(_)))
            && self.is(open + 2, &T::Colon)
        {
            return true;
        }
        let Some(close) = self.close_of(open).filter(|&c| c < end) else { return false };
        let mut depth = 0i32;
        let mut q_depth = 0i32;
        for j in open + 1..close {
            match self.kind(j) {
                Some(T::LParen | T::LBrace | T::LBracket) => depth += 1,
                Some(T::RParen | T::RBrace | T::RBracket) => depth -= 1,
                Some(T::Semicolon) if depth == 0 => return false,
                Some(T::Question) if depth == 0 => q_depth += 1,
                Some(T::Colon) if depth == 0 => {
                    if q_depth > 0 {
                        q_depth -= 1;
                    } else {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn block(&mut self, end: usize) -> Node {
        let open = self.i;
        let close = self.close_of(open).filter(|&c| c < end).unwrap_or(end - 1);
        self.i = open + 1;
        let stmts = self.items(close);
        self.i = close + 1;
        self.node(open, close, Kind::Block(stmts))
    }

    fn switch_block(&mut self, end: usize) -> Node {
        let open = self.i;
        let close = self.close_of(open).filter(|&c| c < end).unwrap_or(end - 1);
        let starts_with_case = matches!(self.ident(open + 1), Some("case" | "default"));
        let mut has_top_arrow = false;
        if !starts_with_case {
            let mut j = open + 1;
            while j < close {
                match self.kind(j) {
                    Some(T::LParen | T::LBrace | T::LBracket) => {
                        j = self.close_of(j).unwrap_or(j) + 1;
                        continue;
                    }
                    Some(T::Arrow) => {
                        has_top_arrow = true;
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        if !has_top_arrow {
            return self.block(end);
        }
        self.i = open + 1;
        let mut arms = Vec::new();
        while self.i < close {
            if self.is(self.i, &T::Comma) {
                self.i += 1;
                continue;
            }
            let arm_first = self.i;
            let mut arrow_at = None;
            let mut j = self.i;
            while j < close {
                match self.kind(j) {
                    Some(T::LParen | T::LBrace | T::LBracket) => {
                        j = self.close_of(j).unwrap_or(j) + 1;
                        continue;
                    }
                    Some(T::Arrow) => {
                        arrow_at = Some(j);
                        break;
                    }
                    Some(T::Comma) => break,
                    _ => {}
                }
                j += 1;
            }
            let Some(arrow_idx) = arrow_at else {
                arms.push(self.stmt(close));
                continue;
            };
            let pat = self.expr_until(arrow_idx, false).unwrap_or_else(|| self.raw());
            self.i = arrow_idx + 1;
            let val = self.expr_until(close, true).unwrap_or_else(|| self.raw());
            let arm_last = self.i.saturating_sub(1).max(arm_first);
            arms.push(self.node(
                arm_first,
                arm_last,
                Kind::Group { tag: "switch_arm", children: vec![pat, val] },
            ));
        }
        self.i = close + 1;
        self.node(open, close, Kind::Block(arms))
    }

    /// `( ... )` right at `self.i`: its contents parsed as statements (a condition or a `for`
    /// header).
    fn parens(&mut self, end: usize) -> Vec<Node> {
        if !self.is(self.i, &T::LParen) {
            return Vec::new();
        }
        let open = self.i;
        let close = self.close_of(open).filter(|&c| c < end).unwrap_or(end - 1);
        self.i = open + 1;
        let inner = self.items(close);
        self.i = close + 1;
        inner
    }

    /// `( ... )` right at `self.i` wrapped as a single `"paren"` group node.
    fn paren_group(&mut self, end: usize) -> Option<Node> {
        if !self.is(self.i, &T::LParen) {
            return None;
        }
        let open = self.i;
        let close = self.close_of(open).filter(|&c| c < end).unwrap_or(end - 1);
        self.i = open + 1;
        let inner = self.items(close);
        self.i = close + 1;
        Some(self.node(open, close, Kind::Group { tag: "paren", children: inner }))
    }

    fn keyword_stmt(&mut self, kw: &str, end: usize) -> Node {
        let first = self.i;
        self.i += 1;
        let mut children = Vec::new();
        let tag = match kw {
            "if" => {
                children.extend(self.parens(end));
                if self.i < end {
                    children.push(self.stmt(end));
                }
                if self.ident(self.i) == Some("else") {
                    self.i += 1;
                    if self.i < end {
                        children.push(self.stmt(end));
                    }
                }
                "if"
            }
            "for" => {
                if let Some(h) = self.paren_group(end) {
                    children.push(h);
                }
                if self.i < end {
                    children.push(self.stmt(end));
                }
                "for"
            }
            "while" => {
                children.extend(self.parens(end));
                if self.i < end {
                    children.push(self.stmt(end));
                }
                "while"
            }
            "do" => {
                if self.i < end {
                    children.push(self.stmt(end));
                }
                if self.ident(self.i) == Some("while") {
                    self.i += 1;
                    children.extend(self.parens(end));
                }
                "do"
            }
            "try" => {
                while self.i < end {
                    match self.kind(self.i) {
                        Some(T::LBrace) => children.push(self.block(end)),
                        Some(T::Ident(k)) if matches!(k.as_str(), "catch" | "on" | "finally") => {
                            self.i += 1;
                        }
                        Some(T::Ident(_)) | Some(T::Dot) => self.i += 1,
                        Some(T::LParen) => children.extend(self.parens(end)),
                        _ => break,
                    }
                }
                "try"
            }
            "switch" => {
                children.extend(self.parens(end));
                if self.is(self.i, &T::LBrace) {
                    children.push(self.switch_block(end));
                }
                "switch"
            }
            _ => {
                // `return e;`, `break;`, `continue;`, `yield e;`
                if self.i < end && !self.is(self.i, &T::Semicolon) {
                    if let Some(e) = self.expr_until(end, false) {
                        children.push(e);
                    }
                }
                match kw {
                    "return" => "return",
                    "yield" => "yield",
                    _ => "jump",
                }
            }
        };
        if self.i < end && self.is(self.i, &T::Semicolon) {
            self.i += 1;
        }
        let last = self.i.saturating_sub(1).max(first);
        self.node(first, last, Kind::Group { tag, children })
    }

    /// The type at `i` (`Foo`, `Foo<Bar>`, `Foo?`, `a.Foo`): the index just past it.
    fn skip_type(&self, mut i: usize, end: usize) -> Option<usize> {
        let first_id = self.ident(i)?;
        if KEYWORD_STMTS.contains(&first_id)
            || matches!(
                first_id,
                "await"
                    | "throw"
                    | "else"
                    | "case"
                    | "default"
                    | "in"
                    | "of"
                    | "is"
                    | "as"
                    | "new"
                    | "const"
                    | "final"
                    | "var"
                    | "late"
                    | "function"
                    | "typeof"
                    | "delete"
            )
        {
            return None;
        }
        i += 1;
        while self.is(i, &T::Dot) && self.ident(i + 1).is_some() {
            i += 2;
        }
        if self.is(i, &T::Lt) {
            let mut depth = 0;
            while i < end {
                match self.kind(i)? {
                    T::Lt => depth += 1,
                    T::Gt => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    T::Ident(_) | T::Comma | T::Dot | T::Question | T::LParen | T::RParen => {}
                    _ => return None,
                }
                i += 1;
            }
        }
        if self.is(i, &T::Question) {
            i += 1;
        }
        if self.ident(i) == Some("Function") && self.is(i + 1, &T::LParen) {
            let close = self.close_of(i + 1).filter(|&c| c < end)?;
            i = close + 1;
            if self.is(i, &T::Question) {
                i += 1;
            }
        }
        Some(i)
    }

    fn skip_type_param_list(&self, mut i: usize, end: usize) -> Option<usize> {
        if !self.is(i, &T::Lt) {
            return None;
        }
        let mut depth = 0;
        while i < end {
            match self.kind(i)? {
                T::Lt => depth += 1,
                T::Gt => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                T::Ident(_) | T::Comma | T::Dot | T::Question => {}
                _ => return None,
            }
            i += 1;
        }
        None
    }

    /// `final x = e;`, `var x;`, `int x = 0, y = 1;`, `late String s;`.
    fn is_local_decl(&self, i: usize, end: usize) -> bool {
        let mut i = i;
        while matches!(self.ident(i), Some("static" | "external" | "covariant"))
            && self.ident(i + 1).is_some()
        {
            i += 1;
        }
        if matches!(self.ident(i), Some("final" | "var" | "let" | "late" | "const"))
            && self.ident(i + 1).is_some()
        {
            if self.ident(i) == Some("const") {
                if matches!(self.kind(i + 2), Some(T::Eq | T::Semicolon | T::Comma))
                    || self.ident(i + 2) == Some("in")
                {
                    return true;
                }
                let Some(after) = self.skip_type(i + 1, end) else { return false };
                return self.ident(after).is_some_and(|id| id != "in")
                    && (matches!(self.kind(after + 1), Some(T::Eq | T::Semicolon | T::Comma))
                        || self.ident(after + 1) == Some("in"));
            }
            return true;
        }
        let Some(after) = self.skip_type(i, end) else { return false };
        self.ident(after).is_some_and(|id| id != "in")
            && (matches!(self.kind(after + 1), Some(T::Eq | T::Semicolon | T::Comma))
                || self.ident(after + 1) == Some("in"))
    }

    fn local_decl(&mut self, end: usize) -> Node {
        let first = self.i;
        let mut vars = Vec::new();
        while matches!(
            self.ident(self.i),
            Some("static" | "external" | "covariant" | "final" | "var" | "let" | "late" | "const")
        ) {
            self.i += 1;
        }
        if let Some(after) = self.skip_type(self.i, end) {
            if self.ident(after).is_some_and(|id| id != "in") {
                self.i = after;
            }
        }
        while self.i < end {
            let Some(name) = self.ident(self.i).map(str::to_string) else { break };
            let at = self.i;
            self.i += 1;
            let mut init = None;
            if self.is(self.i, &T::Eq) {
                self.i += 1;
                init = self.expr_until(end, true).map(Box::new);
            }
            let last = self.i - 1;
            let name_range = self.start(at)..self.end_of(at);
            vars.push(self.node(at, last, Kind::Variable { name, name_range, init }));
            if self.is(self.i, &T::Comma) {
                self.i += 1;
                continue;
            }
            break;
        }
        if self.i < end && self.is(self.i, &T::Semicolon) {
            self.i += 1;
        }
        let last = self.i.saturating_sub(1).max(first);
        self.node(first, last, Kind::VarDecl(vars))
    }

    /// `[abstract] class Name ... { members }` (also `mixin`, `extension`, `enum`).
    fn class_decl(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let mut k = first;
        while matches!(self.ident(k), Some("abstract" | "base" | "final" | "sealed" | "interface"))
        {
            k += 1;
        }
        let kw = self.ident(k)?;
        if !matches!(kw, "class" | "mixin" | "extension" | "enum") {
            return None;
        }
        let name = self.ident(k + 1).unwrap_or("").to_string();
        let Some(open) = (k + 1..end).find(|&j| self.is(j, &T::LBrace)) else {
            if kw == "class" {
                while self.i < end && !self.is(self.i, &T::Semicolon) {
                    self.i += 1;
                }
                if self.i < end && self.is(self.i, &T::Semicolon) {
                    self.i += 1;
                }
                let last = self.i.saturating_sub(1).max(first);
                let body = self.node(first, last, Kind::Raw);
                return Some(self.node(first, last, Kind::Class { name, body: Box::new(body) }));
            }
            return None;
        };
        self.i = open;
        let body = self.block(end);
        let last = self.i - 1;
        Some(self.node(first, last, Kind::Class { name, body: Box::new(body) }))
    }

    /// `void helper(int a) { ... }` / `int twice(int x) => x * 2;` inside a body.
    fn local_function(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let mut start = first;
        while matches!(self.ident(start), Some("static" | "external")) {
            start += 1;
        }
        // `Type get name => ...` / `get name { ... }`: a getter has no parameter list.
        let after_type = self.skip_type(start, end).unwrap_or(start);
        let getter_at = if self.ident(after_type) == Some("get") {
            Some(after_type)
        } else if self.ident(start) == Some("get") {
            Some(start)
        } else {
            None
        };
        let (name, params, body_at) = if let Some(g) = getter_at {
            let name = g + 1;
            self.ident(name)?;
            (name, self.end_of(name)..self.end_of(name), name + 1)
        } else {
            let fn_lparen = |idx: usize| -> Option<usize> {
                self.ident(idx)?;
                if self.is(idx + 1, &T::LParen) {
                    Some(idx + 1)
                } else {
                    self.skip_type_param_list(idx + 1, end).filter(|&p| self.is(p, &T::LParen))
                }
            };
            let (name, lparen) = if let Some(lp) = fn_lparen(after_type) {
                (after_type, lp)
            } else if let Some(lp) = fn_lparen(start) {
                // `name(...) {` with no return type.
                (start, lp)
            } else {
                return None;
            };
            let pclose = self.close_of(lparen)?;
            (name, self.start(lparen)..self.end_of(pclose), pclose + 1)
        };
        let mut body_at = body_at;
        if matches!(self.ident(body_at), Some("async" | "sync")) {
            body_at += 1;
            if self.is(body_at, &T::Star) {
                body_at += 1;
            }
        }
        if !(self.is(body_at, &T::LBrace) || self.is(body_at, &T::Arrow)) || body_at >= end {
            return None;
        }
        self.i = body_at;
        let body = if self.is(body_at, &T::LBrace) {
            self.block(end)
        } else {
            self.i += 1;
            let e = self.expr_until(end, false)?;
            if self.i < end && self.is(self.i, &T::Semicolon) {
                self.i += 1;
            }
            e
        };
        let last = self.i.saturating_sub(1).max(first);
        let fname = self.ident(name).unwrap_or("").to_string();
        Some(self.node(
            first,
            last,
            Kind::Function {
                name: fname,
                params,
                body: Box::new(body),
                getter: getter_at.is_some(),
            },
        ))
    }

    // -----------------------------------------------------------------------
    // Expressions
    // -----------------------------------------------------------------------

    /// Parses an expression up to `end`, `;`, or (if `stop_comma` is true) `,`, grouping any
    /// trailing tokens that follow an unmodeled operator so the returned node spans the full slice.
    fn expr_until(&mut self, end: usize, stop_comma: bool) -> Option<Node> {
        let at_stop = |s: &Self, idx: usize| {
            idx >= end || s.is(idx, &T::Semicolon) || (stop_comma && s.is(idx, &T::Comma))
        };
        let first_node = self.expr(end)?;
        if at_stop(self, self.i) {
            return Some(first_node);
        }
        let start = first_node.range.start;
        let mut children = vec![first_node];
        while !at_stop(self, self.i) {
            let before = self.i;
            match self.expr(end) {
                Some(n) => children.push(n),
                None => children.push(self.raw()),
            }
            if self.i == before {
                children.push(self.raw());
            }
        }
        let end_off = self.end_of(self.i - 1);
        Some(Node { range: start..end_off, kind: Kind::Group { tag: "expr", children } })
    }

    fn expr(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let lhs = self.conditional(end)?;
        let lhs = self.cascades(lhs, end);
        if self.i < end {
            let assign_step = match self.kind(self.i) {
                Some(T::Eq | T::PlusEq | T::MinusEq) => Some(1),
                // `??=`, `*=`, `/=`, `%=`, `~/=`
                Some(T::NullCoalesce | T::Star | T::Slash | T::Percent | T::TildeSlash)
                    if self.is(self.i + 1, &T::Eq) =>
                {
                    Some(2)
                }
                _ => None,
            };
            if let Some(step) = assign_step {
                self.i += step;
                let rhs = self.expr(end)?;
                let last = self.i - 1;
                return Some(self.node(
                    first,
                    last,
                    Kind::Group { tag: "assign", children: vec![lhs, rhs] },
                ));
            }
        }
        Some(lhs)
    }

    /// `target..a()..b = c`.
    fn cascades(&mut self, target: Node, end: usize) -> Node {
        if !(self.i < end && self.is(self.i, &T::Cascade)) {
            return target;
        }
        let start = target.range.start;
        let mut children = vec![target];
        while self.i < end && self.is(self.i, &T::Cascade) {
            self.i += 1;
            if self.ident(self.i).is_none() {
                break;
            }
            let Some(mut section) = self.postfix_from_ident(end) else { break };
            if self.i < end && self.is(self.i, &T::Eq) {
                self.i += 1;
                if let Some(v) = self.conditional(end) {
                    let r = section.range.start..v.range.end;
                    section = Node {
                        range: r,
                        kind: Kind::Group { tag: "assign", children: vec![section, v] },
                    };
                }
            }
            children.push(section);
        }
        let last = self.i - 1;
        Node { range: start..self.end_of(last), kind: Kind::Group { tag: "cascade", children } }
    }

    fn conditional(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let cond = self.binary(0, end)?;
        if self.i < end && self.is(self.i, &T::Question) {
            self.i += 1;
            let then = self.expr(end)?;
            if !(self.i < end && self.is(self.i, &T::Colon)) {
                return Some(cond);
            }
            self.i += 1;
            let els = self.expr(end)?;
            let last = self.i - 1;
            return Some(self.node(
                first,
                last,
                Kind::Ternary { cond: Box::new(cond), then: Box::new(then), els: Box::new(els) },
            ));
        }
        Some(cond)
    }

    fn binary_prec(&self, i: usize) -> Option<u8> {
        Some(match self.kind(i)? {
            T::NullCoalesce if !self.is(i + 1, &T::Eq) => 1,
            T::PipePipe => 2,
            T::AmpAmp => 3,
            T::EqEq | T::NotEq => 4,
            T::Lt | T::LtEq | T::Gt | T::GtEq => 5,
            T::Ident(k) if k == "is" || k == "as" => 5,
            T::Plus | T::Minus => 6,
            T::Star | T::Slash | T::TildeSlash | T::Percent if !self.is(i + 1, &T::Eq) => 7,
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8, end: usize) -> Option<Node> {
        let first = self.i;
        let mut lhs = self.unary(end)?;
        while self.i < end {
            let Some(prec) = self.binary_prec(self.i) else { break };
            if prec < min {
                break;
            }
            let type_test = matches!(self.ident(self.i), Some("is" | "as"));
            // `<<` / `>>` are two adjacent `<` / `>` tokens.
            let shift = matches!(self.kind(self.i), Some(T::Lt | T::Gt))
                && self.i + 1 < end
                && self.kind(self.i + 1) == self.kind(self.i)
                && self.end_of(self.i) == self.start(self.i + 1);
            self.i += if shift { 2 } else { 1 };
            let rhs = if type_test {
                if self.is(self.i, &T::Bang) {
                    self.i += 1;
                }
                let t0 = self.i;
                match self.skip_type(t0, end) {
                    Some(after) if after > t0 => {
                        self.i = after;
                        self.node(t0, after - 1, Kind::Raw)
                    }
                    _ => break,
                }
            } else {
                match self.binary(prec + 1, end) {
                    Some(r) => r,
                    None => break,
                }
            };
            let last = self.i - 1;
            lhs = self.node(first, last, Kind::Group { tag: "binary", children: vec![lhs, rhs] });
        }
        Some(lhs)
    }

    fn unary(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        if first + 1 < end && self.end_of(first) == self.start(first + 1) {
            let inc_dec = match (self.kind(first), self.kind(first + 1)) {
                (Some(T::Plus), Some(T::Plus)) => Some("++"),
                (Some(T::Minus), Some(T::Minus)) => Some("--"),
                _ => None,
            };
            if let Some(op) = inc_dec {
                self.i += 2;
                let operand = self.unary(end)?;
                let last = self.i - 1;
                return Some(self.node(
                    first,
                    last,
                    Kind::Prefix { op: op.to_string(), operand: Box::new(operand) },
                ));
            }
        }
        let op = match self.kind(first)? {
            T::Bang => Some("!"),
            T::Minus => Some("-"),
            T::Tilde => Some("~"),
            T::Spread => Some("..."),
            T::NullSafeSpread => Some("...?"),
            T::Ident(k) if matches!(k.as_str(), "await" | "throw" | "const" | "new") => {
                // `const` / `new` only prefix a constructor or a literal.
                Some(match k.as_str() {
                    "await" => "await",
                    "throw" => "throw",
                    "const" => "const",
                    _ => "new",
                })
            }
            _ => None,
        };
        if let Some(op) = op {
            self.i += 1;
            if self.i >= end {
                self.i = first;
                return None;
            }
            if op == "const" || op == "new" {
                // `const` / `new` apply to the creation expression (`const A.b<T>(...)`, a
                // literal); later selectors apply to the created object.
                let operand = self.creation(end)?;
                let last = self.i - 1;
                let created = self.node(
                    first,
                    last,
                    Kind::Prefix { op: op.to_string(), operand: Box::new(operand) },
                );
                return Some(self.selectors(created, first, end));
            }
            let operand = self.unary(end)?;
            let last = self.i - 1;
            return Some(self.node(
                first,
                last,
                Kind::Prefix { op: op.to_string(), operand: Box::new(operand) },
            ));
        }
        self.postfix(end)
    }

    /// `A`, `A.b`, `A<T>`, then one argument list: what a `const` / `new` creates.
    fn creation(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let mut e = self.primary(end)?;
        if matches!(e.kind, Kind::Ident(_)) {
            if self.i < end && self.is(self.i, &T::Dot) {
                if let Some(name) = self.ident(self.i + 1).map(str::to_string) {
                    self.i += 2;
                    let last = self.i - 1;
                    e = self.node(
                        first,
                        last,
                        Kind::Member { target: Box::new(e), name, null_safe: false },
                    );
                    self.skip_type_args(end);
                }
            }
            if self.i < end && self.is(self.i, &T::LParen) {
                let args = self.args(end)?;
                let last = self.i - 1;
                e = self.node(first, last, Kind::Call { callee: Box::new(e), args });
            }
        }
        Some(e)
    }

    /// `name` (+ type arguments) followed by selectors: the start of a cascade section.
    fn postfix_from_ident(&mut self, end: usize) -> Option<Node> {
        self.postfix(end)
    }

    fn postfix(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        let e = self.primary(end)?;
        Some(self.selectors(e, first, end))
    }

    /// `.name`, `?.name`, `(args)`, `[index]`, and `!` after `e` (which starts at `first`).
    fn selectors(&mut self, mut e: Node, first: usize, end: usize) -> Node {
        if matches!(e.ident(), Some("in" | "final" | "var")) {
            return e;
        }
        loop {
            if self.i >= end {
                break;
            }
            match self.kind(self.i) {
                Some(T::QuestionDot) if self.is(self.i + 1, &T::LParen) => {
                    self.i += 1;
                    let Some(args) = self.args(end) else { break };
                    let last = self.i - 1;
                    e = self.node(first, last, Kind::Call { callee: Box::new(e), args });
                }
                // `a?[k]` is a null-aware index only when `?` touches `[` and the `]` is not followed
                // by the `:` of a conditional: `c ? [x] : [y]` is a conditional between lists.
                Some(T::Question | T::QuestionDot)
                    if self.is(self.i + 1, &T::LBracket)
                        && self.end_of(self.i) == self.start(self.i + 1)
                        && !self
                            .close_of(self.i + 1)
                            .is_some_and(|c| c + 1 < end && self.is(c + 1, &T::Colon)) =>
                {
                    let open = self.i + 1;
                    let Some(close) = self.close_of(open).filter(|&c| c < end) else { break };
                    self.i = open + 1;
                    let mut children = vec![e];
                    children.extend(self.items(close));
                    self.i = close + 1;
                    e = self.node(first, close, Kind::Group { tag: "index", children });
                }
                Some(T::Dot | T::QuestionDot) => {
                    let null_safe = self.is(self.i, &T::QuestionDot);
                    let Some(name) = self.ident(self.i + 1).map(str::to_string) else { break };
                    self.i += 2;
                    let last = self.i - 1;
                    e = self.node(
                        first,
                        last,
                        Kind::Member { target: Box::new(e), name, null_safe },
                    );
                    self.skip_type_args(end);
                }
                Some(T::LParen) => {
                    let Some(args) = self.args(end) else { break };
                    let last = self.i - 1;
                    e = self.node(first, last, Kind::Call { callee: Box::new(e), args });
                }
                Some(T::LBracket) => {
                    let open = self.i;
                    let Some(close) = self.close_of(open).filter(|&c| c < end) else { break };
                    self.i = open + 1;
                    let mut children = vec![e];
                    children.extend(self.items(close));
                    self.i = close + 1;
                    e = self.node(first, close, Kind::Group { tag: "index", children });
                }
                Some(T::Bang) => {
                    // Null assertion `x!` (a following `=` would be `!=`, lexed as NotEq).
                    self.i += 1;
                    let last = self.i - 1;
                    e = self.node(first, last, Kind::Group { tag: "assert", children: vec![e] });
                }
                Some(T::Plus)
                    if self.i + 1 < end
                        && self.is(self.i + 1, &T::Plus)
                        && self.end_of(self.i) == self.start(self.i + 1) =>
                {
                    self.i += 2;
                    let last = self.i - 1;
                    e = self.node(first, last, Kind::Group { tag: "postfix", children: vec![e] });
                }
                Some(T::Minus)
                    if self.i + 1 < end
                        && self.is(self.i + 1, &T::Minus)
                        && self.end_of(self.i) == self.start(self.i + 1) =>
                {
                    self.i += 2;
                    let last = self.i - 1;
                    e = self.node(first, last, Kind::Group { tag: "postfix", children: vec![e] });
                }
                Some(T::Ident(k)) if k == "++" || k == "--" => {
                    self.i += 1;
                }
                _ => break,
            }
        }
        e
    }

    /// Skips `<T, U>` before a call: `foo<int>(...)`, `List<String>.from(...)`.
    fn skip_type_args(&mut self, end: usize) {
        if !self.is(self.i, &T::Lt) {
            return;
        }
        let mut depth = 0;
        let mut j = self.i;
        while j < end {
            match self.kind(j) {
                Some(T::Lt) => depth += 1,
                Some(T::Gt) => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Some(T::Ident(_) | T::Comma | T::Dot | T::Question) => {}
                _ => return,
            }
            j += 1;
        }
        if depth == 0
            && matches!(self.kind(j + 1), Some(T::LParen | T::Dot | T::LBracket | T::LBrace))
        {
            self.i = j + 1;
        }
    }

    /// `( args )` at `self.i`.
    fn args(&mut self, end: usize) -> Option<Vec<Node>> {
        let open = self.i;
        let close = self.close_of(open).filter(|&c| c < end)?;
        self.i = open + 1;
        let mut args = Vec::new();
        while self.i < close {
            if self.is(self.i, &T::Comma) {
                self.i += 1;
                continue;
            }
            let before = self.i;
            if let (Some(name), true) = (self.ident(self.i), self.is(self.i + 1, &T::Colon)) {
                let name = name.to_string();
                let a0 = self.i;
                self.i += 2;
                match self.expr_until(close, true) {
                    Some(v) => {
                        let last = self.i - 1;
                        args.push(self.node(a0, last, Kind::Named { name, value: Box::new(v) }));
                    }
                    None => args.push(self.raw()),
                }
            } else {
                match self.expr_until(close, true) {
                    Some(v) => args.push(v),
                    None => args.push(self.raw()),
                }
            }
            if self.i == before {
                args.push(self.raw());
            }
        }
        self.i = close + 1;
        Some(args)
    }

    /// Whether the `(` at `open` starts a closure: its `)` is followed by `=>` or `{`
    /// (optionally after `async`).
    fn is_closure(&self, open: usize, end: usize) -> Option<(usize, usize)> {
        let close = self.close_of(open).filter(|&c| c < end)?;
        let mut body = close + 1;
        if matches!(self.ident(body), Some("async" | "sync")) {
            body += 1;
            if self.is(body, &T::Star) {
                body += 1;
            }
        }
        (self.is(body, &T::Arrow) || self.is(body, &T::LBrace)).then_some((close, body))
    }

    fn primary(&mut self, end: usize) -> Option<Node> {
        let first = self.i;
        if first >= end {
            return None;
        }
        match self.kind(first)?.clone() {
            T::Ident(name) => {
                // Dart 3 switch expression: `switch (v) { pattern => expr, ... }`
                if name == "switch" && self.is(first + 1, &T::LParen) {
                    self.i += 1;
                    let mut children = self.parens(end);
                    if self.i < end && self.is(self.i, &T::LBrace) {
                        children.push(self.switch_block(end));
                    }
                    let last = self.i.saturating_sub(1).max(first);
                    return Some(self.node(first, last, Kind::Group { tag: "switch", children }));
                }
                if KEYWORD_STMTS.contains(&name.as_str()) && name != "if" && name != "for" {
                    return None;
                }
                if name == "if" || name == "for" {
                    return self.collection_control(&name, end);
                }
                // Single-parameter closure without parentheses: `x => expr`
                if first + 1 < end && self.is(first + 1, &T::Arrow) {
                    self.i = first + 2;
                    let body = self.expr(end)?;
                    let last = self.i - 1;
                    let params = self.start(first)..self.end_of(first);
                    return Some(self.node(
                        first,
                        last,
                        Kind::Closure { params, body: Box::new(body) },
                    ));
                }
                // A generic closure `<T>(x) => ...` is rare; type arguments before a call are
                // skipped by `postfix`.
                self.i += 1;
                let kind = match name.as_str() {
                    "true" | "false" | "null" => Kind::Lit,
                    _ => Kind::Ident(name),
                };
                let n = self.node(first, first, kind);
                self.skip_type_args(end);
                Some(n)
            }
            T::StringLit(v) => {
                let mut value = v;
                self.i += 1;
                while let Some(T::StringLit(more)) = self.kind(self.i) {
                    if self.i >= end {
                        break;
                    }
                    value.push_str(more);
                    self.i += 1;
                }
                let last = self.i - 1;
                let parts = self.str_parts(first, last);
                Some(self.node(first, last, Kind::Str(value, parts)))
            }
            T::IntLit(_) | T::FloatLit(_) => {
                self.i += 1;
                Some(self.node(first, first, Kind::Lit))
            }
            T::Dot
                if first + 1 < end
                    && matches!(self.kind(first + 1), Some(T::IntLit(_)))
                    && self.end_of(first) == self.start(first + 1) =>
            {
                self.i = first + 2;
                Some(self.node(first, first + 1, Kind::Lit))
            }
            T::LParen => {
                if let Some((close, body_at)) = self.is_closure(first, end) {
                    self.i = body_at;
                    let body = if self.is(body_at, &T::Arrow) {
                        self.i += 1;
                        self.expr(end)?
                    } else {
                        self.block(end)
                    };
                    let last = self.i - 1;
                    let params = self.start(first)..self.end_of(close);
                    return Some(self.node(
                        first,
                        last,
                        Kind::Closure { params, body: Box::new(body) },
                    ));
                }
                let close = self.close_of(first).filter(|&c| c < end)?;
                self.i = first + 1;
                let inner = self.items(close);
                self.i = close + 1;
                Some(self.node(first, close, Kind::Group { tag: "paren", children: inner }))
            }
            T::LBracket => {
                let close = self.close_of(first).filter(|&c| c < end)?;
                self.i = first + 1;
                let mut items = Vec::new();
                while self.i < close {
                    if self.is(self.i, &T::Comma) {
                        self.i += 1;
                        continue;
                    }
                    let before = self.i;
                    match self.expr_until(close, true) {
                        Some(e) => items.push(e),
                        None => items.push(self.raw()),
                    }
                    if self.i == before {
                        items.push(self.raw());
                    }
                }
                self.i = close + 1;
                Some(self.node(first, close, Kind::List(items)))
            }
            T::LBrace => {
                let close = self.close_of(first).filter(|&c| c < end)?;
                self.i = first + 1;
                let mut children = Vec::new();
                while self.i < close {
                    if self.is(self.i, &T::Comma) {
                        self.i += 1;
                        continue;
                    }
                    let before = self.i;
                    if let Some(k) = self.expr(close) {
                        children.push(k);
                    }
                    if self.i < close && self.is(self.i, &T::Colon) {
                        self.i += 1;
                        if let Some(v) = self.expr(close) {
                            children.push(v);
                        }
                    }
                    if self.i == before {
                        children.push(self.raw());
                    }
                }
                self.i = close + 1;
                Some(self.node(first, close, Kind::Group { tag: "map", children }))
            }
            T::Lt => {
                // `<T>[...]` / `<K, V>{...}`
                let mut j = first;
                let mut depth = 0;
                while j < end {
                    match self.kind(j)? {
                        T::Lt => depth += 1,
                        T::Gt => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                if !matches!(self.kind(j + 1), Some(T::LBracket | T::LBrace)) {
                    return None;
                }
                self.i = j + 1;
                let mut lit = self.primary(end)?;
                lit.range.start = self.start(first);
                Some(lit)
            }
            _ => None,
        }
    }

    /// Collection `if (c) e [else e]` / `for (...) e` inside a list literal.
    fn collection_control(&mut self, kw: &str, end: usize) -> Option<Node> {
        let first = self.i;
        self.i += 1;
        let mut children = Vec::new();
        if kw == "for" {
            if let Some(hdr) = self.paren_group(end) {
                children.push(hdr);
            }
        } else {
            children.extend(self.parens(end));
        }
        if self.i < end {
            children.push(self.expr(end)?);
        }
        if kw == "if" && self.ident(self.i) == Some("else") {
            self.i += 1;
            if self.i < end {
                children.push(self.expr(end)?);
            }
        }
        let last = self.i - 1;
        Some(self.node(
            first,
            last,
            Kind::Group { tag: if kw == "if" { "if" } else { "for" }, children },
        ))
    }

    /// Extracts literal text and interpolated expression [`Node`]s (`$ident` and `${expr}`)
    /// across the string literal tokens `first..=last`.
    fn str_parts(&self, first: usize, last: usize) -> Vec<StrPart> {
        if self.src.is_empty() {
            return Vec::new();
        }
        let mut parts = Vec::new();
        let mut text_buf = String::new();
        let bytes = self.src.as_bytes();

        for tok_i in first..=last {
            let tok_start = self.start(tok_i).min(bytes.len());
            let tok_end = self.end_of(tok_i).min(bytes.len());
            if tok_start >= tok_end {
                continue;
            }
            let tok_raw = &self.src[tok_start..tok_end];
            if (tok_raw.starts_with("r'") || tok_raw.starts_with("r\"")) && tok_raw.len() >= 2 {
                let q = tok_raw.as_bytes()[1];
                let inner_end = if tok_raw.len() >= 3 && tok_raw.as_bytes()[tok_raw.len() - 1] == q
                {
                    tok_end - 1
                } else {
                    tok_end
                };
                let raw_inner = &self.src[tok_start + 2..inner_end];
                text_buf.push_str(&raw_inner.replace('\\', "\\\\").replace('$', "\\$"));
                continue;
            }
            let is_backtick = tok_raw.starts_with('`');
            let is_triple =
                (tok_raw.starts_with("'''") || tok_raw.starts_with("\"\"\"")) && tok_raw.len() >= 3;
            let delim_len = if is_triple { 3 } else { 1 };
            let inner_start = (tok_start + delim_len).min(tok_end);
            let inner_end = if tok_raw.len() >= delim_len * 2
                && tok_raw[delim_len..].ends_with(&tok_raw[..delim_len])
            {
                tok_end - delim_len
            } else {
                tok_end
            };

            let mut p = inner_start;
            while p < inner_end {
                let b = bytes[p];
                if b == b'\\' && p + 1 < inner_end {
                    let next_ch = self.src[p + 1..inner_end].chars().next().unwrap_or(' ');
                    text_buf.push('\\');
                    text_buf.push(next_ch);
                    p += 1 + next_ch.len_utf8();
                    continue;
                }
                if b == b'$' && p + 1 < inner_end {
                    if bytes[p + 1] == b'{' {
                        if !text_buf.is_empty() {
                            parts.push(StrPart::Text(std::mem::take(&mut text_buf)));
                        }
                        let expr_start = p + 2;
                        let expr_end = find_interp_close_brace(self.src, expr_start, inner_end);
                        let parsed = parse_range(self.src, expr_start..expr_end);
                        let expr_node = match parsed.kind {
                            Kind::Group { tag: "code", mut children } if children.len() == 1 => {
                                children.pop().unwrap()
                            }
                            kind => Node { range: parsed.range, kind },
                        };
                        parts.push(StrPart::Expr(expr_node));
                        p = (expr_end + 1).min(inner_end);
                        continue;
                    } else if !is_backtick
                        && (bytes[p + 1].is_ascii_alphabetic() || bytes[p + 1] == b'_')
                    {
                        if !text_buf.is_empty() {
                            parts.push(StrPart::Text(std::mem::take(&mut text_buf)));
                        }
                        let id_start = p + 1;
                        let mut j = id_start;
                        while j < inner_end
                            && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_')
                        {
                            j += 1;
                        }
                        let ident_name = self.src[id_start..j].to_string();
                        parts.push(StrPart::Expr(Node {
                            range: id_start..j,
                            kind: Kind::Ident(ident_name),
                        }));
                        p = j;
                        continue;
                    }
                }
                let ch = self.src[p..inner_end].chars().next().unwrap_or(' ');
                text_buf.push(ch);
                p += ch.len_utf8();
            }
        }
        if !text_buf.is_empty() {
            parts.push(StrPart::Text(text_buf));
        }
        parts
    }
}

fn find_interp_close_brace(src: &str, expr_start: usize, max_end: usize) -> usize {
    let bytes = src.as_bytes();
    let mut depth = 1usize;
    let mut i = expr_start;
    let mut in_quote: Option<u8> = None;
    while i < max_end {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < max_end {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => in_quote = Some(b),
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    max_end
}
