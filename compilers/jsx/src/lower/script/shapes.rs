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

//! The JavaScript shapes the script tier builds, as AST nodes: the store
//! contract (`Aether.read` / `Aether.write` / `Aether.ref`), the setter as
//! a value, the helper reach, the platform global fallback, and the small
//! vocabulary of literals, members, calls and statements they are made of.
//! Every shape is a node in the compile's arena; `oxc_codegen` prints them
//! (`script/emit.rs`), so precedence, parentheses, quoting and `</script`
//! safety are the printer's, never a `format!`'s.
//!
//! One rule lives here for text that reaches the page: a string whose value
//! contains `<!--` (which puts the HTML parser into its comment-escaped state
//! inside an inline `<script>`) is built as a template literal whose raw text
//! breaks the sequence as `<\!--` (`\!` cooks to `!`, as the printer's own
//! `<\/script` cooks to `</script`). The printer already breaks `</script`
//! in string and template text and spells U+2028/U+2029 in strings; template
//! raw text is the author's, so [`Shapes::template_raw`] escapes those there
//! too.

use super::super::*;
use aether_web_ssr::js::is_identifier_name;
use oxc_allocator::{Box as ArenaBox, GetAllocator, Vec as ArenaVec};
use oxc_ast::builder::{AstBuild, GetAstBuilder};
use oxc_syntax::node::NodeId;

/// The builder the script tier's nodes come from, with the shapes on it.
/// It is its own `AstBuild`er (every node gets the dummy id, as the
/// parser's builder gives), so it is passed where a builder is wanted.
#[derive(Clone, Copy)]
pub(super) struct Shapes<'a> {
    allocator: &'a Allocator,
}

impl<'a> GetAllocator<'a> for Shapes<'a> {
    fn allocator(&self) -> &'a Allocator {
        self.allocator
    }
}

impl<'a> GetAstBuilder<'a> for Shapes<'a> {
    type Builder = Self;

    fn builder(&self) -> &Self {
        self
    }
}

impl<'a> AstBuild<'a> for Shapes<'a> {
    fn node_id(&self) -> NodeId {
        NodeId::DUMMY
    }
}

impl<'a> Shapes<'a> {
    pub(super) fn new(allocator: &'a Allocator) -> Self {
        Self { allocator }
    }

