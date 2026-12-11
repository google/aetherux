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

//! Recursive-descent Kotlin parser producing `KotlinFile` for `@Composable`
//! functions, `@Screen` classes, `Modifier` chains, lambdas, and expressions.

use crate::ast::{
    Annotation, AssignOp, BinOp, CallArg, ClassDecl, CompanionDecl, Expr, FunDecl, ImportDecl,
    KotlinFile, LambdaExpr, LambdaParam, ParamDecl, PropDecl, Stmt, StringPart, TopDecl, UnaryOp,
    WhenBranch, WhenCond,
};
use crate::diag::{ComposeDiagnosticSink, Span};
use crate::lexer::{tokenize, RawStringSegment, Token, TokenKind};

/// Parse a Kotlin source string into a `KotlinFile`.
pub fn parse_kotlin_file(source: &str, file: &str, sink: &mut ComposeDiagnosticSink) -> KotlinFile {
    let tokens = tokenize(source, file, sink);
    let mut parser = Parser::new(&tokens, file, sink);
    parser.parse_file()
}

/// Parse a standalone Kotlin expression (e.g. inside `${...}`).
pub fn parse_kotlin_expr(
    source: &str,
    file: &str,
    base_span: Span,
    sink: &mut ComposeDiagnosticSink,
) -> Expr {
    let mut sub_sink = ComposeDiagnosticSink::new();
    let tokens = tokenize(source, file, &mut sub_sink);
    for mut d in sub_sink.diagnostics().iter().cloned() {
        d.span.line = base_span.line + d.span.line.saturating_sub(1);
        d.span.offset += base_span.offset;
        sink.report(d.code, d.severity, d.file, d.span, d.message, d.suggestion);
    }
    let mut parser = Parser::new(&tokens, file, sink);
    parser.parse_expr()
}

struct Parser<'a, 'b> {
    tokens: &'a [Token],
    pos: usize,
    file: &'a str,
    sink: &'b mut ComposeDiagnosticSink,
    /// Local `class` / `data class` declarations found inside function bodies. They are
    /// hoisted to top-level declarations, which is equivalent for UI lowering.
    hoisted_classes: Vec<ClassDecl>,
}

impl<'a, 'b> Parser<'a, 'b> {
    fn new(tokens: &'a [Token], file: &'a str, sink: &'b mut ComposeDiagnosticSink) -> Self {
        Self { tokens, pos: 0, file, sink, hoisted_classes: Vec::new() }
    }

    /// True when the cursor is at a local class declaration (`data class X`, `class X`,
    /// `enum class X`, `private data class X`).
    fn at_local_class_decl(&self) -> bool {
        let mut i = 0;
        while let TokenKind::Ident(w) = &self.peek_at(i).kind {
            match w.as_str() {
                "data" | "enum" | "private" | "internal" | "sealed" | "open" => i += 1,
                "class" => {
                    return matches!(self.peek_at(i + 1).kind, TokenKind::Ident(_));
                }
                _ => return false,
            }
        }
        false
    }

