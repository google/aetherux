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

//! Imperative statement-block, helper-inlining, promise-chain, and multi-command
//! lowering for event handlers.

use super::command_table::{self, Cmd};
use super::commands::{
    fetch_resource_command, handler_is_empty, set_state_command, HandlerUnit, TypedNames,
};
use super::fetch_errors::{command_is_async, FetchOkCheck};
use super::*;
use crate::expr::lower::{reordered_list, ACTION_ERROR_KEY, AUTH_ERROR_ROOT, ERROR_ROOT};
use layout_rust_proto::FetchResourceParams;
use oxc_ast_visit::{walk, Visit};
use oxc_syntax::scope::ScopeFlags;

/// A helper function found for inlining (`Lowerer::find_helper_ast`).
pub(super) struct HelperAst<'a> {
    /// The name it is declared under; empty for an anonymous default export.
    pub(super) declared: &'a str,
    pub(super) params: &'a oxc_ast::ast::FormalParameters<'a>,
    /// The returned expression of a single-`return` body.
    pub(super) body_expr: Option<&'a Expression<'a>>,
    pub(super) body_stmts: Option<&'a [Statement<'a>]>,
    /// Where the helper was defined, which is where its body is lowered.
    pub(super) view: View,
    /// The lexical scope of the function body (`Function.scope_id` or
    /// `ArrowFunctionExpression.scope_id`), used when inlining custom hooks.
    pub(super) scope_id: Option<oxc_syntax::scope::ScopeId>,
    /// The declaring statement's span, used to omit inlined custom hooks from
    /// `script_module`.
    pub(super) stmt_span: Option<Span>,
}

/// The parameters and body of the function `stmt` declares as `name`
/// (`function name() {}`, `const name = () => ...`, either exported), when
/// it declares that name -- and, given `symbol`, only when the declaration
/// binds that symbol.
fn helper_parts_declaring<'a>(
    stmt: &'a Statement<'a>,
    name: &str,
    symbol: Option<SymbolId>,
) -> Option<(
    &'a str,
    &'a oxc_ast::ast::FormalParameters<'a>,
    Option<&'a Expression<'a>>,
    Option<&'a [Statement<'a>]>,
    Option<oxc_syntax::scope::ScopeId>,
    Option<Span>,
)> {
    let stmt_span = Some(stmt.span());
    let is_it = |id: &BindingIdentifier<'_>| {
        id.name == name && symbol.map_or(true, |s| id.symbol_id.get() == Some(s))
    };
    let from_function = |func: &'a Function<'a>| {
        let id = func.id.as_ref().filter(|id| is_it(id))?;
        let (params, body_expr, body_stmts) = Lowerer::func_to_helper_parts(func);
        Some((id.name.as_str(), params, body_expr, body_stmts, func.scope_id.get(), stmt_span))
    };
    let vars = match stmt {
        Statement::ExportDefaultDeclaration(exp) => match &exp.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                if let Some(res) = from_function(func) {
                    return Some(res);
                }
                if func.id.is_none() && symbol.is_none() && name == "default" {
                    let (params, body_expr, body_stmts) = Lowerer::func_to_helper_parts(func);
                    return Some((
                        "",
                        params,
                        body_expr,
                        body_stmts,
                        func.scope_id.get(),
                        stmt_span,
                    ));
                }
                return None;
            }
            _ => return None,
        },
        Statement::ExportDeclaration(exp) => match &exp.declaration {
            Declaration::FunctionDeclaration(func) => return from_function(func),
            Declaration::VariableDeclaration(vd) => vd.as_ref(),
            _ => return None,
        },
        Statement::FunctionDeclaration(func) => return from_function(func),
        Statement::VariableDeclaration(vd) => vd.as_ref(),
        _ => return None,
    };
    let decl = vars
        .declarations
        .iter()
        .find(|decl| matches!(&decl.id, BindingPattern::BindingIdentifier(id) if is_it(id)))?;
    let BindingPattern::BindingIdentifier(id) = &decl.id else {
        return None;
    };
    let (callable, _) = modules::unwrap_callable_expr(decl.init.as_ref()?);
    match callable {
        Expression::ArrowFunctionExpression(arrow) => Some((
            id.name.as_str(),
            arrow.params.as_ref(),
            arrow.body.as_expression(),
            Some(arrow_statements(arrow)),
            arrow.scope_id.get(),
            stmt_span,
        )),
        Expression::FunctionExpression(func) => {
            let (params, body_expr, body_stmts) = Lowerer::func_to_helper_parts(func);
            Some((id.name.as_str(), params, body_expr, body_stmts, func.scope_id.get(), stmt_span))
        }
        _ => None,
    }
}

impl<'a> Lowerer<'a> {
    /// Whether the handler `expr` on `trigger` does nothing the runtime does
    /// not do anyway, so it is omitted: an empty handler, or one that only
    /// calls its event's `preventDefault()` where the web runtime prevents
    /// the default itself -- `onDragOver` / `onDragEnter` of a drop target
    /// (`gestures.ts`) and `onSubmit` of a form without a native `action`
    /// (`forms.ts`). Anywhere else the call is the handler's whole effect (a
    /// link not followed, a form not posted), and `stopPropagation()` keeps
    /// the event from the ancestors' handlers.
    /// Whether a branch of a conditional or logical handler expression
    /// (`cond ? handler : undefined`, `cond && handler`) deliberately does
    /// nothing: `undefined`, `null`, `void 0`, `false`, or an empty function
    /// (`() => {}`).
    fn is_absent_or_empty_handler_branch(&self, expr: &'a Expression<'a>) -> bool {
        if commands::is_undefined_or_null(expr) || handler_is_empty(expr) {
            return true;
        }
        match expr.without_parentheses() {
            Expression::BooleanLiteral(b) => !b.value,
            Expression::ArrowFunctionExpression(arrow) => {
                arrow.body.as_expression().is_some_and(commands::is_undefined_or_null)
            }
            _ => false,
        }
    }

    /// The truth value of `test` when decided at compile time (via static
    /// binding truthiness or CEL constant folding, e.g. `item.id === 'alex'`
    /// in an unrolled `.map(...)`).
    fn static_or_folded_truthiness(&self, test: &'a Expression<'a>) -> Option<bool> {
        self.static_truthiness(test).or_else(|| {
            self.try_to_proto_cel(test)
                .ok()
                .and_then(|c| crate::expr::const_fold::const_truthiness(&c))
        })
    }

