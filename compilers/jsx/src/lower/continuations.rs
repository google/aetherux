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

//! What a typed handler runs after it waits, and the calls it resolves or
//! drops on the way.
//!
//! A handler statement that waits -- `await C` / `const x = await C` on a
//! `ServerAction` or `Camera` call, or a `confirm()` deciding an `if` or
//! bound to a `const` -- takes the rest of its statement list with it: the
//! rest becomes the waited-on command's continuation (`on_success` /
//! `on_error`, `on_confirm` / `on_cancel`), which the client runs once the
//! wait is over while the list the command sits in goes on. That is the
//! handler's own order only when nothing of the handler is left to run
//! after the list:
//!
//! * after an `await`, JavaScript hands control back to whoever called the function, so the list
//!   must be the whole rest of its function (`top`); a helper inlined into its caller is fine,
//!   since the caller goes on before the continuation in both;
//! * `confirm()` blocks, so the list must be the whole rest of the *handler* (`walk.handler_tail`):
//!   an inlined helper's caller waits for the answer.
//!
//! The event is gone by the time a continuation runs, and the store may
//! have moved on, so a handler local whose value reads either is copied into
//! a scratch key when the handler runs, as a `const` before an `await`
//! already is ([`Lowerer::freeze_continuation_locals`]). State the
//! continuation reads directly is read live, as in a `.then` callback.
//!
//! A prop bound to a function at the call site
//! (`<Row onPick={id => setSel(id)} />`, `onPick={pickIt}`) is that function
//! when the component calls it: it is inlined like a helper, its body
//! lowered where it was written. `console.*` calls whose arguments do
//! nothing are dropped from a typed handler.

use super::command_table::{self, Cmd};
use super::*;
use crate::expr::lower::{ACTION_ERROR_KEY, AUTH_ERROR_ROOT, ERROR_ROOT};
use oxc_ast_visit::Visit;
use oxc_syntax::operator::UnaryOperator;

/// A `confirm()` answer a continuation is lowered under
/// (`walk.confirm_answers`).
#[derive(Clone, Copy)]
pub(super) enum ConfirmAnswer<'a> {
    /// The call starting at `start` answered `answer`.
    Call { start: u32, answer: bool },
    /// The local `name` -- the `const` the answer was bound to, at `index`
    /// of `walk.handler_cel_locals` -- holds `answer`.
    Local { name: &'a str, index: usize, answer: bool },
}

/// What a handler statement waits on before the rest of its list runs.
#[derive(Clone, Copy)]
pub(super) enum Waited<'a> {
    /// `await C;` or `const binding = await C;`.
    Await { call: &'a CallExpression<'a>, binding: Option<&'a str> },
    /// `if (confirm(..)) ..`, the test negated or awaited any number of times.
    ConfirmIf { call: &'a CallExpression<'a> },
    /// `const name = confirm(..)` (or `await confirm(..)`).
    ConfirmConst { call: &'a CallExpression<'a>, name: &'a str },
}

/// The handler locals a continuation reads through scratch keys, and the
/// locals as they were before (see [`Lowerer::freeze_continuation_locals`]).
pub(super) struct FrozenLocals {
    saved: Vec<(String, ProtoExpr)>,
    /// The scratch key of each local whose value was redirected, with that
    /// value.
    frozen: Vec<(String, ProtoExpr)>,
}

/// `console` methods that only report: dropping a call of one changes
/// nothing a handler does but the developer console's output.
const CONSOLE_METHODS: &[&str] = &[
    "assert",
    "count",
    "debug",
    "dir",
    "error",
    "group",
    "groupCollapsed",
    "groupEnd",
    "info",
    "log",
    "table",
    "time",
    "timeEnd",
    "trace",
    "warn",
];

/// Whether evaluating `e` does nothing but compute a value: literals,
/// names, member reads and operators over them, and literals of those. No
/// call, assignment, update, `new`, `delete`, `await` or spread. (A getter
/// or a `toString` the author wrote can still run; a log argument that
/// relies on one is not worth a script.)
fn is_inert(e: &Expression<'_>) -> bool {
    let e = e.without_parentheses();
    if let Some(mem) = e.as_member_expression() {
        return is_inert(mem.object())
            && match mem {
                MemberExpression::ComputedMemberExpression(c) => is_inert(&c.expression),
                _ => true,
            };
    }
    match e {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::Identifier(_) => true,
        Expression::TemplateLiteral(t) => t.expressions.iter().all(is_inert),
        Expression::ChainExpression(ch) => {
            ch.expression.as_member_expression().is_some_and(|mem| {
                is_inert(mem.object())
                    && match mem {
                        MemberExpression::ComputedMemberExpression(c) => is_inert(&c.expression),
                        _ => true,
                    }
            })
        }
        Expression::UnaryExpression(u) => {
            u.operator != UnaryOperator::Delete && is_inert(&u.argument)
        }
        Expression::BinaryExpression(b) => is_inert(&b.left) && is_inert(&b.right),
        Expression::LogicalExpression(l) => is_inert(&l.left) && is_inert(&l.right),
        Expression::ConditionalExpression(c) => {
            is_inert(&c.test) && is_inert(&c.consequent) && is_inert(&c.alternate)
        }
        Expression::ArrayExpression(arr) => arr.elements.iter().all(|el| match el {
            ArrayExpressionElement::Elision(_) => true,
            _ => el.as_expression().is_some_and(is_inert),
        }),
        Expression::ObjectExpression(obj) => obj.properties.iter().all(|prop| match prop {
            ObjectPropertyKind::ObjectProperty(p) => {
                (!p.computed || p.key.as_expression().is_some_and(is_inert)) && is_inert(&p.value)
            }
            ObjectPropertyKind::SpreadProperty(_) => false,
        }),
        _ => false,
    }
}

/// Whether anything under the visited nodes reads the name `name`. Syntax
/// only: a shadowing declaration still counts, which only binds a result
/// nobody reads.
struct ReadsName<'n> {
    name: &'n str,
    found: bool,
}