    fn cur(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens.get(self.pos + offset).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn is_eof(&self) -> bool {
        matches!(self.cur().kind, TokenKind::Eof)
    }

    fn advance(&mut self) -> &Token {
        let tok = self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap());
        if !matches!(tok.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        tok
    }

    fn check_ident(&self, kw: &str) -> bool {
        matches!(&self.cur().kind, TokenKind::Ident(s) if s == kw)
    }

    fn match_ident(&mut self, kw: &str) -> bool {
        if self.check_ident(kw) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn skip_semis(&mut self) {
        while matches!(self.cur().kind, TokenKind::Semi) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: &TokenKind, desc: &str) -> Span {
        if &self.cur().kind == expected {
            self.advance().span
        } else {
            let span = self.cur().span;
            self.sink.error(
                "AE2001",
                self.file,
                span,
                format!("Expected {desc}, found `{:?}`.", self.cur().kind),
            );
            span
        }
    }

    fn expect_ident(&mut self, desc: &str) -> (String, Span) {
        let span = self.cur().span;
        if let TokenKind::Ident(name) = self.cur().kind.clone() {
            self.advance();
            (name, span)
        } else {
            self.sink.error(
                "AE2001",
                self.file,
                span,
                format!("Expected {desc}, found `{:?}`.", self.cur().kind),
            );
            self.advance();
            ("_error_".to_string(), span)
        }
    }

    fn parse_file(&mut self) -> KotlinFile {
        let mut file = KotlinFile::default();
        self.skip_semis();

        // File-level annotations `@file:Screen(...)`
        while matches!(self.cur().kind, TokenKind::At)
            && matches!(&self.peek_at(1).kind, TokenKind::Ident(t) if t == "file")
            && matches!(self.peek_at(2).kind, TokenKind::Colon)
        {
            file.file_annotations.push(self.parse_annotation());
            self.skip_semis();
        }

        // Package declaration
        if self.match_ident("package") {
            file.package_name = Some(self.parse_qualified_name());
            self.skip_semis();
        }

        // Additional file annotations after package (if any)
        while matches!(self.cur().kind, TokenKind::At)
            && matches!(&self.peek_at(1).kind, TokenKind::Ident(t) if t == "file")
            && matches!(self.peek_at(2).kind, TokenKind::Colon)
        {
            file.file_annotations.push(self.parse_annotation());
            self.skip_semis();
        }

        // Import declarations
        while self.match_ident("import") {
            let start = self.peek_at(0).span;
            let mut path = String::new();
            let mut is_wildcard = false;
            loop {
                if let TokenKind::Ident(seg) = self.cur().kind.clone() {
                    self.advance();
                    if !path.is_empty() {
                        path.push('.');
                    }
                    path.push_str(&seg);
                } else if matches!(self.cur().kind, TokenKind::Star) {
                    self.advance();
                    is_wildcard = true;
                    break;
                } else {
                    break;
                }
                if matches!(self.cur().kind, TokenKind::Dot) {
                    self.advance();
                } else {
                    break;
                }
            }
            let alias = if !self.cur().had_newline_before && self.match_ident("as") {
                let (a, _) = self.expect_ident("import alias");
                Some(a)
            } else {
                None
            };
            file.imports.push(ImportDecl { path, is_wildcard, alias, span: start });
            self.skip_semis();
        }

        // Top-level declarations and statements
        while !self.is_eof() {
            self.skip_semis();
            if self.is_eof() {
                break;
            }
            let start_pos = self.pos;
            let annotations = self.parse_annotations();
            let modifiers = self.parse_modifiers();

            if self.check_ident("fun") {
                let mut fun_decl = self.parse_fun_decl(annotations);
                let _ = modifiers;
                if fun_decl.annotations.iter().any(|a| a.target.as_deref() == Some("file")) {
                    for a in &fun_decl.annotations {
                        if a.target.as_deref() == Some("file") {
                            file.file_annotations.push(a.clone());
                        }
                    }
                    fun_decl.annotations.retain(|a| a.target.as_deref() != Some("file"));
                }
                file.declarations.push(TopDecl::Fun(fun_decl));
            } else if self.check_ident("class")
                || self.check_ident("interface")
                || self.check_ident("object")
            {
                let class_decl = self.parse_class_decl(annotations, &modifiers);
                file.declarations.push(TopDecl::Class(class_decl));
            } else if self.check_ident("val") || self.check_ident("var") {
                let prop_decl = self.parse_prop_decl(annotations);
                file.declarations.push(TopDecl::Property(prop_decl));
            } else if self.check_ident("typealias") {
                // Skip `typealias Name = Type`
                self.advance();
                let _ = self.expect_ident("typealias name");
                if matches!(self.cur().kind, TokenKind::Lt) {
                    self.skip_type_args();
                }
                if matches!(self.cur().kind, TokenKind::Assign) {
                    self.advance();
                    let _ = self.parse_type_ref();
                }
            } else {
                // Top-level statement (e.g. `.kts` script or syntax error recovery)
                let stmt = self.parse_stmt();
                file.top_statements.push(stmt);
            }

            if self.pos == start_pos && !self.is_eof() {
                let bad = self.advance().clone();
                self.sink.error(
                    "AE2001",
                    self.file,
                    bad.span,
                    format!("Unexpected token `{:?}` at top level.", bad.kind),
                );
            }
            self.skip_semis();
        }

        for cls in std::mem::take(&mut self.hoisted_classes) {
            file.declarations.push(TopDecl::Class(cls));
        }
        file
    }

    fn parse_qualified_name(&mut self) -> String {
        let mut out = String::new();
        loop {
            if let TokenKind::Ident(seg) = self.cur().kind.clone() {
                self.advance();
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(&seg);
            } else {
                break;
            }
            if matches!(self.cur().kind, TokenKind::Dot)
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                self.advance();
            } else {
                break;
            }
        }
        out
    }

    fn is_function_type_parens(&self) -> bool {
        if !matches!(self.cur().kind, TokenKind::LParen) {
            return false;
        }
        let mut depth = 0usize;
        let mut idx = self.pos;
        while idx < self.tokens.len() {
            match self.tokens[idx].kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self
                            .tokens
                            .get(idx + 1)
                            .is_some_and(|t| matches!(t.kind, TokenKind::Arrow));
                    }
                }
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_annotations(&mut self) -> Vec<Annotation> {
        let mut list = Vec::new();
        while matches!(self.cur().kind, TokenKind::At) {
            list.push(self.parse_annotation());
        }
        list
    }

    fn parse_annotation(&mut self) -> Annotation {
        let start = self.expect(&TokenKind::At, "`@`");
        let mut target = None;
        if matches!(self.peek_at(1).kind, TokenKind::Colon) {
            let (t, _) = self.expect_ident("annotation target");
            self.advance(); // `:`
            target = Some(t);
        }
        let name = self.parse_qualified_name();
        let mut args = Vec::new();
        if !self.cur().had_newline_before
            && matches!(self.cur().kind, TokenKind::LParen)
            && !self.is_function_type_parens()
        {
            args = self.parse_call_args();
        }
        Annotation { target, name, args, span: start }
    }

    fn parse_modifiers(&mut self) -> Vec<String> {
        let mut mods = Vec::new();
        while let TokenKind::Ident(w) = &self.cur().kind {
            if matches!(
                self.peek_at(1).kind,
                TokenKind::Colon | TokenKind::Assign | TokenKind::Comma | TokenKind::RParen
            ) {
                break;
            }
            match w.as_str() {
                "private" | "public" | "internal" | "protected" | "override" | "open"
                | "abstract" | "final" | "data" | "enum" | "sealed" | "inner" | "value"
                | "inline" | "noinline" | "crossinline" | "reified" | "suspend" | "tailrec"
                | "operator" | "infix" | "external" | "const" | "lateinit" => {
                    mods.push(w.clone());
                    self.advance();
                    // Allow annotations interleaved with modifiers
                    while matches!(self.cur().kind, TokenKind::At) {
                        let _ = self.parse_annotation();
                    }
                }
                _ => break,
            }
        }
        mods
    }

    fn parse_fun_decl(&mut self, mut annotations: Vec<Annotation>) -> FunDecl {
        let start = self.cur().span;
        self.expect_ident("`fun`");
        // Optional type parameters `fun <T> ...`
        if matches!(self.cur().kind, TokenKind::Lt) {
            self.skip_type_args();
        }
        // Extra annotations before function name
        annotations.extend(self.parse_annotations());

        // Check for receiver type `fun Modifier.foo(...)`, `fun ColumnScope.bar(...)`,
        // or qualified `fun androidx.compose.ui.graphics.drawscope.DrawScope.baz(...)`
        let (first_name, _) = self.expect_ident("function or receiver name");
        let (receiver_type, name) = if matches!(self.cur().kind, TokenKind::Dot) {
            let mut prev_seg = first_name;
            let mut last_seg = String::new();
            while matches!(self.cur().kind, TokenKind::Dot) {
                self.advance();
                let (seg, _) = self.expect_ident("function or receiver segment");
                if !last_seg.is_empty() {
                    prev_seg = last_seg;
                }
                last_seg = seg;
            }
            (Some(prev_seg), last_seg)
        } else {
            (None, first_name)
        };

        let params = if matches!(self.cur().kind, TokenKind::LParen) {
            self.parse_param_list()
        } else {
            Vec::new()
        };

        let return_type = if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            Some(self.parse_type_ref())
        } else {
            None
        };

        let mut body = Vec::new();
        let mut expr_body = None;
        if matches!(self.cur().kind, TokenKind::LBrace) {
            body = self.parse_block();
        } else if matches!(self.cur().kind, TokenKind::Assign) {
            self.advance();
            expr_body = Some(self.parse_expr());
        }

        FunDecl {
            annotations,
            receiver_type,
            name,
            params,
            return_type,
            body,
            expr_body,
            span: start,
        }
    }