    pub(super) fn handler_is_moot(&self, expr: &'a Expression<'a>, trigger: &str) -> bool {
        if self.is_absent_or_empty_handler_branch(expr) {
            return true;
        }
        match expr.without_parentheses() {
            Expression::ConditionalExpression(cond) => {
                if let Some(truthy) = self.static_or_folded_truthiness(&cond.test) {
                    let chosen = if truthy { &cond.consequent } else { &cond.alternate };
                    return self.handler_is_moot(chosen, trigger);
                }
                if self.handler_is_moot(&cond.consequent, trigger)
                    && self.handler_is_moot(&cond.alternate, trigger)
                {
                    return true;
                }
            }
            Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                if let Some(truthy) = self.static_or_folded_truthiness(&log.left) {
                    return !truthy || self.handler_is_moot(&log.right, trigger);
                }
                if self.handler_is_moot(&log.right, trigger) {
                    return true;
                }
            }
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(body_expr) = arrow.body.as_expression() {
                    if self.handler_is_moot(body_expr, trigger) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        let runtime_prevents = matches!(trigger, "onDragOver" | "onDragEnter")
            || (trigger == "onSubmit" && !self.walk.form_has_native_action);
        if !runtime_prevents {
            return false;
        }
        match expr.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(body_expr) = arrow.body.as_expression() {
                    self.is_event_call(body_expr, &["preventDefault"])
                } else {
                    arrow_statements(arrow).iter().all(|s| self.only_prevents_default(s))
                }
            }
            Expression::FunctionExpression(func) => func
                .body
                .as_ref()
                .is_some_and(|b| b.statements.iter().all(|s| self.only_prevents_default(s))),
            _ => false,
        }
    }

    fn only_prevents_default(&self, stmt: &'a Statement<'a>) -> bool {
        match stmt {
            Statement::EmptyStatement(_) => true,
            Statement::BlockStatement(b) => b.body.iter().all(|s| self.only_prevents_default(s)),
            Statement::ExpressionStatement(es) => {
                self.is_event_call(&es.expression, &["preventDefault"])
            }
            _ => false,
        }
    }

    /// `e.preventDefault()` / `e.stopPropagation()` on the handler's event,
    /// which a typed handler drops as a base-tier no-op.
    pub(super) fn is_noop_event_call(&self, expr: &'a Expression<'a>) -> bool {
        self.is_event_call(expr, &["preventDefault", "stopPropagation"])
    }

    /// A call of one of `methods` on the handler's event.
    fn is_event_call(&self, expr: &'a Expression<'a>, methods: &[&str]) -> bool {
        let unwrapped = expr.without_parentheses();
        let call = match unwrapped {
            Expression::CallExpression(c) => Some(c.as_ref()),
            Expression::ChainExpression(ch) => match &ch.expression {
                ChainElement::CallExpression(c) => Some(c.as_ref()),
                _ => None,
            },
            _ => None,
        };
        let Some(c) = call else {
            return false;
        };
        let path = self.get_callee_path(&c.callee);
        path.len() == 2 && self.is_handler_event(path[0]) && methods.contains(&path[1])
    }

    /// The typed commands of a handler, or none when any part of it has no
    /// typed form (the lowering is all-or-nothing per handler).
    ///
    /// Once lowered, the commands' state reads are checked against the
    /// writes before them ([`snapshot::stale_command_reads`]). React reads
    /// every state value of a handler as the render had it, while the
    /// commands run in order against the live store, so a key read after a
    /// command wrote it is copied into its scratch key up front and the
    /// handler lowered again reading the copy
    /// ([`Self::typed_commands_reading_snapshots`]). A handler whose reads
    /// still diverge, or cannot be told apart, has no typed form.
    pub(super) fn jsx_expr_to_typed_commands(&mut self, expr: &'a Expression<'a>) -> Vec<Command> {
        let saved_inlined = self.audit.inlined_helpers.clone();
        let cmds = self.typed_commands_of_handler(expr);
        if cmds.is_empty() {
            self.audit.inlined_helpers = saved_inlined;
            return cmds;
        }
        let mut out = match snapshot::stale_command_reads(&cmds, &[], &self.state.derived_bindings)
        {
            snapshot::CommandReads::Fresh => cmds,
            snapshot::CommandReads::Ambiguous => Vec::new(),
            snapshot::CommandReads::Stale(keys) => {
                self.typed_commands_reading_snapshots(expr, keys)
            }
        };
        if out.is_empty() {
            self.audit.inlined_helpers = saved_inlined;
        } else {
            self.finish_entity_commands(&mut out, expr.span());
        }
        out
    }

    /// The typed commands of a handler before the stale-read check: an
    /// `onKeyDown` handler through [`Self::enter_guarded_commands`], any
    /// other through [`Self::typed_commands_of`].
    fn typed_commands_of_handler(&mut self, expr: &'a Expression<'a>) -> Vec<Command> {
        let saved_in_cmd = self.walk.in_command_lowering;
        self.walk.in_command_lowering = true;
        let cmds = if self.walk.enter_key_trigger {
            self.enter_guarded_commands(expr)
        } else {
            self.typed_commands_of(expr)
        };
        self.walk.in_command_lowering = saved_in_cmd;
        cmds
    }

    /// Lowers the handler `expr` again with reads of `keys` resolving to
    /// their render snapshots (the scratch keys of [`snapshot::snapshot_key`],
    /// through the [`Resolve`] impl's `walk.snapshots`), behind a `SetState`
    /// per key copying it before anything runs. What still names one of
    /// `keys` after that is a read the lowering made live on purpose -- an
    /// updater's parameter, a predicated write keeping its value -- so only
    /// other keys are checked again. The first lowering's diagnostics stand;
    /// the second's are the same and are dropped. Empty when a key is
    /// already snapshotted by an enclosing handler, when the second lowering
    /// fails, or when a read still diverges (a key the snapshot does not
    /// cover, a toggle after a write).
    fn typed_commands_reading_snapshots(
        &mut self,
        expr: &'a Expression<'a>,
        keys: Vec<String>,
    ) -> Vec<Command> {
        if keys.iter().any(|key| self.is_snapshotted(key)) {
            return Vec::new();
        }
        let diagnostics = self.sink.clone();
        let base = self.walk.snapshots.len();
        for key in &keys {
            self.walk.snapshots.push((key.clone(), snapshot::snapshot_key(key)));
        }
        let lowered = self.typed_commands_of_handler(expr);
        self.walk.snapshots.truncate(base);
        *self.sink = diagnostics;
        if lowered.is_empty() {
            return Vec::new();
        }
        // A key whose stale reads were all live on purpose (a pair of
        // updaters) has no scratch read, and needs no copy.
        let mut cmds = Vec::new();
        for key in &keys {
            let scratch = snapshot::snapshot_key(key);
            if !snapshot::commands_mention(&lowered, &scratch) {
                continue;
            }
            let mut current = ProtoExpr::new();
            current.ident_expr_mut().set_name(key.as_str());
            let mut sp = SetStateParams::new();
            sp.set_key(scratch);
            sp.set_value_expr(current);
            cmds.push(set_state_command(sp));
        }
        cmds.extend(lowered);
        match snapshot::stale_command_reads(&cmds, &keys, &self.state.derived_bindings) {
            snapshot::CommandReads::Fresh => cmds,
            _ => Vec::new(),
        }
    }

    /// An `onKeyDown` handler with typed commands is bound to the Enter key
    /// on every platform (`ae-enter` on the web, the IME action on mobile),
    /// so it lowers only when it is exactly that already: its whole body is
    /// `if (e.key === 'Enter') { ... }` or `e.key === 'Enter' && ...`, and
    /// the guard is dropped. Work done on every key, another key, or an
    /// `else` has no typed form; a handler bound by name is checked through
    /// its binding.
    fn enter_guarded_commands(&mut self, expr: &'a Expression<'a>) -> Vec<Command> {
        let guarded = match expr.without_parentheses() {
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if !matches!(self.binding_named(name), Some(Binding::BodyConst)) {
                    return Vec::new();
                }
                let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                    self.bound(name)
                else {
                    return Vec::new();
                };
                return self.within_view(view, |this| this.enter_guarded_commands(bound_expr));
            }
            Expression::ArrowFunctionExpression(arrow) => match arrow.body.as_expression() {
                Some(body) => enter_guard_of_expression(body),
                None => enter_guard_of_statements(arrow_statements(arrow)),
            },
            Expression::FunctionExpression(func) => {
                func.body.as_ref().and_then(|body| enter_guard_of_statements(&body.statements))
            }
            _ => None,
        };
        let Some((test, guarded)) = guarded else {
            return Vec::new();
        };
        if !self.try_to_proto_cel(test).is_ok_and(|cond| Self::is_enter_key_guard(&cond)) {
            return Vec::new();
        }
        self.walk.enter_key_trigger = false;
        let mut cmds = Vec::new();
        let lowered = match guarded {
            EnterGuarded::Statement(Statement::BlockStatement(block)) => {
                self.statements_to_commands(&block.body, &mut cmds)
            }
            EnterGuarded::Statement(stmt) => {
                self.statements_to_commands(std::slice::from_ref(stmt), &mut cmds)
            }
            EnterGuarded::Expression(e) => match self.try_parse_typed_commands(e) {
                Some(parsed) => {
                    cmds.extend(parsed);
                    true
                }
                None => false,
            },
        };
        self.walk.enter_key_trigger = true;
        if lowered {
            cmds
        } else {
            Vec::new()
        }
    }

    /// [`Self::jsx_expr_to_typed_commands`] without the stale-read check.
    fn typed_commands_of(&mut self, expr: &'a Expression<'a>) -> Vec<Command> {
        // A dropped `console.*` report reads nothing the commands do.
        let units = super::commands::handler_units(expr).map(|units| {
            units
                .into_iter()
                .filter(|unit| !self.is_droppable_console_call(unit.expression()))
                .collect::<Vec<_>>()
        });
        if let Some(units) = units.filter(|units| units.len() > 1) {
            let names = TypedNames(self);
            let exprs: Vec<&Expression<'a>> = units.iter().map(HandlerUnit::expression).collect();
            let keys: Vec<String> = snapshot::stale_read_keys_in(&names, &exprs)
                .into_iter()
                .filter(|key| !self.walk.snapshots.iter().any(|(written, _)| written == key))
                .collect();
            if !keys.is_empty() {
                return self.typed_commands_snapshotted(&units, keys);
            }
        }
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(expr) = arrow.body.as_expression() {
                    let unwrapped_body = expr.without_parentheses();
                    if let Expression::SequenceExpression(seq) = unwrapped_body {
                        let mut cmds = Vec::new();
                        let tail = self.walk.handler_tail;
                        let last = seq.expressions.len().saturating_sub(1);
                        for (idx, e) in seq.expressions.iter().enumerate() {
                            self.walk.handler_tail = tail && idx == last;
                            let parsed = self.try_parse_typed_commands(e);
                            self.walk.handler_tail = tail;
                            if let Some(parsed) = parsed {
                                cmds.extend(parsed);
                            } else {
                                return Vec::new();
                            }
                        }
                        cmds
                    } else {
                        self.try_parse_typed_commands(expr).unwrap_or_default()
                    }
                } else {
                    let mut cmds = Vec::new();
                    if self.statements_to_commands(arrow_statements(arrow), &mut cmds) {
                        cmds
                    } else {
                        Vec::new()
                    }
                }
            }
            Expression::FunctionExpression(func) => {
                let mut cmds = Vec::new();
                if let Some(body) = &func.body {
                    if !self.statements_to_commands(&body.statements, &mut cmds) {
                        return Vec::new();
                    }
                }
                cmds
            }
            Expression::CallExpression(_) => {
                self.try_parse_typed_commands(unwrapped).unwrap_or_default()
            }
            Expression::Identifier(ident) => {
                if let Some(Binding::CameraPermissionRequest { target_state_key }) =
                    self.binding_named(ident.name.as_str())
                {
                    vec![Self::camera_permission_request_command(target_state_key.as_deref())]
                } else {
                    self.open_change_bare_setter_commands(ident.name.as_str())
                        .or_else(|| self.body_const_ident_commands(ident.name.as_str()))
                        .or_else(|| self.helper_ident_commands(ident.name.as_str(), &[]))
                        .unwrap_or_default()
                }
            }
            Expression::StaticMemberExpression(mem) => self
                .member_helper_commands(mem, &[])
                .or_else(|| self.try_parse_typed_commands(unwrapped))
                .unwrap_or_default(),
            Expression::ConditionalExpression(cond)
                if !Self::is_feature_detection_condition(&cond.test) =>
            {
                if let Some(truthy) = self.static_or_folded_truthiness(&cond.test) {
                    let chosen = if truthy { &cond.consequent } else { &cond.alternate };
                    if self.is_absent_or_empty_handler_branch(chosen) {
                        return Vec::new();
                    }
                    return self.typed_commands_of(chosen);
                }
                let Ok(cond_cel) = self.try_to_proto_cel(&cond.test) else {
                    return Vec::new();
                };
                let then_cmds = if self.is_absent_or_empty_handler_branch(&cond.consequent) {
                    Vec::new()
                } else {
                    let cmds = self.typed_commands_of(&cond.consequent);
                    if cmds.is_empty() {
                        return Vec::new();
                    }
                    cmds
                };
                let else_cmds = if self.is_absent_or_empty_handler_branch(&cond.alternate) {
                    Vec::new()
                } else {
                    let cmds = self.typed_commands_of(&cond.alternate);
                    if cmds.is_empty() {
                        return Vec::new();
                    }
                    cmds
                };
                if then_cmds.is_empty() && else_cmds.is_empty() {
                    return Vec::new();
                }
                Self::predicate_commands(&cond_cel, then_cmds, else_cmds).unwrap_or_default()
            }
            Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                if let Some(truthy) = self.static_or_folded_truthiness(&log.left) {
                    if !truthy || self.is_absent_or_empty_handler_branch(&log.right) {
                        return Vec::new();
                    }
                    return self.typed_commands_of(&log.right);
                }
                let Ok(cond_cel) = self.try_to_proto_cel(&log.left) else {
                    return Vec::new();
                };
                let then_cmds = self.typed_commands_of(&log.right);
                if then_cmds.is_empty() {
                    return Vec::new();
                }
                Self::predicate_commands(&cond_cel, then_cmds, Vec::new()).unwrap_or_default()
            }
            _ => self.try_parse_typed_commands(unwrapped).unwrap_or_default(),
        }
    }

    fn body_const_ident_commands(&mut self, name: &str) -> Option<Vec<Command>> {
        if !matches!(self.binding_named(name), Some(Binding::BodyConst)) {
            return None;
        }
        let Bound { value: BoundValue::Expression(bound_expr), view } = self.bound(name)? else {
            return None;
        };
        let cmds = self.within_view(view, |this| this.jsx_expr_to_typed_commands(bound_expr));
        (!cmds.is_empty()).then_some(cmds)
    }

    pub(super) fn func_to_helper_parts(
        func: &'a Function<'a>,
    ) -> (
        &'a oxc_ast::ast::FormalParameters<'a>,
        Option<&'a Expression<'a>>,
        Option<&'a [Statement<'a>]>,
    ) {
        let stmts = func.body.as_ref().map(|b| b.statements.as_slice());
        let body_expr = match stmts {
            Some([Statement::ReturnStatement(ret)]) => ret.argument.as_ref(),
            _ => None,
        };
        (func.params.as_ref(), body_expr, stmts)
    }

    /// The helper `name` resolves to from the current view, with the view
    /// its body must be lowered in -- where it was *defined*, not where it
    /// is called:
    ///
    /// * an import: the defining module's top level;
    /// * a declaration at the module's top level: that top level, which sees no component's locals,
    ///   state or props (in JS such a name is free there);
    /// * a helper declared in a component body (hoisted into `helpers.statements`): that body, with
    ///   the frame of its instance that is in sight of the current view -- for a helper passed down
    ///   through a prop that is the defining component's, not the child's.
    ///
    /// The declaration is found by the symbol `name` resolves to, so a
    /// component's helper is never confused with a same-named helper of
    /// another component or of the module.
    pub(super) fn find_helper_ast(&self, name: &str) -> Option<HelperAst<'a>> {
        self.find_helper_ast_in(name, self.scope.view)
    }

    pub(super) fn find_helper_ast_in(&self, name: &str, view: View) -> Option<HelperAst<'a>> {
        let view_mod = self.body_module(view.body);
        let root_view = |module: ModuleId| View {
            frame: None,
            body: Some(self.graph.modules[module.index()].root_body),
        };
        let declaration = self.declaration_named(name, view.body);
        if let Some((module, symbol, body)) = declaration {
            let scoping = &self.graph.modules[module.index()].scoping;
            if module == view_mod && scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
                // A component-body helper: only the statement declaring this
                // very symbol will do.
                return self.helpers.statements.iter().rev().find_map(|&(mod_id, stmt)| {
                    if mod_id != module {
                        return None;
                    }
                    let (declared, params, body_expr, body_stmts, scope_id, stmt_span) =
                        helper_parts_declaring(stmt, name, Some(symbol))?;
                    Some(HelperAst {
                        declared,
                        params,
                        body_expr,
                        body_stmts,
                        view: self.defining_view(view, body),
                        scope_id,
                        stmt_span,
                    })
                });
            }
            if self.graph.modules[module.index()].import_targets.contains_key(&symbol) {
                let (home_mod, target_sym) = self.canonical_symbol((module, symbol));
                if home_mod != module || target_sym != symbol {
                    let home_table = &self.graph.modules[home_mod.index()];
                    let target_name = home_table.scoping.symbol_name(target_sym);
                    let home_view = root_view(home_mod);
                    if let Some(found) = home_table.program.body.iter().find_map(|stmt| {
                        let (declared, params, body_expr, body_stmts, scope_id, stmt_span) =
                            helper_parts_declaring(stmt, target_name, Some(target_sym))?;
                        Some(HelperAst {
                            declared,
                            params,
                            body_expr,
                            body_stmts,
                            view: home_view,
                            scope_id,
                            stmt_span,
                        })
                    }) {
                        return Some(found);
                    }
                }
            }
        }
        let mod_table = &self.graph.modules[view_mod.index()];
        if let Some(ImportedName {
            kind: ImportKind::Component { func, module: home_mod }, ..
        }) = mod_table.imports.get(name)
        {
            let declared = func.id.as_ref().map_or("", |id| id.name.as_str());
            let (params, body_expr, body_stmts) = Self::func_to_helper_parts(func);
            let home_table = &self.graph.modules[home_mod.index()];
            let stmt_span = home_table
                .program
                .body
                .iter()
                .find_map(|stmt| {
                    helper_parts_declaring(
                        stmt,
                        if declared.is_empty() { "default" } else { declared },
                        None,
                    )
                    .and_then(|(_, _, _, _, _, s)| s)
                })
                .or(Some(func.span));
            return Some(HelperAst {
                declared,
                params,
                body_expr,
                body_stmts,
                view: root_view(*home_mod),
                scope_id: func.scope_id.get(),
                stmt_span,
            });
        }
        let view = root_view(view_mod);
        mod_table.program.body.iter().find_map(|stmt| {
            let (declared, params, body_expr, body_stmts, scope_id, stmt_span) =
                helper_parts_declaring(stmt, name, None)?;
            Some(HelperAst { declared, params, body_expr, body_stmts, view, scope_id, stmt_span })
        })
    }

    /// The view a helper declared in `body` is lowered in, seen from
    /// `from`: the innermost frame in sight of `from` that belongs to
    /// `body` (its instance's constants and props), or none when no frame
    /// of it is open.
    pub(super) fn defining_view(&self, from: View, body: BodyId) -> View {
        let mut idx = from.frame.map_or(0, |frame| frame.index() + 1);
        while idx > 0 {
            idx -= 1;
            if self.scope.frames[idx].body() == Some(body) {
                return View { frame: Some(FrameId::new(idx)), body: Some(body) };
            }
        }
        View { frame: None, body: Some(body) }
    }

    pub(super) fn member_helper_commands(
        &mut self,
        mem: &'a StaticMemberExpression<'a>,
        args: &'a [Argument<'a>],
    ) -> Option<Vec<Command>> {
        let prop = mem.property.name.as_str();
        if let Some(ns_mod) = self.resolve_expr_namespace(&mem.object, self.scope.view.body) {
            let &(func, home_mod) =
                self.graph.modules[ns_mod.index()].exported_callables.get(prop)?;
            if let Some(sym) = declared_symbol(func) {
                if matches!(
                    self.graph.modules[home_mod.index()].symbols.get(sym),
                    Some(Binding::Component { .. } | Binding::ComponentExpr)
                ) {
                    return None;
                }
            }
            let declared_name = func.id.as_ref().map_or(prop, |id| id.name.as_str());
            let (params, body_expr, body_stmts) = Self::func_to_helper_parts(func);
            let home =
                View { frame: None, body: Some(self.graph.modules[home_mod.index()].root_body) };
            return self.inline_helper_commands(
                home,
                Some((declared_name, declared_name)),
                params,
                body_expr,
                body_stmts,
                args,
            );
        }
        let (prop_expr, prop_view) = self.lookup_static_object_prop_in(
            &mem.object,
            prop,
            self.scope.view,
            STATIC_LOOKUP_DEPTH,
        )?;
        if let Expression::Identifier(fn_id) = prop_expr.without_parentheses() {
            // Resolved where the object literal was written, which for an
            // object passed down through a prop is the parent's body.
            let fn_name = fn_id.name.as_str();
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(fn_name, prop_view)
            {
                let (callable, _) = modules::unwrap_callable_expr(bound_expr);
                let parts = match callable {
                    Expression::ArrowFunctionExpression(arrow) => Some((
                        arrow.params.as_ref(),
                        arrow.body.as_expression(),
                        Some(arrow_statements(arrow)),
                    )),
                    Expression::FunctionExpression(func) => Some(Self::func_to_helper_parts(func)),
                    _ => None,
                };
                if let Some((params, body_expr, body_stmts)) = parts {
                    return self.inline_helper_commands(
                        bound_view, None, params, body_expr, body_stmts, args,
                    );
                }
            }
            let helper = self.within_view(prop_view, |this| this.find_helper_ast(fn_name))?;
            return self.inline_helper_commands(
                helper.view,
                Some((fn_name, helper.declared)),
                helper.params,
                helper.body_expr,
                helper.body_stmts,
                args,
            );
        }
        let (callable, _) = modules::unwrap_callable_expr(prop_expr);
        let (params, body_expr, body_stmts) = match callable {
            Expression::ArrowFunctionExpression(arrow) => {
                (arrow.params.as_ref(), arrow.body.as_expression(), Some(arrow_statements(arrow)))
            }
            Expression::FunctionExpression(func) => Self::func_to_helper_parts(func),
            _ => return None,
        };
        // An object-literal member is no helper declaration: no name to
        // guard recursion by or to record as inlined. Its body is lowered
        // where the literal was written.
        self.inline_helper_commands(prop_view, None, params, body_expr, body_stmts, args)
    }

    /// Inlines a component-local or module-level helper function call (or bare
    /// identifier reference) into typed commands by binding its parameters in
    /// `walk.handler_cel_locals` (and `walk.handler_event` when an argument is
    /// the current event identifier) and lowering its body.
    ///
    /// The body sees its parameters and what is in scope where it was
    /// defined, and nothing else of the caller's: the arguments are lowered
    /// in the caller's scope first, then the body in the helper's defining
    /// view ([`Self::find_helper_ast`]) with the caller's locals and event
    /// bindings set aside, so a caller's `const` or event parameter of the
    /// same name as a free name in the helper does not leak into it. A
    /// parameter default is lowered with the earlier parameters bound. A
    /// bare reference (`onSubmit={handleSubmit}`) binds the helper's one
    /// parameter to what the trigger hands it.
    pub(super) fn helper_ident_commands(
        &mut self,
        name: &str,
        args: &'a [Argument<'a>],
    ) -> Option<Vec<Command>> {
        if !matches!(self.binding_named(name), Some(Binding::Helper)) {
            return None;
        }
        let helper = self.find_helper_ast(name)?;
        let declared_as = if helper.declared.is_empty() { name } else { helper.declared };
        self.inline_helper_commands(
            helper.view,
            Some((name, declared_as)),
            helper.params,
            helper.body_expr,
            helper.body_stmts,
            args,
        )
    }

    /// Inlines the helper whose parameters and body are given, lowering the
    /// body in `home`, the view it was defined in. `helper` is how the call
    /// spelled it and how it is declared; `None` for an object-literal
    /// member.
    pub(super) fn inline_helper_commands(
        &mut self,
        home: View,
        helper: Option<(&str, &str)>,
        params: &'a oxc_ast::ast::FormalParameters<'a>,
        body_expr: Option<&'a Expression<'a>>,
        body_stmts: Option<&'a [Statement<'a>]>,
        args: &'a [Argument<'a>],
    ) -> Option<Vec<Command>> {
        let home_mod = self.body_module(home.body);
        // `<module>:<declared name>`, or the member's position for an
        // object-literal member, so two members of one name do not collide.
        let guard_key = match helper {
            Some((_, declared_as)) => format!("{}:{declared_as}", home_mod.index()),
            None => format!("{}:@{}", home_mod.index(), params.span.start),
        };
        if self.walk.inlining_helpers.contains(&guard_key) {
            return None;
        }
        if params.rest.is_some() || args.len() > params.items.len() {
            return None;
        }
        // Lower the arguments where they were written.
        enum Arg<'a> {
            Value(ProtoExpr),
            Event,
            Default(&'a Expression<'a>),
        }
        let mut lowered_args = Vec::with_capacity(params.items.len());
        let mut event: Option<Vec<(&'a str, String)>> = None;
        for (idx, param) in params.items.iter().enumerate() {
            let BindingPattern::BindingIdentifier(id) = &param.pattern else {
                return None;
            };
            match args.get(idx) {
                Some(arg) => {
                    let arg_expr = arg.as_expression()?;
                    if matches!(arg_expr.without_parentheses(),
                        Expression::Identifier(arg_id) if self.is_handler_event(arg_id.name.as_str()))
                    {
                        event = Some(vec![(id.name.as_str(), "$event".to_string())]);
                        lowered_args.push((id.name.as_str(), Arg::Event));
                    } else {
                        let cel = self.try_to_proto_cel_or_parse_int(arg_expr)?;
                        lowered_args.push((id.name.as_str(), Arg::Value(cel)));
                    }
                }
                None if args.is_empty() && idx == 0 && params.items.len() == 1 => {
                    // A bare reference: the one parameter is what the
                    // trigger hands the handler.
                    let root = self.walk.event_root;
                    event = Some(handler_event_params(params, root));
                    lowered_args.push((id.name.as_str(), Arg::Event));
                }
                None => {
                    let default = param.initializer.as_deref()?;
                    lowered_args.push((id.name.as_str(), Arg::Default(default)));
                }
            }
        }
        // Then lower the body with only the parameters bound.
        let outer_locals = std::mem::take(&mut self.walk.handler_cel_locals);
        let outer_event = std::mem::replace(&mut self.walk.handler_event, event);
        self.walk.inlining_helpers.push(guard_key);
        let prev_mod = self.enter_module(home_mod);
        let prev_view = std::mem::replace(&mut self.scope.view, home);
        let mut bound = true;
        for (param, arg) in lowered_args {
            match arg {
                Arg::Value(cel) => self.walk.handler_cel_locals.push((param.to_string(), cel)),
                Arg::Event => {}
                Arg::Default(default) => match self.try_to_proto_cel(default) {
                    Ok(cel) => self.walk.handler_cel_locals.push((param.to_string(), cel)),
                    Err(_) => {
                        bound = false;
                        break;
                    }
                },
            }
        }
        let cmds = if !bound {
            Vec::new()
        } else if let Some(expr) = body_expr {
            self.try_parse_typed_commands(expr).unwrap_or_default()
        } else if let Some(stmts) = body_stmts {
            let mut out = Vec::new();
            if self.statements_to_commands(stmts, &mut out) {
                out
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        self.scope.view = prev_view;
        self.enter_module(prev_mod);
        self.walk.inlining_helpers.pop();
        self.walk.handler_event = outer_event;
        self.walk.handler_cel_locals = outer_locals;
        if !cmds.is_empty() {
            if let Some((called_as, declared_as)) = helper {
                self.note_helper_inlined(called_as, declared_as, home.body);
            }
            Some(cmds)
        } else {
            None
        }
    }

    /// Lowers a function body's statements into typed `Command`s, supporting
    /// local `const` bindings (symbolic substitution, or scratch state keys
    /// when a later callback could read them after they change), mutable
    /// array splice-reorder idioms, early-return guards (`if (cond) return;`)
    /// at the top level of the body, and conditional branches
    /// (`if (cond) { ... } else { ... }`) of state writes.
    pub(super) fn statements_to_commands(
        &mut self,
        stmts: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
    ) -> bool {
        self.scoped_statements_to_commands(stmts, cmds, true)
    }

    /// [`Self::statements_to_commands`] for a block of the body (`top` false)
    /// or the body itself, with the block's `const`s scoped to it. A return
    /// guard inside a nested block would also skip the statements after the
    /// block, so only a top-level one lowers.
    pub(super) fn scoped_statements_to_commands(
        &mut self,
        stmts: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
        top: bool,
    ) -> bool {
        let mut returned = None;
        self.scoped_statements_to_commands_with_return(stmts, cmds, top, &mut returned)
    }

    pub(super) fn scoped_statements_to_commands_with_return(
        &mut self,
        stmts: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
        top: bool,
        returned: &mut Option<ProtoExpr>,
    ) -> bool {
        let base_locals = self.walk.handler_cel_locals.len();
        let list_tail = self.walk.handler_tail;
        let ok = self.statements_to_commands_inner(stmts, cmds, top, returned);
        self.walk.handler_tail = list_tail;
        self.walk.handler_cel_locals.truncate(base_locals);
        ok
    }

    /// The statements of one list (see [`Self::statements_to_commands`]).
    /// `walk.handler_tail` is the list's on entry; each statement sees its
    /// own (the list's, and nothing but empty statements after it), and a
    /// remainder lowered on its own sees the list's again.
    pub(super) fn statements_to_commands_inner(
        &mut self,
        stmts: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
        top: bool,
        returned: &mut Option<ProtoExpr>,
    ) -> bool {
        if stmts.iter().any(|s| matches!(s, Statement::FunctionDeclaration(_))) {
            return false;
        }
        let list_tail = self.walk.handler_tail;
        let mut i = 0;
        while i < stmts.len() {
            self.walk.handler_tail = list_tail
                && stmts[i + 1..].iter().all(|s| matches!(s, Statement::EmptyStatement(_)));
            if i + 3 <= stmts.len() {
                if let Some((next_name, reordered_cel)) =
                    self.try_match_splice_reorder(&stmts[i..i + 3])
                {
                    let deferred_reads = stmts_have_nested_function(&stmts[i + 3..]);
                    self.bind_local(next_name, reordered_cel, deferred_reads, cmds);
                    i += 3;
                    continue;
                }
            }
            let stmt = &stmts[i];
            // What runs after an `await` or a `confirm()` is the waited-on
            // command's continuation: the rest of the list goes with it.
            if let Some(waited) = self.waited_statement(stmt) {
                self.walk.handler_tail = list_tail;
                return self.lower_continuation(waited, stmts, i, top, cmds);
            }
            match stmt {
                Statement::EmptyStatement(_) => {
                    i += 1;
                }
                Statement::ReturnStatement(ret) => {
                    if self.walk.in_loop_body > 0 {
                        return false;
                    }
                    if let Some(arg) = &ret.argument {
                        let Some((ref param_opt, ref target_key)) = self.walk.updater_return_target
                        else {
                            return false;
                        };
                        let is_noop_identity = matches!(
                            arg.without_parentheses(),
                            Expression::Identifier(id)
                                if param_opt.as_deref() == Some(id.name.as_str())
                        );
                        if !is_noop_identity {
                            let target_key = target_key.clone();
                            let param_str = param_opt.clone();
                            let Ok(val_cel) = self.try_to_proto_cel_updater(
                                arg,
                                param_str.as_deref(),
                                &target_key,
                            ) else {
                                return false;
                            };
                            let mut sp = SetStateParams::new();
                            sp.set_key(&target_key);
                            sp.set_value_expr(self.wrap_repeater_state_write(&target_key, val_cel));
                            cmds.push(set_state_command(sp));
                        }
                        *returned = Some(Self::cel_bool(true));
                        break;
                    }
                    if self.walk.updater_return_target.is_some() {
                        return false;
                    }
                    *returned = Some(Self::cel_bool(true));
                    break;
                }
                Statement::BreakStatement(brk) => {
                    if self.walk.in_loop_body == 0 || brk.label.is_some() {
                        return false;
                    }
                    self.walk.loop_saw_break = true;
                    *returned = Some(Self::cel_bool(true));
                    break;
                }
                Statement::ContinueStatement(cont) => {
                    if self.walk.in_loop_body == 0 || cont.label.is_some() {
                        return false;
                    }
                    self.walk.loop_saw_continue = true;
                    *returned = Some(Self::cel_bool(true));
                    break;
                }
                Statement::VariableDeclaration(var_decl) => {
                    let deferred_reads = stmts_have_nested_function(&stmts[i + 1..])
                        || self.stmts_have_entity_mutation(&stmts[i + 1..]);
                    if var_decl.kind != VariableDeclarationKind::Const && deferred_reads {
                        return false;
                    }
                    for decl in &var_decl.declarations {
                        if !deferred_reads {
                            if let Some(init) = &decl.init {
                                if let Some(bindings) =
                                    self.try_lower_mutating_var_decl(&decl.id, init)
                                {
                                    for (bname, bval) in bindings {
                                        self.bind_local(bname, bval, false, cmds);
                                    }
                                    continue;
                                }
                            }
                        }
                        match &decl.id {
                            BindingPattern::BindingIdentifier(id) => {
                                let init_cel = match &decl.init {
                                    Some(init) => {
                                        if let Some(cel) = self.fetch_body_expr_for_init(init) {
                                            cel
                                        } else {
                                            let Ok(cel) = self.try_to_proto_cel(init) else {
                                                return false;
                                            };
                                            cel
                                        }
                                    }
                                    None if var_decl.kind != VariableDeclarationKind::Const => {
                                        Self::cel_null()
                                    }
                                    None => return false,
                                };
                                self.bind_local(
                                    id.name.to_string(),
                                    init_cel,
                                    deferred_reads,
                                    cmds,
                                );
                            }
                            BindingPattern::ArrayPattern(arr_pat) => {
                                if arr_pat.rest.is_some() || deferred_reads {
                                    return false;
                                }
                                let Some(init) = &decl.init else {
                                    return false;
                                };
                                let init_cel =
                                    if let Some(cel) = self.fetch_body_expr_for_init(init) {
                                        cel
                                    } else {
                                        let Ok(cel) = self.try_to_proto_cel(init) else {
                                            return false;
                                        };
                                        cel
                                    };
                                for (elem_idx, elem_pat) in arr_pat.elements.iter().enumerate() {
                                    let Some(pat) = elem_pat else {
                                        continue;
                                    };
                                    let BindingPattern::BindingIdentifier(elem_id) = pat else {
                                        return false;
                                    };
                                    let elem_cel = Self::cel_call(
                                        "_[_]",
                                        vec![init_cel.clone(), Self::cel_int(elem_idx as i64)],
                                    );
                                    self.bind_local(
                                        elem_id.name.to_string(),
                                        elem_cel,
                                        false,
                                        cmds,
                                    );
                                }
                            }
                            BindingPattern::ObjectPattern(obj_pat) => {
                                if !self.bind_object_pattern_locals(
                                    obj_pat,
                                    decl.init.as_ref(),
                                    deferred_reads,
                                    cmds,
                                ) {
                                    return false;
                                }
                            }
                            _ => return false,
                        }
                    }
                    i += 1;
                }
                Statement::IfStatement(if_stmt) => {
                    // A `confirm()` this continuation answers picks its branch
                    // (`lower/continuations.rs`).
                    if let Some(answer) = self.answered_confirm(&if_stmt.test) {
                        let taken = if answer {
                            Some(&if_stmt.consequent)
                        } else {
                            if_stmt.alternate.as_ref()
                        };
                        let Some(branch) = taken else {
                            i += 1;
                            continue;
                        };
                        match self
                            .primitive_then_rest(branch, stmts, i, list_tail, top, cmds, returned)
                        {
                            None => return false,
                            Some(true) => break,
                            Some(false) => i += 1,
                        }
                        continue;
                    }
                    let Ok(cond_cel) = self.try_to_proto_cel(&if_stmt.test) else {
                        return false;
                    };
                    let outer_locals = self.walk.handler_cel_locals.clone();
                    let mut then_cmds = Vec::new();
                    let mut then_ret = None;
                    if !self.statement_to_primitive_command_with_return(
                        &if_stmt.consequent,
                        &mut then_cmds,
                        &mut then_ret,
                    ) {
                        return false;
                    }
                    let mut then_locals =
                        std::mem::replace(&mut self.walk.handler_cel_locals, outer_locals.clone());
                    then_locals.truncate(outer_locals.len());

                    let mut else_cmds = Vec::new();
                    let mut else_ret = None;
                    if let Some(alt) = &if_stmt.alternate {
                        if !self.statement_to_primitive_command_with_return(
                            alt,
                            &mut else_cmds,
                            &mut else_ret,
                        ) {
                            return false;
                        }
                    }
                    let mut else_locals =
                        std::mem::replace(&mut self.walk.handler_cel_locals, outer_locals.clone());
                    else_locals.truncate(outer_locals.len());

                    if Self::is_const_bool_true(&then_ret) && else_ret.is_none() {
                        self.walk.handler_cel_locals = else_locals;
                        if i + 1 < stmts.len() {
                            let mut rem_ret = None;
                            self.walk.handler_tail = list_tail;
                            if !self.scoped_statements_to_commands_with_return(
                                &stmts[i + 1..],
                                &mut else_cmds,
                                top,
                                &mut rem_ret,
                            ) {
                                return false;
                            }
                            else_ret = rem_ret;
                        }
                        let post_else_locals = self.walk.handler_cel_locals.clone();
                        self.walk.handler_cel_locals = Self::merge_branch_locals(
                            &cond_cel,
                            &outer_locals,
                            &then_locals,
                            &post_else_locals,
                        );
                        let predicated = if then_cmds.is_empty() {
                            if else_cmds.is_empty() {
                                Some(Vec::new())
                            } else {
                                let not_cond = Self::cel_unary_not(cond_cel.clone());
                                Self::predicate_commands(&not_cond, else_cmds, Vec::new())
                            }
                        } else {
                            Self::predicate_commands(&cond_cel, then_cmds, else_cmds)
                        };
                        let Some(predicated) = predicated else {
                            return false;
                        };
                        *returned = Self::combine_branch_returns(&cond_cel, &then_ret, &else_ret);
                        Self::extend_coalescing_commands(cmds, predicated);
                        break;
                    }

                    if then_ret.is_none() && Self::is_const_bool_true(&else_ret) {
                        self.walk.handler_cel_locals = then_locals;
                        if i + 1 < stmts.len() {
                            let mut rem_ret = None;
                            self.walk.handler_tail = list_tail;
                            if !self.scoped_statements_to_commands_with_return(
                                &stmts[i + 1..],
                                &mut then_cmds,
                                top,
                                &mut rem_ret,
                            ) {
                                return false;
                            }
                            then_ret = rem_ret;
                        }
                        let post_then_locals = self.walk.handler_cel_locals.clone();
                        self.walk.handler_cel_locals = Self::merge_branch_locals(
                            &cond_cel,
                            &outer_locals,
                            &post_then_locals,
                            &else_locals,
                        );
                        let Some(predicated) =
                            Self::predicate_commands(&cond_cel, then_cmds, else_cmds)
                        else {
                            return false;
                        };
                        *returned = Self::combine_branch_returns(&cond_cel, &then_ret, &else_ret);
                        Self::extend_coalescing_commands(cmds, predicated);
                        break;
                    }

                    let merged_locals = Self::merge_branch_locals(
                        &cond_cel,
                        &outer_locals,
                        &then_locals,
                        &else_locals,
                    );
                    self.walk.handler_cel_locals = merged_locals.clone();

                    let Some(mut predicated) =
                        Self::predicate_commands(&cond_cel, then_cmds, else_cmds)
                    else {
                        return false;
                    };
                    let if_ret = Self::combine_branch_returns(&cond_cel, &then_ret, &else_ret);
                    if let Some(ret_cond) = if_ret {
                        if !Self::is_const_bool_true(&Some(ret_cond.clone())) && i + 1 < stmts.len()
                        {
                            let mut rem_cmds = Vec::new();
                            let mut rem_ret = None;
                            self.walk.handler_tail = list_tail;
                            if !self.scoped_statements_to_commands_with_return(
                                &stmts[i + 1..],
                                &mut rem_cmds,
                                top,
                                &mut rem_ret,
                            ) {
                                return false;
                            }
                            let post_rem_locals = self.walk.handler_cel_locals.clone();
                            self.walk.handler_cel_locals = Self::merge_branch_locals(
                                &ret_cond,
                                &merged_locals,
                                &merged_locals,
                                &post_rem_locals,
                            );
                            let not_ret = Self::cel_unary_not(ret_cond.clone());
                            let Some(guarded_rem) =
                                Self::predicate_commands(&not_ret, rem_cmds, Vec::new())
                            else {
                                return false;
                            };
                            Self::extend_coalescing_commands(&mut predicated, guarded_rem);
                            let true_expr = Some(Self::cel_bool(true));
                            *returned =
                                Self::combine_branch_returns(&ret_cond, &true_expr, &rem_ret);
                        } else {
                            *returned = Some(ret_cond);
                        }
                        Self::extend_coalescing_commands(cmds, predicated);
                        break;
                    }

                    Self::extend_coalescing_commands(cmds, predicated);
                    i += 1;
                }
                // `lower/try_catch.rs`: an `await` in the block takes the rest of the list.
                Statement::TryStatement(try_stmt) => {
                    match self.lower_try_statement(try_stmt, &stmts[i + 1..], top, cmds) {
                        Some(try_catch::TryLowered::Inline) => i += 1,
                        Some(try_catch::TryLowered::TookRest) => break,
                        None => return false,
                    }
                }
                Statement::SwitchStatement(sw) => {
                    let mut consumed_remaining = false;
                    // Case bodies fall through into each other and into
                    // the rest of the list: none is taken for a tail.
                    self.walk.handler_tail = false;
                    if !self.lower_switch_stmt_to_commands(
                        sw,
                        &stmts[i + 1..],
                        cmds,
                        top,
                        returned,
                        &mut consumed_remaining,
                    ) {
                        return false;
                    }
                    if consumed_remaining {
                        break;
                    }
                    i += 1;
                }
                _ => match self.primitive_then_rest(stmt, stmts, i, list_tail, top, cmds, returned)
                {
                    None => return false,
                    Some(true) => break,
                    Some(false) => i += 1,
                },
            }
        }
        true
    }

    /// One statement that is not a block-level form of its own -- an
    /// expression statement, a nested block, a loop, or the branch a
    /// `confirm()` answer picked -- in the place of `stmts[i]`, then, when it
    /// may return, the rest of the list predicated on it not having
    /// returned. `Some(true)` when the rest was consumed that way,
    /// `Some(false)` when the walk goes on with `stmts[i + 1]`, `None` when
    /// the statement has no typed form.
    #[allow(clippy::too_many_arguments)]
    fn primitive_then_rest(
        &mut self,
        stmt: &'a Statement<'a>,
        stmts: &'a [Statement<'a>],
        i: usize,
        list_tail: bool,
        top: bool,
        cmds: &mut Vec<Command>,
        returned: &mut Option<ProtoExpr>,
    ) -> Option<bool> {
        let mut stmt_ret = None;
        if !self.statement_to_primitive_command_with_return(stmt, cmds, &mut stmt_ret) {
            return None;
        }
        if let Some(ret_cond) = stmt_ret {
            if !Self::is_const_bool_true(&Some(ret_cond.clone())) && i + 1 < stmts.len() {
                let pre_rem_locals = self.walk.handler_cel_locals.clone();
                let mut rem_cmds = Vec::new();
                let mut rem_ret = None;
                self.walk.handler_tail = list_tail;
                if !self.scoped_statements_to_commands_with_return(
                    &stmts[i + 1..],
                    &mut rem_cmds,
                    top,
                    &mut rem_ret,
                ) {
                    return None;
                }
                let post_rem_locals = self.walk.handler_cel_locals.clone();
                self.walk.handler_cel_locals = Self::merge_branch_locals(
                    &ret_cond,
                    &pre_rem_locals,
                    &pre_rem_locals,
                    &post_rem_locals,
                );
                let not_ret = Self::cel_unary_not(ret_cond.clone());
                let Some(guarded_rem) = Self::predicate_commands(&not_ret, rem_cmds, Vec::new())
                else {
                    return None;
                };
                Self::extend_coalescing_commands(cmds, guarded_rem);
                let true_expr = Some(Self::cel_bool(true));
                *returned = Self::combine_branch_returns(&ret_cond, &true_expr, &rem_ret);
            } else {
                *returned = Some(ret_cond);
            }
            return Some(true);
        }
        Some(false)
    }

    fn lower_switch_stmt_to_commands(
        &mut self,
        sw: &'a SwitchStatement<'a>,
        rem_stmts: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
        top: bool,
        returned: &mut Option<ProtoExpr>,
        consumed_remaining: &mut bool,
    ) -> bool {
        let Ok(disc_cel) = self.try_to_proto_cel(&sw.discriminant) else {
            return false;
        };
        let mut groups: Vec<(Option<ProtoExpr>, &'a [Statement<'a>])> = Vec::new();
        let mut pending_cond: Option<ProtoExpr> = None;
        let mut saw_default = false;
        let num_cases = sw.cases.len();
        for (idx, case) in sw.cases.iter().enumerate() {
            let body: &'a [Statement<'a>] = match case.consequent.as_slice() {
                [Statement::BlockStatement(b)] => &b.body,
                other => other,
            };
            if body.is_empty() {
                if let Some(t) = &case.test {
                    let Ok(t_cel) = self.try_to_proto_cel(t) else {
                        return false;
                    };
                    let eq = Self::cel_binop("_==_", disc_cel.clone(), t_cel);
                    pending_cond = Some(match pending_cond {
                        Some(prev) => Self::cel_binop("_||_", prev, eq),
                        None => eq,
                    });
                } else {
                    saw_default = true;
                }
                continue;
            }
            let (trimmed, has_break) = match body.last() {
                Some(Statement::BreakStatement(brk)) if brk.label.is_none() => {
                    (&body[..body.len() - 1], true)
                }
                _ => (body, false),
            };
            let ends_with_return = matches!(trimmed.last(), Some(Statement::ReturnStatement(_)));
            if !has_break && !ends_with_return && idx + 1 < num_cases {
                return false;
            }
            if case.test.is_none() || saw_default {
                if idx + 1 < num_cases {
                    return false;
                }
                groups.push((None, trimmed));
                pending_cond = None;
                break;
            }
            if let Some(t) = &case.test {
                let Ok(t_cel) = self.try_to_proto_cel(t) else {
                    return false;
                };
                let eq = Self::cel_binop("_==_", disc_cel.clone(), t_cel);
                pending_cond = Some(match pending_cond {
                    Some(prev) => Self::cel_binop("_||_", prev, eq),
                    None => eq,
                });
            }
            groups.push((pending_cond.take(), trimmed));
        }
        if pending_cond.is_some() {
            groups.push((pending_cond.take(), &[]));
        }
        if groups.is_empty() {
            return true;
        }

        let pre_locals = self.walk.handler_cel_locals.clone();
        let saved_in_loop = self.walk.in_loop_body;
        self.walk.in_loop_body = 0;

        let mut acc_cmds: Vec<Command> = Vec::new();
        let mut acc_ret: Option<ProtoExpr> = None;
        let mut acc_locals = pre_locals.clone();

        for (cond_opt, body) in groups.into_iter().rev() {
            self.walk.handler_cel_locals = pre_locals.clone();
            let mut branch_cmds = Vec::new();
            let mut branch_ret = None;
            let ok = self.scoped_statements_to_commands_with_return(
                body,
                &mut branch_cmds,
                false,
                &mut branch_ret,
            );
            let branch_locals = self.walk.handler_cel_locals.clone();
            if !ok {
                self.walk.in_loop_body = saved_in_loop;
                self.walk.handler_cel_locals = pre_locals;
                return false;
            }
            if let Some(cond) = cond_opt {
                let Some(pred) = Self::predicate_commands(&cond, branch_cmds, acc_cmds) else {
                    self.walk.in_loop_body = saved_in_loop;
                    self.walk.handler_cel_locals = pre_locals;
                    return false;
                };
                acc_cmds = pred;
                acc_ret = Self::combine_branch_returns(&cond, &branch_ret, &acc_ret);
                acc_locals =
                    Self::merge_branch_locals(&cond, &pre_locals, &branch_locals, &acc_locals);
            } else {
                acc_cmds = branch_cmds;
                acc_ret = branch_ret;
                acc_locals = branch_locals;
            }
        }

        self.walk.in_loop_body = saved_in_loop;
        self.walk.handler_cel_locals = acc_locals;

        if let Some(ret_cond) = acc_ret {
            if !Self::is_const_bool_true(&Some(ret_cond.clone())) && !rem_stmts.is_empty() {
                let pre_rem_locals = self.walk.handler_cel_locals.clone();
                let mut rem_cmds = Vec::new();
                let mut rem_ret = None;
                if !self.scoped_statements_to_commands_with_return(
                    rem_stmts,
                    &mut rem_cmds,
                    top,
                    &mut rem_ret,
                ) {
                    return false;
                }
                let post_rem_locals = self.walk.handler_cel_locals.clone();
                self.walk.handler_cel_locals = Self::merge_branch_locals(
                    &ret_cond,
                    &pre_rem_locals,
                    &pre_rem_locals,
                    &post_rem_locals,
                );
                let not_ret = Self::cel_unary_not(ret_cond.clone());
                let Some(guarded_rem) = Self::predicate_commands(&not_ret, rem_cmds, Vec::new())
                else {
                    return false;
                };
                Self::extend_coalescing_commands(&mut acc_cmds, guarded_rem);
                let true_expr = Some(Self::cel_bool(true));
                *returned = Self::combine_branch_returns(&ret_cond, &true_expr, &rem_ret);
            } else {
                *returned = Some(ret_cond);
            }
            Self::extend_coalescing_commands(cmds, acc_cmds);
            *consumed_remaining = true;
            return true;
        }

        Self::extend_coalescing_commands(cmds, acc_cmds);
        true
    }

    /// Binds the local `name` to `value` for the rest of its block: reads
    /// substitute `value` itself, unless a later callback could run after
    /// the state it reads changes (`deferred_reads`), when it is copied into
    /// a scratch key up front and reads read the copy.
    fn bind_local(
        &mut self,
        name: String,
        value: ProtoExpr,
        deferred_reads: bool,
        cmds: &mut Vec<Command>,
    ) {
        if !deferred_reads {
            self.walk.handler_cel_locals.push((name, value));
            return;
        }
        let scratch_key = format!("_ae_local_{name}");
        let mut sp = SetStateParams::new();
        sp.set_key(&scratch_key);
        sp.set_value_expr(value);
        cmds.push(set_state_command(sp));
        let mut read_scratch = ProtoExpr::new();
        read_scratch.ident_expr_mut().set_name(&scratch_key);
        self.walk.handler_cel_locals.push((name, read_scratch));
    }

    /// `const { a, b: c } = init` in a handler: each name bound to its field
    /// of `init` (`init["a"]`), as [`Self::bind_local`] binds one name. A
    /// rest element, a computed key, a nested pattern or a default value has
    /// no field to read, so the declaration is left to the script tier
    /// (`false`).
    fn bind_object_pattern_locals(
        &mut self,
        obj_pat: &'a ObjectPattern<'a>,
        init: Option<&'a Expression<'a>>,
        deferred_reads: bool,
        cmds: &mut Vec<Command>,
    ) -> bool {
        let Some(init) = init else { return false };
        if obj_pat.rest.is_some() {
            return false;
        }
        let mut fields: Vec<(&'a str, &'a str)> = Vec::with_capacity(obj_pat.properties.len());
        for prop in &obj_pat.properties {
            let key = match &prop.key {
                PropertyKey::StaticIdentifier(id) if !prop.computed => id.name.as_str(),
                PropertyKey::StringLiteral(lit) if !prop.computed => lit.value.as_str(),
                _ => return false,
            };
            let BindingPattern::BindingIdentifier(id) = &prop.value else { return false };
            fields.push((key, id.name.as_str()));
        }
        let init_cel = if let Some(cel) = self.fetch_body_expr_for_init(init) {
            cel
        } else {
            let Ok(cel) = self.try_to_proto_cel(init) else { return false };
            cel
        };
        for (key, name) in fields {
            let mut key_cel = ProtoExpr::new();
            key_cel.const_expr_mut().set_string_value(key);
            let field = Self::cel_call("_[_]", vec![init_cel.clone(), key_cel]);
            self.bind_local(name.to_string(), field, deferred_reads, cmds);
        }
        true
    }

    /// The commands of one statement nested in a handler body: an expression
    /// statement, or a block or `if` lowered as a nested block (see
    /// [`Self::scoped_statements_to_commands`]).
    pub(super) fn statement_to_primitive_command(
        &mut self,
        stmt: &'a Statement<'a>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        let mut returned = None;
        self.statement_to_primitive_command_with_return(stmt, cmds, &mut returned)
    }

    pub(super) fn statement_to_primitive_command_with_return(
        &mut self,
        stmt: &'a Statement<'a>,
        cmds: &mut Vec<Command>,
        returned: &mut Option<ProtoExpr>,
    ) -> bool {
        match stmt {
            Statement::EmptyStatement(_) => true,
            Statement::BreakStatement(brk) => {
                if self.walk.in_loop_body == 0 || brk.label.is_some() {
                    return false;
                }
                self.walk.loop_saw_break = true;
                *returned = Some(Self::cel_bool(true));
                true
            }
            Statement::ContinueStatement(cont) => {
                if self.walk.in_loop_body == 0 || cont.label.is_some() {
                    return false;
                }
                self.walk.loop_saw_continue = true;
                *returned = Some(Self::cel_bool(true));
                true
            }
            Statement::ForOfStatement(for_of) => self.lower_for_of_to_commands(for_of, cmds),
            Statement::ForStatement(for_stmt) => self.lower_for_to_commands(for_stmt, cmds),
            Statement::ExpressionStatement(expr_stmt) => {
                if self.is_noop_event_call(&expr_stmt.expression)
                    || self.is_droppable_console_call(&expr_stmt.expression)
                    || self.fetch_body_expr_for_init(&expr_stmt.expression).is_some()
                {
                    return true;
                }
                if let Some(ok) = self.lower_for_each_call(&expr_stmt.expression, cmds) {
                    return ok;
                }
                if let Some(updated) = self.try_update_local_from_expr(&expr_stmt.expression) {
                    return updated;
                }
                if let Some(parsed) = self.try_parse_typed_commands(&expr_stmt.expression) {
                    Self::extend_coalescing_commands(cmds, parsed);
                    true
                } else {
                    false
                }
            }
            Statement::BlockStatement(block) => {
                self.scoped_statements_to_commands_with_return(&block.body, cmds, false, returned)
            }
            Statement::ReturnStatement(_)
            | Statement::IfStatement(_)
            | Statement::SwitchStatement(_) => self.scoped_statements_to_commands_with_return(
                std::slice::from_ref(stmt),
                cmds,
                false,
                returned,
            ),
            _ => false,
        }
    }

    /// Recognizes the 3-statement mutable array splice-reorder idiom:
    /// ```ts
    /// const next = [...arr]; // or arr.slice()
    /// const [moved] = next.splice(from, 1);
    /// next.splice(to, 0, moved);
    /// ```
    /// and lowers `next` to the equivalent pure list expression
    /// ([`reordered_list`]).
    fn try_match_splice_reorder(
        &mut self,
        stmts: &'a [Statement<'a>],
    ) -> Option<(String, ProtoExpr)> {
        if stmts.len() != 3 {
            return None;
        }
        // 1. `const next = [...arr]` or `arr.slice()`
        let Statement::VariableDeclaration(vd0) = &stmts[0] else { return None };
        let [decl0] = vd0.declarations.as_slice() else { return None };
        let BindingPattern::BindingIdentifier(next_id) = &decl0.id else { return None };
        let next_name = next_id.name.as_str();
        let init0 = decl0.init.as_ref()?.without_parentheses();
        let arr_expr = match init0 {
            Expression::ArrayExpression(arr) => match arr.elements.as_slice() {
                [ArrayExpressionElement::SpreadElement(sp)] => &sp.argument,
                _ => return None,
            },
            Expression::CallExpression(call) => {
                let mem = call.callee.as_member_expression()?;
                if mem.static_property_name() != Some("slice") || !call.arguments.is_empty() {
                    return None;
                }
                mem.object()
            }
            _ => return None,
        };

        // 2. `const [moved] = next.splice(from, 1)`
        let Statement::VariableDeclaration(vd1) = &stmts[1] else { return None };
        let [decl1] = vd1.declarations.as_slice() else { return None };
        let BindingPattern::ArrayPattern(arr_pat) = &decl1.id else { return None };
        if arr_pat.rest.is_some() || arr_pat.elements.len() != 1 {
            return None;
        }
        let Some(BindingPattern::BindingIdentifier(moved_id)) = arr_pat.elements[0].as_ref() else {
            return None;
        };
        let moved_name = moved_id.name.as_str();
        let Expression::CallExpression(splice1) = decl1.init.as_ref()?.without_parentheses() else {
            return None;
        };
        let mem1 = splice1.callee.as_member_expression()?;
        if mem1.static_property_name() != Some("splice") {
            return None;
        }
        let Expression::Identifier(recv1) = mem1.object().without_parentheses() else {
            return None;
        };
        if recv1.name.as_str() != next_name || splice1.arguments.len() != 2 {
            return None;
        }
        let from_expr = splice1.arguments[0].as_expression()?;
        let del1_expr = splice1.arguments[1].as_expression()?.without_parentheses();
        if !matches!(del1_expr, Expression::NumericLiteral(n) if n.value == 1.0) {
            return None;
        }

        // 3. `next.splice(to, 0, moved)`
        let Statement::ExpressionStatement(es2) = &stmts[2] else { return None };
        let Expression::CallExpression(splice2) = es2.expression.without_parentheses() else {
            return None;
        };
        let mem2 = splice2.callee.as_member_expression()?;
        if mem2.static_property_name() != Some("splice") {
            return None;
        }
        let Expression::Identifier(recv2) = mem2.object().without_parentheses() else {
            return None;
        };
        if recv2.name.as_str() != next_name || splice2.arguments.len() != 3 {
            return None;
        }
        let to_expr = splice2.arguments[0].as_expression()?;
        let del2_expr = splice2.arguments[1].as_expression()?.without_parentheses();
        if !matches!(del2_expr, Expression::NumericLiteral(n) if n.value == 0.0) {
            return None;
        }
        let Expression::Identifier(ins_id) =
            splice2.arguments[2].as_expression()?.without_parentheses()
        else {
            return None;
        };
        if ins_id.name.as_str() != moved_name {
            return None;
        }

        let arr_cel = self.try_to_proto_cel(arr_expr).ok()?;
        let from_cel = self.try_to_proto_cel(from_expr).ok()?;
        let to_cel = self.try_to_proto_cel(to_expr).ok()?;
        Some((next_name.to_string(), reordered_list(arr_cel, from_cel, to_cel)))
    }

    pub(super) fn cel_unary_not(arg: ProtoExpr) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut c = e.call_expr_mut();
        c.set_function("!_");
        c.args_mut().push(arg);
        e
    }

    pub(super) fn cel_ternary(cond: ProtoExpr, truthy: ProtoExpr, falsy: ProtoExpr) -> ProtoExpr {
        crate::expr::lower::cel_ternary(cond, truthy, falsy)
    }

    pub(super) fn cel_bool(val: bool) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        e.const_expr_mut().set_bool_value(val);
        e
    }

    pub(super) fn cel_and(lhs: ProtoExpr, rhs: ProtoExpr) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut c = e.call_expr_mut();
        c.set_function("_&&_");
        c.args_mut().push(lhs);
        c.args_mut().push(rhs);
        e
    }

    pub(super) fn is_const_bool_true(expr: &Option<ProtoExpr>) -> bool {
        expr.as_ref().is_some_and(|e| {
            e.has_const_expr() && e.const_expr().has_bool_value() && e.const_expr().bool_value()
        })
    }

    pub(super) fn combine_branch_returns(
        cond: &ProtoExpr,
        then_ret: &Option<ProtoExpr>,
        else_ret: &Option<ProtoExpr>,
    ) -> Option<ProtoExpr> {
        match (then_ret, else_ret) {
            (None, None) => None,
            (Some(t), None) => {
                if Self::is_const_bool_true(then_ret) {
                    Some(cond.clone())
                } else {
                    Some(Self::cel_and(cond.clone(), t.clone()))
                }
            }
            (None, Some(e)) => {
                let not_cond = Self::cel_unary_not(cond.clone());
                if Self::is_const_bool_true(else_ret) {
                    Some(not_cond)
                } else {
                    Some(Self::cel_and(not_cond, e.clone()))
                }
            }
            (Some(t), Some(e)) => {
                if Self::is_const_bool_true(then_ret) && Self::is_const_bool_true(else_ret) {
                    Some(Self::cel_bool(true))
                } else {
                    Some(Self::cel_ternary(cond.clone(), t.clone(), e.clone()))
                }
            }
        }
    }

    pub(super) fn extend_coalescing_commands(cmds: &mut Vec<Command>, incoming: Vec<Command>) {
        cmds.extend(incoming);
    }

    fn is_enter_key_guard(cond: &ProtoExpr) -> bool {
        if !cond.has_call_expr() {
            return false;
        }
        let call = cond.call_expr();
        if call.function() != "_==_" || call.args().len() != 2 {
            return false;
        }
        // The event path lowers to one dotted identifier (`$event.key`); a
        // select on `$event` is the same read.
        let is_event_key = |e: &expr_rust_proto::ExprView<'_>| {
            (e.has_ident_expr() && e.ident_expr().name() == "$event.key")
                || (e.has_select_expr()
                    && e.select_expr().field() == "key"
                    && e.select_expr().operand().has_ident_expr()
                    && e.select_expr().operand().ident_expr().name() == "$event")
        };
        let is_enter_str = |e: &expr_rust_proto::ExprView<'_>| {
            e.has_const_expr() && e.const_expr().string_value() == "Enter"
        };
        let (Some(a0), Some(a1)) = (call.args().get(0), call.args().get(1)) else {
            return false;
        };
        (is_event_key(&a0) && is_enter_str(&a1)) || (is_enter_str(&a0) && is_event_key(&a1))
    }

    /// Combines `then_cmds` and `else_cmds` under `cond`.
    ///
    /// When both branches only write state (`SetState` / `ToggleState`, after
    /// `Batch` flattening), each write becomes a conditional `SetState`
    /// (`cond ? then_val : else_val`, or `cond ? then_val : key` when only one
    /// branch writes `key`). Any other command in either branch (`Navigate`,
    /// `Haptic`, a toast) cannot be predicated that way -- emitted, it would
    /// run whichever way `cond` went -- so the branches become one
    /// `COMMAND_TYPE_CONDITIONAL` instead, both lists in program order, with
    /// `cond` evaluated once before either runs (STATE_SEMANTICS.md §18). An
    /// empty branch is an empty list: `cond` is never negated here.
    pub(super) fn predicate_commands(
        cond: &ProtoExpr,
        then_cmds: Vec<Command>,
        else_cmds: Vec<Command>,
    ) -> Option<Vec<Command>> {
        let mut then_flat = Vec::new();
        for c in then_cmds {
            if c.r#type() == CommandType::Batch {
                for sub in c.batch_params().commands() {
                    then_flat.push(sub.to_owned());
                }
            } else {
                then_flat.push(c);
            }
        }
        let mut else_flat = Vec::new();
        for c in else_cmds {
            if c.r#type() == CommandType::Batch {
                for sub in c.batch_params().commands() {
                    else_flat.push(sub.to_owned());
                }
            } else {
                else_flat.push(c);
            }
        }

        // A constant condition (an unrolled constant row's field) keeps only the branch it takes.
        if cond.has_const_expr() && cond.const_expr().has_bool_value() {
            return Some(if cond.const_expr().bool_value() { then_flat } else { else_flat });
        }
        let state_write_expr = |cmd: &Command| -> Option<(String, ProtoExpr)> {
            match cmd.r#type() {
                CommandType::SetState => {
                    let sp = cmd.set_state_params();
                    let key = sp.key().to_str().ok()?.to_string();
                    let expr = if sp.has_value_expr() {
                        sp.value_expr().to_owned()
                    } else if sp.has_value() {
                        Self::literal_value_to_cel(sp.value())?
                    } else {
                        return None;
                    };
                    Some((key, expr))
                }
                CommandType::ToggleState => {
                    let key = cmd.toggle_state_params().key().to_str().ok()?.to_string();
                    let mut id = ProtoExpr::new();
                    id.ident_expr_mut().set_name(&key);
                    Some((key, Self::cel_unary_not(id)))
                }
                _ => None,
            }
        };

        if !then_flat.iter().chain(else_flat.iter()).all(|c| state_write_expr(c).is_some()) {
            return Some(vec![conditional_command(cond.clone(), then_flat, else_flat)]);
        }

        let mut out = Vec::new();
        let mut else_used = vec![false; else_flat.len()];

        for tc in &then_flat {
            if let Some((key, then_val)) = state_write_expr(tc) {
                let mut matched_else = None;
                for (idx, ec) in else_flat.iter().enumerate() {
                    if !else_used[idx] {
                        if let Some((ekey, eval)) = state_write_expr(ec) {
                            if ekey == key {
                                let can_hoist = (0..idx).all(|p| {
                                    else_used[p]
                                        || state_write_expr(&else_flat[p]).is_some_and(|(pk, _)| {
                                            !super::snapshot::keys_overlap(&pk, &key)
                                                && !super::snapshot::commands_mention(
                                                    std::slice::from_ref(&else_flat[p]),
                                                    &key,
                                                )
                                                && !super::snapshot::commands_mention(
                                                    std::slice::from_ref(ec),
                                                    &pk,
                                                )
                                        })
                                });
                                if can_hoist {
                                    else_used[idx] = true;
                                    matched_else = Some(eval);
                                }
                                break;
                            }
                        }
                    }
                }
                let fallback = matched_else.unwrap_or_else(|| {
                    let mut id = ProtoExpr::new();
                    id.ident_expr_mut().set_name(&key);
                    id
                });
                let mut sp = SetStateParams::new();
                sp.set_key(&key);
                sp.set_value_expr(Self::cel_ternary(cond.clone(), then_val, fallback));
                out.push(set_state_command(sp));
            } else {
                // Unreachable: every command was checked to be a state write.
                return None;
            }
        }

        for (idx, ec) in else_flat.into_iter().enumerate() {
            if else_used[idx] {
                continue;
            }
            if let Some((key, else_val)) = state_write_expr(&ec) {
                let mut id = ProtoExpr::new();
                id.ident_expr_mut().set_name(&key);
                let mut sp = SetStateParams::new();
                sp.set_key(&key);
                sp.set_value_expr(Self::cel_ternary(cond.clone(), id, else_val));
                out.push(set_state_command(sp));
            } else {
                return None;
            }
        }

        Some(out)
    }

    fn literal_value_to_cel(lv: layout_rust_proto::LiteralValueView<'_>) -> Option<ProtoExpr> {
        let mut e = ProtoExpr::new();
        if lv.has_string_value() {
            e.const_expr_mut().set_string_value(lv.string_value().to_str().ok()?);
        } else if lv.has_int_value() {
            e.const_expr_mut().set_int64_value(lv.int_value());
        } else if lv.has_double_value() {
            let n = lv.double_value();
            if n.fract() == 0.0 && n >= (i64::MIN as f64) && n <= (i64::MAX as f64) {
                e.const_expr_mut().set_int64_value(n as i64);
            } else {
                e.const_expr_mut().set_double_value(n);
            }
        } else if lv.has_bool_value() {
            e.const_expr_mut().set_bool_value(lv.bool_value());
        } else if lv.has_list_value() {
            let mut lv_list = e.list_expr_mut();
            for item in lv.list_value().items() {
                lv_list.elements_mut().push(Self::literal_value_to_cel(item)?);
            }
        } else if lv.has_struct_value() {
            let mut st = e.struct_expr_mut();
            for (k, v) in lv.struct_value().fields() {
                let mut entry = expr_rust_proto::expr::create_struct::Entry::new();
                let mut ke = ProtoExpr::new();
                ke.const_expr_mut().set_string_value(k.to_str().ok()?);
                entry.set_map_key(ke);
                entry.set_value(Self::literal_value_to_cel(v)?);
                st.entries_mut().push(entry);
            }
        } else {
            return None;
        }
        Some(e)
    }

    /// Parses an expression into one or more typed `Command`s: a call of a
    /// helper inlines its body, anything else is a single command.
    pub(super) fn try_parse_typed_commands(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<Vec<Command>> {
        let unwrapped = expr.without_parentheses();
        // A callback the caller passed as a prop is the caller's function,
        // called here (`lower/continuations.rs`).
        if let Some(cmds) = self.prop_callback_call_commands(unwrapped) {
            return Some(cmds);
        }
        if let Expression::CallExpression(call) = unwrapped {
            let path = self.get_callee_path(&call.callee);
            if let [name] = path.as_slice() {
                if matches!(self.binding_named(name), Some(Binding::Helper)) {
                    return self.helper_ident_commands(name, &call.arguments);
                }
                if matches!(self.binding_named(name), Some(Binding::BodyConst)) {
                    if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                        self.bound(name)
                    {
                        if view.body != self.scope.view.body
                            || view.body.is_some_and(|b| self.scope.custom_hook_bodies.contains(&b))
                        {
                            let (callable, _) = modules::unwrap_callable_expr(bound_expr);
                            let parts = match callable {
                                Expression::ArrowFunctionExpression(arrow) => Some((
                                    arrow.params.as_ref(),
                                    arrow.body.as_expression(),
                                    Some(arrow_statements(arrow)),
                                )),
                                Expression::FunctionExpression(func) => {
                                    Some(Self::func_to_helper_parts(func))
                                }
                                _ => None,
                            };
                            if let Some((params, body_expr, body_stmts)) = parts {
                                if let Some(cmds) = self.inline_helper_commands(
                                    view,
                                    None,
                                    params,
                                    body_expr,
                                    body_stmts,
                                    &call.arguments,
                                ) {
                                    return Some(cmds);
                                }
                            }
                        }
                    }
                }
            }
            if let Expression::StaticMemberExpression(mem) = call.callee.without_parentheses() {
                if let Some(cmds) = self.member_helper_commands(mem, &call.arguments) {
                    return Some(cmds);
                }
            }
        }
        match unwrapped {
            Expression::ConditionalExpression(cond)
                if !Self::is_feature_detection_condition(&cond.test) =>
            {
                if let Some(truthy) = self.static_or_folded_truthiness(&cond.test) {
                    let chosen = if truthy { &cond.consequent } else { &cond.alternate };
                    if self.is_absent_or_empty_handler_branch(chosen) {
                        return Some(Vec::new());
                    }
                    return self.try_parse_typed_commands(chosen);
                }
                let cond_cel = self.try_to_proto_cel(&cond.test).ok()?;
                let then_cmds = if self.is_absent_or_empty_handler_branch(&cond.consequent) {
                    Vec::new()
                } else {
                    self.try_parse_typed_commands(&cond.consequent)?
                };
                let else_cmds = if self.is_absent_or_empty_handler_branch(&cond.alternate) {
                    Vec::new()
                } else {
                    self.try_parse_typed_commands(&cond.alternate)?
                };
                if then_cmds.is_empty() && else_cmds.is_empty() {
                    return None;
                }
                return Self::predicate_commands(&cond_cel, then_cmds, else_cmds);
            }
            Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                if let Some(truthy) = self.static_or_folded_truthiness(&log.left) {
                    if !truthy || self.is_absent_or_empty_handler_branch(&log.right) {
                        return Some(Vec::new());
                    }
                    return self.try_parse_typed_commands(&log.right);
                }
                let cond_cel = self.try_to_proto_cel(&log.left).ok()?;
                let then_cmds = self.try_parse_typed_commands(&log.right)?;
                if then_cmds.is_empty() {
                    return None;
                }
                return Self::predicate_commands(&cond_cel, then_cmds, Vec::new());
            }
            _ => {}
        }
        self.try_parse_typed_command(expr).map(|c| vec![c])
    }

    /// Lowers a `.then(...)` / `.catch(...)` promise chain rooted at
    /// `Aether.dispatchAction(...)`, `Aether.serverAction(...)`, or `fetch(url, init?)`
    /// into a `ServerAction` command with `on_success` and `on_error` command lists,
    /// or rooted at a camera call (`camera.scanQrCode(...)`, ...) into a `Camera`
    /// command with the same lists (STATE_SEMANTICS.md §19). A camera chain's first
    /// `.then` parameter is the result: it reads the command's `target_binding`
    /// (`_ae_local_<name>`), which the result is written to before `on_success` runs.
    ///
    /// Only the shape both lists can express lowers: one-argument `.then`s
    /// followed by at most one `.catch`, outermost. A `.then` after the
    /// `.catch` runs on both paths, and a second `.then` argument handles
    /// only the call's own rejection; neither has a typed form. The first
    /// `.then` callback's parameter (the response) reads the command's
    /// `target_binding` -- always for a camera, and for a server action when
    /// the callback reads it. A `.catch` callback's parameter is the error: its `message`
    /// is the action's error text, which the command writes to its error
    /// key `__ae_action_error` (a call naming another key refuses) before
    /// `on_error` runs; any other read of it refuses. A `fetch` chain must
    /// lead with `res => { if (!res.ok) throw ... }`: that is what the action
    /// does natively on an HTTP error, so it is dropped, and without it the
    /// `fetch` would resolve where the action fails. When the `.catch` reads
    /// the message, `on_error` first writes the thrown message to the key
    /// (`lower/fetch_errors.rs`); a thrown value without a typed form then
    /// refuses.
    pub(super) fn lower_promise_chain_command(
        &mut self,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        let mut then_cbs: Vec<&'a Expression<'a>> = Vec::new();
        let mut catch_cb: Option<&'a Expression<'a>> = None;
        let mut cur_call = call;
        loop {
            let Some(mem) = cur_call.callee.as_member_expression() else {
                break;
            };
            let name = mem.static_property_name();
            if !matches!(name, Some("then" | "catch")) {
                break;
            }
            let [arg] = cur_call.arguments.as_slice() else {
                return None;
            };
            let cb = arg.as_expression()?;
            if name == Some("catch") {
                // Only the outermost call may be the `.catch`.
                if !std::ptr::eq(cur_call, call) {
                    return None;
                }
                catch_cb = Some(cb);
            } else {
                then_cbs.push(cb);
            }
            let Expression::CallExpression(inner) = mem.object().without_parentheses() else {
                return None;
            };
            cur_call = inner;
        }
        if then_cbs.is_empty() && catch_cb.is_none() {
            return None;
        }
        then_cbs.reverse();

        let root_path = self.get_callee_path(&cur_call.callee);
        let is_fetch = matches!(root_path.as_slice(), ["fetch"] | ["window", "fetch"])
            && !self.callee_is_authors(&root_path);
        let mut base_cmd = if is_fetch {
            self.lower_fetch_as_server_action(cur_call)?
        } else {
            self.lower_awaitable_root(cur_call)?
        };
        let is_camera = base_cmd.r#type() == CommandType::Camera;

        // The first `.then` of a camera chain reads the result through the
        // binding, and so does a server action's when it reads its parameter
        // at all. An action whose result is unread stays unbound: a binding
        // changes how a client applies the response (the web runtime then
        // skips the state delta). A `fetch` chain's first `.then` is its
        // ok-check or `res.json()`/`res.text()` body extractor.
        let mut result_binding = None;
        if is_fetch {
            if then_cbs.is_empty() {
                base_cmd.server_action_params_mut().set_http_errors_succeed(true);
            } else {
                let (check, body_read) = Self::fetch_first_then_callback(then_cbs[0])?;
                if check.is_none() {
                    base_cmd.server_action_params_mut().set_http_errors_succeed(true);
                }
                if let Some(as_text) = body_read {
                    base_cmd.server_action_params_mut().set_response_as_text(as_text);
                    if let Some((cb, param)) = then_cbs.get(1).and_then(|cb| {
                        Self::callback_first_param_name(cb).map(|param| (*cb, param))
                    }) {
                        if continuations::callback_reads(cb, param) {
                            result_binding = Some(Self::bind_awaited_result(&mut base_cmd, param)?);
                        }
                    }
                }
            }
        } else if let Some((cb, param)) = then_cbs
            .first()
            .and_then(|cb| Self::callback_first_param_name(cb).map(|param| (*cb, param)))
        {
            if is_camera || continuations::callback_reads(cb, param) {
                result_binding = Some(Self::bind_awaited_result(&mut base_cmd, param)?);
            }
        }

        let is_auth = matches!(base_cmd.r#type(), CommandType::Auth | CommandType::Notifications);
        let prev_event = self.walk.handler_event.take();
        let lowered =
            self.promise_callback_commands(is_fetch, is_auth, &then_cbs, catch_cb, result_binding);
        self.walk.handler_event = prev_event;
        let (on_success, mut on_error, ok_check) = lowered?;

        let reads_message = snapshot::commands_mention(&on_error, ACTION_ERROR_KEY);
        if reads_message {
            if let Some(check) = &ok_check {
                let prev_event = self.walk.handler_event.take();
                let set_message = self.fetch_thrown_message_command(check, &base_cmd);
                self.walk.handler_event = prev_event;
                on_error.insert(0, set_message?);
            }
        }
        Self::attach_continuations(&mut base_cmd, on_success, on_error, reads_message)?;
        Some(base_cmd)
    }

    /// The command an awaited call or the root of a promise chain lowers to: a
    /// `ServerAction`, `Camera`, `FetchResource`, `Clipboard`, or `Parallel`
    /// command. Anything else, `fetch` included (its ok-check has no awaited
    /// form), is `None`.
    pub(super) fn lower_awaitable_root(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let root_path = self.get_callee_path(&call.callee);
        // The author's own function (`const refetch = useCallback(..)`, a
        // `parallel` helper, a prop) is never a command, as in
        // `lower_call_command`.
        if self.callee_is_authors(&root_path) {
            return None;
        }
        if let [name] = root_path.as_slice() {
            if let Some(Binding::ResourceRefetch { resource }) = self.binding_named(name) {
                let mut frp = FetchResourceParams::new();
                frp.set_resource_id(resource);
                frp.set_force_refetch(true);
                return Some(fetch_resource_command(frp));
            }
            if let Some(op) = self.auth_action_named(name) {
                return self.lower_auth(op, call);
            }
            if let Some(op) = self.notifications_action_named(name) {
                return self.lower_notifications(op, call);
            }
        }
        if let [obj, method] = root_path.as_slice() {
            if self.is_auth_handle_named(obj) {
                use layout_rust_proto::auth_params::Op;
                let op = match *method {
                    "signIn" => Some(Op::AuthOpSignIn),
                    "signOut" => Some(Op::AuthOpSignOut),
                    "switchAccount" => Some(Op::AuthOpSwitchAccount),
                    "refresh" => Some(Op::AuthOpRefresh),
                    _ => None,
                };
                if let Some(op) = op {
                    return self.lower_auth(op, call);
                }
            }
            if self.is_notifications_handle_named(obj) {
                if let Some(op) = super::commands::notifications_op_of_method(method) {
                    return self.lower_notifications(op, call);
                }
            }
        }
        let cmd = match root_path.as_slice() {
            [request]
                if matches!(
                    self.binding_named(request),
                    Some(Binding::CameraPermissionRequest { .. })
                ) =>
            {
                Cmd::CameraPermission
            }
            _ => command_table::lookup(&root_path)?,
        };
        let first = call.arguments.first().and_then(|a| a.as_expression());
        let second = call.arguments.get(1).and_then(|a| a.as_expression());
        match cmd {
            Cmd::ServerAction { dispatch } => self.lower_server_action(call, dispatch),
            Cmd::CameraScan | Cmd::CameraCapture | Cmd::CameraPick | Cmd::CameraPermission => {
                self.lower_camera(cmd, call, &root_path)
            }
            Cmd::AuthSignIn => {
                self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSignIn, call)
            }
            Cmd::AuthSignOut => {
                self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSignOut, call)
            }
            Cmd::AuthSwitchAccount => {
                self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSwitchAccount, call)
            }
            Cmd::AuthRefresh => {
                self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpRefresh, call)
            }
            Cmd::NotificationsRequestPermission => self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpRequestPermission,
                call,
            ),
            Cmd::NotificationsRegister => self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpRegister,
                call,
            ),
            Cmd::NotificationsUnregister => self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpUnregister,
                call,
            ),
            Cmd::FetchResource => self.lower_fetch_resource(call),
            Cmd::ClipboardWrite => self.lower_clipboard_write(first),
            Cmd::ClipboardRead => self.lower_clipboard_read(first, second),
            Cmd::Parallel => self.lower_parallel(call),
            _ => None,
        }
    }

    /// Binds the awaited result of `cmd` (a `Camera`, `ServerAction`,
    /// `FetchResource`, or `Clipboard::Read`) to the local `name`: the command
    /// writes it to `target_binding` `_ae_local_<name>`, and reads of `name`
    /// read that key. `None` when the author already named a different binding.
    pub(super) fn bind_awaited_result(
        cmd: &mut Command,
        name: &str,
    ) -> Option<(String, ProtoExpr)> {
        let key = format!("_ae_local_{name}");
        let current = match cmd.r#type() {
            CommandType::Camera => cmd.camera_params().target_binding().to_str().ok()?.to_owned(),
            CommandType::ServerAction => {
                cmd.server_action_params().target_binding().to_str().ok()?.to_owned()
            }
            CommandType::FetchResource => {
                cmd.fetch_resource_params().target_binding().to_str().ok()?.to_owned()
            }
            CommandType::Clipboard
                if cmd.clipboard_params().action()
                    == layout_rust_proto::clipboard_params::Action::Read =>
            {
                cmd.clipboard_params().target_binding().to_str().ok()?.to_owned()
            }
            _ => return None,
        };
        if !current.is_empty() && current != key {
            return None;
        }
        match cmd.r#type() {
            CommandType::Camera => cmd.camera_params_mut().set_target_binding(&key),
            CommandType::ServerAction => cmd.server_action_params_mut().set_target_binding(&key),
            CommandType::FetchResource => cmd.fetch_resource_params_mut().set_target_binding(&key),
            CommandType::Clipboard => cmd.clipboard_params_mut().set_target_binding(&key),
            _ => return None,
        }
        let mut read = ProtoExpr::new();
        read.ident_expr_mut().set_name(&key);
        Some((name.to_string(), read))
    }

    /// Appends the continuation lists to a `ServerAction`, `Camera`,
    /// `FetchResource`, `Clipboard`, or `Parallel` command, and names
    /// [`ACTION_ERROR_KEY`] its error key when `on_error` reads the message;
    /// `None` when the author already named another error key.
    pub(super) fn attach_continuations(
        cmd: &mut Command,
        on_success: Vec<Command>,
        on_error: Vec<Command>,
        reads_message: bool,
    ) -> Option<()> {
        macro_rules! push_cont {
            ($p:expr) => {{
                let mut p = $p;
                if reads_message {
                    let current = p.error_state_key().to_str().ok()?.to_owned();
                    if current.is_empty() {
                        p.set_error_state_key(ACTION_ERROR_KEY);
                    } else if current != ACTION_ERROR_KEY {
                        return None;
                    }
                }
                for c in on_success {
                    p.on_success_mut().push(c);
                }
                for c in on_error {
                    p.on_error_mut().push(c);
                }
                Some(())
            }};
        }
        match cmd.r#type() {
            CommandType::Camera => push_cont!(cmd.camera_params_mut()),
            CommandType::ServerAction => push_cont!(cmd.server_action_params_mut()),
            CommandType::FetchResource => push_cont!(cmd.fetch_resource_params_mut()),
            CommandType::Clipboard => push_cont!(cmd.clipboard_params_mut()),
            CommandType::Parallel => {
                // Android and iOS start a `PARALLEL`'s branches without waiting
                // for the asynchronous ones (a server action, a fetch, a
                // dialog, ...), so `await Promise.all([..]); rest` would run
                // `rest` before the requests finish and never take `on_error`.
                // Until the native clients join their branches, such a chain
                // stays a script; synchronous branches have nothing to wait on.
                if cmd.parallel_command_params().commands().iter().any(|c| command_is_async(&c)) {
                    return None;
                }
                push_cont!(cmd.parallel_command_params_mut())
            }
            CommandType::Auth => {
                if reads_message {
                    return None;
                }
                let mut ap = cmd.auth_params_mut();
                for c in on_success {
                    ap.on_success_mut().push(c);
                }
                for c in on_error {
                    ap.on_error_mut().push(c);
                }
                Some(())
            }
            CommandType::Notifications => {
                if reads_message {
                    return None;
                }
                let mut np = cmd.notifications_params_mut();
                for c in on_success {
                    np.on_success_mut().push(c);
                }
                for c in on_error {
                    np.on_error_mut().push(c);
                }
                Some(())
            }
            _ => None,
        }
    }

    /// The `on_success` and `on_error` commands of a promise chain's
    /// callbacks (see [`Self::lower_promise_chain_command`]), and the
    /// `fetch` ok-check that was dropped; `None` when a callback has no typed
    /// form or reads a parameter the commands cannot carry. Expects
    /// `walk.handler_event` cleared: the enclosing handler's event is gone
    /// by the time a callback runs.
    fn promise_callback_commands(
        &mut self,
        is_fetch: bool,
        is_auth: bool,
        then_cbs: &[&'a Expression<'a>],
        catch_cb: Option<&'a Expression<'a>>,
        result_binding: Option<(String, ProtoExpr)>,
    ) -> Option<(Vec<Command>, Vec<Command>, Option<FetchOkCheck<'a>>)> {
        let mut ok_check = None;
        let mut on_success = Vec::new();
        let mut result_binding = result_binding;
        for (idx, cb) in then_cbs.iter().enumerate() {
            if is_fetch && idx == 0 {
                let (check, _) = Self::fetch_first_then_callback(cb)?;
                ok_check = check;
                continue;
            }
            self.walk.handler_event = None;
            // Only the first callback's parameter is the result (`bind_awaited_result`).
            let base_locals = self.walk.handler_cel_locals.len();
            if let Some(b) = result_binding.take() {
                self.walk.handler_cel_locals.push(b);
            }
            let cmds = self.jsx_expr_to_typed_commands(cb);
            self.walk.handler_cel_locals.truncate(base_locals);
            if cmds.is_empty() && !handler_is_empty(cb) {
                return None;
            }
            on_success.extend(cmds);
        }
        let error_root = if is_auth { AUTH_ERROR_ROOT } else { ERROR_ROOT };
        let mut on_error = Vec::new();
        if let Some(cb) = catch_cb {
            if is_auth {
                let params = match cb.get_inner_expression() {
                    Expression::ArrowFunctionExpression(arrow) => Some(arrow.params.as_ref()),
                    Expression::FunctionExpression(func) => Some(func.params.as_ref()),
                    _ => None,
                };
                self.walk.handler_event =
                    params.map(|p| crate::expr::lower::handler_event_params(p, AUTH_ERROR_ROOT));
            } else {
                self.walk.handler_event = Self::callback_first_param_name(cb)
                    .map(|err| vec![(err, ERROR_ROOT.to_string())]);
            }
            let cmds = self.jsx_expr_to_typed_commands(cb);
            self.walk.handler_event = None;
            if cmds.is_empty() && !handler_is_empty(cb) {
                return None;
            }
            on_error = cmds;
        }
        if snapshot::commands_mention(&on_success, error_root)
            || snapshot::commands_mention(&on_error, error_root)
        {
            return None;
        }
        Some((on_success, on_error, ok_check))
    }

    /// Recognizes the first `.then` callback of a `fetch(...)` chain:
    /// * `res => { if (!res.ok) throw ...; }` -> `(Some(check), None)`
    /// * `res => res.json()` / `res => res.text()` (or block `return`) -> `(None, Some(is_text))`
    /// * `res => { if (!res.ok) throw ...; return res.json(); }` -> `(Some(check), Some(false))`
    fn fetch_first_then_callback(
        cb: &'a Expression<'a>,
    ) -> Option<(Option<FetchOkCheck<'a>>, Option<bool>)> {
        let param = Self::callback_first_param_name(cb)?;
        let (params, body_expr, stmts) = match cb.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow))
            }
            Expression::FunctionExpression(func) => {
                (&func.params, None, func.body.as_ref()?.statements.as_slice())
            }
            _ => return None,
        };
        if params.items.len() != 1 || params.rest.is_some() {
            return None;
        }
        if let Some(expr) = body_expr {
            return Self::res_body_read(expr, param).map(|text| (None, Some(text)));
        }
        match stmts {
            [stmt] => {
                if let Some(check) = Self::fetch_ok_check_statement(stmt, param) {
                    return Some((Some(check), None));
                }
                let Statement::ReturnStatement(ret) = stmt else { return None };
                let text = Self::res_body_read(ret.argument.as_ref()?, param)?;
                Some((None, Some(text)))
            }
            [stmt0, Statement::ReturnStatement(ret)] => {
                let check = Self::fetch_ok_check_statement(stmt0, param)?;
                let text = Self::res_body_read(ret.argument.as_ref()?, param)?;
                Some((Some(check), Some(text)))
            }
            _ => None,
        }
    }

    pub(super) fn callback_first_param_name(cb: &'a Expression<'a>) -> Option<&'a str> {
        let params = match cb.without_parentheses() {
            Expression::ArrowFunctionExpression(a) => &a.params,
            Expression::FunctionExpression(f) => &f.params,
            _ => return None,
        };
        let first = params.items.first()?;
        match &first.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        }
    }
}

