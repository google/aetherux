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

//! Recursive-descent Swift & SwiftUI `@ViewBuilder` parser producing a typed
//! [`SwiftFile`] AST.
//!
//! Supports `import`, `@Attribute` / property wrappers (`@State`, `@Binding`,
//! `@AppStorage`, `@SceneStorage`, `@Environment`, `@Screen`, `@McpApp`,
//! `@ViewBuilder`), `struct Name: View`, model `struct` / `enum` / `extension`
//! declarations, computed properties (`var body: some View { ... }`), `func` &
//! `init` declarations with external/internal parameter labels, `@ViewBuilder`
//! control flow (`if` / `else if` / `else`, `if let`, `guard let`, `switch`,
//! `ForEach`), multiple trailing closures (`Button { ... } label: { ... }`),
//! leading-dot member expressions (`.leading`, `.system(size: 14, weight: .bold)`),
//! `$binding` projections, `$0` shorthand closure parameters, key-paths
//! (`\.id`, `\.colorScheme`), and multi-line postfix `.modifier(...)` chains.

use crate::ast::{
    AssignOp, Attribute, BinOp, CallArg, CastKind, ClosureExpr, ClosureParam, ConditionItem,
    EnumCaseDecl, EnumDecl, Expr, ExtensionDecl, ForPattern, FuncDecl, ImportDecl, ParamDecl,
    PreviewDecl, PropDecl, Stmt, StringPart, StructDecl, SwiftFile, SwitchCase, SwitchPattern,
    TopDecl, TryKind, TypeAliasDecl, TypeDeclKind, UnaryOp,
};
use crate::diag::{Span, SwiftDiagnosticSink};
use crate::lexer::{tokenize, RawStringSegment, Token, TokenKind};

/// Parses a complete `.swift` source file into a [`SwiftFile`] AST.
pub fn parse_swift_file(source: &str, file: &str, sink: &mut SwiftDiagnosticSink) -> SwiftFile {
    let tokens = tokenize(source, file, sink);
    let mut parser = Parser::new(tokens, file, sink);
    parser.parse_file()
}

fn parse_inline_expr(
    source: &str,
    file: &str,
    base_span: Span,
    sink: &mut SwiftDiagnosticSink,
) -> Expr {
    let mut sub_sink = SwiftDiagnosticSink::new();
    let mut tokens = tokenize(source, file, &mut sub_sink);
    for tok in &mut tokens {
        tok.span.line = base_span.line + tok.span.line.saturating_sub(1);
        if tok.span.line == base_span.line {
            tok.span.col = base_span.col + tok.span.col.saturating_sub(1);
        }
        tok.span.offset += base_span.offset;
    }
    for d in sub_sink.diagnostics() {
        sink.report(
            d.code,
            d.severity,
            d.file.clone(),
            Span::new(
                base_span.line + d.span.line.saturating_sub(1),
                base_span.col + d.span.col.saturating_sub(1),
                base_span.offset + d.span.offset,
                d.span.len,
            ),
            d.message.clone(),
            d.suggestion.clone(),
        );
    }
    let mut parser = Parser::new(tokens, file, sink);
    let value = parser.parse_expr();
    // SwiftUI `Text` interpolation options: `\(price, specifier: "%.2f")` and
    // `\(ratio, format: .percent)`. Rewrite into `String(format:_:)` / `.formatted(_)` calls,
    // which the expression lowering already understands.
    if matches!(parser.cur().kind, TokenKind::Comma) {
        parser.advance();
        if let TokenKind::Ident(label) = parser.cur().kind.clone() {
            if matches!(parser.peek_at(1).kind, TokenKind::Colon) {
                parser.advance();
                parser.advance();
                let opt = parser.parse_expr();
                let span = value.span();
                match label.as_str() {
                    "specifier" => {
                        return Expr::Call {
                            callee: Box::new(Expr::Ident("String".to_string(), span)),
                            type_args: Vec::new(),
                            args: vec![
                                CallArg { label: Some("format".to_string()), value: opt, span },
                                CallArg { label: None, value, span },
                            ],
                            trailing_closure: None,
                            additional_trailing_closures: Vec::new(),
                            span,
                        };
                    }
                    "format" => {
                        return Expr::Call {
                            callee: Box::new(Expr::Member {
                                target: Box::new(value),
                                optional_chain: false,
                                name: "formatted".to_string(),
                                span,
                            }),
                            type_args: Vec::new(),
                            args: vec![CallArg { label: None, value: opt, span }],
                            trailing_closure: None,
                            additional_trailing_closures: Vec::new(),
                            span,
                        };
                    }
                    _ => {}
                }
            }
        }
    }
    value
}

struct DeclModifiers {
    visibility: Option<String>,
    is_static: bool,
    is_mutating: bool,
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    file: &'a str,
    sink: &'a mut SwiftDiagnosticSink,
    allow_trailing_closure: bool,
}

impl<'a> Parser<'a> {
    fn new(tokens: Vec<Token>, file: &'a str, sink: &'a mut SwiftDiagnosticSink) -> Self {
        Self { tokens, pos: 0, file, sink, allow_trailing_closure: true }
    }