    fn parse_class_decl(
        &mut self,
        annotations: Vec<Annotation>,
        modifiers: &[String],
    ) -> ClassDecl {
        let start = self.cur().span;
        let is_data = modifiers.iter().any(|m| m == "data");
        let is_enum = modifiers.iter().any(|m| m == "enum");
        let is_object = self.check_ident("object");
        self.advance(); // `class`, `interface`, or `object`

        let (name, _) = self.expect_ident("class or object name");
        if matches!(self.cur().kind, TokenKind::Lt) {
            self.skip_type_args();
        }

        // Optional `constructor` keyword
        let _ = self.parse_annotations();
        let _ = self.parse_modifiers();
        self.match_ident("constructor");

        let primary_params = if matches!(self.cur().kind, TokenKind::LParen) {
            self.parse_param_list()
        } else {
            Vec::new()
        };

        let mut supertypes = Vec::new();
        if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            loop {
                let st = self.parse_type_ref();
                if !st.is_empty() {
                    supertypes.push(st);
                }
                if matches!(self.cur().kind, TokenKind::LParen) {
                    let _ = self.parse_call_args();
                }
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }

        let mut properties = Vec::new();
        let mut methods = Vec::new();
        let mut companion = None;
        let mut enum_entries = Vec::new();
        let mut enum_entry_args = Vec::new();

        if matches!(self.cur().kind, TokenKind::LBrace) {
            self.advance(); // `{`
            self.skip_semis();

            if is_enum {
                while !self.is_eof()
                    && !matches!(self.cur().kind, TokenKind::RBrace | TokenKind::Semi)
                {
                    let _ = self.parse_annotations();
                    if let TokenKind::Ident(entry_name) = self.cur().kind.clone() {
                        if entry_name == "fun"
                            || entry_name == "val"
                            || entry_name == "var"
                            || entry_name == "companion"
                        {
                            break;
                        }
                        self.advance();
                        enum_entries.push(entry_name);
                        let entry_args = if matches!(self.cur().kind, TokenKind::LParen) {
                            self.parse_call_args()
                        } else {
                            Vec::new()
                        };
                        enum_entry_args.push(entry_args);
                        if matches!(self.cur().kind, TokenKind::LBrace) {
                            let _ = self.parse_block();
                        }
                        if matches!(self.cur().kind, TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                self.skip_semis();
            }

            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                self.skip_semis();
                if matches!(self.cur().kind, TokenKind::RBrace) {
                    break;
                }
                let pos_before = self.pos;
                let mem_anns = self.parse_annotations();
                let mem_mods = self.parse_modifiers();

                if self.check_ident("companion") {
                    let comp_span = self.cur().span;
                    self.advance(); // `companion`
                    self.match_ident("object");
                    // Optional companion name
                    if matches!(self.cur().kind, TokenKind::Ident(_))
                        && !matches!(self.cur().kind, TokenKind::LBrace)
                    {
                        self.advance();
                    }
                    let mut comp = CompanionDecl {
                        properties: Vec::new(),
                        methods: Vec::new(),
                        span: comp_span,
                    };
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        self.advance();
                        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                            self.skip_semis();
                            if matches!(self.cur().kind, TokenKind::RBrace) {
                                break;
                            }
                            let c_pos = self.pos;
                            let c_anns = self.parse_annotations();
                            let _c_mods = self.parse_modifiers();
                            if self.check_ident("fun") {
                                comp.methods.push(self.parse_fun_decl(c_anns));
                            } else if self.check_ident("val") || self.check_ident("var") {
                                comp.properties.push(self.parse_prop_decl(c_anns));
                            } else {
                                let _ = self.parse_stmt();
                            }
                            if self.pos == c_pos {
                                self.advance();
                            }
                        }
                        self.expect(&TokenKind::RBrace, "`}`");
                    }
                    companion = Some(Box::new(comp));
                } else if self.check_ident("fun") {
                    methods.push(self.parse_fun_decl(mem_anns));
                } else if self.check_ident("val") || self.check_ident("var") {
                    properties.push(self.parse_prop_decl(mem_anns));
                } else if self.check_ident("init") {
                    self.advance();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        let _ = self.parse_block();
                    }
                } else if self.check_ident("class")
                    || self.check_ident("object")
                    || self.check_ident("interface")
                {
                    let _ = self.parse_class_decl(mem_anns, &mem_mods);
                } else {
                    let _ = self.parse_stmt();
                }

                if self.pos == pos_before {
                    self.advance();
                }
                self.skip_semis();
            }
            self.expect(&TokenKind::RBrace, "`}`");
        }