/// Array methods that call their callback before they return, so a local
/// it reads has not changed yet.
const SYNC_CALLBACK_METHODS: &[&str] = &[
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "reduce",
    "reduceRight",
    "some",
    "sort",
    "toSorted",
];

/// Whether `stmts` hold a function that may run after the handler moves on
/// (a `.then`, `setTimeout` or listener callback) -- any nested function but
/// the callback of an array method in [`SYNC_CALLBACK_METHODS`] -- or an
/// `await`, whose continuation also runs later. A local
/// such a function reads is copied into a scratch key first, since its
/// substituted initializer would read the store when the callback runs.
fn stmts_have_nested_function(stmts: &[Statement<'_>]) -> bool {
    #[derive(Default)]
    struct Finder {
        found: bool,
    }
    impl<'a> Visit<'a> for Finder {
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            let sync = call
                .callee
                .as_member_expression()
                .and_then(|mem| mem.static_property_name())
                .is_some_and(|name| SYNC_CALLBACK_METHODS.contains(&name));
            if !sync {
                walk::walk_call_expression(self, call);
                return;
            }
            self.visit_expression(&call.callee);
            for arg in &call.arguments {
                match arg.as_expression().map(Expression::without_parentheses) {
                    Some(Expression::ArrowFunctionExpression(arrow)) => {
                        self.visit_arrow_function_body(&arrow.body);
                    }
                    Some(Expression::FunctionExpression(func)) => {
                        if let Some(body) = &func.body {
                            self.visit_function_body(body);
                        }
                    }
                    _ => self.visit_argument(arg),
                }
            }
        }

        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {
            self.found = true;
        }

        fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {
            self.found = true;
        }

        // What follows an `await` runs later too (`lower/try_catch.rs`).
        fn visit_await_expression(&mut self, _: &AwaitExpression<'a>) {
            self.found = true;
        }
    }
    let mut finder = Finder::default();
    for stmt in stmts {
        finder.visit_statement(stmt);
    }
    finder.found
}