    /// `text`, copied into the arena.
    pub(super) fn text(&self, text: &str) -> &'a str {
        self.allocator.alloc_str(text)
    }

    pub(super) fn vec<T>(&self) -> ArenaVec<'a, T> {
        ArenaVec::new_in(self)
    }

    pub(super) fn vec_from<T>(&self, items: impl IntoIterator<Item = T>) -> ArenaVec<'a, T> {
        ArenaVec::from_iter_in(items, self)
    }

    // ---- literals ---------------------------------------------------------

    pub(super) fn ident(&self, name: &str) -> Expression<'a> {
        Expression::new_identifier(SPAN, self.text(name), self)
    }

    pub(super) fn undefined(&self) -> Expression<'a> {
        self.ident("undefined")
    }

    pub(super) fn bool_lit(&self, value: bool) -> Expression<'a> {
        Expression::new_boolean_literal(SPAN, value, self)
    }

    pub(super) fn null_lit(&self) -> Expression<'a> {
        Expression::new_null_literal(SPAN, self)
    }

    /// A number. A negative value is the negation of its magnitude, which is
    /// how JavaScript spells it (there is no negative literal).
    pub(super) fn num(&self, value: f64) -> Expression<'a> {
        if value.is_sign_negative() && !value.is_nan() {
            let magnitude =
                Expression::new_numeric_literal(SPAN, -value, None, NumberBase::Decimal, self);
            return Expression::new_unary_expression(
                SPAN,
                UnaryOperator::UnaryNegation,
                magnitude,
                self,
            );
        }
        Expression::new_numeric_literal(SPAN, value, None, NumberBase::Decimal, self)
    }

    /// A string. Plain unless its value would put the HTML parser into its
    /// comment-escaped state, in which case it is a template literal whose
    /// raw text escapes the `<` (see the module documentation).
    pub(super) fn str_lit(&self, value: &str) -> Expression<'a> {
        if needs_template(value) {
            return self.template_string(value);
        }
        Expression::new_string_literal(SPAN, self.text(value), None, self)
    }

    /// `value` as a template literal with no substitutions, its raw text
    /// escaped for the page.
    pub(super) fn template_string(&self, value: &str) -> Expression<'a> {
        let raw = self.template_raw(value);
        let element = TemplateElement::new(
            SPAN,
            TemplateElementValue { raw: Str::from(raw), cooked: Some(Str::from(self.text(value))) },
            true,
            self,
        );
        Expression::new_template_literal(
            SPAN,
            self.vec_from([element]),
            self.vec::<Expression<'a>>(),
            self,
        )
    }

    /// The raw text of a template element that cooks to `value`, spelled so
    /// that it is safe inside an inline `<script>`: backslashes, backticks
    /// and `${` escaped as the grammar needs, `<!--` broken as `<\!--`, and
    /// U+2028/U+2029 (line terminators to older parsers) spelled out.
    /// `</script` is left for the printer, which breaks it in every template
    /// element it prints.
    pub(super) fn template_raw(&self, value: &str) -> &'a str {
        let mut out = String::with_capacity(value.len() + 8);
        let mut chars = value.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.push_str("\\\\"),
                '`' => out.push_str("\\`"),
                '\r' => out.push_str("\\r"),
                '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
                '<' if value_has_comment_open(&mut chars.clone()) => out.push_str("<\\"),
                '\u{2028}' => out.push_str("\\u2028"),
                '\u{2029}' => out.push_str("\\u2029"),
                other => out.push(other),
            }
        }
        self.text(&out)
    }

    /// Re-escapes an existing template element's raw text for the page:
    /// `<!--` and U+2028/U+2029 only. Idempotent, so a quasi the fold walks
    /// twice (the expression walk and the template walk) is escaped once.
    pub(super) fn escape_quasi(&self, raw: &str) -> Option<&'a str> {
        if !raw.contains("<!--") && !raw.contains('\u{2028}') && !raw.contains('\u{2029}') {
            return None;
        }
        let escaped = raw
            .replace("<!--", "<\\!--")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        Some(self.text(&escaped))
    }

    // ---- members, calls, operators -----------------------------------------

    /// `object.name` when `name` can follow a dot, else `object["name"]`;
    /// `?.` for `optional`.
    pub(super) fn member(
        &self,
        object: Expression<'a>,
        name: &str,
        optional: bool,
    ) -> Expression<'a> {
        if is_identifier_name(name) {
            let property = IdentifierName::new(SPAN, self.text(name), self);
            Expression::new_static_member_expression(SPAN, object, property, optional, self)
        } else {
            let key = self.str_lit(name);
            Expression::new_computed_member_expression(SPAN, object, key, optional, self)
        }
    }

    /// `callee(args)`; `callee?.(args)` for `optional`.
    pub(super) fn call(
        &self,
        callee: Expression<'a>,
        args: impl IntoIterator<Item = Expression<'a>>,
        optional: bool,
    ) -> Expression<'a> {
        let arguments = self.vec_from(args.into_iter().map(Argument::from));
        Expression::new_call_expression(SPAN, callee, None, arguments, optional, self)
    }

    /// The optional chain whose last link is `expr`: a member or call built
    /// with `optional` links needs the wrapper for the short circuit to be
    /// one it prints as `a?.b`. Anything else is returned as it is.
    pub(super) fn chain(&self, expr: Expression<'a>) -> Expression<'a> {
        let element = match expr {
            Expression::StaticMemberExpression(m) => ChainElement::StaticMemberExpression(m),
            Expression::ComputedMemberExpression(m) => ChainElement::ComputedMemberExpression(m),
            Expression::PrivateFieldExpression(m) => ChainElement::PrivateFieldExpression(m),
            Expression::CallExpression(c) => ChainElement::CallExpression(c),
            other => return other,
        };
        Expression::new_chain_expression(SPAN, element, self)
    }

    /// `object?.a?.b...` for a dotted `path`, each link optional.
    pub(super) fn optional_path(
        &self,
        object: Expression<'a>,
        path: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Expression<'a> {
        let mut out = object;
        for segment in path {
            out = self.member(out, segment.as_ref(), true);
        }
        self.chain(out)
    }

    pub(super) fn binary(
        &self,
        left: Expression<'a>,
        op: BinaryOperator,
        right: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_binary_expression(SPAN, left, op, right, self)
    }

    pub(super) fn logical(
        &self,
        left: Expression<'a>,
        op: LogicalOperator,
        right: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_logical_expression(SPAN, left, op, right, self)
    }

    pub(super) fn cond(
        &self,
        test: Expression<'a>,
        consequent: Expression<'a>,
        alternate: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_conditional_expression(SPAN, test, consequent, alternate, self)
    }

    pub(super) fn sequence(
        &self,
        exprs: impl IntoIterator<Item = Expression<'a>>,
    ) -> Expression<'a> {
        Expression::new_sequence_expression(SPAN, self.vec_from(exprs), self)
    }

    pub(super) fn array(&self, items: impl IntoIterator<Item = Expression<'a>>) -> Expression<'a> {
        let elements = self.vec_from(items.into_iter().map(ArrayExpressionElement::from));
        Expression::new_array_expression(SPAN, elements, self)
    }

    /// `typeof name !== 'undefined'`.
    pub(super) fn typeof_defined(&self, name: &str) -> Expression<'a> {
        let probe =
            Expression::new_unary_expression(SPAN, UnaryOperator::Typeof, self.ident(name), self);
        self.binary(probe, BinaryOperator::StrictInequality, self.str_lit("undefined"))
    }

    /// `typeof expr === 'type_name'`.
    pub(super) fn typeof_is(&self, expr: Expression<'a>, type_name: &str) -> Expression<'a> {
        let probe = Expression::new_unary_expression(SPAN, UnaryOperator::Typeof, expr, self);
        self.binary(probe, BinaryOperator::StrictEquality, self.str_lit(type_name))
    }

    /// `name = value` as an expression.
    pub(super) fn assign_named(&self, name: &str, value: Expression<'a>) -> Expression<'a> {
        let target =
            AssignmentTarget::new_assignment_target_identifier(SPAN, self.text(name), self);
        Expression::new_assignment_expression(SPAN, AssignmentOperator::Assign, target, value, self)
    }

    /// `object[key] = value` as an expression.
    pub(super) fn assign_computed(
        &self,
        object: Expression<'a>,
        key: Expression<'a>,
        value: Expression<'a>,
    ) -> Expression<'a> {
        let target =
            AssignmentTarget::new_computed_member_expression(SPAN, object, key, false, self);
        Expression::new_assignment_expression(SPAN, AssignmentOperator::Assign, target, value, self)
    }

    /// `{a, b}`: an object of the bindings `names`, each under its own name
    /// (shorthand; a name that cannot be one is quoted: `{"x": x}`).
    pub(super) fn object_of_bindings<'n>(
        &self,
        names: impl IntoIterator<Item = &'n str>,
    ) -> Expression<'a> {
        let props = self.vec_from(names.into_iter().map(|name| {
            let shorthand = is_identifier_name(name);
            let key = if shorthand {
                PropertyKey::new_static_identifier(SPAN, self.text(name), self)
            } else {
                PropertyKey::from(self.str_lit(name))
            };
            ObjectPropertyKind::new_object_property(
                SPAN,
                PropertyKind::Init,
                key,
                self.ident(name),
                false,
                shorthand,
                false,
                self,
            )
        }));
        Expression::new_object_expression(SPAN, props, self)
    }

    pub(super) fn await_expr(&self, argument: Expression<'a>) -> Expression<'a> {
        Expression::new_await_expression(SPAN, argument, self)
    }

    // ---- the store contract -------------------------------------------------
    //
    // Every runtime that executes a script module or a handler payload
    // defines the same three names on its `Aether` object -- the web's main
    // window (`client/web/runtime/src/aether.ts`), its sandbox iframe
    // (`client/web/runtime/src/plugins/sandbox.ts`) and the Boa engine the
    // mobile shells embed (`core/src/boa_runtime.rs`) -- and a compiled
    // script spells every state read, every state write and every `useRef`
    // handle through them and through nothing else (plan item 4.4). The
    // runtime decides which store a key lives in (`session.*`, `storage.*`,
    // `sys.*` and the rest), what a key never written reads as
    // (`undefined`: the screen's initial state is seeded by the runtime
    // before any script runs, so no default is spelled here, and a written
    // `null` reads back as `null`), and applies an updater to the current
    // value. The module does not polyfill the three, on purpose: a runtime
    // without them fails at the first read instead of behaving differently
    // from the others.

    /// `Aether.read("K")`: the value of state key `full_key`.
    pub(super) fn read(&self, full_key: &str) -> Expression<'a> {
        self.call(self.member(self.ident("Aether"), "read", false), [self.str_lit(full_key)], false)
    }

    /// `Aether.write("K", value)`: the store write. `value` is a value or an
    /// updater of the current one, as a `useState` setter accepts; the
    /// expression's value is what was written.
    pub(super) fn write(&self, full_key: &str, value: Expression<'a>) -> Expression<'a> {
        self.call(
            self.member(self.ident("Aether"), "write", false),
            [self.str_lit(full_key), value],
            false,
        )
    }

    /// `(v) => Aether.write("K", v)`: a setter as a value -- passed as a
    /// callback in a handler, or bound as the module's `const setX`.
    pub(super) fn setter(&self, full_key: &str) -> Expression<'a> {
        self.arrow_expr(["v"], self.write(full_key, self.ident("v")))
    }

    /// `Aether.ref("id")`: the handle of a `useRef` binding attached to node
    /// `id` -- `{ current }`, the node where the runtime keeps one.
    pub(super) fn node_ref(&self, id: &str) -> Expression<'a> {
        self.call(self.member(self.ident("Aether"), "ref", false), [self.str_lit(id)], false)
    }

    /// `Aether.helpers.K` as a `SimpleAssignmentTarget`, for handler writes
    /// to mutable (`let` / `var`) module-level bindings published with live
    /// getter/setter accessors on `Aether.helpers`.
    pub(super) fn helper_assignment_target(&self, name: &str) -> SimpleAssignmentTarget<'a> {
        let helpers = self.member(self.ident("Aether"), "helpers", false);
        if is_identifier_name(name) {
            let property = IdentifierName::new(SPAN, self.text(name), self);
            SimpleAssignmentTarget::new_static_member_expression(
                SPAN, helpers, property, false, self,
            )
        } else {
            let key = self.str_lit(name);
            SimpleAssignmentTarget::new_computed_member_expression(SPAN, helpers, key, false, self)
        }
    }

    /// `{ k: { get() { return k; }, set(__ae_v) { k = __ae_v; }, configurable: true, enumerable: true }, ... }`
    /// for `Object.defineProperties(__ae_g.Aether.helpers, ...)` so handlers
    /// running outside the module block read and mutate module-level `let`/`var`
    /// bindings live.
    pub(super) fn mutable_helper_descriptors<'n>(
        &self,
        names: impl IntoIterator<Item = &'n str>,
    ) -> Expression<'a> {
        let props = self.vec_from(names.into_iter().map(|name| {
            let key = if is_identifier_name(name) {
                PropertyKey::new_static_identifier(SPAN, self.text(name), self)
            } else {
                PropertyKey::from(self.str_lit(name))
            };
            let param_name = if name == "__ae_v" { "__ae_val" } else { "__ae_v" };
            let getter_params = FormalParameters::boxed(
                SPAN,
                FormalParameterKind::UniqueFormalParameters,
                self.vec(),
                None,
                self,
            );
            let getter_body = FunctionBody::boxed(
                SPAN,
                self.vec::<Directive<'a>>(),
                self.vec_from([self.return_stmt(self.ident(name))]),
                self,
            );
            let getter = Expression::new_function_expression(
                SPAN,
                FunctionType::FunctionExpression,
                None,
                false,
                false,
                false,
                None,
                None,
                getter_params,
                None,
                Some(getter_body),
                self,
            );
            let setter_params = FormalParameters::boxed(
                SPAN,
                FormalParameterKind::UniqueFormalParameters,
                self.vec_from([self.param(param_name)]),
                None,
                self,
            );
            let setter_body = FunctionBody::boxed(
                SPAN,
                self.vec::<Directive<'a>>(),
                self.vec_from([self.expr_stmt(self.assign_named(name, self.ident(param_name)))]),
                self,
            );
            let setter = Expression::new_function_expression(
                SPAN,
                FunctionType::FunctionExpression,
                None,
                false,
                false,
                false,
                None,
                None,
                setter_params,
                None,
                Some(setter_body),
                self,
            );
            let mk_prop = |k: &str, v: Expression<'a>| {
                ObjectPropertyKind::new_object_property(
                    SPAN,
                    PropertyKind::Init,
                    PropertyKey::new_static_identifier(SPAN, self.text(k), self),
                    v,
                    false,
                    false,
                    false,
                    self,
                )
            };
            let desc = Expression::new_object_expression(
                SPAN,
                self.vec_from([
                    mk_prop("get", getter),
                    mk_prop("set", setter),
                    mk_prop("configurable", self.bool_lit(true)),
                    mk_prop("enumerable", self.bool_lit(true)),
                ]),
                self,
            );
            ObjectPropertyKind::new_object_property(
                SPAN,
                PropertyKind::Init,
                key,
                desc,
                false,
                false,
                false,
                self,
            )
        }));
        Expression::new_object_expression(SPAN, props, self)
    }

    /// `Aether.helpers.K`: a helper of the module as a handler payload,
    /// which runs outside the module's scope, reaches it. The module
    /// publishes every helper there as it declares it.
    pub(super) fn helper(&self, name: &str) -> Expression<'a> {
        self.member(self.member(self.ident("Aether"), "helpers", false), name, false)
    }

    // ---- functions ----------------------------------------------------------

    pub(super) fn param(&self, name: &str) -> FormalParameter<'a> {
        let pattern = BindingPattern::new_binding_identifier(SPAN, self.text(name), self);
        FormalParameter::new_plain(SPAN, pattern, self)
    }

    pub(super) fn params(
        &self,
        names: impl IntoIterator<Item = &'static str>,
    ) -> ArenaBox<'a, FormalParameters<'a>> {
        let items = self.vec_from(names.into_iter().map(|n| self.param(n)));
        FormalParameters::boxed(SPAN, FormalParameterKind::ArrowFormalParameters, items, None, self)
    }

    /// `(names) => expr`.
    pub(super) fn arrow_expr(
        &self,
        names: impl IntoIterator<Item = &'static str>,
        body: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_arrow_function_expression(
            SPAN,
            false,
            None,
            self.params(names),
            None,
            ArrowFunctionBody::from(body),
            self,
        )
    }

    /// `(names) => { stmts }`; `async` when asked.
    pub(super) fn arrow_block(
        &self,
        is_async: bool,
        names: impl IntoIterator<Item = &'static str>,
        stmts: ArenaVec<'a, Statement<'a>>,
    ) -> Expression<'a> {
        let body = FunctionBody::boxed(SPAN, self.vec::<Directive<'a>>(), stmts, self);
        Expression::new_arrow_function_expression(
            SPAN,
            is_async,
            None,
            self.params(names),
            None,
            ArrowFunctionBody::FunctionBody(body),
            self,
        )
    }

    // ---- statements ---------------------------------------------------------

    pub(super) fn expr_stmt(&self, expr: Expression<'a>) -> Statement<'a> {
        Statement::new_expression_statement(SPAN, expr, self)
    }

    pub(super) fn block(&self, stmts: ArenaVec<'a, Statement<'a>>) -> Statement<'a> {
        Statement::new_block_statement(SPAN, stmts, self)
    }

    /// `const pattern = init;`
    pub(super) fn const_decl(
        &self,
        pattern: BindingPattern<'a>,
        init: Expression<'a>,
    ) -> Statement<'a> {
        let declarator = VariableDeclarator::new(SPAN, pattern, None, Some(init), false, self);
        Statement::new_variable_declaration(
            SPAN,
            VariableDeclarationKind::Const,
            self.vec_from([declarator]),
            false,
            self,
        )
    }

    /// `const name = init;`
    pub(super) fn const_named(&self, name: &str, init: Expression<'a>) -> Statement<'a> {
        self.const_decl(BindingPattern::new_binding_identifier(SPAN, self.text(name), self), init)
    }

    /// `let name;` -- declared without a value, for the module to assign
    /// later.
    pub(super) fn let_uninit(&self, name: &str) -> Statement<'a> {
        let pattern = BindingPattern::new_binding_identifier(SPAN, self.text(name), self);
        let declarator = VariableDeclarator::new(SPAN, pattern, None, None, false, self);
        Statement::new_variable_declaration(
            SPAN,
            VariableDeclarationKind::Let,
            self.vec_from([declarator]),
            false,
            self,
        )
    }

    /// `function name() { stmts }`
    pub(super) fn function_decl(
        &self,
        name: &str,
        stmts: ArenaVec<'a, Statement<'a>>,
    ) -> Statement<'a> {
        let id = BindingIdentifier::new(SPAN, self.text(name), self);
        let params = FormalParameters::boxed(
            SPAN,
            FormalParameterKind::FormalParameter,
            self.vec::<FormalParameter<'a>>(),
            None,
            self,
        );
        let body = FunctionBody::boxed(SPAN, self.vec::<Directive<'a>>(), stmts, self);
        Statement::new_function_declaration(
            SPAN,
            FunctionType::FunctionDeclaration,
            Some(id),
            false,
            false,
            false,
            None,
            None,
            params,
            None,
            Some(body),
            self,
        )
    }

    /// `if (test) consequent`
    pub(super) fn if_stmt(&self, test: Expression<'a>, consequent: Statement<'a>) -> Statement<'a> {
        Statement::new_if_statement(SPAN, test, consequent, None, self)
    }

    /// `return expr;`
    pub(super) fn return_stmt(&self, expr: Expression<'a>) -> Statement<'a> {
        Statement::new_return_statement(SPAN, Some(expr), self)
    }

    /// `try { stmt } catch (e) { console.error(e); }`
    pub(super) fn try_report(&self, stmt: Statement<'a>) -> Statement<'a> {
        let report =
            self.call(self.member(self.ident("console"), "error", false), [self.ident("e")], false);
        self.try_catch(self.vec_from([stmt]), self.vec_from([self.expr_stmt(report)]))
    }

    /// `try { stmts } catch (e) {}`
    pub(super) fn try_swallow(&self, stmts: ArenaVec<'a, Statement<'a>>) -> Statement<'a> {
        self.try_catch(stmts, self.vec())
    }

    fn try_catch(
        &self,
        stmts: ArenaVec<'a, Statement<'a>>,
        recover: ArenaVec<'a, Statement<'a>>,
    ) -> Statement<'a> {
        let block = BlockStatement::boxed(SPAN, stmts, self);
        let param = CatchParameter::new(
            SPAN,
            BindingPattern::new_binding_identifier(SPAN, self.text("e"), self),
            None,
            self,
        );
        let handler =
            CatchClause::boxed(SPAN, Some(param), BlockStatement::boxed(SPAN, recover, self), self);
        Statement::new_try_statement(SPAN, block, Some(handler), None, self)
    }

    /// A program with `body` and nothing else, for the printer.
    pub(super) fn program(&self, body: ArenaVec<'a, Statement<'a>>) -> Program<'a> {
        Program::new(
            SPAN,
            SourceType::mjs(),
            "",
            self.vec::<Comment>(),
            None,
            self.vec::<Directive<'a>>(),
            body,
            self,
        )
    }
}

/// Whether a string has to be printed as an escaped template literal to be
/// safe inside an inline `<script>`.
pub(super) fn needs_template(value: &str) -> bool {
    value.contains("<!--")
}

/// Whether the characters after a `<` spell `!--`.
fn value_has_comment_open(rest: &mut std::iter::Peekable<std::str::Chars<'_>>) -> bool {
    rest.next() == Some('!') && rest.next() == Some('-') && rest.next() == Some('-')
}