impl<'a> Visit<'a> for ReadsName<'_> {
    fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
        if ident.name == self.name {
            self.found = true;
        }
    }
}

/// Whether the callback `cb` reads its parameter `name`.
pub(super) fn callback_reads(cb: &Expression<'_>, name: &str) -> bool {
    let mut finder = ReadsName { name, found: false };
    finder.visit_expression(cb);
    finder.found
}

/// Whether `stmts` read `name`.
fn statements_read(stmts: &[Statement<'_>], name: &str) -> bool {
    let mut finder = ReadsName { name, found: false };
    for stmt in stmts {
        finder.visit_statement(stmt);
    }
    finder.found
}

/// Validates that every reference to `res_name` in `stmts` is either:
/// * a non-optional `res.ok` or `res.status` property read (`reads_meta`), or
/// * `await res.json()` / `await res.text()` in a `const` declaration or expression statement
///   (`first_body_binding`).
/// Returns `None` if `res_name` is used in any other way, or its body is read
/// both as text and as JSON. The third value is whether the body is read as
/// text (`ServerActionParams.response_as_text`).
fn validate_fetch_response_uses(
    stmts: &[Statement<'_>],
    res_name: &str,
) -> Option<(bool, Option<String>, bool)> {
    struct FetchResponseUses<'n> {
        res_name: &'n str,
        total_ident_refs: usize,
        valid_meta_refs: usize,
        valid_body_refs: usize,
        first_body_binding: Option<String>,
        text_reads: usize,
        json_reads: usize,
        invalid: bool,
    }
    impl FetchResponseUses<'_> {
        fn count_read(&mut self, expr: &Expression<'_>) {
            match Lowerer::res_body_read(expr, self.res_name) {
                Some(true) => self.text_reads += 1,
                Some(false) => self.json_reads += 1,
                None => {}
            }
        }
    }

    impl<'a> Visit<'a> for FetchResponseUses<'_> {
        fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
            if ident.name == self.res_name {
                self.total_ident_refs += 1;
            }
        }

        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if let Some(mem) = call.callee.without_parentheses().as_member_expression() {
                if matches!(
                    mem.object().without_parentheses(),
                    Expression::Identifier(id) if id.name == self.res_name
                ) && matches!(mem.static_property_name(), Some("ok" | "status"))
                {
                    self.invalid = true;
                }
            }
            oxc_ast_visit::walk::walk_call_expression(self, call);
        }

        fn visit_member_expression(&mut self, mem: &MemberExpression<'a>) {
            if !mem.optional()
                && matches!(mem.static_property_name(), Some("ok" | "status"))
                && matches!(
                    mem.object().without_parentheses(),
                    Expression::Identifier(id) if id.name == self.res_name
                )
            {
                self.valid_meta_refs += 1;
            }
            oxc_ast_visit::walk::walk_member_expression(self, mem);
        }

        fn visit_variable_declaration(&mut self, vd: &VariableDeclaration<'a>) {
            if vd.kind == VariableDeclarationKind::Const {
                for decl in &vd.declarations {
                    if let Some(init) = &decl.init {
                        if matches!(init.without_parentheses(), Expression::AwaitExpression(_))
                            && Lowerer::is_res_body_call(init, self.res_name)
                        {
                            self.valid_body_refs += 1;
                            self.count_read(init);
                            if self.first_body_binding.is_none() {
                                let bname = match &decl.id {
                                    BindingPattern::BindingIdentifier(id) => id.name.to_string(),
                                    _ => format!("__ae_body_{}", self.res_name),
                                };
                                self.first_body_binding = Some(bname);
                            }
                        }
                    }
                }
            }
            oxc_ast_visit::walk::walk_variable_declaration(self, vd);
        }

        fn visit_statement(&mut self, stmt: &Statement<'a>) {
            if let Statement::ExpressionStatement(es) = stmt {
                if matches!(es.expression.without_parentheses(), Expression::AwaitExpression(_))
                    && Lowerer::is_res_body_call(&es.expression, self.res_name)
                {
                    self.valid_body_refs += 1;
                    self.count_read(&es.expression);
                    if self.first_body_binding.is_none() {
                        self.first_body_binding = Some(format!("__ae_body_{}", self.res_name));
                    }
                }
            }
            oxc_ast_visit::walk::walk_statement(self, stmt);
        }
    }

    let mut v = FetchResponseUses {
        res_name,
        total_ident_refs: 0,
        valid_meta_refs: 0,
        valid_body_refs: 0,
        first_body_binding: None,
        text_reads: 0,
        json_reads: 0,
        invalid: false,
    };
    for stmt in stmts {
        v.visit_statement(stmt);
    }
    if v.invalid
        || v.total_ident_refs != v.valid_meta_refs + v.valid_body_refs
        || (v.text_reads > 0 && v.json_reads > 0)
    {
        return None;
    }
    Some((v.valid_meta_refs > 0, v.first_body_binding, v.text_reads > 0))
}