    fn cur(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().expect("non-empty tokens"))
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().expect("non-empty tokens"))
    }

    fn is_eof(&self) -> bool {
        matches!(self.cur().kind, TokenKind::Eof)
    }

    fn span(&self) -> Span {
        self.cur().span
    }

    fn advance(&mut self) -> &Token {
        let idx = self.pos;
        if !self.is_eof() {
            self.pos += 1;
        }
        &self.tokens[idx]
    }

    fn check_ident(&self, expected: &str) -> bool {
        matches!(&self.cur().kind, TokenKind::Ident(s) if s == expected)
    }

    fn eat_ident(&mut self, expected: &str) -> bool {
        if self.check_ident(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn eat_semi(&mut self) {
        while matches!(self.cur().kind, TokenKind::Semi) {
            self.advance();
        }
    }

    fn expect_ident(&mut self, context: &str) -> String {
        match &self.cur().kind {
            TokenKind::Ident(s) => {
                let out = s.clone();
                self.advance();
                out
            }
            _ => {
                let sp = self.span();
                self.sink.error(
                    "AE2001",
                    self.file,
                    sp,
                    format!("Expected identifier in {context}, found `{:?}`.", self.cur().kind),
                );
                String::new()
            }
        }
    }

    fn expect_token(&mut self, expected: &TokenKind, label: &str) -> bool {
        if &self.cur().kind == expected {
            self.advance();
            true
        } else {
            let sp = self.span();
            self.sink.error(
                "AE2001",
                self.file,
                sp,
                format!("Expected `{label}`, found `{:?}`.", self.cur().kind),
            );
            false
        }
    }

    fn parse_file(&mut self) -> SwiftFile {
        let mut file = SwiftFile::default();
        self.eat_semi();

        while !self.is_eof() {
            // Conditional compilation `#if ... #else ... #endif`: parse active branch items
            if let TokenKind::PoundIdent(dir) = &self.cur().kind {
                let dir_name = dir.clone();
                if dir_name == "Preview" {
                    if let Some(prev) = self.parse_preview_decl() {
                        file.previews.push(prev);
                    }
                    self.eat_semi();
                    continue;
                }
                if dir_name == "if"
                    || dir_name == "elseif"
                    || dir_name == "else"
                    || dir_name == "endif"
                {
                    self.skip_compiler_directive_line();
                    self.eat_semi();
                    continue;
                }
            }

            let attrs = self.parse_attributes();
            let mods = self.parse_decl_modifiers();

            if self.check_ident("import") {
                let imp = self.parse_import_decl(attrs);
                file.imports.push(imp);
                self.eat_semi();
                continue;
            }

            if self.check_ident("let") || self.check_ident("var") {
                for prop in self.parse_prop_decls(attrs, mods) {
                    file.declarations.push(TopDecl::Prop(prop));
                }
                self.eat_semi();
                continue;
            }

            let start_pos = self.pos;
            if let Some(decl) = self.parse_top_decl(attrs, mods) {
                file.declarations.push(decl);
            } else if self.pos == start_pos && !self.is_eof() {
                let sp = self.span();
                self.sink.error(
                    "AE2001",
                    self.file,
                    sp,
                    format!("Unexpected top-level token `{:?}` in Swift file.", self.cur().kind),
                );
                self.advance();
            }
            self.eat_semi();
        }

        file
    }

    fn skip_compiler_directive_line(&mut self) {
        let line = self.span().line;
        self.advance();
        while !self.is_eof() && self.cur().span.line == line && !self.cur().had_newline_before {
            self.advance();
        }
    }

    fn parse_preview_decl(&mut self) -> Option<PreviewDecl> {
        let start_span = self.span();
        self.advance(); // `#Preview`
        let mut name = None;
        if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            if let TokenKind::StringLit(s) = &self.cur().kind {
                name = Some(s.clone());
            }
            let mut depth = 1usize;
            while !self.is_eof() && depth > 0 {
                match self.cur().kind {
                    TokenKind::LParen => {
                        depth += 1;
                        self.advance();
                    }
                    TokenKind::RParen => {
                        depth -= 1;
                        self.advance();
                    }
                    _ => {
                        self.advance();
                    }
                }
            }
        }
        let body = if matches!(self.cur().kind, TokenKind::LBrace) {
            self.parse_block_stmts()
        } else {
            Vec::new()
        };
        Some(PreviewDecl { name, body, span: start_span })
    }

    fn parse_attributes(&mut self) -> Vec<Attribute> {
        let mut attrs = Vec::new();
        while matches!(self.cur().kind, TokenKind::At) {
            let start_span = self.span();
            self.advance(); // `@`
            let mut name = self.expect_ident("attribute");
            while matches!(self.cur().kind, TokenKind::Dot) {
                self.advance();
                let part = self.expect_ident("qualified attribute");
                name.push('.');
                name.push_str(&part);
            }
            let args =
                if matches!(self.cur().kind, TokenKind::LParen) && !self.cur().had_newline_before {
                    self.parse_call_args()
                } else {
                    Vec::new()
                };
            attrs.push(Attribute { name, args, span: start_span });
        }
        attrs
    }

    fn parse_decl_modifiers(&mut self) -> DeclModifiers {
        let mut mods = DeclModifiers { visibility: None, is_static: false, is_mutating: false };
        loop {
            let TokenKind::Ident(w) = &self.cur().kind else {
                break;
            };
            match w.as_str() {
                "public" | "private" | "fileprivate" | "internal" | "open" => {
                    let vis = w.clone();
                    self.advance();
                    // Handle `private(set)` / `internal(set)`
                    if matches!(self.cur().kind, TokenKind::LParen)
                        && matches!(&self.peek_at(1).kind, TokenKind::Ident(s) if s == "set")
                        && matches!(self.peek_at(2).kind, TokenKind::RParen)
                    {
                        self.advance();
                        self.advance();
                        self.advance();
                    }
                    mods.visibility = Some(vis);
                }
                "static" => {
                    mods.is_static = true;
                    self.advance();
                }
                "class"
                    if matches!(
                        &self.peek_at(1).kind,
                        TokenKind::Ident(next) if matches!(next.as_str(), "func" | "var" | "let")
                    ) =>
                {
                    mods.is_static = true;
                    self.advance();
                }
                "mutating" => {
                    mods.is_mutating = true;
                    self.advance();
                }
                "nonmutating" | "final" | "override" | "lazy" | "weak" | "unowned"
                | "convenience" | "required" | "indirect" | "nonisolated" => {
                    self.advance();
                }
                _ => break,
            }
        }
        mods
    }

    fn parse_import_decl(&mut self, attributes: Vec<Attribute>) -> ImportDecl {
        let span = self.span();
        self.advance(); // `import`
        let kind = if let TokenKind::Ident(w) = &self.cur().kind {
            if matches!(
                w.as_str(),
                "struct" | "class" | "enum" | "protocol" | "func" | "var" | "let" | "typealias"
            ) && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                let k = w.clone();
                self.advance();
                Some(k)
            } else {
                None
            }
        } else {
            None
        };
        let mut path = self.expect_ident("import path");
        while matches!(self.cur().kind, TokenKind::Dot) {
            self.advance();
            let seg = self.expect_ident("import path segment");
            path.push('.');
            path.push_str(&seg);
        }
        ImportDecl { attributes, kind, path, span }
    }

    fn parse_top_decl(&mut self, attrs: Vec<Attribute>, mods: DeclModifiers) -> Option<TopDecl> {
        let TokenKind::Ident(kw) = &self.cur().kind else {
            return None;
        };
        match kw.as_str() {
            "struct" => {
                Some(TopDecl::Struct(self.parse_type_decl(TypeDeclKind::Struct, attrs, mods)))
            }
            "class" => {
                Some(TopDecl::Struct(self.parse_type_decl(TypeDeclKind::Class, attrs, mods)))
            }
            "actor" => {
                Some(TopDecl::Struct(self.parse_type_decl(TypeDeclKind::Actor, attrs, mods)))
            }
            "protocol" => {
                Some(TopDecl::Struct(self.parse_type_decl(TypeDeclKind::Protocol, attrs, mods)))
            }
            "enum" => Some(TopDecl::Enum(self.parse_enum_decl(attrs, mods))),
            "extension" => Some(TopDecl::Extension(self.parse_extension_decl(attrs))),
            "func" => Some(TopDecl::Func(self.parse_func_decl(attrs, mods, false))),
            "init" => Some(TopDecl::Func(self.parse_func_decl(attrs, mods, true))),
            "let" | "var" => Some(TopDecl::Prop(self.parse_prop_decl(attrs, mods))),
            "typealias" => Some(TopDecl::TypeAlias(self.parse_typealias_decl())),
            _ => None,
        }
    }

    fn parse_generic_params(&mut self) -> Vec<String> {
        if !matches!(self.cur().kind, TokenKind::Lt) {
            return Vec::new();
        }
        self.advance(); // `<`
        let mut params = Vec::new();
        let mut cur_param = String::new();
        let mut depth = 1usize;
        while !self.is_eof() && depth > 0 {
            match &self.cur().kind {
                TokenKind::Lt => {
                    depth += 1;
                    cur_param.push('<');
                    self.advance();
                }
                TokenKind::Gt => {
                    depth -= 1;
                    if depth > 0 {
                        cur_param.push('>');
                    }
                    self.advance();
                }
                TokenKind::Shr => {
                    if depth >= 2 {
                        depth -= 2;
                        if depth > 0 {
                            cur_param.push_str(">>");
                        }
                        self.advance();
                    } else {
                        depth = 0;
                        self.advance();
                    }
                }
                TokenKind::Comma if depth == 1 => {
                    let trimmed = cur_param.trim().to_string();
                    if !trimmed.is_empty() {
                        params.push(trimmed);
                    }
                    cur_param.clear();
                    self.advance();
                }
                _ => {
                    self.append_token_to_type_buf(&mut cur_param);
                    self.advance();
                }
            }
        }
        let trimmed = cur_param.trim().to_string();
        if !trimmed.is_empty() {
            params.push(trimmed);
        }
        params
    }

    fn parse_conformances(&mut self) -> Vec<String> {
        let mut conformances = Vec::new();
        if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            loop {
                if matches!(self.cur().kind, TokenKind::LBrace | TokenKind::Eof)
                    || self.check_ident("where")
                {
                    break;
                }
                let ty = self.parse_type_annotation();
                if !ty.is_empty() {
                    conformances.push(ty);
                }
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        if self.check_ident("where") {
            self.skip_where_clause_until_lbrace();
        }
        conformances
    }

    fn skip_where_clause_until_lbrace(&mut self) {
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::LBrace) {
            self.advance();
        }
    }

    fn parse_type_decl(
        &mut self,
        kind: TypeDeclKind,
        attributes: Vec<Attribute>,
        mods: DeclModifiers,
    ) -> StructDecl {
        let span = self.span();
        self.advance(); // `struct` / `class` / `actor` / `protocol`
        let name = self.expect_ident("type declaration");
        let generic_params = self.parse_generic_params();
        let conformances = self.parse_conformances();

        let mut properties = Vec::new();
        let mut methods = Vec::new();
        let mut nested_types = Vec::new();

        if self.expect_token(&TokenKind::LBrace, "{") {
            self.eat_semi();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                if let TokenKind::PoundIdent(dir) = &self.cur().kind {
                    if matches!(dir.as_str(), "if" | "elseif" | "else" | "endif") {
                        self.skip_compiler_directive_line();
                        self.eat_semi();
                        continue;
                    }
                }
                let m_attrs = self.parse_attributes();
                let m_mods = self.parse_decl_modifiers();
                let before = self.pos;
                if self.check_ident("let") || self.check_ident("var") {
                    properties.extend(self.parse_prop_decls(m_attrs, m_mods));
                } else if self.check_ident("func") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, false));
                } else if self.check_ident("init") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, true));
                } else if self.check_ident("deinit") {
                    self.advance();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        let _ = self.parse_block_stmts();
                    }
                } else if let Some(nested) = self.parse_top_decl(m_attrs, m_mods) {
                    nested_types.push(nested);
                } else if self.pos == before {
                    let sp = self.span();
                    self.sink.error(
                        "AE2001",
                        self.file,
                        sp,
                        format!("Unexpected token `{:?}` inside `{name}` body.", self.cur().kind),
                    );
                    self.advance();
                }
                self.eat_semi();
            }
            let _ = self.expect_token(&TokenKind::RBrace, "}");
        }

        StructDecl {
            attributes,
            kind,
            visibility: mods.visibility,
            name,
            generic_params,
            conformances,
            properties,
            methods,
            nested_types,
            span,
        }
    }

    fn parse_enum_decl(&mut self, attributes: Vec<Attribute>, mods: DeclModifiers) -> EnumDecl {
        let span = self.span();
        self.advance(); // `enum`
        let name = self.expect_ident("enum declaration");
        let generic_params = self.parse_generic_params();
        let conformances = self.parse_conformances();

        let mut cases = Vec::new();
        let mut properties = Vec::new();
        let mut methods = Vec::new();
        let mut nested_types = Vec::new();

        if self.expect_token(&TokenKind::LBrace, "{") {
            self.eat_semi();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                if matches!(&self.cur().kind, TokenKind::PoundIdent(d) if d == "if" || d == "elseif" || d == "else" || d == "endif")
                {
                    let line = self.cur().span.line;
                    while !self.is_eof()
                        && self.cur().span.line == line
                        && !matches!(self.cur().kind, TokenKind::RBrace)
                    {
                        self.advance();
                    }
                    continue;
                }
                let m_attrs = self.parse_attributes();
                let m_mods = self.parse_decl_modifiers();
                if self.check_ident("case") {
                    self.advance();
                    loop {
                        let c_span = self.span();
                        let c_name = self.expect_ident("enum case");
                        let associated_params = if matches!(self.cur().kind, TokenKind::LParen) {
                            self.parse_param_list()
                        } else {
                            Vec::new()
                        };
                        let raw_value = if matches!(self.cur().kind, TokenKind::Assign) {
                            self.advance();
                            Some(self.parse_expr_with_trailing(false))
                        } else {
                            None
                        };
                        cases.push(EnumCaseDecl {
                            name: c_name,
                            associated_params,
                            raw_value,
                            span: c_span,
                        });
                        if matches!(self.cur().kind, TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                } else if self.check_ident("let") || self.check_ident("var") {
                    properties.extend(self.parse_prop_decls(m_attrs, m_mods));
                } else if self.check_ident("func") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, false));
                } else if self.check_ident("init") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, true));
                } else if let Some(nested) = self.parse_top_decl(m_attrs, m_mods) {
                    nested_types.push(nested);
                } else {
                    let sp = self.span();
                    self.sink.error(
                        "AE2001",
                        self.file,
                        sp,
                        format!("Unexpected token `{:?}` inside enum `{name}`.", self.cur().kind),
                    );
                    self.advance();
                }
                self.eat_semi();
            }
            let _ = self.expect_token(&TokenKind::RBrace, "}");
        }

        EnumDecl {
            attributes,
            visibility: mods.visibility,
            name,
            generic_params,
            conformances,
            cases,
            properties,
            methods,
            nested_types,
            span,
        }
    }

    fn parse_extension_decl(&mut self, attributes: Vec<Attribute>) -> ExtensionDecl {
        let span = self.span();
        self.advance(); // `extension`
        let mut target_type = self.expect_ident("extension target type");
        while matches!(self.cur().kind, TokenKind::Dot) {
            self.advance();
            let part = self.expect_ident("extension nested type");
            target_type.push('.');
            target_type.push_str(&part);
        }
        let conformances = self.parse_conformances();

        let mut properties = Vec::new();
        let mut methods = Vec::new();
        let mut nested_types = Vec::new();

        if self.expect_token(&TokenKind::LBrace, "{") {
            self.eat_semi();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                let m_attrs = self.parse_attributes();
                let m_mods = self.parse_decl_modifiers();
                let before = self.pos;
                if self.check_ident("let") || self.check_ident("var") {
                    properties.extend(self.parse_prop_decls(m_attrs, m_mods));
                } else if self.check_ident("func") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, false));
                } else if self.check_ident("init") {
                    methods.push(self.parse_func_decl(m_attrs, m_mods, true));
                } else if let Some(nested) = self.parse_top_decl(m_attrs, m_mods) {
                    nested_types.push(nested);
                } else if self.pos == before {
                    self.advance();
                }
                self.eat_semi();
            }
            let _ = self.expect_token(&TokenKind::RBrace, "}");
        }

        ExtensionDecl {
            attributes,
            target_type,
            conformances,
            properties,
            methods,
            nested_types,
            span,
        }
    }

    fn parse_typealias_decl(&mut self) -> TypeAliasDecl {
        let span = self.span();
        self.advance(); // `typealias`
        let name = self.expect_ident("typealias name");
        let _ = self.parse_generic_params();
        let target_type = if matches!(self.cur().kind, TokenKind::Assign) {
            self.advance();
            self.parse_type_annotation()
        } else {
            String::new()
        };
        TypeAliasDecl { name, target_type, span }
    }

    fn parse_func_decl(
        &mut self,
        attributes: Vec<Attribute>,
        mods: DeclModifiers,
        is_init: bool,
    ) -> FuncDecl {
        let span = self.span();
        let name = if is_init {
            self.advance(); // `init`
            if matches!(self.cur().kind, TokenKind::Question | TokenKind::Bang) {
                self.advance();
            }
            "init".to_string()
        } else {
            self.advance(); // `func`
            let op_opt = match &self.cur().kind {
                TokenKind::Plus => Some("+"),
                TokenKind::Minus => Some("-"),
                TokenKind::Star => Some("*"),
                TokenKind::Slash => Some("/"),
                TokenKind::Percent => Some("%"),
                TokenKind::EqEq => Some("=="),
                TokenKind::NotEq => Some("!="),
                TokenKind::Lt => Some("<"),
                TokenKind::LtEq => Some("<="),
                TokenKind::Gt => Some(">"),
                TokenKind::GtEq => Some(">="),
                _ => None,
            };
            if let Some(op) = op_opt {
                self.advance();
                op.to_string()
            } else {
                self.expect_ident("function name")
            }
        };

        let generic_params = self.parse_generic_params();
        let params = if matches!(self.cur().kind, TokenKind::LParen) {
            self.parse_param_list()
        } else {
            Vec::new()
        };

        let mut is_async = false;
        let mut is_throws = false;
        loop {
            if self.eat_ident("async") {
                is_async = true;
            } else if self.eat_ident("throws") || self.eat_ident("rethrows") {
                is_throws = true;
            } else {
                break;
            }
        }

        let return_type = if matches!(self.cur().kind, TokenKind::Arrow) {
            self.advance();
            Some(self.parse_type_annotation())
        } else {
            None
        };

        if self.check_ident("where") {
            self.skip_where_clause_until_lbrace();
        }

        // Protocol method declarations have no `{ ... }` body.
        let body = if matches!(self.cur().kind, TokenKind::LBrace) {
            self.parse_block_stmts()
        } else {
            Vec::new()
        };

        FuncDecl {
            attributes,
            visibility: mods.visibility,
            is_static: mods.is_static,
            is_mutating: mods.is_mutating,
            is_async,
            is_throws,
            is_init,
            name,
            generic_params,
            params,
            return_type,
            body,
            span,
        }
    }

    fn parse_param_list(&mut self) -> Vec<ParamDecl> {
        let mut params = Vec::new();
        if !self.expect_token(&TokenKind::LParen, "(") {
            return params;
        }
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
            let p_attrs = self.parse_attributes();
            let p_span = self.span();

            // Check whether two identifiers precede `:` (`externalLabel internalName: Type`)
            // or a single identifier precedes `:` (`name: Type`), or unlabeled enum case `(Type)`.
            let (external_label, name, type_ann) = if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
                && matches!(self.peek_at(2).kind, TokenKind::Colon)
            {
                let ext = self.expect_ident("parameter external label");
                let internal = self.expect_ident("parameter internal name");
                self.advance(); // `:`
                let (ty, _) = self.parse_param_type_with_modifiers();
                (Some(ext), internal, Some(ty))
            } else if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                let single = self.expect_ident("parameter name");
                self.advance(); // `:`
                let (ty, _) = self.parse_param_type_with_modifiers();
                let ext = if single == "_" { Some("_".to_string()) } else { None };
                (ext, single, Some(ty))
            } else {
                // Unlabeled associated value in `enum` case, e.g. `case error(String)`
                let (ty, _) = self.parse_param_type_with_modifiers();
                (Some("_".to_string()), String::new(), Some(ty))
            };

            let is_inout = type_ann.as_deref().is_some_and(|t| t.starts_with("inout "));
            let is_escaping = type_ann.as_deref().is_some_and(|t| t.contains("@escaping"));

            // Variadic `...`
            if matches!(self.cur().kind, TokenKind::DotDotDot) {
                self.advance();
            }

            let default_value = if matches!(self.cur().kind, TokenKind::Assign) {
                self.advance();
                Some(self.parse_expr())
            } else {
                None
            };

            params.push(ParamDecl {
                attributes: p_attrs,
                external_label,
                name,
                is_inout,
                is_escaping,
                type_ann,
                default_value,
                span: p_span,
            });

            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        params
    }

    fn parse_param_type_with_modifiers(&mut self) -> (String, bool) {
        let mut prefix = String::new();
        let mut is_inout = false;
        loop {
            if self.eat_ident("inout") {
                is_inout = true;
                prefix.push_str("inout ");
            } else if matches!(self.cur().kind, TokenKind::At) {
                self.advance();
                let attr_name = self.expect_ident("parameter type attribute");
                prefix.push('@');
                prefix.push_str(&attr_name);
                if matches!(self.cur().kind, TokenKind::LParen) {
                    let _ = self.parse_call_args();
                }
                prefix.push(' ');
            } else {
                break;
            }
        }
        let ty = self.parse_type_annotation();
        (format!("{prefix}{ty}"), is_inout)
    }

    fn parse_prop_decls(
        &mut self,
        attributes: Vec<Attribute>,
        mods: DeclModifiers,
    ) -> Vec<PropDecl> {
        let first = self.parse_prop_decl(
            attributes.clone(),
            DeclModifiers {
                visibility: mods.visibility.clone(),
                is_static: mods.is_static,
                is_mutating: mods.is_mutating,
            },
        );
        let mut out = vec![first];
        while out.last().is_some_and(|p| p.getter.is_none())
            && matches!(self.cur().kind, TokenKind::Comma)
        {
            self.advance(); // `,`
            out.push(self.parse_single_prop_binding(
                out[0].is_var,
                attributes.clone(),
                DeclModifiers {
                    visibility: mods.visibility.clone(),
                    is_static: mods.is_static,
                    is_mutating: mods.is_mutating,
                },
            ));
        }
        out
    }

    fn parse_prop_decl(&mut self, attributes: Vec<Attribute>, mods: DeclModifiers) -> PropDecl {
        let is_var = self.check_ident("var");
        self.advance(); // `let` or `var`
        self.parse_single_prop_binding(is_var, attributes, mods)
    }

    fn parse_single_prop_binding(
        &mut self,
        is_var: bool,
        attributes: Vec<Attribute>,
        mods: DeclModifiers,
    ) -> PropDecl {
        let span = self.span();

        let mut destructured_names = Vec::new();
        let name = if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                destructured_names.push(self.expect_ident("destructured binding"));
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            let _ = self.expect_token(&TokenKind::RParen, ")");
            destructured_names.first().cloned().unwrap_or_default()
        } else {
            self.expect_ident("property name")
        };

        let type_ann = if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            Some(self.parse_type_annotation())
        } else {
            None
        };

        let init = if matches!(self.cur().kind, TokenKind::Assign) {
            self.advance();
            Some(self.parse_expr())
        } else {
            None
        };

        let mut getter = None;
        let mut setter = None;
        let mut did_set = None;
        let mut will_set = None;

        if matches!(self.cur().kind, TokenKind::LBrace) {
            // If `= init` was present, `{ ... }` is only part of `var` when it starts with
            // `didSet` or `willSet`.
            let should_parse_accessors = if init.is_some() {
                matches!(
                    &self.peek_at(1).kind,
                    TokenKind::Ident(s) if s == "didSet" || s == "willSet"
                )
            } else {
                is_var
            };

            if should_parse_accessors {
                self.parse_property_accessors_or_observers(
                    &mut getter,
                    &mut setter,
                    &mut did_set,
                    &mut will_set,
                );
            }
        }

        let init = match (init, type_ann.as_deref()) {
            (Some(e), Some(ty)) => Some(label_tuple_literals(e, ty)),
            (init, _) => init,
        };
        PropDecl {
            attributes,
            visibility: mods.visibility,
            is_static: mods.is_static,
            is_var,
            name,
            destructured_names,
            type_ann,
            init,
            getter,
            setter,
            did_set,
            will_set,
            span,
        }
    }

    fn parse_property_accessors_or_observers(
        &mut self,
        getter: &mut Option<Vec<Stmt>>,
        setter: &mut Option<(Option<String>, Vec<Stmt>)>,
        did_set: &mut Option<(Option<String>, Vec<Stmt>)>,
        will_set: &mut Option<(Option<String>, Vec<Stmt>)>,
    ) {
        self.advance(); // `{`
        self.eat_semi();

        // Protocol property `{ get set }` or explicit `get { ... }` / `set { ... }` / `didSet { ...
        // }`
        if self.has_explicit_accessor_keyword() {
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                let _ = self.parse_attributes();
                let _ = self.parse_decl_modifiers();
                if self.eat_ident("get") {
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        *getter = Some(self.parse_block_stmts());
                    }
                } else if self.eat_ident("set") {
                    let param = self.parse_optional_accessor_param();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        *setter = Some((param, self.parse_block_stmts()));
                    }
                } else if self.eat_ident("didSet") {
                    let param = self.parse_optional_accessor_param();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        *did_set = Some((param, self.parse_block_stmts()));
                    }
                } else if self.eat_ident("willSet") {
                    let param = self.parse_optional_accessor_param();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        *will_set = Some((param, self.parse_block_stmts()));
                    }
                } else {
                    self.advance();
                }
                self.eat_semi();
            }
            let _ = self.expect_token(&TokenKind::RBrace, "}");
        } else {
            let prev = self.allow_trailing_closure;
            self.allow_trailing_closure = true;
            let mut stmts = Vec::new();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                let before = self.pos;
                self.parse_stmt_into(&mut stmts);
                self.eat_semi();
                if self.pos == before {
                    self.advance();
                }
            }
            let _ = self.expect_token(&TokenKind::RBrace, "}");
            self.allow_trailing_closure = prev;
            *getter = Some(stmts);
        }
    }

    fn has_explicit_accessor_keyword(&self) -> bool {
        let mut idx = self.pos;
        while let Some(tok) = self.tokens.get(idx) {
            if matches!(tok.kind, TokenKind::At) {
                idx += 2;
                continue;
            }
            if let TokenKind::Ident(w) = &tok.kind {
                if matches!(w.as_str(), "mutating" | "nonmutating" | "private" | "internal") {
                    idx += 1;
                    continue;
                }
                if matches!(w.as_str(), "get" | "set" | "didSet" | "willSet") {
                    let next = self.tokens.get(idx + 1).map(|t| &t.kind);
                    return matches!(
                        next,
                        Some(
                            TokenKind::LBrace
                                | TokenKind::LParen
                                | TokenKind::RBrace
                                | TokenKind::Ident(_)
                        )
                    );
                }
            }
            break;
        }
        false
    }

    fn parse_optional_accessor_param(&mut self) -> Option<String> {
        if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            let p = self.expect_ident("accessor parameter");
            let _ = self.expect_token(&TokenKind::RParen, ")");
            Some(p)
        } else {
            None
        }
    }

    fn parse_type_annotation(&mut self) -> String {
        let mut out = String::new();
        // `some View` / `any View`
        if self.check_ident("some") || self.check_ident("any") {
            if let TokenKind::Ident(kw) = &self.cur().kind {
                out.push_str(kw);
                out.push(' ');
            }
            self.advance();
        }

        // `[Element]` or `[Key: Value]`
        if matches!(self.cur().kind, TokenKind::LBracket) {
            self.advance();
            let first = self.parse_type_annotation();
            let inner = if matches!(self.cur().kind, TokenKind::Colon) {
                self.advance();
                let val = self.parse_type_annotation();
                format!("[{first}: {val}]")
            } else {
                format!("[{first}]")
            };
            let _ = self.expect_token(&TokenKind::RBracket, "]");
            out.push_str(&inner);
        } else if matches!(self.cur().kind, TokenKind::LParen) {
            // Tuple or function parameter type `(Int, String) -> Bool`
            self.advance();
            let mut depth = 1usize;
            out.push('(');
            while !self.is_eof() && depth > 0 {
                match &self.cur().kind {
                    TokenKind::LParen => {
                        depth += 1;
                        out.push('(');
                        self.advance();
                    }
                    TokenKind::RParen => {
                        depth -= 1;
                        out.push(')');
                        self.advance();
                    }
                    _ => {
                        self.append_token_to_type_buf(&mut out);
                        self.advance();
                    }
                }
            }
        } else if matches!(self.cur().kind, TokenKind::Ident(_)) {
            let base = self.expect_ident("type name");
            out.push_str(&base);
            while matches!(self.cur().kind, TokenKind::Dot) {
                self.advance();
                let member = self.expect_ident("nested type name");
                out.push('.');
                out.push_str(&member);
            }
            if matches!(self.cur().kind, TokenKind::Lt) {
                let gparams = self.parse_generic_params();
                out.push('<');
                out.push_str(&gparams.join(", "));
                out.push('>');
            }
        }

        // Optional / IUO suffix (`?`, `!`) without preceding newline
        while !self.cur().had_newline_before
            && !self.cur().had_space_before
            && matches!(self.cur().kind, TokenKind::Question | TokenKind::Bang)
        {
            if matches!(self.cur().kind, TokenKind::Question) {
                out.push('?');
            } else {
                out.push('!');
            }
            self.advance();
        }

        // Protocol composition `A & B`
        while matches!(self.cur().kind, TokenKind::BitAnd) {
            self.advance();
            let rhs = self.parse_type_annotation();
            out.push_str(" & ");
            out.push_str(&rhs);
        }

        // Function return arrow `async throws -> ReturnType`
        if self.check_ident("async")
            || self.check_ident("throws")
            || matches!(self.cur().kind, TokenKind::Arrow)
        {
            if self.eat_ident("async") {
                out.push_str(" async");
            }
            if self.eat_ident("throws") {
                out.push_str(" throws");
            }
            if matches!(self.cur().kind, TokenKind::Arrow) {
                self.advance();
                let ret = self.parse_type_annotation();
                out.push_str(" -> ");
                out.push_str(&ret);
            }
        }

        out.trim().to_string()
    }

    fn append_token_to_type_buf(&self, buf: &mut String) {
        if self.cur().had_space_before
            && !buf.ends_with('(')
            && !buf.ends_with('[')
            && !buf.is_empty()
        {
            buf.push(' ');
        }
        match &self.cur().kind {
            TokenKind::Ident(s) => buf.push_str(s),
            TokenKind::Colon => buf.push_str(": "),
            TokenKind::Comma => buf.push_str(", "),
            TokenKind::Dot => buf.push('.'),
            TokenKind::Question => buf.push('?'),
            TokenKind::Bang => buf.push('!'),
            TokenKind::Arrow => buf.push_str(" -> "),
            TokenKind::LBracket => buf.push('['),
            TokenKind::RBracket => buf.push(']'),
            TokenKind::At => buf.push('@'),
            TokenKind::BitAnd => buf.push_str(" & "),
            _ => {}
        }
    }

    fn parse_block_stmts(&mut self) -> Vec<Stmt> {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let mut stmts = Vec::new();
        if !self.expect_token(&TokenKind::LBrace, "{") {
            self.allow_trailing_closure = prev;
            return stmts;
        }
        self.eat_semi();
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
            if let TokenKind::PoundIdent(dir) = &self.cur().kind {
                if matches!(dir.as_str(), "if" | "elseif" | "else" | "endif") {
                    self.skip_compiler_directive_line();
                    self.eat_semi();
                    continue;
                }
            }
            let before = self.pos;
            self.parse_stmt_into(&mut stmts);
            self.eat_semi();
            if self.pos == before {
                let sp = self.span();
                self.sink.error(
                    "AE2001",
                    self.file,
                    sp,
                    format!("Unexpected token `{:?}` in statement block.", self.cur().kind),
                );
                self.advance();
            }
        }
        let _ = self.expect_token(&TokenKind::RBrace, "}");
        self.allow_trailing_closure = prev;
        stmts
    }

    fn parse_stmt_into(&mut self, out: &mut Vec<Stmt>) {
        if matches!(self.cur().kind, TokenKind::At) {
            let saved = self.pos;
            let attrs = self.parse_attributes();
            let mods = self.parse_decl_modifiers();
            if self.check_ident("let") || self.check_ident("var") {
                for p in self.parse_prop_decls(attrs, mods) {
                    out.push(Stmt::Prop(p));
                }
                return;
            }
            self.pos = saved;
        } else if self.check_ident("let") || self.check_ident("var") {
            let props = self.parse_prop_decls(
                Vec::new(),
                DeclModifiers { visibility: None, is_static: false, is_mutating: false },
            );
            for p in props {
                out.push(Stmt::Prop(p));
            }
            return;
        }
        out.push(self.parse_stmt());
    }

    fn parse_stmt(&mut self) -> Stmt {
        let span = self.span();

        // Local `@State` / `@ViewBuilder` / `let` / `var` / `func`
        if matches!(self.cur().kind, TokenKind::At) {
            let attrs = self.parse_attributes();
            let mods = self.parse_decl_modifiers();
            if self.check_ident("let") || self.check_ident("var") {
                return Stmt::Prop(self.parse_prop_decl(attrs, mods));
            }
            if self.check_ident("func") {
                return Stmt::LocalFunc(self.parse_func_decl(attrs, mods, false));
            }
        }

        if self.check_ident("let") || self.check_ident("var") {
            return Stmt::Prop(self.parse_prop_decl(
                Vec::new(),
                DeclModifiers { visibility: None, is_static: false, is_mutating: false },
            ));
        }
        if self.check_ident("func") {
            return Stmt::LocalFunc(self.parse_func_decl(
                Vec::new(),
                DeclModifiers { visibility: None, is_static: false, is_mutating: false },
                false,
            ));
        }
        if self.check_ident("if") {
            return self.parse_if_stmt();
        }
        if self.check_ident("guard") {
            return self.parse_guard_stmt();
        }
        if self.check_ident("switch") {
            return self.parse_switch_stmt();
        }
        if self.check_ident("for") {
            return self.parse_for_stmt();
        }
        if self.check_ident("while") {
            return self.parse_while_stmt();
        }
        if self.check_ident("repeat") {
            return self.parse_repeat_while_stmt();
        }
        if self.check_ident("do") {
            return self.parse_do_catch_stmt();
        }
        if self.check_ident("defer") {
            self.advance();
            let body = self.parse_block_stmts();
            return Stmt::Defer { body, span };
        }
        if self.check_ident("return") {
            self.advance();
            let value = if self.is_eof()
                || self.cur().had_newline_before
                || matches!(self.cur().kind, TokenKind::RBrace | TokenKind::Semi)
                || self.check_ident("case")
                || self.check_ident("default")
            {
                None
            } else {
                Some(self.parse_expr())
            };
            return Stmt::Return { value, span };
        }
        if self.check_ident("break") {
            self.advance();
            // Optional loop label `break outer`
            if !self.cur().had_newline_before && matches!(self.cur().kind, TokenKind::Ident(_)) {
                self.advance();
            }
            return Stmt::Break(span);
        }
        if self.check_ident("continue") {
            self.advance();
            if !self.cur().had_newline_before && matches!(self.cur().kind, TokenKind::Ident(_)) {
                self.advance();
            }
            return Stmt::Continue(span);
        }
        if self.check_ident("fallthrough") {
            self.advance();
            return Stmt::Fallthrough(span);
        }

        // Expression or assignment (`target = value`, `count += 1`)
        let expr = self.parse_expr();
        if let Some(op) = self.match_assign_op() {
            self.advance();
            let value = self.parse_expr();
            return Stmt::Assign { target: expr, op, value, span };
        }
        Stmt::Expr(expr)
    }

    fn match_assign_op(&self) -> Option<AssignOp> {
        match self.cur().kind {
            TokenKind::Assign => Some(AssignOp::Assign),
            TokenKind::PlusAssign => Some(AssignOp::AddAssign),
            TokenKind::MinusAssign => Some(AssignOp::SubAssign),
            TokenKind::StarAssign => Some(AssignOp::MulAssign),
            TokenKind::SlashAssign => Some(AssignOp::DivAssign),
            TokenKind::PercentAssign => Some(AssignOp::RemAssign),
            _ => None,
        }
    }

    fn parse_condition_list(&mut self, stop_at_else: bool) -> Vec<ConditionItem> {
        let mut items = Vec::new();
        loop {
            if self.is_eof()
                || matches!(self.cur().kind, TokenKind::LBrace)
                || (stop_at_else && self.check_ident("else"))
            {
                break;
            }
            let c_span = self.span();
            if let TokenKind::PoundIdent(name) = &self.cur().kind {
                if name == "available" || name == "unavailable" {
                    let dir = name.clone();
                    self.advance();
                    let mut raw = format!("#{dir}");
                    if matches!(self.cur().kind, TokenKind::LParen) {
                        self.advance();
                        raw.push('(');
                        let mut depth = 1usize;
                        while !self.is_eof() && depth > 0 {
                            match &self.cur().kind {
                                TokenKind::LParen => {
                                    depth += 1;
                                    raw.push('(');
                                    self.advance();
                                }
                                TokenKind::RParen => {
                                    depth -= 1;
                                    raw.push(')');
                                    self.advance();
                                }
                                TokenKind::Ident(s) => {
                                    raw.push_str(s);
                                    raw.push(' ');
                                    self.advance();
                                }
                                TokenKind::Int(n) => {
                                    raw.push_str(&n.to_string());
                                    self.advance();
                                }
                                TokenKind::Float(f) => {
                                    raw.push_str(&f.to_string());
                                    self.advance();
                                }
                                TokenKind::Comma => {
                                    raw.push_str(", ");
                                    self.advance();
                                }
                                TokenKind::Star => {
                                    raw.push('*');
                                    self.advance();
                                }
                                _ => {
                                    self.advance();
                                }
                            }
                        }
                    }
                    items.push(ConditionItem::Available { raw_spec: raw, span: c_span });
                } else {
                    items.push(ConditionItem::Bool(self.parse_expr_with_trailing(false)));
                }
            } else if self.check_ident("let") || self.check_ident("var") {
                let is_var = self.check_ident("var");
                self.advance();
                let name = self.expect_ident("optional binding name");
                let type_ann = if matches!(self.cur().kind, TokenKind::Colon) {
                    self.advance();
                    Some(self.parse_type_annotation())
                } else {
                    None
                };
                let value = if matches!(self.cur().kind, TokenKind::Assign) {
                    self.advance();
                    Some(self.parse_expr_with_trailing(false))
                } else {
                    None
                };
                items.push(ConditionItem::Let { is_var, name, type_ann, value, span: c_span });
            } else if self.eat_ident("case") {
                let pattern = self.parse_switch_pattern();
                let _ = self.expect_token(&TokenKind::Assign, "=");
                let value = self.parse_expr_with_trailing(false);
                items.push(ConditionItem::Case { pattern, value, span: c_span });
            } else {
                items.push(ConditionItem::Bool(self.parse_expr_with_trailing(false)));
            }

            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        items
    }

    fn parse_if_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `if`
        let conditions = self.parse_condition_list(false);
        let then_branch = self.parse_block_stmts();
        let else_branch = if self.eat_ident("else") {
            if self.check_ident("if") {
                vec![self.parse_if_stmt()]
            } else {
                self.parse_block_stmts()
            }
        } else {
            Vec::new()
        };
        Stmt::If { conditions, then_branch, else_branch, span }
    }

    fn parse_guard_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `guard`
        let conditions = self.parse_condition_list(true);
        let _ = self.eat_ident("else");
        let else_branch = self.parse_block_stmts();
        Stmt::Guard { conditions, else_branch, span }
    }

    fn parse_switch_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `switch`
        let subject = self.parse_expr_with_trailing(false);
        let cases = self.parse_switch_cases();
        Stmt::Switch { subject, cases, span }
    }

    fn parse_switch_cases(&mut self) -> Vec<SwitchCase> {
        let mut cases = Vec::new();
        if !self.expect_token(&TokenKind::LBrace, "{") {
            return cases;
        }
        self.eat_semi();
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
            let c_span = self.span();
            if self.eat_ident("default") {
                let _ = self.expect_token(&TokenKind::Colon, ":");
                let body = self.parse_switch_case_body();
                cases.push(SwitchCase { items: Vec::new(), is_default: true, body, span: c_span });
            } else if self.eat_ident("case") {
                let mut items = Vec::new();
                loop {
                    let pat = self.parse_switch_pattern();
                    let guard = if self.eat_ident("where") {
                        Some(self.parse_expr_with_trailing(false))
                    } else {
                        None
                    };
                    items.push((pat, guard));
                    if matches!(self.cur().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let _ = self.expect_token(&TokenKind::Colon, ":");
                let body = self.parse_switch_case_body();
                cases.push(SwitchCase { items, is_default: false, body, span: c_span });
            } else {
                let sp = self.span();
                self.sink.error(
                    "AE2001",
                    self.file,
                    sp,
                    format!(
                        "Expected `case` or `default` in `switch`, found `{:?}`.",
                        self.cur().kind
                    ),
                );
                self.advance();
            }
        }
        let _ = self.expect_token(&TokenKind::RBrace, "}");
        cases
    }

    fn parse_switch_case_body(&mut self) -> Vec<Stmt> {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let mut body = Vec::new();
        self.eat_semi();
        while !self.is_eof()
            && !matches!(self.cur().kind, TokenKind::RBrace)
            && !self.check_ident("case")
            && !self.check_ident("default")
        {
            let before = self.pos;
            self.parse_stmt_into(&mut body);
            self.eat_semi();
            if self.pos == before {
                self.advance();
            }
        }
        self.allow_trailing_closure = prev;
        body
    }

    fn parse_switch_pattern(&mut self) -> SwitchPattern {
        let span = self.span();
        if self.check_ident("_") {
            self.advance();
            return SwitchPattern::Wildcard(span);
        }
        if self.check_ident("let") || self.check_ident("var") {
            let is_var = self.check_ident("var");
            self.advance();
            let inner = self.parse_switch_pattern();
            return SwitchPattern::ValueBinding { is_var, inner: Box::new(inner), span };
        }
        if self.eat_ident("is") {
            let ty = self.parse_type_annotation();
            return SwitchPattern::IsType { type_name: ty, span };
        }
        // `.caseName(let x, var y)` or `EnumType.caseName(let x)`
        if matches!(self.cur().kind, TokenKind::Dot) {
            self.advance();
            let case_name = self.expect_ident("enum case pattern");
            if matches!(self.cur().kind, TokenKind::LParen) {
                let bindings = self.parse_enum_pattern_bindings();
                return SwitchPattern::EnumCase { type_prefix: None, case_name, bindings, span };
            }
            return SwitchPattern::EnumCase {
                type_prefix: None,
                case_name,
                bindings: Vec::new(),
                span,
            };
        }
        if matches!(self.cur().kind, TokenKind::Ident(_))
            && matches!(self.peek_at(1).kind, TokenKind::Dot)
            && matches!(self.peek_at(2).kind, TokenKind::Ident(_))
            && matches!(self.peek_at(3).kind, TokenKind::LParen)
        {
            let type_prefix = Some(self.expect_ident("enum type"));
            self.advance(); // `.`
            let case_name = self.expect_ident("enum case");
            let bindings = self.parse_enum_pattern_bindings();
            return SwitchPattern::EnumCase { type_prefix, case_name, bindings, span };
        }
        SwitchPattern::Expr(self.parse_expr_with_trailing(false))
    }

    fn parse_enum_pattern_bindings(&mut self) -> Vec<(bool, String)> {
        let mut out = Vec::new();
        if !self.expect_token(&TokenKind::LParen, "(") {
            return out;
        }
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
            // Optional label `label: let x`
            if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                self.advance();
                self.advance();
            }
            // Nested enum case pattern, e.g. `.failure(.permissionDenied)`: recorded as a
            // binding whose name keeps the leading dot so callers can tell it apart.
            if matches!(self.cur().kind, TokenKind::Dot)
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                self.advance();
                let case_name = self.expect_ident("nested enum case");
                out.push((false, format!(".{case_name}")));
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                    continue;
                }
                break;
            }
            let is_var = if self.eat_ident("var") {
                true
            } else {
                let _ = self.eat_ident("let");
                false
            };
            let b_name = self.expect_ident("associated value binding");
            out.push((is_var, b_name));
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        out
    }

    fn parse_for_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `for`
        let _ = self.eat_ident("try");
        let _ = self.eat_ident("await");
        let is_case = self.eat_ident("case");
        let _ = self.eat_ident("let");
        let _ = self.eat_ident("var");

        let pattern = if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            let mut names = Vec::new();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                let _ = self.eat_ident("let");
                let _ = self.eat_ident("var");
                names.push(self.expect_ident("tuple loop variable"));
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            let _ = self.expect_token(&TokenKind::RParen, ")");
            ForPattern::Tuple(names)
        } else {
            ForPattern::Single(self.expect_ident("loop variable"))
        };

        // Optional `: Type` annotation before `in`
        if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            let _ = self.parse_type_annotation();
        }

        if !self.eat_ident("in") {
            let sp = self.span();
            self.sink.error("AE2001", self.file, sp, "Expected `in` in `for` loop.");
        }

        let iterable = self.parse_expr_with_trailing(false);
        let where_clause =
            if self.eat_ident("where") { Some(self.parse_expr_with_trailing(false)) } else { None };
        let body = self.parse_block_stmts();

        Stmt::For { is_case, pattern, iterable, where_clause, body, span }
    }

    fn parse_while_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `while`
        let conditions = self.parse_condition_list(false);
        let body = self.parse_block_stmts();
        Stmt::While { conditions, body, span }
    }

    fn parse_repeat_while_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `repeat`
        let body = self.parse_block_stmts();
        let _ = self.eat_ident("while");
        let cond = self.parse_expr();
        Stmt::RepeatWhile { body, cond, span }
    }

    fn parse_do_catch_stmt(&mut self) -> Stmt {
        let span = self.span();
        self.advance(); // `do`
        let do_body = self.parse_block_stmts();
        let mut catch_clauses = Vec::new();
        while self.eat_ident("catch") {
            let pat = if !matches!(self.cur().kind, TokenKind::LBrace) {
                let _ = self.eat_ident("let");
                Some(self.expect_ident("catch pattern"))
            } else {
                None
            };
            if self.eat_ident("where") {
                let _ = self.parse_expr_with_trailing(false);
            }
            let c_body = self.parse_block_stmts();
            catch_clauses.push((pat, c_body));
        }
        Stmt::DoCatch { do_body, catch_clauses, span }
    }

    // =========================================================================
    // Expression Parsing (Pratt / Precedence Climbing)
    // =========================================================================

    fn parse_expr(&mut self) -> Expr {
        self.parse_ternary_expr()
    }

    fn parse_expr_with_trailing(&mut self, allow_trailing: bool) -> Expr {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = allow_trailing;
        let out = self.parse_expr();
        self.allow_trailing_closure = prev;
        out
    }

    fn parse_ternary_expr(&mut self) -> Expr {
        let cond = self.parse_binary_expr(1);
        if matches!(self.cur().kind, TokenKind::Question) {
            let span = cond.span();
            self.advance(); // `?`
            let then_expr = self.parse_expr();
            let _ = self.expect_token(&TokenKind::Colon, ":");
            let else_expr = self.parse_ternary_expr();
            return Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
                span,
            };
        }
        cond
    }

    fn binary_precedence(&self) -> Option<(u8, bool)> {
        // Don't treat a newline-leading prefix `-x` or `+x` (without space after `-`/`+`) as
        // binary!
        if self.cur().had_newline_before
            && matches!(self.cur().kind, TokenKind::Minus | TokenKind::Plus)
            && !self.peek_at(1).had_space_before
        {
            return None;
        }
        match &self.cur().kind {
            TokenKind::QuestionQuestion => Some((2, true)), // right-associative `a ?? b ?? c`
            TokenKind::OrOr => Some((3, false)),
            TokenKind::AndAnd => Some((4, false)),
            TokenKind::EqEq
            | TokenKind::NotEq
            | TokenKind::EqEqEq
            | TokenKind::NotEqEq
            | TokenKind::Lt
            | TokenKind::LtEq
            | TokenKind::Gt
            | TokenKind::GtEq => Some((5, false)),
            TokenKind::Ident(s) if s == "is" || s == "as" => Some((6, false)),
            TokenKind::DotDotDot | TokenKind::DotDotLt => Some((7, false)),
            TokenKind::BitOr => Some((8, false)),
            TokenKind::BitXor => Some((9, false)),
            TokenKind::BitAnd => Some((10, false)),
            TokenKind::Shl | TokenKind::Shr => Some((11, false)),
            TokenKind::Plus | TokenKind::Minus => Some((12, false)),
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => Some((13, false)),
            _ => None,
        }
    }

    fn parse_binary_expr(&mut self, min_prec: u8) -> Expr {
        let mut left = self.parse_prefix_expr();
        while let Some((prec, right_assoc)) = self.binary_precedence() {
            if prec < min_prec {
                break;
            }
            let span = left.span();

            if self.eat_ident("is") {
                let type_name = self.parse_type_annotation();
                left = Expr::IsType { expr: Box::new(left), type_name, span };
                continue;
            }
            if self.eat_ident("as") {
                let kind = if !self.cur().had_space_before
                    && matches!(self.cur().kind, TokenKind::Question)
                {
                    self.advance();
                    CastKind::Conditional
                } else if !self.cur().had_space_before && matches!(self.cur().kind, TokenKind::Bang)
                {
                    self.advance();
                    CastKind::Force
                } else {
                    CastKind::Normal
                };
                let type_name = self.parse_type_annotation();
                left = Expr::TypeCast { expr: Box::new(left), kind, type_name, span };
                continue;
            }

            // Postfix one-sided range `items[1...]` or `case 0...:` when no RHS expression follows
            if matches!(self.cur().kind, TokenKind::DotDotDot) && self.is_postfix_range_end() {
                self.advance();
                left = Expr::Unary { op: UnaryOp::PostfixRangeFrom, expr: Box::new(left), span };
                break;
            }

            let op = match self.cur().kind {
                TokenKind::QuestionQuestion => BinOp::NilCoalesce,
                TokenKind::OrOr => BinOp::Or,
                TokenKind::AndAnd => BinOp::And,
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::NotEq,
                TokenKind::EqEqEq => BinOp::RefEq,
                TokenKind::NotEqEq => BinOp::RefNotEq,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::LtEq => BinOp::LtEq,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::GtEq => BinOp::GtEq,
                TokenKind::DotDotDot => BinOp::ClosedRange,
                TokenKind::DotDotLt => BinOp::HalfOpenRange,
                TokenKind::BitOr => BinOp::BitOr,
                TokenKind::BitXor => BinOp::BitXor,
                TokenKind::BitAnd => BinOp::BitAnd,
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Rem,
                _ => break,
            };
            self.advance();

            let next_min = if right_assoc { prec } else { prec + 1 };
            let right = self.parse_binary_expr(next_min);
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
        }
        left
    }

    fn is_postfix_range_end(&self) -> bool {
        matches!(
            self.peek_at(1).kind,
            TokenKind::RBracket
                | TokenKind::RParen
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::RBrace
                | TokenKind::Eof
        )
    }

    fn parse_prefix_expr(&mut self) -> Expr {
        let span = self.span();
        if self.eat_ident("try") {
            let kind = if !self.cur().had_space_before
                && matches!(self.cur().kind, TokenKind::Question)
            {
                self.advance();
                TryKind::Optional
            } else if !self.cur().had_space_before && matches!(self.cur().kind, TokenKind::Bang) {
                self.advance();
                TryKind::Force
            } else {
                TryKind::Normal
            };
            let expr = self.parse_prefix_expr();
            return Expr::Try { kind, expr: Box::new(expr), span };
        }
        if self.eat_ident("await") {
            let expr = self.parse_prefix_expr();
            return Expr::Await { expr: Box::new(expr), span };
        }
        match self.cur().kind {
            TokenKind::Minus => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::Neg, expr: Box::new(expr), span }
            }
            TokenKind::Plus => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::Pos, expr: Box::new(expr), span }
            }
            TokenKind::Bang => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::Not, expr: Box::new(expr), span }
            }
            TokenKind::Tilde => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::BitNot, expr: Box::new(expr), span }
            }
            TokenKind::BitAnd => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::InOut, expr: Box::new(expr), span }
            }
            TokenKind::DotDotDot => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::PrefixRangeTo, expr: Box::new(expr), span }
            }
            TokenKind::DotDotLt => {
                self.advance();
                let expr = self.parse_prefix_expr();
                Expr::Unary { op: UnaryOp::PrefixRangeUntil, expr: Box::new(expr), span }
            }
            _ => self.parse_postfix_expr(),
        }
    }

    fn parse_postfix_expr(&mut self) -> Expr {
        let mut expr = self.parse_primary_expr();
        loop {
            let span = expr.span();

            // 1. `.member` or `.0` tuple element (allowed across newlines for SwiftUI modifier
            //    chains!)
            if matches!(self.cur().kind, TokenKind::Dot | TokenKind::QuestionDot) {
                let optional_chain = matches!(self.cur().kind, TokenKind::QuestionDot);
                self.advance();
                let member_name = match &self.cur().kind {
                    TokenKind::Ident(s) => {
                        let out = s.clone();
                        self.advance();
                        out
                    }
                    TokenKind::Int(idx) => {
                        let out = idx.to_string();
                        self.advance();
                        out
                    }
                    _ => self.expect_ident("member name"),
                };
                expr = match expr {
                    Expr::Binding { target, span: bspan } => Expr::Binding {
                        target: Box::new(Expr::Member {
                            target,
                            optional_chain,
                            name: member_name,
                            span,
                        }),
                        span: bspan,
                    },
                    other => Expr::Member {
                        target: Box::new(other),
                        optional_chain,
                        name: member_name,
                        span,
                    },
                };
                continue;
            }

            // 2. Postfix `!` force-unwrap (same line, no space before `!`)
            if matches!(self.cur().kind, TokenKind::Bang)
                && !self.cur().had_space_before
                && !self.cur().had_newline_before
            {
                self.advance();
                expr = Expr::Unary { op: UnaryOp::ForceUnwrap, expr: Box::new(expr), span };
                continue;
            }

            // 3. Optional subscript `opt?[idx]`
            if matches!(self.cur().kind, TokenKind::Question)
                && !self.cur().had_space_before
                && !self.cur().had_newline_before
                && matches!(self.peek_at(1).kind, TokenKind::LBracket)
                && !self.peek_at(1).had_space_before
            {
                self.advance(); // `?`
                let args = self.parse_subscript_args();
                expr = match expr {
                    Expr::Binding { target, span: bspan } => Expr::Binding {
                        target: Box::new(Expr::Subscript {
                            target,
                            optional_chain: true,
                            args,
                            span,
                        }),
                        span: bspan,
                    },
                    other => Expr::Subscript {
                        target: Box::new(other),
                        optional_chain: true,
                        args,
                        span,
                    },
                };
                continue;
            }

            // 4. Subscript `target[idx]` (same line)
            if matches!(self.cur().kind, TokenKind::LBracket) && !self.cur().had_newline_before {
                let args = self.parse_subscript_args();
                expr = match expr {
                    Expr::Binding { target, span: bspan } => Expr::Binding {
                        target: Box::new(Expr::Subscript {
                            target,
                            optional_chain: false,
                            args,
                            span,
                        }),
                        span: bspan,
                    },
                    other => Expr::Subscript {
                        target: Box::new(other),
                        optional_chain: false,
                        args,
                        span,
                    },
                };
                continue;
            }

            // 5. Generic call specialization `Array<Int>(...)` or `Optional<String>.none`
            let type_args = if matches!(self.cur().kind, TokenKind::Lt)
                && !self.cur().had_space_before
                && !self.cur().had_newline_before
            {
                self.try_parse_call_generic_args()
            } else {
                Vec::new()
            };
            if !type_args.is_empty() && matches!(self.cur().kind, TokenKind::Dot) {
                // e.g. `Optional<Int>.none` -> keep chaining on `.none`
                continue;
            }

            // 6. Function/View call `callee(args)` + optional trailing closure(s), OR paren-less
            //    trailing closure `VStack { ... }` / `.padding { ... }`
            if (!type_args.is_empty() || !self.cur().had_newline_before)
                && matches!(self.cur().kind, TokenKind::LParen)
            {
                let args = self.parse_call_args();
                let (trailing_closure, additional_trailing_closures) =
                    if self.allow_trailing_closure {
                        // After `f(...)`, Swift also takes a `{` on the next line as the
                        // trailing closure (the layout swift-format emits for long calls).
                        self.parse_trailing_closures_after_args()
                    } else {
                        (None, Vec::new())
                    };
                expr = Expr::Call {
                    callee: Box::new(expr),
                    type_args,
                    args,
                    trailing_closure,
                    additional_trailing_closures,
                    span,
                };
                continue;
            }

            if self.allow_trailing_closure
                && !self.cur().had_newline_before
                && matches!(self.cur().kind, TokenKind::LBrace)
                && can_attach_trailing_closure(&expr)
            {
                let first_closure = self.parse_closure_expr();
                let additional = self.parse_additional_trailing_closures();
                expr = Expr::Call {
                    callee: Box::new(expr),
                    type_args,
                    args: Vec::new(),
                    trailing_closure: Some(Box::new(first_closure)),
                    additional_trailing_closures: additional,
                    span,
                };
                continue;
            }

            break;
        }
        expr
    }

    fn try_parse_call_generic_args(&mut self) -> Vec<String> {
        let saved = self.pos;
        let diag_before = self.sink.diagnostics().len();
        let gargs = self.parse_generic_params();
        if !gargs.is_empty()
            && self.sink.diagnostics().len() == diag_before
            && !self.cur().had_newline_before
            && matches!(self.cur().kind, TokenKind::LParen | TokenKind::LBrace | TokenKind::Dot)
        {
            gargs
        } else {
            self.pos = saved;
            self.sink.truncate(diag_before);
            Vec::new()
        }
    }

    fn parse_optional_trailing_closures(
        &mut self,
    ) -> (Option<Box<ClosureExpr>>, Vec<(String, ClosureExpr)>) {
        if !self.cur().had_newline_before && matches!(self.cur().kind, TokenKind::LBrace) {
            let first = self.parse_closure_expr();
            let rest = self.parse_additional_trailing_closures();
            (Some(Box::new(first)), rest)
        } else {
            (None, Vec::new())
        }
    }

    fn parse_trailing_closures_after_args(
        &mut self,
    ) -> (Option<Box<ClosureExpr>>, Vec<(String, ClosureExpr)>) {
        if matches!(self.cur().kind, TokenKind::LBrace) {
            let first = self.parse_closure_expr();
            let rest = self.parse_additional_trailing_closures();
            (Some(Box::new(first)), rest)
        } else {
            (None, Vec::new())
        }
    }

    fn parse_additional_trailing_closures(&mut self) -> Vec<(String, ClosureExpr)> {
        let mut out = Vec::new();
        while matches!(self.cur().kind, TokenKind::Ident(_))
            && matches!(self.peek_at(1).kind, TokenKind::Colon)
            && matches!(self.peek_at(2).kind, TokenKind::LBrace)
        {
            let label = self.expect_ident("trailing closure label");
            self.advance(); // `:`
            let closure = self.parse_closure_expr();
            out.push((label, closure));
        }
        out
    }

    fn parse_call_args(&mut self) -> Vec<CallArg> {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let mut args = Vec::new();
        if !self.expect_token(&TokenKind::LParen, "(") {
            self.allow_trailing_closure = prev;
            return args;
        }
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
            let a_span = self.span();
            let label = if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                let lbl = self.expect_ident("argument label");
                self.advance(); // `:`
                Some(lbl)
            } else {
                None
            };
            let value = self.parse_operator_reference().unwrap_or_else(|| self.parse_expr());
            args.push(CallArg { label, value, span: a_span });
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        self.allow_trailing_closure = prev;
        args
    }

    /// Parses a bare operator passed as a function value (`xs.reduce(0, +)`,
    /// `xs.sorted(by: >)`) into the equivalent shorthand closure `{ $0 + $1 }`.
    fn parse_operator_reference(&mut self) -> Option<Expr> {
        let op = match self.cur().kind {
            TokenKind::Plus => BinOp::Add,
            TokenKind::Minus => BinOp::Sub,
            TokenKind::Star => BinOp::Mul,
            TokenKind::Slash => BinOp::Div,
            TokenKind::Percent => BinOp::Rem,
            TokenKind::Lt => BinOp::Lt,
            TokenKind::LtEq => BinOp::LtEq,
            TokenKind::Gt => BinOp::Gt,
            TokenKind::GtEq => BinOp::GtEq,
            TokenKind::EqEq => BinOp::Eq,
            TokenKind::NotEq => BinOp::NotEq,
            TokenKind::AndAnd => BinOp::And,
            TokenKind::OrOr => BinOp::Or,
            _ => return None,
        };
        if !matches!(self.peek_at(1).kind, TokenKind::RParen | TokenKind::Comma) {
            return None;
        }
        let span = self.span();
        self.advance();
        let body = Expr::Binary {
            op,
            left: Box::new(Expr::ClosureShorthand(0, span)),
            right: Box::new(Expr::ClosureShorthand(1, span)),
            span,
        };
        Some(Expr::Closure(ClosureExpr {
            captures: Vec::new(),
            params: Vec::new(),
            return_type: None,
            body: vec![Stmt::Expr(body)],
            span,
        }))
    }

    fn parse_subscript_args(&mut self) -> Vec<CallArg> {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let mut args = Vec::new();
        if !self.expect_token(&TokenKind::LBracket, "[") {
            self.allow_trailing_closure = prev;
            return args;
        }
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBracket) {
            let a_span = self.span();
            let label = if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                let lbl = self.expect_ident("subscript label");
                self.advance();
                Some(lbl)
            } else {
                None
            };
            let value = self.parse_expr();
            args.push(CallArg { label, value, span: a_span });
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RBracket, "]");
        self.allow_trailing_closure = prev;
        args
    }

    fn parse_primary_expr(&mut self) -> Expr {
        let span = self.span();
        match &self.cur().kind {
            TokenKind::Int(v) => {
                let n = *v;
                self.advance();
                Expr::IntLit(n, span)
            }
            TokenKind::Float(v) => {
                let f = *v;
                self.advance();
                Expr::FloatLit(f, span)
            }
            TokenKind::Bool(b) => {
                let v = *b;
                self.advance();
                Expr::BoolLit(v, span)
            }
            TokenKind::Nil => {
                self.advance();
                Expr::NilLit(span)
            }
            TokenKind::StringLit(s) => {
                let val = s.clone();
                self.advance();
                Expr::StringLit(val, span)
            }
            TokenKind::StringTemplate(segs) => {
                let segs_cloned = segs.clone();
                self.advance();
                let mut parts = Vec::with_capacity(segs_cloned.len());
                for seg in segs_cloned {
                    match seg {
                        RawStringSegment::Literal(lit) => parts.push(StringPart::Literal(lit)),
                        RawStringSegment::ExprSource { source, span: sub_span } => {
                            let sub_expr =
                                parse_inline_expr(&source, self.file, sub_span, self.sink);
                            parts.push(StringPart::Interpolation(sub_expr));
                        }
                    }
                }
                Expr::StringTemplate(parts, span)
            }
            TokenKind::DollarIdent(raw) => {
                let name = raw.clone();
                self.advance();
                if let Ok(idx) = name.parse::<usize>() {
                    Expr::ClosureShorthand(idx, span)
                } else {
                    Expr::Binding { target: Box::new(Expr::Ident(name, span)), span }
                }
            }
            TokenKind::PoundIdent(name) => {
                let macro_name = name.clone();
                self.advance();
                let args = if matches!(self.cur().kind, TokenKind::LParen) {
                    self.parse_call_args()
                } else {
                    Vec::new()
                };
                Expr::MacroCall { name: macro_name, args, span }
            }
            TokenKind::Dot => {
                self.advance();
                let name = self.expect_ident("leading-dot member");
                Expr::LeadingDot { name, span }
            }
            TokenKind::Backslash => self.parse_keypath_expr(),
            TokenKind::LBracket => self.parse_array_or_dict_literal(),
            TokenKind::LParen => self.parse_paren_or_tuple_expr(),
            TokenKind::LBrace => Expr::Closure(self.parse_closure_expr()),
            TokenKind::Ident(w) if w == "self" => {
                self.advance();
                Expr::SelfRef(span)
            }
            TokenKind::Ident(w) if w == "if" => {
                let Stmt::If { conditions, then_branch, else_branch, span } = self.parse_if_stmt()
                else {
                    unreachable!()
                };
                Expr::IfExpr { conditions, then_branch, else_branch, span }
            }
            TokenKind::Ident(w) if w == "switch" => {
                let Stmt::Switch { subject, cases, span } = self.parse_switch_stmt() else {
                    unreachable!()
                };
                Expr::SwitchExpr { subject: Box::new(subject), cases, span }
            }
            TokenKind::Ident(w) => {
                let name = w.clone();
                self.advance();
                Expr::Ident(name, span)
            }
            _ => {
                self.sink.error(
                    "AE2001",
                    self.file,
                    span,
                    format!("Unexpected token `{:?}` in Swift expression.", self.cur().kind),
                );
                self.advance();
                Expr::NilLit(span)
            }
        }
    }

    fn parse_keypath_expr(&mut self) -> Expr {
        let span = self.span();
        self.advance(); // `\`
        let root = if matches!(self.cur().kind, TokenKind::Ident(_)) {
            Some(self.expect_ident("keypath root type"))
        } else {
            None
        };
        let mut path = Vec::new();
        while matches!(self.cur().kind, TokenKind::Dot | TokenKind::QuestionDot) {
            self.advance();
            path.push(self.expect_ident("keypath component"));
        }
        Expr::KeyPath { root, path, span }
    }

    fn parse_array_or_dict_literal(&mut self) -> Expr {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let span = self.span();
        self.advance(); // `[`

        // Empty array `[]`
        if matches!(self.cur().kind, TokenKind::RBracket) {
            self.advance();
            self.allow_trailing_closure = prev;
            return Expr::ArrayLit(Vec::new(), span);
        }
        // Empty dictionary `[:]`
        if matches!(self.cur().kind, TokenKind::Colon)
            && matches!(self.peek_at(1).kind, TokenKind::RBracket)
        {
            self.advance();
            self.advance();
            self.allow_trailing_closure = prev;
            return Expr::DictLit(Vec::new(), span);
        }

        let first = self.parse_expr();
        if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            let first_val = self.parse_expr();
            let mut pairs = vec![(first, first_val)];
            while matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
                if matches!(self.cur().kind, TokenKind::RBracket) {
                    break;
                }
                let k = self.parse_expr();
                let _ = self.expect_token(&TokenKind::Colon, ":");
                let v = self.parse_expr();
                pairs.push((k, v));
            }
            let _ = self.expect_token(&TokenKind::RBracket, "]");
            self.allow_trailing_closure = prev;
            return Expr::DictLit(pairs, span);
        }

        let mut items = vec![first];
        while matches!(self.cur().kind, TokenKind::Comma) {
            self.advance();
            if matches!(self.cur().kind, TokenKind::RBracket) {
                break;
            }
            items.push(self.parse_expr());
        }
        let _ = self.expect_token(&TokenKind::RBracket, "]");
        self.allow_trailing_closure = prev;
        Expr::ArrayLit(items, span)
    }

    fn parse_paren_or_tuple_expr(&mut self) -> Expr {
        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let span = self.span();
        self.advance(); // `(`

        if matches!(self.cur().kind, TokenKind::RParen) {
            self.advance();
            self.allow_trailing_closure = prev;
            return Expr::Tuple(Vec::new(), span);
        }

        let mut elems: Vec<(Option<String>, Expr)> = Vec::new();
        loop {
            let lbl = if matches!(self.cur().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                let l = self.expect_ident("tuple element label");
                self.advance();
                Some(l)
            } else {
                None
            };
            let val = self.parse_expr();
            elems.push((lbl, val));
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
                if matches!(self.cur().kind, TokenKind::RParen) {
                    break;
                }
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        self.allow_trailing_closure = prev;

        if elems.len() == 1 && elems[0].0.is_none() {
            elems.into_iter().next().unwrap().1
        } else {
            Expr::Tuple(elems, span)
        }
    }

    fn parse_closure_expr(&mut self) -> ClosureExpr {
        let span = self.span();
        if !self.expect_token(&TokenKind::LBrace, "{") {
            return ClosureExpr {
                captures: Vec::new(),
                params: Vec::new(),
                return_type: None,
                body: Vec::new(),
                span,
            };
        }

        let (captures, params, return_type) = self.try_parse_closure_signature();

        let prev = self.allow_trailing_closure;
        self.allow_trailing_closure = true;
        let mut body = Vec::new();
        self.eat_semi();
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
            if let TokenKind::PoundIdent(dir) = &self.cur().kind {
                if matches!(dir.as_str(), "if" | "elseif" | "else" | "endif") {
                    self.skip_compiler_directive_line();
                    self.eat_semi();
                    continue;
                }
            }
            let before = self.pos;
            self.parse_stmt_into(&mut body);
            self.eat_semi();
            if self.pos == before {
                let sp = self.span();
                self.sink.error(
                    "AE2001",
                    self.file,
                    sp,
                    format!("Unexpected token `{:?}` inside closure.", self.cur().kind),
                );
                self.advance();
            }
        }
        let _ = self.expect_token(&TokenKind::RBrace, "}");
        self.allow_trailing_closure = prev;

        ClosureExpr { captures, params, return_type, body, span }
    }

    /// Speculatively parses an optional capture list + closure parameter header ending in `in`.
    /// Rewinds `self.pos` and `self.sink` cleanly if no valid `... in` signature is present.
    fn try_parse_closure_signature(&mut self) -> (Vec<String>, Vec<ClosureParam>, Option<String>) {
        let saved = self.pos;
        let diag_count_before = self.sink.diagnostics().len();
        let (captures, params, return_type, ok) = self.try_parse_closure_signature_inner();
        if ok && self.sink.diagnostics().len() == diag_count_before {
            (captures, params, return_type)
        } else {
            self.pos = saved;
            self.sink.truncate(diag_count_before);
            (Vec::new(), Vec::new(), None)
        }
    }

    fn try_parse_closure_signature_inner(
        &mut self,
    ) -> (Vec<String>, Vec<ClosureParam>, Option<String>, bool) {
        let mut captures = Vec::new();
        if matches!(self.cur().kind, TokenKind::LBracket) {
            self.advance();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBracket) {
                let _ = self.eat_ident("weak");
                let _ = self.eat_ident("unowned");
                if let TokenKind::Ident(c) = &self.cur().kind {
                    captures.push(c.clone());
                    self.advance();
                } else {
                    return (Vec::new(), Vec::new(), None, false);
                }
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            if !matches!(self.cur().kind, TokenKind::RBracket) {
                return (Vec::new(), Vec::new(), None, false);
            }
            self.advance();
        }

        let mut params = Vec::new();
        if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                if matches!(self.cur().kind, TokenKind::LParen) {
                    self.advance();
                    let mut tup = Vec::new();
                    while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                        if let TokenKind::Ident(n) = &self.cur().kind {
                            tup.push(n.clone());
                            self.advance();
                        } else {
                            return (Vec::new(), Vec::new(), None, false);
                        }
                        if matches!(self.cur().kind, TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    if !matches!(self.cur().kind, TokenKind::RParen) {
                        return (Vec::new(), Vec::new(), None, false);
                    }
                    self.advance();
                    if matches!(self.cur().kind, TokenKind::Colon) {
                        self.advance();
                        let _ = self.parse_type_annotation();
                    }
                    params.push(ClosureParam::Tuple(tup));
                } else if let TokenKind::Ident(n) = &self.cur().kind {
                    let name = n.clone();
                    self.advance();
                    let ty = if matches!(self.cur().kind, TokenKind::Colon) {
                        self.advance();
                        Some(self.parse_type_annotation())
                    } else {
                        None
                    };
                    params.push(ClosureParam::Single { name, type_ann: ty });
                } else {
                    return (Vec::new(), Vec::new(), None, false);
                }
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            if !matches!(self.cur().kind, TokenKind::RParen) {
                return (Vec::new(), Vec::new(), None, false);
            }
            self.advance();
        } else if (matches!(self.cur().kind, TokenKind::Ident(_)) && !self.check_ident("in"))
            || matches!(self.cur().kind, TokenKind::DollarIdent(_))
        {
            loop {
                // `ForEach($items) { $item in ... }` binds a projected element binding.
                let name = match &self.cur().kind {
                    TokenKind::Ident(n) if n == "in" => break,
                    TokenKind::Ident(n) => n.clone(),
                    TokenKind::DollarIdent(n) => format!("${n}"),
                    _ => return (Vec::new(), Vec::new(), None, false),
                };
                self.advance();
                params.push(ClosureParam::Single { name, type_ann: None });
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }

        let _ = self.eat_ident("async");
        let _ = self.eat_ident("throws");
        let return_type = if matches!(self.cur().kind, TokenKind::Arrow) {
            self.advance();
            Some(self.parse_type_annotation())
        } else {
            None
        };

        let found_in = self.eat_ident("in");
        (captures, params, return_type, found_in)
    }
}