        ClassDecl {
            annotations,
            is_data,
            is_enum,
            is_object,
            name,
            primary_params,
            supertypes,
            properties,
            methods,
            companion,
            enum_entries,
            enum_entry_args,
            span: start,
        }
    }

    fn parse_param_list(&mut self) -> Vec<ParamDecl> {
        let mut params = Vec::new();
        self.expect(&TokenKind::LParen, "`(`");
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
            let start = self.cur().span;
            let annotations = self.parse_annotations();
            let _mods = self.parse_modifiers();
            let is_val = self.match_ident("val");
            let is_var = if !is_val { self.match_ident("var") } else { false };
            let _is_vararg = self.match_ident("vararg");
            let (name, _) = self.expect_ident("parameter name");
            let type_ann = if matches!(self.cur().kind, TokenKind::Colon) {
                self.advance();
                Some(self.parse_type_ref())
            } else {
                None
            };
            let default_value = if matches!(self.cur().kind, TokenKind::Assign) {
                self.advance();
                Some(self.parse_expr())
            } else {
                None
            };
            params.push(ParamDecl {
                annotations,
                is_val,
                is_var,
                name,
                type_ann,
                default_value,
                span: start,
            });
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`");
        params
    }

    fn parse_prop_decl(&mut self, annotations: Vec<Annotation>) -> PropDecl {
        let start = self.cur().span;
        let is_var = if self.match_ident("var") {
            true
        } else {
            self.match_ident("val");
            false
        };

        let mut destructured_names = Vec::new();
        let name = if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                let (dname, _) = self.expect_ident("destructured variable name");
                if matches!(self.cur().kind, TokenKind::Colon) {
                    self.advance();
                    let _ = self.parse_type_ref();
                }
                destructured_names.push(dname);
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect(&TokenKind::RParen, "`)`");
            destructured_names.first().cloned().unwrap_or_default()
        } else {
            let (n, _) = self.expect_ident("property name");
            n
        };

        let type_ann = if matches!(self.cur().kind, TokenKind::Colon) {
            self.advance();
            Some(self.parse_type_ref())
        } else {
            None
        };

        let mut is_by_delegate = false;
        let init = if matches!(self.cur().kind, TokenKind::Assign) {
            self.advance();
            Some(self.parse_expr())
        } else if self.match_ident("by") {
            is_by_delegate = true;
            Some(self.parse_expr())
        } else {
            None
        };

        // Optional getter `get() = ...` or `get() { ... }`
        if self.check_ident("get") && matches!(self.peek_at(1).kind, TokenKind::LParen) {
            self.advance(); // `get`
            self.advance(); // `(`
            self.expect(&TokenKind::RParen, "`)`");
            if matches!(self.cur().kind, TokenKind::Assign) {
                self.advance();
                let expr = self.parse_expr();
                return PropDecl {
                    annotations,
                    is_var,
                    is_by_delegate,
                    name,
                    destructured_names,
                    type_ann,
                    init: Some(expr),
                    span: start,
                };
            } else if matches!(self.cur().kind, TokenKind::LBrace) {
                let stmts = self.parse_block();
                if stmts.len() == 1 {
                    match &stmts[0] {
                        Stmt::Return { value: Some(expr), .. } | Stmt::Expr(expr) => {
                            return PropDecl {
                                annotations,
                                is_var,
                                is_by_delegate,
                                name,
                                destructured_names,
                                type_ann,
                                init: Some(expr.clone()),
                                span: start,
                            };
                        }
                        _ => {}
                    }
                }
            }
        }

        PropDecl {
            annotations,
            is_var,
            is_by_delegate,
            name,
            destructured_names,
            type_ann,
            init,
            span: start,
        }
    }

    fn parse_type_ref(&mut self) -> String {
        let mut out = String::new();
        while matches!(self.cur().kind, TokenKind::At) {
            let ann = self.parse_annotation();
            out.push('@');
            out.push_str(&ann.name);
            out.push(' ');
        }
        // Function type `(A, B) -> C`
        if matches!(self.cur().kind, TokenKind::LParen) {
            out.push('(');
            self.advance();
            let mut depth = 1usize;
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
                    TokenKind::Ident(s) => {
                        out.push_str(s);
                        self.advance();
                    }
                    TokenKind::Comma => {
                        out.push_str(", ");
                        self.advance();
                    }
                    TokenKind::Colon => {
                        out.push_str(": ");
                        self.advance();
                    }
                    TokenKind::Arrow => {
                        out.push_str(" -> ");
                        self.advance();
                    }
                    TokenKind::Question => {
                        out.push('?');
                        self.advance();
                    }
                    _ => {
                        self.advance();
                    }
                }
            }
            if matches!(self.cur().kind, TokenKind::Arrow) {
                self.advance();
                out.push_str(" -> ");
                out.push_str(&self.parse_type_ref());
            }
            if matches!(self.cur().kind, TokenKind::Question) {
                self.advance();
                out.push('?');
            }
            return out;
        }

        let qname = self.parse_qualified_name();
        out.push_str(&qname);
        if matches!(self.cur().kind, TokenKind::Lt) {
            out.push_str(&self.read_type_args_string());
        }
        if matches!(self.cur().kind, TokenKind::Dot) {
            self.advance();
            out.push('.');
            out.push_str(&self.parse_type_ref());
        }
        if matches!(self.cur().kind, TokenKind::Question) {
            self.advance();
            out.push('?');
        }
        out
    }

    fn skip_type_args(&mut self) {
        let _ = self.read_type_args_string();
    }

    fn read_type_args_string(&mut self) -> String {
        if !matches!(self.cur().kind, TokenKind::Lt) {
            return String::new();
        }
        let mut out = String::from("<");
        self.advance();
        let mut depth = 1usize;
        while !self.is_eof() && depth > 0 {
            match &self.cur().kind {
                TokenKind::Lt => {
                    depth += 1;
                    out.push('<');
                    self.advance();
                }
                TokenKind::Gt => {
                    depth -= 1;
                    out.push('>');
                    self.advance();
                }
                TokenKind::Ident(s) => {
                    out.push_str(s);
                    self.advance();
                }
                TokenKind::Comma => {
                    out.push_str(", ");
                    self.advance();
                }
                TokenKind::Question => {
                    out.push('?');
                    self.advance();
                }
                TokenKind::Star => {
                    out.push('*');
                    self.advance();
                }
                _ => {
                    self.advance();
                }
            }
        }
        out
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        self.expect(&TokenKind::LBrace, "`{`");
        let stmts = self.parse_stmt_list_until_rbrace();
        self.expect(&TokenKind::RBrace, "`}`");
        stmts
    }

    fn parse_stmt_list_until_rbrace(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        self.skip_semis();
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
            let pos_before = self.pos;
            if matches!(self.cur().kind, TokenKind::At) {
                let saved = self.pos;
                let anns = self.parse_annotations();
                if self.at_local_class_decl() {
                    let mods = self.parse_modifiers();
                    let cls = self.parse_class_decl(anns, &mods);
                    self.hoisted_classes.push(cls);
                    self.skip_semis();
                    continue;
                }
                self.pos = saved;
            }
            if self.at_local_class_decl() {
                let mods = self.parse_modifiers();
                let cls = self.parse_class_decl(Vec::new(), &mods);
                self.hoisted_classes.push(cls);
                self.skip_semis();
                continue;
            }
            stmts.push(self.parse_stmt());
            self.skip_semis();
            if self.pos == pos_before && !self.is_eof() {
                let bad = self.advance().clone();
                self.sink.error(
                    "AE2001",
                    self.file,
                    bad.span,
                    format!("Unexpected token `{:?}` in block.", bad.kind),
                );
            }
        }
        stmts
    }

    fn parse_stmt(&mut self) -> Stmt {
        self.skip_semis();
        // Check for annotations/modifiers before local `val`/`var`/`fun` or statement
        if matches!(self.cur().kind, TokenKind::At) {
            let anns = self.parse_annotations();
            let _mods = self.parse_modifiers();
            if self.check_ident("fun") {
                return Stmt::LocalFun(self.parse_fun_decl(anns));
            } else if self.check_ident("val") || self.check_ident("var") {
                return Stmt::Prop(self.parse_prop_decl(anns));
            }
        }

        if self.check_ident("val") || self.check_ident("var") {
            return Stmt::Prop(self.parse_prop_decl(Vec::new()));
        }
        if self.check_ident("fun") {
            return Stmt::LocalFun(self.parse_fun_decl(Vec::new()));
        }
        if self.check_ident("if") {
            return self.parse_if_stmt();
        }
        if self.check_ident("when") {
            return self.parse_when_stmt();
        }
        if self.check_ident("for") {
            return self.parse_for_stmt();
        }
        if self.check_ident("while") {
            return self.parse_while_stmt();
        }
        if self.check_ident("return") {
            let span = self.advance().span;
            let mut label = None;
            if !self.cur().had_newline_before && matches!(self.cur().kind, TokenKind::At) {
                self.advance();
                let (lbl, _) = self.expect_ident("return label");
                label = Some(lbl);
            }
            let value = if !self.cur().had_newline_before
                && !matches!(self.cur().kind, TokenKind::RBrace | TokenKind::Semi | TokenKind::Eof)
            {
                Some(self.parse_expr())
            } else {
                None
            };
            return Stmt::Return { label, value, span };
        }
        if self.check_ident("break") || self.check_ident("continue") {
            let kw = match &self.cur().kind {
                TokenKind::Ident(s) => s.clone(),
                _ => String::new(),
            };
            let span = self.advance().span;
            if matches!(self.cur().kind, TokenKind::At) {
                self.advance();
                if matches!(self.cur().kind, TokenKind::Ident(_)) {
                    self.advance();
                }
            }
            return Stmt::Expr(Expr::Ident(kw, span));
        }

        let expr = self.parse_expr();
        let assign_op = match self.cur().kind {
            TokenKind::Assign => Some(AssignOp::Assign),
            TokenKind::PlusAssign => Some(AssignOp::AddAssign),
            TokenKind::MinusAssign => Some(AssignOp::SubAssign),
            TokenKind::StarAssign => Some(AssignOp::MulAssign),
            TokenKind::SlashAssign => Some(AssignOp::DivAssign),
            TokenKind::PercentAssign => Some(AssignOp::RemAssign),
            _ => None,
        };
        if let Some(op) = assign_op {
            let span = expr.span();
            self.advance();
            let value = self.parse_expr();
            return Stmt::Assign { target: expr, op, value, span };
        }
        Stmt::Expr(expr)
    }

    fn parse_if_stmt(&mut self) -> Stmt {
        let span = self.cur().span;
        self.expect_ident("`if`");
        self.expect(&TokenKind::LParen, "`(`");
        let cond = self.parse_expr();
        self.expect(&TokenKind::RParen, "`)`");
        let then_branch = self.parse_branch_body();
        let else_branch =
            if self.match_ident("else") { self.parse_branch_body() } else { Vec::new() };
        Stmt::If { cond, then_branch, else_branch, span }
    }

    fn parse_branch_body(&mut self) -> Vec<Stmt> {
        if matches!(self.cur().kind, TokenKind::LBrace) {
            self.parse_block()
        } else {
            vec![self.parse_stmt()]
        }
    }

    fn parse_when_stmt(&mut self) -> Stmt {
        let (subject, branches, span) = self.parse_when_common();
        Stmt::When { subject, branches, span }
    }

    fn parse_when_common(&mut self) -> (Option<Expr>, Vec<WhenBranch>, Span) {
        let span = self.cur().span;
        self.expect_ident("`when`");
        let subject = if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            // Support `when (val x = expr)` or `when (expr)`
            let subj = if self.check_ident("val") {
                let prop = self.parse_prop_decl(Vec::new());
                prop.init.unwrap_or(Expr::NullLit(span))
            } else {
                self.parse_expr()
            };
            self.expect(&TokenKind::RParen, "`)`");
            Some(subj)
        } else {
            None
        };

        self.expect(&TokenKind::LBrace, "`{`");
        let mut branches = Vec::new();
        self.skip_semis();
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
            let b_span = self.cur().span;
            let pos_before = self.pos;
            if self.match_ident("else") {
                self.expect(&TokenKind::Arrow, "`->`");
                let body = self.parse_branch_body();
                branches.push(WhenBranch {
                    conditions: Vec::new(),
                    is_else: true,
                    body,
                    span: b_span,
                });
            } else {
                let mut conditions = Vec::new();
                loop {
                    if self.match_ident("in") {
                        let e = self.parse_expr();
                        conditions.push(WhenCond::In { negated: false, expr: e });
                    } else if matches!(self.cur().kind, TokenKind::Bang)
                        && matches!(&self.peek_at(1).kind, TokenKind::Ident(s) if s == "in")
                    {
                        self.advance();
                        self.advance();
                        let e = self.parse_expr();
                        conditions.push(WhenCond::In { negated: true, expr: e });
                    } else if self.match_ident("is") {
                        let t = self.parse_type_ref();
                        conditions.push(WhenCond::Is { negated: false, type_name: t });
                    } else if matches!(self.cur().kind, TokenKind::Bang)
                        && matches!(&self.peek_at(1).kind, TokenKind::Ident(s) if s == "is")
                    {
                        self.advance();
                        self.advance();
                        let t = self.parse_type_ref();
                        conditions.push(WhenCond::Is { negated: true, type_name: t });
                    } else {
                        conditions.push(WhenCond::Expr(self.parse_expr()));
                    }
                    if matches!(self.cur().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(&TokenKind::Arrow, "`->`");
                let body = self.parse_branch_body();
                branches.push(WhenBranch { conditions, is_else: false, body, span: b_span });
            }
            if matches!(self.cur().kind, TokenKind::Comma | TokenKind::Semi) {
                self.advance();
            }
            self.skip_semis();
            if self.pos == pos_before {
                self.advance();
            }
        }
        self.expect(&TokenKind::RBrace, "`}`");
        (subject, branches, span)
    }

    fn parse_for_stmt(&mut self) -> Stmt {
        let span = self.cur().span;
        self.expect_ident("`for`");
        self.expect(&TokenKind::LParen, "`(`");
        let mut vars = Vec::new();
        if matches!(self.cur().kind, TokenKind::LParen) {
            self.advance();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                let (v, _) = self.expect_ident("loop variable");
                if matches!(self.cur().kind, TokenKind::Colon) {
                    self.advance();
                    let _ = self.parse_type_ref();
                }
                vars.push(v);
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect(&TokenKind::RParen, "`)`");
        } else {
            let (v, _) = self.expect_ident("loop variable");
            if matches!(self.cur().kind, TokenKind::Colon) {
                self.advance();
                let _ = self.parse_type_ref();
            }
            vars.push(v);
        }
        self.expect_ident("`in`");
        let iterable = self.parse_expr();
        self.expect(&TokenKind::RParen, "`)`");
        let body = self.parse_branch_body();
        Stmt::For { vars, iterable, body, span }
    }

    fn parse_while_stmt(&mut self) -> Stmt {
        let span = self.cur().span;
        self.expect_ident("`while`");
        self.expect(&TokenKind::LParen, "`(`");
        let cond = self.parse_expr();
        self.expect(&TokenKind::RParen, "`)`");
        let body = self.parse_branch_body();
        Stmt::While { cond, body, span }
    }

    fn parse_expr(&mut self) -> Expr {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Expr {
        let mut left = self.parse_and();
        while matches!(self.cur().kind, TokenKind::OrOr) {
            let span = self.advance().span;
            let right = self.parse_and();
            left =
                Expr::Binary { op: BinOp::Or, left: Box::new(left), right: Box::new(right), span };
        }
        left
    }

    fn parse_and(&mut self) -> Expr {
        let mut left = self.parse_equality();
        while matches!(self.cur().kind, TokenKind::AndAnd) {
            let span = self.advance().span;
            let right = self.parse_equality();
            left =
                Expr::Binary { op: BinOp::And, left: Box::new(left), right: Box::new(right), span };
        }
        left
    }

    fn parse_equality(&mut self) -> Expr {
        let mut left = self.parse_comparison();
        loop {
            let op = match self.cur().kind {
                TokenKind::EqEq => Some(BinOp::Eq),
                TokenKind::NotEq => Some(BinOp::NotEq),
                TokenKind::EqEqEq => Some(BinOp::RefEq),
                TokenKind::NotEqEq => Some(BinOp::RefNotEq),
                _ => None,
            };
            if let Some(op) = op {
                let span = self.advance().span;
                let right = self.parse_comparison();
                left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
            } else {
                break;
            }
        }
        left
    }

    fn parse_comparison(&mut self) -> Expr {
        let mut left = self.parse_elvis();
        loop {
            let op = match self.cur().kind {
                TokenKind::Lt => Some(BinOp::Lt),
                TokenKind::LtEq => Some(BinOp::LtEq),
                TokenKind::Gt => Some(BinOp::Gt),
                TokenKind::GtEq => Some(BinOp::GtEq),
                _ => None,
            };
            if let Some(op) = op {
                let span = self.advance().span;
                let right = self.parse_elvis();
                left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
                continue;
            }
            if !self.cur().had_newline_before && self.match_ident("is") {
                let span = left.span();
                let type_name = self.parse_type_ref();
                left = Expr::IsCheck { expr: Box::new(left), negated: false, type_name, span };
                continue;
            }
            if !self.cur().had_newline_before
                && matches!(self.cur().kind, TokenKind::Bang)
                && matches!(&self.peek_at(1).kind, TokenKind::Ident(s) if s == "is")
            {
                let span = left.span();
                self.advance();
                self.advance();
                let type_name = self.parse_type_ref();
                left = Expr::IsCheck { expr: Box::new(left), negated: true, type_name, span };
                continue;
            }
            if !self.cur().had_newline_before && self.match_ident("in") {
                let span = left.span();
                let right = self.parse_elvis();
                left = Expr::Binary {
                    op: BinOp::In,
                    left: Box::new(left),
                    right: Box::new(right),
                    span,
                };
                continue;
            }
            if !self.cur().had_newline_before
                && matches!(self.cur().kind, TokenKind::Bang)
                && matches!(&self.peek_at(1).kind, TokenKind::Ident(s) if s == "in")
            {
                let span = left.span();
                self.advance();
                self.advance();
                let right = self.parse_elvis();
                left = Expr::Binary {
                    op: BinOp::NotIn,
                    left: Box::new(left),
                    right: Box::new(right),
                    span,
                };
                continue;
            }
            break;
        }
        left
    }

    fn parse_elvis(&mut self) -> Expr {
        let mut left = self.parse_infix();
        while matches!(self.cur().kind, TokenKind::Elvis) {
            let span = self.advance().span;
            let right = self.parse_infix();
            left = Expr::Binary {
                op: BinOp::Elvis,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
        left
    }

    fn parse_infix(&mut self) -> Expr {
        let mut left = self.parse_range();
        loop {
            if self.cur().had_newline_before {
                break;
            }
            if let TokenKind::Ident(word) = &self.cur().kind {
                match word.as_str() {
                    "to" => {
                        let span = self.advance().span;
                        let right = self.parse_range();
                        left = Expr::Binary {
                            op: BinOp::To,
                            left: Box::new(left),
                            right: Box::new(right),
                            span,
                        };
                    }
                    "until" => {
                        let span = self.advance().span;
                        let right = self.parse_range();
                        left = Expr::Binary {
                            op: BinOp::RangeUntil,
                            left: Box::new(left),
                            right: Box::new(right),
                            span,
                        };
                    }
                    "downTo" | "step" | "or" | "and" | "xor" | "shl" | "shr" | "ushr" | "zip"
                    | "orElse" | "eq" | "neq" | "ne" | "gt" | "gte" | "ge" | "lt" | "lte"
                    | "le" | "plus" | "minus" | "times" | "div" | "rem" | "at" | "field"
                    | "matches" | "provides" | "providesDefault" | "togetherWith" | "using" => {
                        let fn_name = word.clone();
                        let span = self.advance().span;
                        let right = self.parse_range();
                        let rspan = right.span();
                        left = Expr::Call {
                            callee: Box::new(Expr::Member {
                                target: Box::new(left),
                                null_safe: false,
                                name: fn_name,
                                span,
                            }),
                            type_args: Vec::new(),
                            args: vec![CallArg { name: None, value: right, span: rspan }],
                            trailing_lambda: None,
                            span,
                        };
                    }
                    _ => break,
                }
            } else {
                break;
            }
        }
        left
    }

    fn parse_range(&mut self) -> Expr {
        let mut left = self.parse_additive();
        loop {
            let op = match self.cur().kind {
                TokenKind::DotDot => Some(BinOp::Range),
                TokenKind::DotDotLt => Some(BinOp::RangeUntil),
                _ => None,
            };
            if let Some(op) = op {
                let span = self.advance().span;
                let right = self.parse_additive();
                left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
            } else {
                break;
            }
        }
        left
    }

    fn parse_additive(&mut self) -> Expr {
        let mut left = self.parse_multiplicative();
        loop {
            // Do not treat `+` or `-` at the start of a new line as binary if it could be a unary
            // statement
            let op = match self.cur().kind {
                TokenKind::Plus => Some(BinOp::Add),
                TokenKind::Minus if !self.cur().had_newline_before => Some(BinOp::Sub),
                _ => None,
            };
            if let Some(op) = op {
                let span = self.advance().span;
                let right = self.parse_multiplicative();
                left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
            } else {
                break;
            }
        }
        left
    }

    fn parse_multiplicative(&mut self) -> Expr {
        let mut left = self.parse_as_cast();
        loop {
            let op = match self.cur().kind {
                TokenKind::Star => Some(BinOp::Mul),
                TokenKind::Slash => Some(BinOp::Div),
                TokenKind::Percent => Some(BinOp::Rem),
                _ => None,
            };
            if let Some(op) = op {
                let span = self.advance().span;
                let right = self.parse_as_cast();
                left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), span };
            } else {
                break;
            }
        }
        left
    }

    fn parse_as_cast(&mut self) -> Expr {
        let mut expr = self.parse_prefix();
        while !self.cur().had_newline_before && self.match_ident("as") {
            let span = expr.span();
            let safe = if matches!(self.cur().kind, TokenKind::Question) {
                self.advance();
                true
            } else {
                false
            };
            let type_name = self.parse_type_ref();
            expr = Expr::TypeCast { expr: Box::new(expr), safe, type_name, span };
        }
        expr
    }

    fn parse_prefix(&mut self) -> Expr {
        let span = self.cur().span;
        let op = match self.cur().kind {
            TokenKind::Minus => Some(UnaryOp::Neg),
            TokenKind::Plus => Some(UnaryOp::Pos),
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::PlusPlus => Some(UnaryOp::PreInc),
            TokenKind::MinusMinus => Some(UnaryOp::PreDec),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let inner = self.parse_prefix();
            return Expr::Unary { op, expr: Box::new(inner), span };
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        loop {
            match &self.cur().kind {
                TokenKind::Dot | TokenKind::QuestionDot => {
                    let null_safe = matches!(self.cur().kind, TokenKind::QuestionDot);
                    let span = self.advance().span;
                    let (name, _) = match &self.cur().kind {
                        TokenKind::Ident(n) => {
                            let n = n.clone();
                            let s = self.advance().span;
                            (n, s)
                        }
                        _ => self.expect_ident("member name"),
                    };
                    expr = Expr::Member { target: Box::new(expr), null_safe, name, span };
                }
                TokenKind::ColonColon => {
                    let span = self.advance().span;
                    let (name, _) = self.expect_ident("callable reference name");
                    expr = Expr::Member { target: Box::new(expr), null_safe: false, name, span };
                }
                TokenKind::BangBang if !self.cur().had_newline_before => {
                    let span = self.advance().span;
                    expr = Expr::Unary { op: UnaryOp::NotNullAssert, expr: Box::new(expr), span };
                }
                TokenKind::PlusPlus if !self.cur().had_newline_before => {
                    let span = self.advance().span;
                    expr = Expr::Unary { op: UnaryOp::PostInc, expr: Box::new(expr), span };
                }
                TokenKind::MinusMinus if !self.cur().had_newline_before => {
                    let span = self.advance().span;
                    expr = Expr::Unary { op: UnaryOp::PostDec, expr: Box::new(expr), span };
                }
                TokenKind::LBracket if !self.cur().had_newline_before => {
                    let span = self.advance().span;
                    let index = self.parse_expr();
                    self.expect(&TokenKind::RBracket, "`]`");
                    expr = Expr::Index { target: Box::new(expr), index: Box::new(index), span };
                }
                TokenKind::Lt
                    if !self.cur().had_newline_before && self.looks_like_call_type_args() =>
                {
                    let span = expr.span();
                    let type_args = vec![self.read_type_args_string()];
                    let args = if matches!(self.cur().kind, TokenKind::LParen) {
                        self.parse_call_args()
                    } else {
                        Vec::new()
                    };
                    let mut args = args;
                    name_positional_modifier_arg(&expr, &mut args);
                    let trailing_lambda = if matches!(self.cur().kind, TokenKind::LBrace) {
                        Some(Box::new(self.parse_lambda()))
                    } else {
                        content_arg_as_trailing_lambda(&mut args)
                    };
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        type_args,
                        args,
                        trailing_lambda,
                        span,
                    };
                }
                TokenKind::LParen if !self.cur().had_newline_before => {
                    let span = expr.span();
                    let args = self.parse_call_args();
                    let mut args = args;
                    name_positional_modifier_arg(&expr, &mut args);
                    let trailing_lambda = if matches!(self.cur().kind, TokenKind::LBrace) {
                        Some(Box::new(self.parse_lambda()))
                    } else {
                        content_arg_as_trailing_lambda(&mut args)
                    };
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        type_args: Vec::new(),
                        args,
                        trailing_lambda,
                        span,
                    };
                }
                TokenKind::LBrace if self.can_attach_trailing_lambda(&expr) => {
                    let span = expr.span();
                    let lambda = self.parse_lambda();
                    match expr {
                        Expr::Call {
                            callee,
                            type_args,
                            args,
                            trailing_lambda: None,
                            span: call_span,
                        } => {
                            expr = Expr::Call {
                                callee,
                                type_args,
                                args,
                                trailing_lambda: Some(Box::new(lambda)),
                                span: call_span,
                            };
                        }
                        other => {
                            expr = Expr::Call {
                                callee: Box::new(other),
                                type_args: Vec::new(),
                                args: Vec::new(),
                                trailing_lambda: Some(Box::new(lambda)),
                                span,
                            };
                        }
                    }
                }
                _ => break,
            }
        }
        expr
    }

    fn can_attach_trailing_lambda(&self, expr: &Expr) -> bool {
        if self.cur().had_newline_before {
            // Across a newline, only attach `{ ... }` to a call `Foo(...)\n{ ... }` that does not
            // yet have a trailing lambda
            matches!(expr, Expr::Call { trailing_lambda: None, .. })
        } else {
            // On the same line, attach `{ ... }` to `Ident`, `Member`, or `Call` without a trailing
            // lambda
            matches!(
                expr,
                Expr::Ident(_, _) | Expr::Member { .. } | Expr::Call { trailing_lambda: None, .. }
            )
        }
    }

    fn looks_like_call_type_args(&self) -> bool {
        if !matches!(self.cur().kind, TokenKind::Lt) {
            return false;
        }
        let mut idx = self.pos + 1;
        let mut depth = 1usize;
        while idx < self.tokens.len() && depth > 0 {
            let tok = &self.tokens[idx];
            if tok.had_newline_before {
                return false;
            }
            match &tok.kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => depth -= 1,
                TokenKind::Ident(_)
                | TokenKind::Dot
                | TokenKind::Comma
                | TokenKind::Question
                | TokenKind::Star => {}
                _ => return false,
            }
            idx += 1;
        }
        if depth != 0 || idx >= self.tokens.len() {
            return false;
        }
        matches!(self.tokens[idx].kind, TokenKind::LParen | TokenKind::LBrace)
    }

    fn parse_call_args(&mut self) -> Vec<CallArg> {
        let mut args = Vec::new();
        self.expect(&TokenKind::LParen, "`(`");
        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
            let arg_span = self.cur().span;
            // Named argument `name = expr`
            let name = if let TokenKind::Ident(arg_name) = &self.cur().kind {
                if matches!(self.peek_at(1).kind, TokenKind::Assign) {
                    let n = arg_name.clone();
                    self.advance(); // ident
                    self.advance(); // `=`
                    Some(n)
                } else {
                    None
                }
            } else {
                None
            };
            // Ignore spread `*` prefix if present
            if matches!(self.cur().kind, TokenKind::Star) {
                self.advance();
            }
            let value = self.parse_expr();
            args.push(CallArg { name, value, span: arg_span });
            if matches!(self.cur().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`");
        args
    }

    fn parse_primary(&mut self) -> Expr {
        let tok = self.cur().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Expr::IntLit(v, tok.span)
            }
            TokenKind::Float(v) => {
                self.advance();
                Expr::FloatLit(v, tok.span)
            }
            TokenKind::Bool(v) => {
                self.advance();
                Expr::BoolLit(v, tok.span)
            }
            TokenKind::Null => {
                self.advance();
                Expr::NullLit(tok.span)
            }
            TokenKind::StringLit(s) => {
                self.advance();
                Expr::StringLit(s, tok.span)
            }
            TokenKind::StringTemplate(segments) => {
                self.advance();
                let mut parts = Vec::with_capacity(segments.len());
                for seg in segments {
                    match seg {
                        RawStringSegment::Literal(lit) => parts.push(StringPart::Literal(lit)),
                        RawStringSegment::ExprSource { source, span } => {
                            let expr = parse_kotlin_expr(&source, self.file, span, self.sink);
                            parts.push(StringPart::Interpolation(expr));
                        }
                    }
                }
                Expr::StringTemplate(parts, tok.span)
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr();
                self.expect(&TokenKind::RParen, "`)`");
                inner
            }
            TokenKind::LBrace => Expr::Lambda(self.parse_lambda()),
            TokenKind::LBracket => {
                // Collection literal `[a, b, c]` -> treat as `listOf(a, b, c)`
                let span = self.advance().span;
                let mut args = Vec::new();
                while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBracket) {
                    let s = self.cur().span;
                    let v = self.parse_expr();
                    args.push(CallArg { name: None, value: v, span: s });
                    if matches!(self.cur().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket, "`]`");
                Expr::Call {
                    callee: Box::new(Expr::Ident("listOf".to_string(), span)),
                    type_args: Vec::new(),
                    args,
                    trailing_lambda: None,
                    span,
                }
            }
            TokenKind::Ident(word) => match word.as_str() {
                "this" => {
                    self.advance();
                    Expr::This(tok.span)
                }
                "return" => {
                    let span = self.advance().span;
                    if !self.cur().had_newline_before && matches!(self.cur().kind, TokenKind::At) {
                        self.advance();
                        let _ = self.expect_ident("return label");
                    }
                    let mut args = Vec::new();
                    if !self.cur().had_newline_before
                        && !matches!(
                            self.cur().kind,
                            TokenKind::RBrace
                                | TokenKind::RParen
                                | TokenKind::RBracket
                                | TokenKind::Comma
                                | TokenKind::Semi
                                | TokenKind::Eof
                        )
                    {
                        let val = self.parse_expr();
                        let vspan = val.span();
                        args.push(CallArg { name: None, value: val, span: vspan });
                    }
                    Expr::Call {
                        callee: Box::new(Expr::Ident("__aether_return".to_string(), span)),
                        type_args: Vec::new(),
                        args,
                        trailing_lambda: None,
                        span,
                    }
                }
                "if" => {
                    if let Stmt::If { cond, then_branch, else_branch, span } = self.parse_if_stmt()
                    {
                        Expr::IfExpr { cond: Box::new(cond), then_branch, else_branch, span }
                    } else {
                        Expr::NullLit(tok.span)
                    }
                }
                "when" => {
                    let (subject, branches, span) = self.parse_when_common();
                    Expr::WhenExpr { subject: subject.map(Box::new), branches, span }
                }
                "try" => {
                    let span = self.advance().span;
                    let try_body = self.parse_block();
                    let mut catch_body = Vec::new();
                    while self.match_ident("catch") {
                        if matches!(self.cur().kind, TokenKind::LParen) {
                            let _ = self.parse_param_list();
                        }
                        catch_body = self.parse_block();
                    }
                    if self.match_ident("finally") {
                        let _ = self.parse_block();
                    }
                    Expr::TryExpr { try_body, catch_body, span }
                }
                "object" => {
                    let span = self.advance().span;
                    let mut supertypes = Vec::new();
                    if matches!(self.cur().kind, TokenKind::Colon) {
                        self.advance();
                        loop {
                            supertypes.push(self.parse_type_ref());
                            if matches!(self.cur().kind, TokenKind::LParen) {
                                let _ = self.parse_call_args();
                            }
                            if matches!(self.cur().kind, TokenKind::Comma) {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    let mut properties = Vec::new();
                    let mut methods = Vec::new();
                    if matches!(self.cur().kind, TokenKind::LBrace) {
                        self.advance();
                        while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RBrace) {
                            self.skip_semis();
                            if matches!(self.cur().kind, TokenKind::RBrace) {
                                break;
                            }
                            let p_before = self.pos;
                            let anns = self.parse_annotations();
                            let _mods = self.parse_modifiers();
                            if self.check_ident("fun") {
                                methods.push(self.parse_fun_decl(anns));
                            } else if self.check_ident("val") || self.check_ident("var") {
                                properties.push(self.parse_prop_decl(anns));
                            } else {
                                let _ = self.parse_stmt();
                            }
                            if self.pos == p_before {
                                self.advance();
                            }
                        }
                        self.expect(&TokenKind::RBrace, "`}`");
                    }
                    Expr::ObjectLiteral { supertypes, properties, methods, span }
                }
                _ => {
                    self.advance();
                    Expr::Ident(word, tok.span)
                }
            },
            _ => {
                self.sink.error(
                    "AE2001",
                    self.file,
                    tok.span,
                    format!("Unexpected token `{:?}` in expression.", tok.kind),
                );
                self.advance();
                Expr::NullLit(tok.span)
            }
        }
    }

    fn parse_lambda(&mut self) -> LambdaExpr {
        let span = self.expect(&TokenKind::LBrace, "`{`");
        let params = if self.looks_like_lambda_params() {
            let mut list = Vec::new();
            while !self.is_eof() && !matches!(self.cur().kind, TokenKind::Arrow) {
                if matches!(self.cur().kind, TokenKind::LParen) {
                    self.advance();
                    let mut names = Vec::new();
                    while !self.is_eof() && !matches!(self.cur().kind, TokenKind::RParen) {
                        let (n, _) = self.expect_ident("destructured lambda parameter");
                        if matches!(self.cur().kind, TokenKind::Colon) {
                            self.advance();
                            let _ = self.parse_type_ref();
                        }
                        names.push(n);
                        if matches!(self.cur().kind, TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen, "`)`");
                    if matches!(self.cur().kind, TokenKind::Colon) {
                        self.advance();
                        let _ = self.parse_type_ref();
                    }
                    list.push(LambdaParam::Destructured(names));
                } else {
                    let (n, _) = self.expect_ident("lambda parameter");
                    if matches!(self.cur().kind, TokenKind::Colon) {
                        self.advance();
                        let _ = self.parse_type_ref();
                    }
                    list.push(LambdaParam::Single(n));
                }
                if matches!(self.cur().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect(&TokenKind::Arrow, "`->`");
            list
        } else {
            Vec::new()
        };

        let body = self.parse_stmt_list_until_rbrace();
        self.expect(&TokenKind::RBrace, "`}`");
        LambdaExpr { params, body, span }
    }

    fn looks_like_lambda_params(&self) -> bool {
        let mut idx = self.pos;
        let mut paren_depth = 0usize;
        let mut angle_depth = 0usize;
        while idx < self.tokens.len() {
            let tok = &self.tokens[idx];
            match &tok.kind {
                TokenKind::Arrow if paren_depth == 0 && angle_depth == 0 => return true,
                TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semi | TokenKind::Eof => {
                    return false
                }
                TokenKind::LParen => paren_depth += 1,
                TokenKind::RParen => {
                    if paren_depth == 0 {
                        return false;
                    }
                    paren_depth -= 1;
                }
                TokenKind::Lt => angle_depth += 1,
                TokenKind::Gt => {
                    if angle_depth == 0 {
                        return false;
                    }
                    angle_depth -= 1;
                }
                TokenKind::Ident(_)
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::Dot
                | TokenKind::Question => {}
                _ => return false,
            }
            idx += 1;
        }
        false
    }
}

/// `Column(modifier, content = { ... })` / `Column(content = content)`: a `content =` argument is
/// the same slot a trailing lambda fills, so it becomes one (a lambda as is, a slot parameter as
/// `{ content() }`). Only when the call has no trailing lambda of its own.
fn content_arg_as_trailing_lambda(args: &mut Vec<CallArg>) -> Option<Box<LambdaExpr>> {
    let idx = args.iter().position(|a| {
        a.name.as_deref() == Some("content") && matches!(a.value, Expr::Lambda(_) | Expr::Ident(..))
    })?;
    let arg = args.remove(idx);
    let span = arg.span;
    match arg.value {
        Expr::Lambda(l) => Some(Box::new(l)),
        callee @ Expr::Ident(..) => Some(Box::new(LambdaExpr {
            params: Vec::new(),
            body: vec![Stmt::Expr(Expr::Call {
                callee: Box::new(callee),
                type_args: Vec::new(),
                args: Vec::new(),
                trailing_lambda: None,
                span,
            })],
            span,
        })),
        other => {
            args.insert(idx, CallArg { name: arg.name, value: other, span });
            None
        }
    }
}

/// `Row(Modifier.padding(8.dp)) { ... }`: a positional argument that is a `Modifier` chain can
/// only fill the composable's `Modifier` parameter, which Compose names `modifier`, so it is
/// named that (unless the call already passes `modifier =`).
fn name_positional_modifier_arg(callee: &Expr, args: &mut [CallArg]) {
    // Inside a modifier chain (`Modifier.then(Modifier.x())`) the argument is the chain's own.
    if is_modifier_chain(callee) || args.iter().any(|a| a.name.as_deref() == Some("modifier")) {
        return;
    }
    if let Some(arg) = args.iter_mut().find(|a| a.name.is_none() && is_modifier_chain(&a.value)) {
        arg.name = Some("modifier".to_string());
    }
}

/// `Modifier`, `Modifier.x(...)`, `Modifier.x(...).y(...)`, ...
fn is_modifier_chain(e: &Expr) -> bool {
    match e {
        Expr::Ident(name, _) => name == "Modifier",
        Expr::Member { target, .. } => is_modifier_chain(target),
        Expr::Call { callee, .. } => is_modifier_chain(callee),
        _ => false,
    }
}