/// The call under a `confirm()` test: `call`, `!call`, `await call`, any
/// mix of those, parenthesized or not.
fn confirm_call_of<'a>(test: &'a Expression<'a>) -> Option<&'a CallExpression<'a>> {
    let mut e = test;
    loop {
        match e.without_parentheses() {
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => {
                e = &u.argument;
            }
            Expression::AwaitExpression(aw) => e = &aw.argument,
            Expression::CallExpression(call) => return Some(call),
            _ => return None,
        }
    }
}

/// `x` of `const x = init` declaring nothing else, with `init`.
fn sole_const<'a>(stmt: &'a Statement<'a>) -> Option<(&'a str, &'a Expression<'a>)> {
    let Statement::VariableDeclaration(vd) = stmt else {
        return None;
    };
    let [decl] = vd.declarations.as_slice() else {
        return None;
    };
    if vd.kind != VariableDeclarationKind::Const {
        return None;
    }
    let BindingPattern::BindingIdentifier(id) = &decl.id else {
        return None;
    };
    Some((id.name.as_str(), decl.init.as_ref()?))
}

/// Whether a scratch-free CEL value reads anything that can change before a
/// continuation runs: a state key, or a path of the event. The compiler's
/// own scratch keys (`_ae_*`, `__ae*`) are written once per run.
fn reads_live(value: &ProtoExpr) -> bool {
    let mut live = false;
    snapshot::collect_reads(&value.as_view(), &mut Vec::new(), &mut |name| {
        if !(name.starts_with("_ae_") || name.starts_with("__ae")) {
            live = true;
        }
    });
    live
}

/// Whether `value` reads the identifier `key`.
fn reads_key(value: &ProtoExpr, key: &str) -> bool {
    let mut found = false;
    snapshot::collect_reads(&value.as_view(), &mut Vec::new(), &mut |name| {
        found |= name == key;
    });
    found
}

impl<'a> Lowerer<'a> {
    /// `await C;` or `const x = await C;`, as the awaited call and the name
    /// its result is bound to.
    pub(super) fn awaited_call(
        stmt: &'a Statement<'a>,
    ) -> Option<(&'a CallExpression<'a>, Option<&'a str>)> {
        let (awaited, binding) = match stmt {
            Statement::ExpressionStatement(es) => (&es.expression, None),
            _ => {
                let (name, init) = sole_const(stmt)?;
                (init, Some(name))
            }
        };
        let Expression::AwaitExpression(aw) = awaited.without_parentheses() else {
            return None;
        };
        let Expression::CallExpression(call) = aw.argument.without_parentheses() else {
            return None;
        };
        Some((call, binding))
    }