fn can_attach_trailing_closure(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Ident(_, _) | Expr::Member { .. } | Expr::LeadingDot { .. } | Expr::Call { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_swiftui_screen_modifiers_bindings_and_multiple_trailing_closures() {
        let src = r#"
import SwiftUI

enum TodoFilter: String, CaseIterable, Identifiable {
    case all = "All"
    case active = "Active"
    case completed = "Completed"
    var id: String { rawValue }
}

struct TodoItem: Identifiable, Equatable {
    let id: Int
    var title: String
    var done: Bool = false
}

@Screen(title: "SwiftUI Todo")
struct TodoScreen: View {
    @State private var items: [TodoItem] = [
        TodoItem(id: 1, title: "Ship Swift compiler", done: true)
    ]
    @State private var query: String = ""
    @AppStorage("filter") private var filter: String = "All"
    @Environment(\.colorScheme) private var colorScheme

    var visibleItems: [TodoItem] {
        items.filter { !$0.done || filter == "All" }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            TextField("Add a task...", text: $query)
                .padding(12)
                .background(Color(hex: 0xFF1E293B))
                .cornerRadius(8)

            if let first = visibleItems.first, !first.title.isEmpty {
                Text("Top: \(first.title)")
                    .font(.system(size: 14, weight: .semibold))
            }

            ForEach(visibleItems, id: \.id) { item in
                HStack {
                    Text(item.title)
                    Spacer()
                }
            }

            Button {
                guard !query.isEmpty else { return }
                items.append(TodoItem(id: items.count + 1, title: query))
                query = ""
            } label: {
                Text("Add Task")
                    .frame(maxWidth: .infinity)
            }
        }
        .padding(16)
    }
}

#Preview("Dark") {
    TodoScreen()
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let ast = parse_swift_file(src, "TodoScreen.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics:\n{}", sink.to_text());
        assert_eq!(ast.imports.len(), 1);
        assert_eq!(ast.imports[0].path, "SwiftUI");
        assert_eq!(ast.declarations.len(), 3);
        assert_eq!(ast.previews.len(), 1);

        let TopDecl::Struct(screen) = &ast.declarations[2] else {
            panic!("expected struct TodoScreen");
        };
        assert!(screen.is_view());
        assert!(screen.screen_attribute().is_some());
        assert_eq!(screen.properties.len(), 6); // 4 stored/wrapped + visibleItems + body
        let body = screen.body_property().expect("body property");
        assert_eq!(body.getter.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn parses_keyword_argument_labels_and_generic_comparisons_cleanly() {
        let src = r#"
import SwiftUI

struct SliderAndTimerScreen: View {
    @State private var vol: Double = 50
    @State private var low: Int = 1
    @State private var high: Int = 10

    var body: some View {
        VStack {
            if low < 5 && high > 2 {
                Slider(value: $vol, in: 0...100, step: 5)
            }
        }
        .task {
            try? await Task.sleep(for: .milliseconds(500))
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let ast = parse_swift_file(src, "SliderAndTimerScreen.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics:\n{}", sink.to_text());
        assert_eq!(ast.declarations.len(), 1);
    }

    #[test]
    fn parses_hex_member_nested_tuple_multi_let_and_spaceless_comparisons() {
        let src = r#"
import SwiftUI

struct EdgeCaseScreen: View {
    @State private var a = 1, b = 5, c = 10, d = 2
    let nested = ((10, 20), 30)

    private var headerSection: some View {
        let cx = 100, cy = 200
        let hexLabel = 0xFF.description
        let hexFloat = 0x1.8p2
        let innerVal = nested.0.1
        let computed = [1, 2, 3].map { (a + b) * $0 }
        return Text("\(cx),\(cy),\(hexLabel),\(hexFloat),\(innerVal),\(computed.count)")
    }

    var body: some View {
        VStack {
            if a<b && c>d {
                headerSection
            }
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let ast = parse_swift_file(src, "EdgeCaseScreen.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics:\n{}", sink.to_text());
        let TopDecl::Struct(s) = &ast.declarations[0] else {
            panic!("expected struct");
        };
        // 4 `@State` bindings (`a, b, c, d`) + `nested` + `headerSection` + `body` = 7
        assert_eq!(s.properties.len(), 7);
    }

    #[test]
    fn parses_projected_member_bindings_and_inout_prefix_args() {
        let src = r#"
import SwiftUI

struct BindingAndInOutScreen: View {
    @State private var item = (done: false, count: 1)

    func bump(_ x: inout Int) {
        x += 1
    }

    var body: some View {
        VStack {
            Toggle("Done", isOn: $item.done)
            Button("Bump") {
                bump(&item.count)
            }
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let ast = parse_swift_file(src, "BindingAndInOutScreen.swift", &mut sink);
        assert!(sink.is_empty(), "unexpected diagnostics:\n{}", sink.to_text());
        let TopDecl::Struct(s) = &ast.declarations[0] else {
            panic!("expected struct");
        };
        assert_eq!(s.methods.len(), 1);
        assert!(s.methods[0].params[0].is_inout);
    }
}

/// The element labels of a labeled tuple type (`(label: String, x: CGFloat)`), or `None` when
/// any element is unlabeled.
fn tuple_type_labels(ty: &str) -> Option<Vec<String>> {
    let inner = ty.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, c) in inner.char_indices() {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    if parts.len() < 2 {
        return None;
    }
    parts
        .into_iter()
        .map(|p| {
            let (label, _) = p.split_once(':')?;
            let label = label.trim();
            (!label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '_'))
                .then(|| label.to_string())
        })
        .collect()
}

/// Gives unlabeled tuple literals the labels of the declared tuple type, as Swift does:
/// `let options: [(label: String, x: CGFloat)] = [("A", 78)]` makes `options[0].label` "A".
/// Covers a tuple and an array of tuples.
fn label_tuple_literals(expr: Expr, ty: &str) -> Expr {
    let ty = ty.trim();
    if let Some(labels) = tuple_type_labels(ty) {
        return match expr {
            Expr::Tuple(elems, span)
                if elems.len() == labels.len() && elems.iter().all(|(l, _)| l.is_none()) =>
            {
                Expr::Tuple(
                    elems.into_iter().zip(labels).map(|((_, v), l)| (Some(l), v)).collect(),
                    span,
                )
            }
            other => other,
        };
    }
    if let Some(elem_ty) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        if tuple_type_labels(elem_ty).is_some() {
            if let Expr::ArrayLit(items, span) = expr {
                return Expr::ArrayLit(
                    items.into_iter().map(|e| label_tuple_literals(e, elem_ty)).collect(),
                    span,
                );
            }
        }
    }
    expr
}