/// What an Enter guard ([`enter_guard_of_statements`]) guards.
enum EnterGuarded<'a> {
    /// The consequent of `if (test) ...`.
    Statement(&'a Statement<'a>),
    /// The right side of `test && ...`.
    Expression(&'a Expression<'a>),
}

/// The test and the guarded part of a handler body that is exactly one
/// guard: an `if` without `else` (empty statements aside) or an expression
/// statement that [`enter_guard_of_expression`] accepts.
fn enter_guard_of_statements<'a>(
    stmts: &'a [Statement<'a>],
) -> Option<(&'a Expression<'a>, EnterGuarded<'a>)> {
    let mut rest = stmts.iter().filter(|stmt| !matches!(stmt, Statement::EmptyStatement(_)));
    let (Some(stmt), None) = (rest.next(), rest.next()) else {
        return None;
    };
    match stmt {
        Statement::IfStatement(if_stmt) if if_stmt.alternate.is_none() => {
            Some((&if_stmt.test, EnterGuarded::Statement(&if_stmt.consequent)))
        }
        Statement::ExpressionStatement(es) => enter_guard_of_expression(&es.expression),
        _ => None,
    }
}

/// The test and the guarded part of `test && body`.
fn enter_guard_of_expression<'a>(
    expr: &'a Expression<'a>,
) -> Option<(&'a Expression<'a>, EnterGuarded<'a>)> {
    match expr.without_parentheses() {
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
            Some((&logical.left, EnterGuarded::Expression(&logical.right)))
        }
        _ => None,
    }
}

/// A `COMMAND_TYPE_CONDITIONAL` running `then_cmds` when `cond` is `true` and
/// `else_cmds` otherwise ([`Lowerer::predicate_commands`]).
pub(super) fn conditional_command(
    cond: ProtoExpr,
    then_cmds: Vec<Command>,
    else_cmds: Vec<Command>,
) -> Command {
    let mut cp = layout_rust_proto::ConditionalParams::new();
    cp.set_condition(cond);
    for c in then_cmds {
        cp.then_commands_mut().push(c);
    }
    for c in else_cmds {
        cp.else_commands_mut().push(c);
    }
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Conditional);
    cmd.set_conditional_params(cp);
    cmd
}