    /// What `stmt` waits on, if it is one of the shapes a continuation
    /// carries ([`Waited`]); syntax and the callee's name only, so a
    /// statement that is not one costs a match. A `confirm()` whose answer
    /// is already being lowered is the branch it picked, not a new wait.
    pub(super) fn waited_statement(&self, stmt: &'a Statement<'a>) -> Option<Waited<'a>> {
        match stmt {
            Statement::IfStatement(if_stmt) => {
                let call = confirm_call_of(&if_stmt.test)?;
                let answered = self.walk.confirm_answers.iter().any(
                    |a| matches!(a, ConfirmAnswer::Call { start, .. } if *start == call.span.start),
                );
                (!answered && self.is_native_confirm(call)).then_some(Waited::ConfirmIf { call })
            }
            Statement::VariableDeclaration(vd) => {
                if vd.declarations.iter().any(|d| {
                    d.init
                        .as_ref()
                        .is_some_and(|init| self.fetch_body_expr_for_init(init).is_some())
                }) {
                    return None;
                }
                let (name, init) = sole_const(stmt)?;
                let inner = match init.without_parentheses() {
                    Expression::AwaitExpression(aw) => &aw.argument,
                    _ => init,
                };
                if let Expression::CallExpression(call) = inner.without_parentheses() {
                    if self.is_native_confirm(call) {
                        return Some(Waited::ConfirmConst { call, name });
                    }
                }
                let (call, binding) = Self::awaited_call(stmt)?;
                Some(Waited::Await { call, binding })
            }
            Statement::ExpressionStatement(es) => {
                if self.fetch_body_expr_for_init(&es.expression).is_some() {
                    return None;
                }
                let (call, binding) = Self::awaited_call(stmt)?;
                Some(Waited::Await { call, binding })
            }
            _ => None,
        }
    }

    /// The browser's `confirm` (or a dialect's), not a function of the
    /// author's by that name: a handler local, a helper, a prop, a body
    /// constant or a module value shadows it.
    fn is_native_confirm(&self, call: &'a CallExpression<'a>) -> bool {
        // Every spelling ends in `confirm`; anything else costs no lookup.
        let named = match call.callee.without_parentheses() {
            Expression::Identifier(id) => id.name == "confirm",
            callee => callee
                .as_member_expression()
                .is_some_and(|mem| mem.static_property_name() == Some("confirm")),
        };
        if !named {
            return false;
        }
        let path = self.get_callee_path(&call.callee);
        if command_table::lookup(&path) != Some(Cmd::Confirm) {
            return false;
        }
        let Some(root) = path.first() else {
            return false;
        };
        !self.walk.handler_cel_locals.iter().any(|(name, _)| name == root)
            && !matches!(
                self.binding_named(root),
                Some(
                    Binding::Helper
                        | Binding::Prop
                        | Binding::BodyConst
                        | Binding::ModuleValue { .. }
                )
            )
    }

    /// The answer `test` has under the `confirm()` answers being lowered:
    /// the answered call or the local bound to it, negated or awaited any
    /// number of times. `None` for any other test.
    pub(super) fn answered_confirm(&self, test: &'a Expression<'a>) -> Option<bool> {
        if self.walk.confirm_answers.is_empty() {
            return None;
        }
        let mut negated = false;
        let mut e = test;
        loop {
            match e.without_parentheses() {
                Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => {
                    negated = !negated;
                    e = &u.argument;
                }
                Expression::AwaitExpression(aw) => e = &aw.argument,
                Expression::CallExpression(call) => {
                    let answer = self.walk.confirm_answers.iter().rev().find_map(|a| match a {
                        ConfirmAnswer::Call { start, answer } if *start == call.span.start => {
                            Some(*answer)
                        }
                        _ => None,
                    })?;
                    return Some(answer != negated);
                }
                Expression::Identifier(ident) => {
                    let name = ident.name.as_str();
                    // Only while the name still means that local.
                    let current = self
                        .walk
                        .handler_cel_locals
                        .iter()
                        .rposition(|(local, _)| local == name)?;
                    let answer = self.walk.confirm_answers.iter().rev().find_map(|a| match a {
                        ConfirmAnswer::Local { name: local, index, answer }
                            if *local == name && *index == current =>
                        {
                            Some(*answer)
                        }
                        _ => None,
                    })?;
                    return Some(answer != negated);
                }
                _ => return None,
            }
        }
    }

    /// Lowers the waited-on statement `stmts[i]` and the rest of its list
    /// as the command it waits on with the rest as its continuation(s).
    /// False when the shape has no typed form here.
    pub(super) fn lower_continuation(
        &mut self,
        waited: Waited<'a>,
        stmts: &'a [Statement<'a>],
        i: usize,
        top: bool,
        cmds: &mut Vec<Command>,
    ) -> bool {
        match waited {
            Waited::Await { call, binding } => {
                top && self.lower_await_continuation(call, binding, &stmts[i + 1..], None, cmds)
            }
            Waited::ConfirmIf { call } => {
                self.lower_confirm_continuation(call, None, &stmts[i..], top, cmds)
            }
            Waited::ConfirmConst { call, name } => {
                self.lower_confirm_continuation(call, Some(name), &stmts[i + 1..], top, cmds)
            }
        }
    }

    /// When `init` is `await res.json()` or `await res.text()` for an active
    /// `const res = await fetch(...)` response `res`, returns the CEL
    /// identifier reading the `ServerAction`'s `target_binding`.
    pub(super) fn fetch_body_expr_for_init(&self, init: &'a Expression<'a>) -> Option<ProtoExpr> {
        let Expression::AwaitExpression(aw) = init.without_parentheses() else {
            return None;
        };
        let Expression::CallExpression(call) = aw.argument.without_parentheses() else {
            return None;
        };
        if !call.arguments.is_empty() {
            return None;
        }
        let mem = call.callee.without_parentheses().as_member_expression()?;
        if !matches!(mem.static_property_name(), Some("json" | "text")) || mem.optional() {
            return None;
        }
        let Expression::Identifier(id) = mem.object().without_parentheses() else {
            return None;
        };
        let marker = format!("__ae_fetch_body:{}", id.name);
        self.walk
            .handler_cel_locals
            .iter()
            .rev()
            .find_map(|(k, v)| (k == &marker).then(|| v.clone()))
    }

    /// `C` -- a `Camera`, `ServerAction`, `FetchResource`, `Clipboard`,
    /// `Parallel`, or `fetch` call -- with `rest` as its `on_success` and the
    /// `catch` body of `handler`, if any, as its `on_error`, exactly what the
    /// `await` does. Without a `catch` a rejection ends the handler (an
    /// unhandled rejection in JavaScript), so `on_error` is empty. `binding`
    /// reads the command's `target_binding` when `rest` reads it; `e.message` /
    /// `e?.message` reads the action's error key.
    pub(super) fn lower_await_continuation(
        &mut self,
        call: &'a CallExpression<'a>,
        binding: Option<&'a str>,
        rest: &'a [Statement<'a>],
        handler: Option<&'a CatchClause<'a>>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        // The `await` of a `try` block being lowered takes its `catch`, its
        // `finally` and what follows it (`lower/try_catch.rs`). Not while its
        // own lists are lowered: an `await` there is not the block's. A
        // `confirm()` before it lowers it once per answer, so each copy takes
        // the tail.
        let pending_try = self.walk.pending_try.take();
        let ok =
            self.lower_await_continuation_in_try(call, binding, rest, handler, pending_try, cmds);
        if let Some(mut pending) = pending_try {
            pending.taken |= ok;
            self.walk.pending_try = Some(pending);
        }
        ok
    }

    fn lower_await_continuation_in_try(
        &mut self,
        call: &'a CallExpression<'a>,
        binding: Option<&'a str>,
        mut rest: &'a [Statement<'a>],
        handler: Option<&'a CatchClause<'a>>,
        pending_try: Option<try_catch::PendingTry<'a>>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        if self.walk.in_loop_body > 0 {
            return false;
        }
        let handler = handler.or(pending_try.and_then(|t| t.handler));
        let root_path = self.get_callee_path(&call.callee);
        let is_fetch = matches!(root_path.as_slice(), ["fetch"] | ["window", "fetch"])
            && !self.callee_is_authors(&root_path);
        let Some(mut base_cmd) = (if is_fetch {
            self.lower_fetch_as_server_action(call)
        } else {
            self.lower_awaitable_root(call)
        }) else {
            return false;
        };
        let catch_param = match handler.and_then(|h| h.param.as_ref()) {
            None => None,
            Some(param) => match &param.pattern {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => return false,
            },
        };

        let mut fetch_ok_check = None;
        let mut fetch_locals: Vec<(String, ProtoExpr)> = Vec::new();
        let mut fetch_body_target_key: Option<String> = None;
        let mut result_binding = None;

        if is_fetch {
            match binding {
                None => {
                    base_cmd.server_action_params_mut().set_http_errors_succeed(true);
                }
                Some(res_name) => {
                    if handler.is_some_and(|h| {
                        catch_param != Some(res_name) && statements_read(&h.body.body, res_name)
                    }) {
                        return false;
                    }
                    if let Some((first_stmt, tail)) = rest.split_first() {
                        if let Some(check) = Self::fetch_ok_check_statement(first_stmt, res_name) {
                            fetch_ok_check = Some(check);
                            rest = tail;
                        }
                    }
                    if fetch_ok_check.is_none() {
                        base_cmd.server_action_params_mut().set_http_errors_succeed(true);
                    }
                    let Some((reads_meta, body_binding, body_as_text)) =
                        validate_fetch_response_uses(rest, res_name)
                    else {
                        return false;
                    };
                    base_cmd.server_action_params_mut().set_response_as_text(body_as_text);
                    if reads_meta {
                        let resp_key = format!("_ae_local_{res_name}");
                        base_cmd.server_action_params_mut().set_response_binding(&resp_key);
                        let mut read_resp = ProtoExpr::new();
                        read_resp.ident_expr_mut().set_name(&resp_key);
                        fetch_locals.push((res_name.to_string(), read_resp));
                    }
                    if let Some(body_name) = body_binding {
                        let body_key = format!("_ae_local_{body_name}");
                        let mut read_body = ProtoExpr::new();
                        read_body.ident_expr_mut().set_name(&body_key);
                        fetch_locals.push((format!("__ae_fetch_body:{res_name}"), read_body));
                        fetch_body_target_key = Some(body_key);
                    }
                }
            }
        } else if let Some(name) = binding {
            if statements_read(rest, name) {
                match Self::bind_awaited_result(&mut base_cmd, name) {
                    Some(b) => result_binding = Some(b),
                    None => return false,
                }
            }
        }

        let frozen = self.freeze_continuation_locals();
        let prev_event = self.walk.handler_event.take();
        let base_locals = self.walk.handler_cel_locals.len();
        if let Some(b) = result_binding {
            self.walk.handler_cel_locals.push(b);
        }
        self.walk.handler_cel_locals.extend(fetch_locals);
        let mut on_success = Vec::new();
        let success_ok = self.scoped_statements_to_commands(rest, &mut on_success, true);
        self.walk.handler_cel_locals.truncate(base_locals);
        let is_auth = matches!(base_cmd.r#type(), CommandType::Auth | CommandType::Notifications);
        let error_root = if is_auth { AUTH_ERROR_ROOT } else { ERROR_ROOT };
        let mut on_error = Vec::new();
        let error_ok = match handler {
            Some(handler) => {
                self.walk.handler_event =
                    catch_param.map(|err| vec![(err, error_root.to_string())]);
                let ok =
                    self.scoped_statements_to_commands(&handler.body.body, &mut on_error, true);
                self.walk.handler_event = None;
                ok
            }
            None => true,
        };
        self.walk.handler_event = prev_event;
        let tail_ok = match pending_try {
            Some(pending) => self.lower_pending_try_tail(pending, &mut on_success, &mut on_error),
            None => true,
        };
        if !success_ok || !error_ok || !tail_ok {
            self.walk.handler_cel_locals = frozen.saved;
            return false;
        }
        if snapshot::commands_mention(&on_success, error_root)
            || snapshot::commands_mention(&on_error, error_root)
        {
            self.walk.handler_cel_locals = frozen.saved;
            return false;
        }
        if let Some(body_key) = fetch_body_target_key {
            if snapshot::commands_mention(&on_success, &body_key) {
                base_cmd.server_action_params_mut().set_target_binding(&body_key);
            }
        }
        let reads_message = snapshot::commands_mention(&on_error, ACTION_ERROR_KEY);
        if reads_message {
            if let Some(check) = &fetch_ok_check {
                let prev_event = self.walk.handler_event.take();
                let set_message = self.fetch_thrown_message_command(check, &base_cmd);
                self.walk.handler_event = prev_event;
                let Some(set_message) = set_message else {
                    self.walk.handler_cel_locals = frozen.saved;
                    return false;
                };
                on_error.insert(0, set_message);
            }
        }
        if Self::attach_continuations(&mut base_cmd, on_success, on_error, reads_message).is_none()
        {
            self.walk.handler_cel_locals = frozen.saved;
            return false;
        }
        self.thaw_continuation_locals(frozen, base_cmd, cmds);
        true
    }

    /// A `confirm(message)` deciding the rest of the handler: a CONFIRM
    /// dialog whose `on_confirm` is `rest` lowered as if the call had
    /// answered `true`, and whose `on_cancel` is `rest` lowered as if it had
    /// answered `false`. `local` is the `const` the answer was bound to
    /// (`rest` follows the declaration), else `rest` starts with the `if`
    /// whose test holds the call. The dialog must be one the command
    /// carries: a static message (a computed one is refused with AE2104 as
    /// anywhere) and no buttons or handlers of its own. Lowers only where
    /// nothing of the handler runs after the list (`walk.handler_tail`),
    /// and never in a loop.
    fn lower_confirm_continuation(
        &mut self,
        call: &'a CallExpression<'a>,
        local: Option<&'a str>,
        rest: &'a [Statement<'a>],
        top: bool,
        cmds: &mut Vec<Command>,
    ) -> bool {
        if !self.walk.handler_tail || self.walk.in_loop_body > 0 {
            return false;
        }
        let Some(mut dialog) = self.lower_dialog(Cmd::Confirm, call) else {
            return false;
        };
        {
            let dp = dialog.dialog_params();
            if dp.dialog_type() != DialogType::Confirm
                || !dp.on_confirm().is_empty()
                || !dp.on_cancel().is_empty()
            {
                return false;
            }
        }

        let frozen = self.freeze_continuation_locals();
        let prev_event = self.walk.handler_event.take();
        let mut lists = [Vec::new(), Vec::new()];
        let mut ok = true;
        for (list, answer) in lists.iter_mut().zip([true, false]) {
            let base_locals = self.walk.handler_cel_locals.len();
            let entry = match local {
                Some(name) => {
                    self.walk.handler_cel_locals.push((name.to_string(), Self::cel_bool(answer)));
                    ConfirmAnswer::Local { name, index: base_locals, answer }
                }
                None => ConfirmAnswer::Call { start: call.span.start, answer },
            };
            self.walk.confirm_answers.push(entry);
            let mut returned = None;
            ok = self.scoped_statements_to_commands_with_return(rest, list, top, &mut returned);
            self.walk.confirm_answers.pop();
            self.walk.handler_cel_locals.truncate(base_locals);
            if !ok {
                break;
            }
        }
        self.walk.handler_event = prev_event;
        if !ok {
            self.walk.handler_cel_locals = frozen.saved;
            return false;
        }
        let [on_confirm, on_cancel] = lists;
        {
            let mut dp = dialog.dialog_params_mut();
            for c in on_confirm {
                dp.on_confirm_mut().push(c);
            }
            for c in on_cancel {
                dp.on_cancel_mut().push(c);
            }
        }
        self.thaw_continuation_locals(frozen, dialog, cmds);
        true
    }

    /// Redirects every handler local whose value reads state or the event
    /// to a scratch name, for a continuation about to be lowered: the
    /// continuation runs after the event is gone and the store may have
    /// changed, while JavaScript's local still holds what it held when the
    /// handler ran. [`Self::thaw_continuation_locals`] binds the names the
    /// continuation actually reads, and restores the locals.
    fn freeze_continuation_locals(&mut self) -> FrozenLocals {
        let saved = self.walk.handler_cel_locals.clone();
        let mut frozen: Vec<(String, ProtoExpr)> = Vec::new();
        for (name, value) in self.walk.handler_cel_locals.iter_mut() {
            if !reads_live(value) {
                continue;
            }
            let mut key = format!("_ae_local_{name}");
            let mut n = 1;
            while frozen.iter().any(|(k, _)| *k == key)
                || saved.iter().any(|(_, v)| reads_key(v, &key))
            {
                n += 1;
                key = format!("_ae_local_{name}_{n}");
            }
            let mut read = ProtoExpr::new();
            read.ident_expr_mut().set_name(&key);
            frozen.push((key, std::mem::replace(value, read)));
        }
        FrozenLocals { saved, frozen }
    }

    /// The other half of [`Self::freeze_continuation_locals`]: pushes
    /// `waited` (the command carrying the continuations) onto `cmds`, inside a
    /// `LET` binding each scratch name it reads to the value the local had
    /// when the handler ran (STATE_SEMANTICS.md §18.1) -- a lexical binding
    /// its continuations see, never a state key -- and restores the locals.
    fn thaw_continuation_locals(
        &mut self,
        locals: FrozenLocals,
        waited: Command,
        cmds: &mut Vec<Command>,
    ) {
        let mut params = layout_rust_proto::LetParams::new();
        for (key, value) in locals.frozen {
            if !snapshot::commands_mention(std::slice::from_ref(&waited), &key) {
                continue;
            }
            let mut binding = layout_rust_proto::LetBinding::new();
            binding.set_name(&key);
            binding.set_value_expr(value);
            params.bindings_mut().push(binding);
        }
        self.walk.handler_cel_locals = locals.saved;
        if params.bindings().is_empty() {
            cmds.push(waited);
            return;
        }
        params.commands_mut().push(waited);
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Let);
        cmd.set_let_params(params);
        cmds.push(cmd);
    }

    /// A call of a prop the caller bound to a function -- `onPick(x)` or
    /// `onPick?.(x)` in `Row`, rendered as `<Row onPick={id => setSel(id)} />`
    /// or `onPick={pickIt}` -- inlined as that function's body, lowered in
    /// the view it was written in with its parameters bound to the
    /// arguments as lowered here ([`Self::inline_helper_commands`], whose
    /// guard stops recursion). `None` for any other call, a prop bound to
    /// anything else (a setter or a router passed by name take their own
    /// arms), and a body with no typed form.
    pub(super) fn prop_callback_call_commands(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<Vec<Command>> {
        let call = match expr {
            Expression::CallExpression(call) => call,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => call,
                _ => return None,
            },
            _ => return None,
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let name = callee.name.as_str();
        if self.walk.handler_cel_locals.iter().any(|(local, _)| local == name) {
            return None;
        }
        // Passed at the call site (a frame binding written elsewhere), or
        // the prop's own default.
        let passed = lookup(&self.scope.frames, self.scope.view, name)
            .is_some_and(|(_, binding, _)| binding.view.is_some());
        if !passed && !matches!(self.binding_named(name), Some(Binding::Prop)) {
            return None;
        }
        let Bound { value: BoundValue::Expression(bound), view } = self.bound(name)? else {
            return None;
        };
        let (callable, _) = modules::unwrap_callable_expr(bound);
        match callable {
            Expression::ArrowFunctionExpression(arrow) => self.inline_helper_commands(
                view,
                None,
                arrow.params.as_ref(),
                arrow.body.as_expression(),
                Some(arrow_statements(arrow)),
                &call.arguments,
            ),
            Expression::FunctionExpression(func) => {
                let (params, body_expr, body_stmts) = Self::func_to_helper_parts(func);
                self.inline_helper_commands(
                    view,
                    None,
                    params,
                    body_expr,
                    body_stmts,
                    &call.arguments,
                )
            }
            Expression::Identifier(fn_id) => {
                let fn_name = fn_id.name.as_str();
                let is_helper = self.within_view(view, |this| {
                    matches!(this.binding_named(fn_name), Some(Binding::Helper))
                });
                if !is_helper {
                    return None;
                }
                let helper = self.find_helper_ast_in(fn_name, view)?;
                let declared_as =
                    if helper.declared.is_empty() { fn_name } else { helper.declared };
                self.inline_helper_commands(
                    helper.view,
                    Some((fn_name, declared_as)),
                    helper.params,
                    helper.body_expr,
                    helper.body_stmts,
                    &call.arguments,
                )
            }
            _ => None,
        }
    }

    /// A `console.*` report whose arguments do nothing ([`is_inert`]),
    /// dropped from a typed handler rather than sending the handler to the
    /// script tier: the typed tier has no console, and the call changes
    /// nothing else. Every build drops it; a handler that runs as a script
    /// anyway keeps it.
    // TODO: keep these calls (in the script tier) in development builds once
    // `CompileOptions` can tell a development build from a production one.
    pub(super) fn is_droppable_console_call(&self, expr: &'a Expression<'a>) -> bool {
        let Expression::CallExpression(call) = expr.without_parentheses() else {
            return false;
        };
        let Some(mem) = call.callee.as_member_expression() else {
            return false;
        };
        let (Expression::Identifier(obj), Some(method)) =
            (mem.object().without_parentheses(), mem.static_property_name())
        else {
            return false;
        };
        obj.name == "console"
            && CONSOLE_METHODS.contains(&method)
            && !self.walk.handler_cel_locals.iter().any(|(local, _)| local == "console")
            && self.binding_named("console").is_none()
            && !self.is_callback_local("console", self.scope.view)
            && call.arguments.iter().all(|arg| arg.as_expression().is_some_and(is_inert))
    }
}
