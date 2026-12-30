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

//! The script fold (plan item 4.1): a `VisitMut` over a copy of the source
//! AST that rewrites, in place, every name that will not exist where the
//! script runs, strips the TypeScript, and leaves a tree `oxc_codegen`
//! prints (`script/emit.rs`).
//!
//! The copy is made with `clone_in_with_semantic_ids`, so every reference
//! still carries the id `oxc_semantic` gave it in its module. That is what
//! decides *locals*: a name whose reference resolves to a symbol declared
//! inside the copied fragment (a parameter, a `const`, a `catch` binding, a
//! function) is the script's own and is never rewritten, whatever the
//! component calls it. A handler's first parameter is bound to what the
//! runtime hands the payload; an updater's parameter to the store read.
//! Every other name resolves by its spelling, in one fixed order
//! (`resolve_identifier`): a prop or constant is substituted (the writer's
//! expression, copied and folded in the writer's view and module, so its own
//! names read where they were written), a state value becomes
//! `Aether.read("k")`, a setter call `Aether.write("k", v)` and a setter
//! passed as a value `(v) => Aether.write("k", v)`, a `useRef` binding
//! `Aether.ref("id")`, and a helper -- in a handler payload, which runs
//! outside the module -- `Aether.helpers.name`; inside the module a helper
//! is the declaration beside it. The three `Aether` names are the store
//! contract every executor defines (`shapes.rs`).
//!
//! Symbol and reference ids are per module. The fold tracks the module of
//! the fragment it is walking and switches when it descends into a value
//! written elsewhere; a reference is only ever resolved against the scoping
//! of the module it was parsed in.
//!
//! What no rewrite can make faithful is reported (`AE2106`) where it is
//! written and otherwise left as it is: JSX in a script, TypeScript's `enum`
//! and `namespace`, an assignment to a name the script reads through the
//! store, `with`, `eval`, `Function(..)`, and `arguments` outside a
//! `function` of the script's own ([`Fold::refuse_dynamic_code`]).

use super::super::static_eval::StaticSeg;
use super::super::*;
use super::shapes::{needs_template, Shapes};
use super::ScriptKind;
use oxc_allocator::{ReplaceWith, TakeIn, Vec as ArenaVec};
use oxc_ast_visit::{walk_mut, Visit, VisitMut};
use oxc_syntax::scope::ScopeFlags;

/// A symbol of one module.
pub(super) type SymbolKey = (ModuleId, SymbolId);

/// What a parameter the fold binds itself stands for.
#[derive(Clone)]
pub(super) enum ParamValue {
    /// The handler's own event, as the runtime passes it: `event`.
    Event,
    /// The value a value callback hands its handler: `Aether?.$event?.value`.
    EventValue,
    /// The arguments an agent tool hands its `execute` handler: `event?.args`.
    EventArgs,
}

/// One construct the fold had to report (AE2106), with the module whose
/// file the span belongs to.
pub(super) struct Fallback {
    pub(super) module: ModuleId,
    pub(super) message: String,
    pub(super) span: Span,
}

pub(super) struct Fold<'c, 'a> {
    pub(super) cx: &'c Lowerer<'a>,
    pub(super) sh: Shapes<'a>,
    pub(super) kind: ScriptKind,
    /// The module whose scoping resolves the references of the fragment
    /// being walked.
    pub(super) module: ModuleId,
    /// The view props and constants are read through.
    pub(super) view: View,
    /// Symbols declared inside the copied fragments: the script's own names.
    pub(super) locals: HashSet<SymbolKey>,
    /// Parameters the fold binds to something other than their name.
    pub(super) params: Vec<(SymbolKey, ParamValue)>,
    /// (View, name) pairs whose bound expression is being folded, innermost
    /// last: a reference back to one from inside its own expression in the
    /// same view stays the bare name instead of expanding without end.
    substituting: Vec<(View, String)>,
    /// How many `function`s -- not arrows -- the walk is inside. At zero,
    /// `arguments` is the wrapper the runtime runs the script in, not
    /// anything the developer wrote.
    functions: u32,
    pub(super) fallbacks: Vec<Fallback>,
    /// Nodes visited by the screen's scripts so far, this fold included:
    /// the count starts where the previous fold left it.
    pub(super) nodes: u32,
    /// Where the node budget ran out, if it did.
    pub(super) overflow: Option<(ModuleId, Span)>,
    /// Inside a function body that reads state after a setter wrote it:
    /// each such key with the `const` its snapshot is bound to
    /// ([`Self::visit_snapshotted`]). Empty everywhere else.
    snapshots: Vec<(String, String)>,
    /// Re-entrancy guard while folding an enclosing `lang={expr}` expression.
    scoping_locale: bool,
    /// Folding a stripped constant written back into the module
    /// ([`Lowerer::project_stripped_constants`]): its markup and component
    /// references become `null` instead of being reported.
    pub(super) project_markup: bool,
    /// Custom-hook JS functions lazily folded during this fold pass, to be
    /// appended into `script_module` / `Aether.helpers` once the fold finishes.
    pub(super) hoisted_hook_fns: Vec<custom_hooks::HoistedHookFn<'a>>,
}

impl<'c, 'a> Fold<'c, 'a> {
    pub(super) fn new(cx: &'c Lowerer<'a>, kind: ScriptKind, module: ModuleId, view: View) -> Self {
        Self {
            cx,
            sh: Shapes::new(cx.allocator),
            kind,
            module,
            view,
            locals: HashSet::new(),
            params: Vec::new(),
            substituting: Vec::new(),
            functions: 0,
            fallbacks: Vec::new(),
            nodes: cx.budget.script_nodes,
            overflow: None,
            snapshots: Vec::new(),
            scoping_locale: false,
            project_markup: false,
            hoisted_hook_fns: Vec::new(),
        }
    }

    /// What a finished fold has to report: its AE2106 findings, where the
    /// node budget ran out if it did, and the screen's node count as it
    /// leaves it. Consumes the fold, and with it its borrow of the compiler.
    pub(super) fn into_findings(self) -> (Vec<Fallback>, Option<(ModuleId, Span)>, u32) {
        (self.fallbacks, self.overflow, self.nodes)
    }

    // ---- budget and reporting ------------------------------------------------

    fn tick(&mut self, span: Span) {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > limits::MAX_SCRIPT_NODES && self.overflow.is_none() {
            self.overflow = Some((self.module, span));
        }
    }

    fn overflowed(&self) -> bool {
        self.overflow.is_some()
    }

    pub(super) fn fallback(&mut self, message: String, span: Span) {
        self.fallbacks.push(Fallback { module: self.module, message, span });
    }

    /// Refuses a script read or write of `key` when it is per-row state of a
    /// keyed repeater (`state.<key>[String(rowKey)]`): the store holds one map
    /// for every row, and a script cannot name the row whose entry it means,
    /// so `Aether.read` / `Aether.write` would see or replace every row's
    /// value. Returns whether it refused.
    fn refuse_repeater_scoped(&mut self, name: &str, key: &str, span: Span) -> bool {
        let base = key.strip_prefix("state.").unwrap_or(key);
        if !self.cx.state.repeater_scoped.contains_key(base) {
            return false;
        }
        self.fallback(
            format!(
                "`{name}` is per-row state of a keyed repeater item, which only typed handlers and bindings can read or write; a script cannot address the row it belongs to. Keep the handler to state updates and native commands, or keep the state in the parent keyed by item id (`openById[item.id]`)."
            ),
            span,
        );
        true
    }

    /// The constructs no rewrite makes faithful, reported where they are
    /// written and otherwise left as they are. `eval(..)` and `Function(..)`
    /// compile text the fold never sees, so a state value, prop or helper
    /// named inside it is not rewritten and does not exist where the script
    /// runs; `arguments` outside a `function` of the script's own is the
    /// wrapper the runtime runs the script in. Only the globals: a local
    /// named `eval` or `Function` is the developer's. (`with` is a
    /// statement, refused in [`VisitMut::visit_statement`].)
    fn refuse_dynamic_code(&mut self, expr: &Expression<'a>) {
        const FUNCTION: &str = "`Function(...)` evaluates code at runtime, so state, props, and helpers inside it are not rewritten. Define a normal function instead.";
        match expr {
            Expression::Identifier(ident) if self.is_global(ident, "eval") => self.fallback(
                "`eval` evaluates code at runtime, so state, props, and helpers inside it are not rewritten. Compute the value directly instead.".to_owned(),
                ident.span,
            ),
            Expression::Identifier(ident) if self.functions == 0 && self.is_global(ident, "arguments") => self.fallback(
                "`arguments` at the top level of a handler refers to the runtime wrapper, not handler parameters. Declare explicit parameters instead.".to_owned(),
                ident.span,
            ),
            Expression::NewExpression(new) => {
                if let Expression::Identifier(ident) = new.callee.get_inner_expression() {
                    if self.is_global(ident, "Function") {
                        self.fallback(FUNCTION.to_owned(), new.span);
                    }
                }
            }
            Expression::CallExpression(call) => {
                if let Expression::Identifier(ident) = call.callee.get_inner_expression() {
                    if self.is_global(ident, "Function") {
                        self.fallback(FUNCTION.to_owned(), call.span);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether `ident` is the global `name`: spelled so, and resolving to no
    /// symbol of the module.
    fn is_global(&self, ident: &IdentifierReference<'a>, name: &str) -> bool {
        ident.name.as_str() == name && self.symbol_of(ident).is_none()
    }

    /// What the declaration `ident` resolves to is, if the compiler has
    /// classified it: the hook that bound it, the helper it is. Resolved in
    /// the module being walked, which `substitute` switches to the writer's
    /// for an expression copied from another module. A global, an undeclared
    /// name or a node the fold built is `None`.
    fn binding(&self, ident: &IdentifierReference<'_>) -> Option<&Binding<'a>> {
        self.cx.binding_of_in_view(self.module, ident, self.view.body)
    }

    // ---- symbols ----------------------------------------------------------------

    /// The symbol `ident` names in the module being walked; `None` for a
    /// global, an undeclared name, or a node the fold built.
    pub(super) fn symbol_of(&self, ident: &IdentifierReference<'_>) -> Option<SymbolKey> {
        let reference_id = ident.reference_id.get()?;
        let scoping = &self.cx.graph.modules[self.module.index()].scoping;
        scoping.get_reference(reference_id).symbol_id().map(|symbol| (self.module, symbol))
    }

    pub(super) fn is_local(&self, ident: &IdentifierReference<'_>) -> bool {
        match self.symbol_of(ident) {
            Some(key) => self.locals.contains(&key) || self.params.iter().any(|(k, _)| *k == key),
            None => false,
        }
    }

    pub(super) fn param_value(&self, key: SymbolKey) -> Option<ParamValue> {
        self.params.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    }

    /// Records every symbol `expr` declares as a local.
    pub(super) fn collect_locals_expr(&mut self, expr: &Expression<'a>, module: ModuleId) {
        DeclaredSymbols { module, out: &mut self.locals }.visit_expression(expr);
    }

    /// Records the symbols `stmt` declares as locals. At the top level of
    /// the module the statement's own names are left out: a helper or
    /// module constant is resolved by name like every reference to it (the
    /// declaration beside it in the module, `Aether.helpers.name` in a
    /// payload), and only what is declared inside it -- parameters, body
    /// locals -- is a local.
    pub(super) fn collect_locals_stmt(
        &mut self,
        stmt: &Statement<'a>,
        module: ModuleId,
        top_level: bool,
    ) {
        let mut collector = DeclaredSymbols { module, out: &mut self.locals };
        if !top_level {
            collector.visit_statement(stmt);
            return;
        }
        if let Statement::ExportDefaultDeclaration(export) = stmt {
            match &export.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                    collector.visit_formal_parameters(&func.params);
                    if let Some(body) = &func.body {
                        collector.visit_function_body(body);
                    }
                }
                oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                    if let Some(heritage) = &class.heritage {
                        collector.visit_expression(&heritage.expression);
                    }
                    collector.visit_class_body(&class.body);
                }
                oxc_ast::ast::ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {}
                _ => {
                    if let Some(expr) = export.declaration.as_expression() {
                        collector.visit_expression(expr);
                    }
                }
            }
            return;
        }
        let declaration = match stmt {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        match declaration {
            Some(Declaration::VariableDeclaration(decl)) => {
                for declarator in &decl.declarations {
                    if let Some(init) = &declarator.init {
                        collector.visit_expression(init);
                    }
                }
            }
            Some(Declaration::FunctionDeclaration(func)) => {
                collector.visit_formal_parameters(&func.params);
                if let Some(body) = &func.body {
                    collector.visit_function_body(body);
                }
            }
            Some(Declaration::ClassDeclaration(class)) => {
                if let Some(heritage) = &class.heritage {
                    collector.visit_expression(&heritage.expression);
                }
                collector.visit_class_body(&class.body);
            }
            Some(_) => {}
            None => collector.visit_statement(stmt),
        }
    }

    // ---- what a free name is ---------------------------------------------------

    /// The name the script module declares what `ident` names under, when
    /// that is a helper or module constant the module has: by symbol -- the
    /// declaration the reference resolves to, followed through imports --
    /// so a name two declarations share reaches the one it means, and an
    /// import alias (`fmtA`) the declaration it binds (`fmt`). A node the
    /// fold built, which resolves to no symbol, goes by its spelling.
    pub(super) fn helper_name_of(&self, ident: &IdentifierReference<'_>) -> Option<&'c str> {
        let cx: &'c Lowerer<'a> = self.cx;
        match self.symbol_of(ident) {
            Some(key) => cx.emitted_name(key),
            None => {
                let name = ident.name.as_str();
                cx.helpers.known.get(name).map(String::as_str)
            }
        }
    }

    /// When folding a handler payload, returns the emitted `Aether.helpers` name
    /// if `ident` refers to a mutable (`let`/`var`) module-level variable
    /// declared in the current module (not shadowed by a local or prop).
    fn mutable_helper_name(&self, ident: &IdentifierReference<'_>) -> Option<&'c str> {
        if !matches!(self.kind, ScriptKind::Handler)
            || self.is_local(ident)
            || self.is_substituted(ident.name.as_str())
        {
            return None;
        }
        let key = self.symbol_of(ident)?;
        let canonical = self.cx.canonical_symbol(key);
        if canonical.0 != self.module || !self.cx.helpers.mutable_symbols.contains(&canonical) {
            return None;
        }
        self.cx.emitted_name(key)
    }

    /// The prop or component constant `name` is bound to, with the view it
    /// was written in. While a component is being lowered that is the frames
    /// in sight from the current view; once lowering has finished and the
    /// body's helpers are being hoisted into the module, no frame is open and
    /// the root component's constants stand in.
    fn bound_value(&self, name: &str) -> Option<Bound<'a>> {
        if self.view.frame.is_none() && self.cx.scope.view.frame.is_none() {
            self.cx.scope.root_values.get(name).copied()
        } else {
            self.cx.bound_in(name, self.view)
        }
    }

    /// Whether `name` is substituted with a bound value (an expression other
    /// than the name itself in the same view, or a literal).
    fn is_substituted(&self, name: &str) -> bool {
        match self.bound_value(name) {
            None => false,
            Some(bound) => match bound.value {
                BoundValue::JsxElement(_)
                | BoundValue::JsxFragment(_)
                | BoundValue::JsxChildren(_)
                | BoundValue::Local => false,
                BoundValue::Expression(e) => {
                    !(bound.view == self.view
                        && matches!(
                            e.get_inner_expression(),
                            Expression::Identifier(id) if id.name.as_str() == name
                        ))
                }
                _ => true,
            },
        }
    }

    /// What the script tier rewrites the free name `ident` into, if
    /// anything. `None` means the name is copied as written.
    fn rewritten_role(&self, ident: &IdentifierReference<'a>) -> Option<ScriptRole> {
        if self.is_substituted(ident.name.as_str()) {
            return Some(ScriptRole::BoundValue);
        }
        match self.binding(ident)? {
            Binding::StateValue { .. } | Binding::ResourceRefetch { .. } => {
                Some(ScriptRole::StateValue)
            }
            Binding::StateSetter { .. } if matches!(self.kind, ScriptKind::Handler) => {
                Some(ScriptRole::StateSetter)
            }
            _ => None,
        }
    }

    /// The state key a write to the bare name `ident` lands on: a `useState`
    /// value or a hook alias, unless a prop or constant of that name shadows
    /// it. `None` for anything the script does not spell as a store read.
    fn state_write_key(&self, ident: &IdentifierReference<'a>) -> Option<String> {
        if self.is_substituted(ident.name.as_str()) {
            return None;
        }
        match self.binding(ident)? {
            Binding::StateValue { key } => Some(key.clone()),
            _ => None,
        }
    }

    /// [`Self::state_write_key`] for an assignment target: a bare name that
    /// is not a local, under any TypeScript wrapper.
    fn state_write_target(&self, target: &AssignmentTarget<'a>) -> Option<String> {
        self.state_write_simple_target(target.as_simple_assignment_target()?)
    }

    fn state_write_simple_target(&self, target: &SimpleAssignmentTarget<'a>) -> Option<String> {
        let ident = simple_target_identifier(target)?;
        if self.is_local(ident) {
            return None;
        }
        self.state_write_key(ident)
    }

    /// The setter bound to the same state key as the value `ident`, for a
    /// hint: the first by name, anywhere in the graph.
    fn setter_for(&self, ident: &IdentifierReference<'a>) -> Option<&str> {
        let Some(Binding::StateValue { key }) = self.binding(ident) else {
            return None;
        };
        self.cx
            .bindings_named()
            .filter(|(_, binding)| matches!(binding, Binding::StateSetter { key: k } if k == key))
            .map(|(name, _)| name)
            .min()
    }

    /// A component named in a script (plan item 1.14): inlined where its tag
    /// is written, it does not exist where the script runs.
    fn is_component_ref(&self, ident: &IdentifierReference<'a>) -> bool {
        self.cx.components.names.contains(ident.name.as_str())
            || matches!(
                self.binding(ident),
                Some(Binding::Component { .. } | Binding::ComponentExpr)
            )
    }

    fn note_component(&mut self, ident: &IdentifierReference<'a>) {
        let name = ident.name.as_str();
        if !self.is_component_ref(ident) {
            return;
        }
        self.fallback(
            format!(
                "`{name}` is a component and is inlined at JSX call sites, so it does not exist at runtime in scripts. Render `<{name} />` in JSX, or move shared logic into a helper function."
            ),
            ident.span,
        );
    }

    /// The left side of `name = ...` / `name++` that is not a store write:
    /// a setter, prop or constant cannot be assigned, and a state value only
    /// by an assignment or update of its own. Reported (AE2106); the name is
    /// left as written, which is what a permissive compile ships.
    fn check_assignment_name(&mut self, ident: &IdentifierReference<'a>) {
        if self.is_local(ident) {
            return;
        }
        let name = ident.name.as_str();
        let role = if matches!(self.binding(ident), Some(Binding::StateSetter { .. })) {
            Some(ScriptRole::StateSetter)
        } else {
            self.rewritten_role(ident)
        };
        let Some(role) = role else { return };
        let hint = match role {
            ScriptRole::StateValue if self.state_write_key(ident).is_some() => {
                match self.setter_for(ident) {
                    Some(setter) => {
                        format!(" Assign it in a statement of its own, or call `{setter}(...)`.")
                    }
                    None => " Assign it in a statement of its own.".to_owned(),
                }
            }
            ScriptRole::StateValue | ScriptRole::StateSetter => String::new(),
            ScriptRole::BoundValue => " Copy it into a local first.".to_owned(),
        };
        let message = format!(
            "`{name}` is {} and cannot be assigned in a handler script.{hint}",
            role.describe()
        );
        self.fallback(message, ident.span);
    }

    // ---- resolution -------------------------------------------------------------

    /// What a bare `ident` in expression position becomes, or `None` to keep
    /// the name as written. Resolution order, first match wins: a parameter
    /// the fold bound; a local of the script; a prop or component constant;
    /// what its declaration is classified as -- a state value or hook alias,
    /// a setter, a router alias, a resource `refetch`, a `useRef` binding;
    /// a helper or module constant; a legacy platform global.
    /// If `expr` in `view` is a registered custom-hook callable, ensures it is
    /// folded once into `script_module` / `Aether.helpers` and returns its
    /// hoisted identifier name (`__ae_hook_<inst>__<name>`).
    pub(super) fn maybe_hoist_custom_hook_fn(
        &mut self,
        view: View,
        expr: &'a Expression<'a>,
    ) -> Option<String> {
        if !self.cx.opts.scripting {
            return None;
        }
        let body = view.body?;
        let (callable, _) = modules::unwrap_callable_expr(expr);
        let ptr = callable as *const Expression<'a> as usize;
        let claim = self.cx.helpers.custom_hook_fns.claim_for_hoist(body, ptr)?;
        match claim {
            custom_hooks::HoistClaim::AlreadyEmitted(name) => Some(name),
            custom_hooks::HoistClaim::EmitNow { hoisted_name, fn_view, fn_module, fn_expr } => {
                let mut inner = Fold::new(self.cx, ScriptKind::Module, fn_module, fn_view);
                inner.nodes = self.nodes;
                let folded = inner.folded_copy(fn_expr);
                let inner_hoisted = std::mem::take(&mut inner.hoisted_hook_fns);
                let (fallbacks, overflow, nodes) = inner.into_findings();
                self.nodes = nodes;
                self.fallbacks.extend(fallbacks);
                if self.overflow.is_none() {
                    self.overflow = overflow;
                }
                self.hoisted_hook_fns.extend(inner_hoisted);
                let stmt = self.sh.const_named(&hoisted_name, folded);
                self.hoisted_hook_fns.push(custom_hooks::HoistedHookFn {
                    hoisted_name: hoisted_name.clone(),
                    stmt,
                    fn_view,
                    fn_module,
                    fn_expr,
                });
                Some(hoisted_name)
            }
        }
    }

    fn resolve_identifier(&mut self, ident: &IdentifierReference<'a>) -> Option<Expression<'a>> {
        let name = ident.name.as_str();
        if self.substituting.iter().any(|(v, n)| *v == self.view && n == name) {
            return None;
        }
        if let Some(key) = self.symbol_of(ident) {
            if let Some(value) = self.param_value(key) {
                return Some(self.param_expr(&value));
            }
            if self.locals.contains(&key) {
                return None;
            }
        }
        if self.project_markup && self.is_component_ref(ident) {
            return Some(self.sh.null_lit());
        }
        self.note_component(ident);

        if let Some(bound) = self.bound_value(name) {
            match bound.value {
                BoundValue::Expression(expr) => {
                    if let Some(hoisted_name) = self.maybe_hoist_custom_hook_fn(bound.view, expr) {
                        return Some(match self.kind {
                            ScriptKind::Handler => self.sh.helper(&hoisted_name),
                            ScriptKind::Module => self.sh.ident(&hoisted_name),
                        });
                    }
                    if let Expression::Identifier(id) = expr.get_inner_expression() {
                        if let Some(&(orig_expr, orig_view)) =
                            self.cx.state.cel_derived_ast.get(id.name.as_str())
                        {
                            let sub_view = if self.view.body == orig_view.body {
                                self.view
                            } else {
                                orig_view
                            };
                            return Some(self.substitute(name, orig_expr, sub_view));
                        }
                    }
                    let is_self_ref = bound.view == self.view
                        && matches!(
                            expr.get_inner_expression(),
                            Expression::Identifier(id) if id.name.as_str() == name
                        );
                    if !is_self_ref {
                        return Some(self.substitute(name, expr, bound.view));
                    }
                }
                BoundValue::String(s) => return Some(self.sh.str_lit(&s)),
                BoundValue::Number(n) => return Some(self.sh.num(n)),
                BoundValue::Bool(b) => return Some(self.sh.bool_lit(b)),
                BoundValue::Null => return Some(self.sh.null_lit()),
                BoundValue::JsxElement(_)
                | BoundValue::JsxFragment(_)
                | BoundValue::JsxChildren(_)
                | BoundValue::Local
                | BoundValue::PropMap(_) => {}
            }
        }
        if let Some(&(orig_expr, orig_view)) = self.cx.state.cel_derived_ast.get(name) {
            let sub_view = if self.view.body == orig_view.body { self.view } else { orig_view };
            return Some(self.substitute(name, orig_expr, sub_view));
        }
        if name.starts_with("__ae_derived_") && self.cx.state.initial.contains_key(name) {
            return Some(self.state_read(name));
        }
        match self.binding(ident) {
            Some(Binding::StateValue { key }) => {
                if key == crate::expr::lower::KEY_SYS_WINDOW_DIMENSIONS {
                    // No client publishes the pseudo key: the prelude's hook
                    // builds the object from the live viewport keys.
                    return Some(self.sh.call(self.sh.ident("useWindowDimensions"), [], false));
                }
                if key == "sys.auth" {
                    return Some(self.sh.call(self.sh.ident("useAuth"), [], false));
                }
                if key == "sys.notifications" {
                    return Some(self.sh.call(self.sh.ident("useNotifications"), [], false));
                }
                let key = key.clone();
                self.refuse_repeater_scoped(name, &key, ident.span);
                return Some(self.state_read(&key));
            }
            Some(Binding::AuthAction(op)) => {
                use layout_rust_proto::auth_params::Op;
                let method = match *op {
                    Op::AuthOpSignIn => "signIn",
                    Op::AuthOpSignOut => "signOut",
                    Op::AuthOpSwitchAccount => "switchAccount",
                    _ => "refresh",
                };
                return Some(self.sh.optional_path(self.sh.ident("Aether"), ["auth", method]));
            }
            Some(Binding::NotificationsAction(op)) => {
                use layout_rust_proto::notifications_params::Op;
                let method = match *op {
                    Op::NotificationsOpRegister => "register",
                    Op::NotificationsOpUnregister => "unregister",
                    _ => "requestPermission",
                };
                return Some(
                    self.sh.optional_path(self.sh.ident("Aether"), ["notifications", method]),
                );
            }
            // A setter as a value (a call is rewritten whole, see
            // `fold_setter_call`): the module binds each as a `const`; a
            // handler payload, which runs outside the module, spells it. So
            // does the module for an inlined component's setter, which is
            // one per instance and has no `const` (`module_bindings_named`).
            Some(Binding::StateSetter { key }) => {
                let key = key.clone();
                self.refuse_repeater_scoped(name, &key, ident.span);
                let per_instance = self
                    .symbol_of(ident)
                    .is_some_and(|(module, symbol)| self.cx.is_instance_symbol(module, symbol));
                return match self.kind {
                    ScriptKind::Handler => Some(self.sh.setter(&key)),
                    ScriptKind::Module if per_instance => Some(self.sh.setter(&key)),
                    ScriptKind::Module => None,
                };
            }
            // The module binds each router alias as a `const` too.
            Some(Binding::Router(_)) => return None,
            Some(Binding::ResourceRefetch { resource }) => return Some(self.refetch(resource)),
            // The node the ref is attached to, by the symbol's classification
            // (which follows a ref passed through a prop to the node inside
            // the component). A handler payload is folded where its node is
            // lowered, so a ref whose `ref={..}` is met later in the tree has
            // no node yet -- the gap the typed tier has too
            // (`attached_node_named`) -- and is spelled with the empty id it
            // has, as `Aether.focus("")` was before; the module, folded after
            // the walk, sees every ref attached. Nothing is invented for it:
            // no node carries a ref's name.
            Some(Binding::Ref { target }) => return Some(self.sh.node_ref(target)),
            Some(Binding::I18n) => {
                return Some(self.sh.member(self.sh.ident("Aether"), "i18n", false));
            }
            Some(Binding::I18nReady) => return Some(self.sh.bool_lit(true)),
            Some(Binding::I18nT(scope)) => {
                let scope = scope.clone();
                self.cx.record_i18n_scope_escape(&scope, ident.span);
                return Some(self.sh.member(
                    self.sh.member(self.sh.ident("Aether"), "i18n", false),
                    "t",
                    false,
                ));
            }
            Some(Binding::ModuleNamespace { module, .. }) => {
                let claimed = self.cx.helpers.namespace_names.get(module)?;
                return Some(match self.kind {
                    ScriptKind::Handler => self.sh.helper(claimed),
                    ScriptKind::Module => self.sh.ident(claimed),
                });
            }
            Some(Binding::Import { source })
                if matches!(source.as_str(), "clsx" | "clsx/lite" | "classnames") =>
            {
                return Some(self.sh.ident("clsx"));
            }
            _ => {}
        }
        if name == "router" {
            return None;
        }
        if let Some(emitted) = self.helper_name_of(ident) {
            // The module publishes each helper on `Aether.helpers` as it
            // declares it; inside the module the declaration is in scope,
            // under the name it claimed (`visit_identifier_reference`).
            return match self.kind {
                ScriptKind::Handler => Some(self.sh.helper(emitted)),
                ScriptKind::Module => None,
            };
        }
        match name {
            "haptic" | "camera" | "clipboard" | "share" | "dialog" | "sys" | "navigate"
            | "storage" | "session" => Some(self.global_fallback(name)),
            "i18n" | "i18next" => Some(self.sh.member(self.sh.ident("Aether"), "i18n", false)),
            _ => None,
        }
    }

    /// A read of a stripped constant ([`Helpers::stripped`]) through fixed
    /// keys -- `TABS[0].id`, `TABS.length`, `REGISTRY.a` -- resolved at
    /// build time: the literal it reads, so the script needs no copy of the
    /// constant. A read that ends at markup or a component is reported
    /// (AE2106) and reads `undefined`: neither exists where a script runs.
    /// `None` for anything else, a whole-value read included, which then
    /// spells the name and has the constant written back without its
    /// markup ([`Lowerer::project_stripped_constants`]).
    fn fold_stripped_constant_read(&mut self, expr: &Expression<'a>) -> Option<Expression<'a>> {
        if self.cx.helpers.stripped.is_empty() && self.cx.helpers.projected.is_empty() {
            return None;
        }
        let mut segs: Vec<StaticSeg<'_>> = Vec::new();
        let mut cur = expr.get_inner_expression();
        let root = loop {
            match cur {
                Expression::StaticMemberExpression(mem) => {
                    segs.push(StaticSeg::Key(mem.property.name.as_str()));
                    cur = mem.object.get_inner_expression();
                }
                Expression::ComputedMemberExpression(mem) => {
                    segs.push(match mem.expression.get_inner_expression() {
                        Expression::NumericLiteral(n)
                            if n.value >= 0.0 && n.value.fract() == 0.0 =>
                        {
                            StaticSeg::Index(n.value as usize)
                        }
                        Expression::StringLiteral(s) => StaticSeg::Key(s.value.as_str()),
                        _ => return None,
                    });
                    cur = mem.object.get_inner_expression();
                }
                Expression::Identifier(ident) => break ident,
                _ => return None,
            }
        };
        if segs.is_empty() || self.is_local(root) {
            return None;
        }
        let key = self.cx.canonical_symbol(self.symbol_of(root)?);
        let (init, view) = self.cx.stripped_constant_init(key)?;
        let mut bound = Bound { value: BoundValue::Expression(init), view };
        for seg in segs.into_iter().rev() {
            bound = self.cx.static_member_of(bound, seg)?;
        }
        let markup = match bound.value {
            BoundValue::String(s) => return Some(self.sh.str_lit(s)),
            BoundValue::Number(n) => return Some(self.sh.num(n)),
            BoundValue::Bool(b) => return Some(self.sh.bool_lit(b)),
            BoundValue::Null => return Some(self.sh.null_lit()),
            BoundValue::JsxElement(_) | BoundValue::JsxFragment(_) | BoundValue::JsxChildren(_) => {
                true
            }
            BoundValue::Expression(e) => self.cx.component_choice_in(e, bound.view, 8).is_some(),
            BoundValue::PropMap(_) | BoundValue::Local => false,
        };
        if !markup {
            return None;
        }
        self.fallback(
            format!(
                "`{}` reads markup or a component out of the constant `{}`, which exists only at build time. Read a plain field (an id, a label) and render the markup in JSX instead.",
                expr.span().source_text(self.cx.graph.modules[self.module.index()].source),
                root.name
            ),
            expr.span(),
        );
        Some(self.sh.undefined())
    }

    fn resolve_namespace_object(&self, expr: &Expression<'a>) -> Option<ModuleId> {
        match expr.get_inner_expression() {
            Expression::Identifier(ident) => {
                if self.is_local(ident) || self.is_substituted(ident.name.as_str()) {
                    return None;
                }
                match self.binding(ident)? {
                    Binding::ModuleNamespace { module, .. } => Some(*module),
                    _ => None,
                }
            }
            Expression::StaticMemberExpression(mem) if !mem.optional => {
                let parent_mod = self.resolve_namespace_object(&mem.object)?;
                self.cx.graph.modules[parent_mod.index()]
                    .exported_namespaces
                    .get(mem.property.name.as_str())
                    .copied()
            }
            _ => None,
        }
    }

    fn fold_namespace_member(&mut self, expr: &Expression<'a>) -> Option<Expression<'a>> {
        let Expression::StaticMemberExpression(mem) = expr else {
            return None;
        };
        if mem.optional {
            return None;
        }
        let ns_mod = self.resolve_namespace_object(&mem.object)?;
        let prop = mem.property.name.as_str();
        let module_info = &self.cx.graph.modules[ns_mod.index()];
        if let Some(&target_key) = module_info.export_targets.get(prop) {
            let (target_mod, target_sym) = self.cx.canonical_symbol(target_key);
            if matches!(
                self.cx.graph.modules[target_mod.index()].symbols.get(target_sym),
                Some(Binding::Component { .. } | Binding::ComponentExpr)
            ) {
                self.fallback(
                    format!(
                        "`{prop}` is a component and is inlined at JSX call sites, so it does not exist at runtime in scripts. Render `<{prop} />` in JSX, or move shared logic into a helper function."
                    ),
                    mem.span,
                );
                return None;
            }
            let claimed = self.cx.emitted_name(target_key)?;
            return Some(match self.kind {
                ScriptKind::Handler => self.sh.helper(claimed),
                ScriptKind::Module => self.sh.ident(claimed),
            });
        }
        if let Some(&child_mod) = module_info.exported_namespaces.get(prop) {
            let claimed = self.cx.helpers.namespace_names.get(&child_mod)?;
            return Some(match self.kind {
                ScriptKind::Handler => self.sh.helper(claimed),
                ScriptKind::Module => self.sh.ident(claimed),
            });
        }
        None
    }

    /// Resolves a static/indexed member access on a whole-object custom hook
    /// binding (e.g. `const form = useForm(); form.submit(...)` or `form.text`)
    /// directly to the hook's returned leaf expression instead of materializing
    /// the entire returned object literal at every member access.
    fn resolve_custom_hook_member_expr(
        &self,
        expr: &Expression<'a>,
    ) -> Option<(&'a str, &'a Expression<'a>, View)> {
        let mut segs: Vec<PathSeg<'a>> = Vec::new();
        let mut cur = expr.get_inner_expression();
        let root = loop {
            match cur {
                Expression::StaticMemberExpression(mem) if !mem.optional => {
                    segs.push(PathSeg::Prop(mem.property.name.as_str()));
                    cur = mem.object.get_inner_expression();
                }
                Expression::ComputedMemberExpression(mem) if !mem.optional => {
                    segs.push(match mem.expression.get_inner_expression() {
                        Expression::NumericLiteral(n)
                            if n.value >= 0.0 && n.value.fract() == 0.0 =>
                        {
                            PathSeg::Index(n.value as usize)
                        }
                        Expression::StringLiteral(s) => PathSeg::Prop(s.value.as_str()),
                        _ => return None,
                    });
                    cur = mem.object.get_inner_expression();
                }
                Expression::Identifier(ident) => break ident,
                _ => return None,
            }
        };
        if segs.is_empty() || self.is_local(root) {
            return None;
        }
        let root_name = root.name.as_str();
        if self.substituting.iter().any(|(v, n)| *v == self.view && n == root_name) {
            return None;
        }
        let bound = self.bound_value(root_name)?;
        let BoundValue::Expression(root_expr) = bound.value else {
            return None;
        };
        if !bound.view.body.is_some_and(|b| self.cx.scope.custom_hook_bodies.contains(&b)) {
            return None;
        }
        segs.reverse();
        let (leaf_expr, leaf_view) =
            self.cx.resolve_custom_hook_member(root_expr, bound.view, &segs, 8)?;
        Some((root_name, leaf_expr, leaf_view))
    }

    fn fold_custom_hook_member(&mut self, expr: &Expression<'a>) -> Option<Expression<'a>> {
        let (root_name, leaf_expr, leaf_view) = self.resolve_custom_hook_member_expr(expr)?;
        if let Some(hoisted_name) = self.maybe_hoist_custom_hook_fn(leaf_view, leaf_expr) {
            return Some(match self.kind {
                ScriptKind::Handler => self.sh.helper(&hoisted_name),
                ScriptKind::Module => self.sh.ident(&hoisted_name),
            });
        }
        Some(self.substitute(root_name, leaf_expr, leaf_view))
    }

    /// The state key the setter `ident` writes, when `ident` is one that
    /// the script does not bind itself and no non-setter prop or constant
    /// shadows (following prop aliases like `<Child setCount={setCount} />`).
    fn setter_key(&self, ident: &IdentifierReference<'a>) -> Option<String> {
        if self.is_local(ident) {
            return None;
        }
        let mut cur_view = self.view;
        let mut cur_module = self.module;
        let mut cur_ident = ident;
        let mut hops = 0usize;
        loop {
            if hops >= 16 {
                return None;
            }
            hops += 1;
            let name = cur_ident.name.as_str();
            if self.substituting.iter().any(|(v, n)| *v == cur_view && n == name) {
                return None;
            }
            if let Some(bound) = self.cx.bound_in(name, cur_view) {
                match bound.value {
                    BoundValue::Expression(expr) => {
                        if let Expression::Identifier(next_id) = expr.get_inner_expression() {
                            if bound.view == cur_view && next_id.name.as_str() == name {
                                // Self-reference in same view; fall through to binding check.
                            } else {
                                cur_view = bound.view;
                                cur_module = self.module_of(cur_view);
                                cur_ident = next_id;
                                continue;
                            }
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
            return match self.cx.binding_of_in_view(cur_module, cur_ident, cur_view.body)? {
                Binding::StateSetter { key } => Some(key.clone()),
                _ => None,
            };
        }
    }

    /// The writer's expression for a prop or constant, copied and folded in
    /// the writer's view and module, with `(reader_view, name)` guarded
    /// against expanding into itself.
    fn substitute(&mut self, name: &str, expr: &'a Expression<'a>, view: View) -> Expression<'a> {
        let mut copy = expr.clone_in_with_semantic_ids(self.cx.allocator);
        let module = self.module_of(view);
        let reader_view = self.view;
        self.collect_locals_expr(&copy, module);
        let saved = (self.module, self.view);
        self.module = module;
        self.view = view;
        self.substituting.push((reader_view, name.to_owned()));
        self.visit_expression(&mut copy);
        self.substituting.pop();
        (self.module, self.view) = saved;
        copy
    }

    /// The module the expressions of `view` were parsed in.
    fn module_of(&self, view: View) -> ModuleId {
        view.body.map(|body| self.cx.scope.bodies[body.index()].module).unwrap_or(ModuleId::ROUTE)
    }

    pub(super) fn param_expr(&self, value: &ParamValue) -> Expression<'a> {
        match value {
            ParamValue::Event => self.sh.ident("event"),
            ParamValue::EventValue => self.event_value(),
            ParamValue::EventArgs => self.sh.optional_path(self.sh.ident("event"), ["args"]),
        }
    }

    /// `Aether?.$event?.value`.
    pub(super) fn event_value(&self) -> Expression<'a> {
        self.sh.optional_path(self.sh.ident("Aether"), ["$event", "value"])
    }

    // ---- the emitted shapes ------------------------------------------------------

    /// The read of state key `full_key` wherever a compiled script runs:
    /// `Aether.read("K")`. The store is flat on every client, so a dotted
    /// key is the one string it is; which store it lives in (`session.*`,
    /// `storage.*`, `sys.*`) is the runtime's to know. Inside a function
    /// that reads the key after a setter wrote it, the read is the
    /// function's snapshot of it instead ([`Self::visit_snapshotted`]).
    pub(super) fn state_read(&self, full_key: &str) -> Expression<'a> {
        if let Some((_, ident)) = self.snapshots.iter().find(|(key, _)| key == full_key) {
            return self.sh.ident(ident);
        }
        self.sh.read(full_key)
    }

    /// The statements of one function body, folded: when the body reads a
    /// state value after a setter call wrote it ([`snapshot::stale_read_keys`]),
    /// each such key is read once, into `const __ae_snap_K`, before
    /// anything else runs, and every read of the value in the body reads
    /// that constant, as a React render closure would. Nested functions do
    /// not: they may run later, and read the store
    /// ([`Self::with_live_reads`]).
    pub(super) fn visit_snapshotted(&mut self, stmts: &mut ArenaVec<'a, Statement<'a>>) {
        let outer = std::mem::take(&mut self.snapshots);
        let keys = snapshot::stale_read_keys(&*self, stmts);
        if keys.is_empty() {
            self.visit_statements(stmts);
            self.snapshots = outer;
            return;
        }
        self.snapshots =
            keys.iter().map(|key| (key.clone(), snapshot::snapshot_ident(key))).collect();
        self.visit_statements(stmts);
        let snapshots = std::mem::replace(&mut self.snapshots, outer);
        let sh = self.sh;
        let mut out = sh.vec();
        for (key, ident) in &snapshots {
            out.push(sh.const_named(ident, sh.read(key)));
        }
        for stmt in stmts.drain(..) {
            out.push(stmt);
        }
        *stmts = out;
    }

    /// Runs `f` with no snapshot in force: a nested function reads state
    /// from the store, whatever the body around it snapshotted.
    fn with_live_reads(&mut self, f: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.snapshots);
        f(self);
        self.snapshots = outer;
    }

    /// `Aether.write("K", value)` as a statement.
    fn store_write_stmt(&self, full_key: &str, value: Expression<'a>) -> Statement<'a> {
        self.sh.expr_stmt(self.sh.write(full_key, value))
    }

    /// `(() => Aether?.fetchResource?.(ID, undefined, true))`.
    fn refetch(&self, resource_id: &str) -> Expression<'a> {
        let sh = self.sh;
        let callee = sh.member(sh.ident("Aether"), "fetchResource", true);
        let call =
            sh.call(callee, [sh.str_lit(resource_id), sh.undefined(), sh.bool_lit(true)], true);
        sh.arrow_expr([], sh.chain(call))
    }

    /// `(typeof N !== 'undefined' ? N : Aether?.N)`, for the shells that
    /// still install a platform global by its bare name.
    fn global_fallback(&self, name: &str) -> Expression<'a> {
        let sh = self.sh;
        sh.cond(
            sh.typeof_defined(name),
            sh.ident(name),
            sh.optional_path(sh.ident("Aether"), [name]),
        )
    }

    // ---- state writes ---------------------------------------------------------------

    /// `count += 1` / `flag = !flag` on a state value: the store write its
    /// setter would make. A compound operator reads the current value first;
    /// a logical one (`||=`, `&&=`, `??=`) keeps its short circuit and writes
    /// only when the operator would. `right` is already folded.
    fn state_assignment(
        &mut self,
        operator: AssignmentOperator,
        full_key: &str,
        right: Expression<'a>,
        as_statement: bool,
    ) -> Folded<'a> {
        let sh = self.sh;
        match (operator.to_logical_operator(), operator.to_binary_operator()) {
            (Some(logical), _) => {
                let read = self.state_read(full_key);
                let write = sh.write(full_key, right);
                let expr = sh.logical(read, logical, write);
                if as_statement {
                    Folded::Statement(sh.expr_stmt(expr))
                } else {
                    Folded::Expression(expr)
                }
            }
            (None, Some(binary)) => {
                let value = sh.binary(self.state_read(full_key), binary, right);
                self.state_write(full_key, value, as_statement)
            }
            (None, None) => self.state_write(full_key, right, as_statement),
        }
    }

    fn state_write(&self, full_key: &str, value: Expression<'a>, as_statement: bool) -> Folded<'a> {
        if as_statement {
            Folded::Statement(self.store_write_stmt(full_key, value))
        } else {
            Folded::Expression(self.sh.write(full_key, value))
        }
    }

    /// `count++` / `--count` on a state value: a store write of the value
    /// plus or minus one. As an expression a prefix form is the new value
    /// and a postfix form the old one, as in JavaScript.
    fn state_update(
        &self,
        operator: UpdateOperator,
        prefix: bool,
        full_key: &str,
        as_statement: bool,
    ) -> Folded<'a> {
        let sh = self.sh;
        let step = match operator {
            UpdateOperator::Increment => BinaryOperator::Addition,
            UpdateOperator::Decrement => BinaryOperator::Subtraction,
        };
        if as_statement || prefix {
            let value = sh.binary(self.state_read(full_key), step, sh.num(1.0));
            return self.state_write(full_key, value, as_statement);
        }
        // ((v) => (Aether.write(K, v + 1), v))(read)
        let write = sh.write(full_key, sh.binary(sh.ident("v"), step, sh.num(1.0)));
        let updater = sh.arrow_expr(["v"], sh.sequence([write, sh.ident("v")]));
        Folded::Expression(sh.call(updater, [self.state_read(full_key)], false))
    }

    /// The statement form of an expression statement that writes state, if
    /// it does.
    fn fold_expression_statement(
        &mut self,
        stmt: &mut ExpressionStatement<'a>,
    ) -> Option<Statement<'a>> {
        unwrap_wrappers(&mut stmt.expression);
        match &mut stmt.expression {
            Expression::AssignmentExpression(assign) => {
                if let Some(key) = self.state_write_target(&assign.left) {
                    self.refuse_repeater_scoped(&key, &key, assign.span);
                    self.visit_expression(&mut assign.right);
                    let right = assign.right.take_in(&self.sh);
                    return self
                        .state_assignment(assign.operator, &key, right, true)
                        .into_statement(self.sh);
                }
                self.fold_element_property_assignment(assign)
            }
            Expression::UpdateExpression(update) => {
                let key = self.state_write_simple_target(&update.argument)?;
                self.refuse_repeater_scoped(&key, &key, update.span);
                self.state_update(update.operator, update.prefix, &key, true)
                    .into_statement(self.sh)
            }
            _ => None,
        }
    }

    /// Rewrites `arr[idx].prop = right` on a local array `arr` (such as a shallow
    /// copy `const next = [...stateArr]`) to `arr[idx] = Object.assign({}, arr[idx], { prop: right
    /// })` so that mutating a field on a shallow-copied state array element replaces the
    /// read-only `AetherNativeView` proxy element instead of silently failing in
    /// non-strict mode.
    fn fold_element_property_assignment(
        &mut self,
        assign: &mut AssignmentExpression<'a>,
    ) -> Option<Statement<'a>> {
        if assign.operator != AssignmentOperator::Assign {
            return None;
        }
        let sh = self.sh;
        if let Some(simple) = assign.left.as_simple_assignment_target_mut() {
            unwrap_target(simple, sh);
        }
        let AssignmentTarget::StaticMemberExpression(mem) = &mut assign.left else {
            return None;
        };
        if mem.optional {
            return None;
        }
        let prop_name = mem.property.name.as_str();
        unwrap_wrappers(&mut mem.object);
        let Expression::ComputedMemberExpression(comp) = &mut mem.object else {
            return None;
        };
        if comp.optional || !is_pure_index_expr(&comp.expression) {
            return None;
        }
        let Expression::Identifier(arr_id) = comp.object.get_inner_expression() else {
            return None;
        };
        if !self.is_local(arr_id) {
            return None;
        }
        self.visit_expression(&mut comp.object);
        self.visit_expression(&mut comp.expression);
        self.visit_expression(&mut assign.right);
        let arr = comp.object.take_in(&sh);
        let idx = comp.expression.take_in(&sh);
        let right = assign.right.take_in(&sh);
        let arr_read = arr.clone_in_with_semantic_ids(self.cx.allocator);
        let idx_read = idx.clone_in_with_semantic_ids(self.cx.allocator);
        let elem_read =
            Expression::new_computed_member_expression(SPAN, arr_read, idx_read, false, &sh);
        let empty_obj = Expression::new_object_expression(SPAN, sh.vec(), &sh);
        let patch_prop = ObjectPropertyKind::new_object_property(
            SPAN,
            PropertyKind::Init,
            PropertyKey::new_static_identifier(SPAN, sh.text(prop_name), &sh),
            right,
            false,
            false,
            false,
            &sh,
        );
        let patch_obj = Expression::new_object_expression(SPAN, sh.vec_from([patch_prop]), &sh);
        let cloned = sh.call(
            sh.member(sh.ident("Object"), "assign", false),
            [empty_obj, elem_read, patch_obj],
            false,
        );
        Some(sh.expr_stmt(sh.assign_computed(arr, idx, cloned)))
    }

    /// `setX(value)` on a `useState` setter or a hook alias's: the store
    /// write `Aether.write("x", value)`, the runtime applying an updater
    /// (`setX(c => c + 1)` keeps the function, whose parameter is its own).
    /// A call with more than one argument or a spread is not a setter's
    /// (`None`): the setter resolves as a value and the call stands.
    fn fold_setter_call(&mut self, expr: &mut Expression<'a>) -> Option<Expression<'a>> {
        let Expression::CallExpression(call) = expr else {
            return None;
        };
        let (full_key, setter_name, setter_span) = match call.callee.get_inner_expression() {
            Expression::Identifier(ident) => {
                (self.setter_key(ident)?, ident.name.to_string(), ident.span)
            }
            callee => {
                let (_, leaf_expr, leaf_view) = self.resolve_custom_hook_member_expr(callee)?;
                let Expression::Identifier(ident) = leaf_expr.get_inner_expression() else {
                    return None;
                };
                let leaf_mod = self.module_of(leaf_view);
                let Binding::StateSetter { key } =
                    self.cx.binding_of_in_view(leaf_mod, ident, leaf_view.body)?
                else {
                    return None;
                };
                (key.clone(), ident.name.to_string(), callee.span())
            }
        };
        if call.arguments.len() > 1
            || matches!(call.arguments.first(), Some(Argument::SpreadElement(_)))
        {
            return None;
        }
        self.refuse_repeater_scoped(&setter_name, &full_key, setter_span);
        let sh = self.sh;
        let mut value =
            match call.arguments.first_mut().and_then(|argument| argument.as_expression_mut()) {
                Some(argument) => argument.take_in(&sh),
                None => sh.undefined(),
            };
        self.visit_expression(&mut value);
        Some(sh.write(&full_key, value))
    }

    /// Folds `t(...)`, `formatMessage(...)`, `i18n.t(...)`, and `i18n.exists(...)`
    /// inside script handlers and helpers, recording referenced catalog keys on
    /// the screen's `i18n_catalog` (or emitting `AE2106` for unsupported dynamic
    /// keys, `lng`, or `returnObjects`).
    fn fold_i18n_call(&mut self, expr: &mut Expression<'a>) -> Option<Expression<'a>> {
        let Expression::CallExpression(call) = expr else {
            return None;
        };
        let call_span = call.span;
        enum I18nCallee {
            T(I18nScope),
            Exists,
        }
        let callee_kind = match call.callee.get_inner_expression() {
            Expression::Identifier(ident) if !self.is_local(ident) => match self.binding(ident) {
                Some(Binding::I18nT(scope)) => Some(I18nCallee::T(scope.clone())),
                None if ident.name == "t" || ident.name == "formatMessage" => {
                    Some(I18nCallee::T(I18nScope::default()))
                }
                _ => None,
            },
            Expression::StaticMemberExpression(mem) => {
                let is_i18n_obj = match mem.object.get_inner_expression() {
                    Expression::Identifier(id) => {
                        !self.is_local(id)
                            && (matches!(self.binding(id), Some(Binding::I18n))
                                || ((id.name == "i18n" || id.name == "i18next")
                                    && self.binding(id).is_none()))
                    }
                    Expression::StaticMemberExpression(sub) if sub.property.name == "i18n" => {
                        matches!(
                            sub.object.get_inner_expression(),
                            Expression::Identifier(id)
                                if !self.is_local(id)
                                    && (matches!(self.binding(id), Some(Binding::I18n))
                                        || (id.name == "Aether" && self.binding(id).is_none()))
                        )
                    }
                    _ => false,
                };
                if !is_i18n_obj {
                    None
                } else if mem.property.name == "t" {
                    Some(I18nCallee::T(I18nScope::default()))
                } else if mem.property.name == "exists" {
                    Some(I18nCallee::Exists)
                } else {
                    None
                }
            }
            _ => None,
        }?;

        match callee_kind {
            I18nCallee::Exists => {
                let raw_key = match call.arguments.first().and_then(|a| a.as_expression()) {
                    Some(arg) => match arg.get_inner_expression() {
                        Expression::StringLiteral(s) => Some(s.value.as_str().to_string()),
                        other => super::super::i18n::extract_selector_key(other),
                    },
                    None => None,
                };
                if let Some(key) = raw_key {
                    let exists = self.cx.check_i18n_key_exists(&key, &I18nScope::default());
                    return Some(self.sh.bool_lit(exists));
                }
                self.fallback(
                    "`i18n.exists()` requires a static string literal or selector (`$ => $.a.b`) key.".to_owned(),
                    call_span,
                );
                Some(self.sh.bool_lit(false))
            }
            I18nCallee::T(scope) => {
                let mut default_value: Option<String> = None;
                let mut explicit_ns: Option<String> = None;
                let mut ordinal = false;
                let mut has_context = false;
                if let Some(second) = call.arguments.get(1).and_then(|a| a.as_expression()) {
                    match second.get_inner_expression() {
                        Expression::StringLiteral(s) => {
                            default_value = Some(s.value.as_str().to_string());
                        }
                        Expression::ObjectExpression(obj) => {
                            for prop in &obj.properties {
                                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                                    continue;
                                };
                                let prop_name = match &p.key {
                                    PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                    PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                    _ => None,
                                };
                                let Some(prop_name) = prop_name else {
                                    continue;
                                };
                                match prop_name {
                                    "lng" => {
                                        self.fallback(
                                            "Per-call `lng` override in `t(key, { lng })` is not supported because the server pre-resolves the active locale's catalog per screen.".to_owned(),
                                            p.span,
                                        );
                                    }
                                    "returnObjects" | "returnDetails" => {
                                        if !matches!(
                                            p.value.get_inner_expression(),
                                            Expression::BooleanLiteral(b) if !b.value
                                        ) {
                                            self.fallback(
                                                format!(
                                                    "`t(key, {{ {prop_name}: true }})` is not supported; translation lookups must resolve to strings."
                                                ),
                                                p.span,
                                            );
                                        }
                                    }
                                    "ns" => {
                                        if let Expression::StringLiteral(s) =
                                            p.value.get_inner_expression()
                                        {
                                            let v = s.value.as_str().trim();
                                            if !v.is_empty() {
                                                explicit_ns = Some(v.to_string());
                                            }
                                        }
                                    }
                                    "defaultValue" => {
                                        if let Expression::StringLiteral(s) =
                                            p.value.get_inner_expression()
                                        {
                                            default_value = Some(s.value.as_str().to_string());
                                        }
                                    }
                                    "ordinal" => {
                                        if let Expression::BooleanLiteral(b) =
                                            p.value.get_inner_expression()
                                        {
                                            ordinal = b.value;
                                        }
                                    }
                                    "context" => {
                                        has_context = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }

                let static_key = match call.arguments.first().and_then(|a| a.as_expression()) {
                    Some(arg) => match arg.get_inner_expression() {
                        Expression::StringLiteral(s) => Some(s.value.as_str().to_string()),
                        other => super::super::i18n::extract_selector_key(other),
                    },
                    None => None,
                };

                if let Some(raw_key) = static_key {
                    let resolved_key = scope.resolve_key(&raw_key, explicit_ns.as_deref());
                    if has_context {
                        let prefix = format!("{resolved_key}_");
                        self.cx.record_i18n_prefix_entries(&prefix, call_span);
                    }
                    self.cx.record_i18n_key_entry(
                        &resolved_key,
                        default_value.as_deref(),
                        ordinal,
                        call_span,
                    );
                    if let Some(first_arg) = call.arguments.first_mut() {
                        *first_arg = Argument::from(self.sh.str_lit(&resolved_key));
                    }
                } else if let Some(Expression::TemplateLiteral(tpl)) =
                    call.arguments.first_mut().and_then(|a| a.as_expression_mut())
                {
                    let prefix = tpl
                        .quasis
                        .first()
                        .and_then(|q| {
                            q.value
                                .cooked
                                .as_ref()
                                .map(|c| c.as_str())
                                .or(Some(q.value.raw.as_str()))
                        })
                        .unwrap_or("")
                        .to_string();
                    if prefix.is_empty() {
                        self.fallback(
                            "`t()` in a handler requires a static key literal, selector (`t($ => $.a.b)`), or prefixed template literal (`t(`status.${s}`)`).".to_owned(),
                            call_span,
                        );
                    } else {
                        let resolved_prefix = scope.resolve_key(&prefix, explicit_ns.as_deref());
                        self.cx.record_i18n_prefix_entries(&resolved_prefix, call_span);
                        if resolved_prefix != prefix {
                            if let Some(first_quasi) = tpl.quasis.first_mut() {
                                let raw = self.sh.template_raw(&resolved_prefix);
                                let cooked = self.sh.text(&resolved_prefix);
                                first_quasi.value = TemplateElementValue {
                                    raw: Str::from(raw),
                                    cooked: Some(Str::from(cooked)),
                                };
                            }
                        }
                    }
                } else {
                    self.fallback(
                        "`t()` in a handler requires a static key literal, selector (`t($ => $.a.b)`), or prefixed template literal (`t(`status.${s}`)`).".to_owned(),
                        call_span,
                    );
                }

                call.type_arguments = None;
                call.callee = self.sh.member(
                    self.sh.member(self.sh.ident("Aether"), "i18n", false),
                    "t",
                    false,
                );
                for arg in &mut call.arguments {
                    self.visit_argument(arg);
                }
                Some(expr.take_in(&self.sh))
            }
        }
    }

    /// The expression form of an assignment or update that writes state, if
    /// it does.
    fn fold_state_write_expression(&mut self, expr: &mut Expression<'a>) -> Option<Expression<'a>> {
        match expr {
            Expression::AssignmentExpression(assign) => {
                let key = self.state_write_target(&assign.left)?;
                self.refuse_repeater_scoped(&key, &key, assign.span);
                self.visit_expression(&mut assign.right);
                let right = assign.right.take_in(&self.sh);
                self.state_assignment(assign.operator, &key, right, false).into_expression()
            }
            Expression::UpdateExpression(update) => {
                let key = self.state_write_simple_target(&update.argument)?;
                self.refuse_repeater_scoped(&key, &key, update.span);
                self.state_update(update.operator, update.prefix, &key, false).into_expression()
            }
            _ => None,
        }
    }

    // ---- Scoped formatting in handlers ------------------------------------------------

    fn scoped_handler_locale(&mut self) -> Option<Expression<'a>> {
        if self.scoping_locale {
            return None;
        }
        let scoped = self.cx.scope.script_locales.last()?.clone();
        match scoped {
            ScopedScriptLocale::Static(tag) => Some(self.sh.str_lit(&tag)),
            ScopedScriptLocale::Expr { module, view, expr } => {
                let mut copy = expr.clone_in_with_semantic_ids(self.cx.allocator);
                self.collect_locals_expr(&copy, module);
                let saved = (self.module, self.view);
                self.module = module;
                self.view = view;
                self.scoping_locale = true;
                self.visit_expression(&mut copy);
                self.scoping_locale = false;
                (self.module, self.view) = saved;
                Some(copy)
            }
        }
    }

    fn object_prop(&self, name: &str, value: Expression<'a>) -> ObjectPropertyKind<'a> {
        ObjectPropertyKind::new_object_property(
            SPAN,
            PropertyKind::Init,
            PropertyKey::new_static_identifier(SPAN, self.sh.text(name), &self.sh),
            value,
            false,
            false,
            false,
            &self.sh,
        )
    }

    fn object_lit(
        &self,
        entries: impl IntoIterator<Item = (&'static str, Expression<'a>)>,
    ) -> Expression<'a> {
        let props = self.sh.vec_from(entries.into_iter().map(|(k, v)| self.object_prop(k, v)));
        Expression::new_object_expression(SPAN, props, &self.sh)
    }

    fn is_global_ident(&self, ident: &IdentifierReference<'a>, expected: &str) -> bool {
        ident.name == expected && !self.is_local(ident) && self.binding(ident).is_none()
    }

    fn is_intl_constructor_callee(&self, callee: &Expression<'a>) -> bool {
        let Expression::StaticMemberExpression(mem) = callee.get_inner_expression() else {
            return false;
        };
        if !matches!(
            mem.property.name.as_str(),
            "NumberFormat" | "DateTimeFormat" | "RelativeTimeFormat" | "ListFormat"
        ) {
            return false;
        }
        matches!(
            mem.object.get_inner_expression(),
            Expression::Identifier(id) if self.is_global_ident(id, "Intl")
        )
    }

    fn is_locale_first_arg_callee(&self, callee: &Expression<'a>) -> bool {
        if self.is_intl_constructor_callee(callee) {
            return true;
        }
        let Expression::StaticMemberExpression(mem) = callee.get_inner_expression() else {
            return false;
        };
        matches!(
            mem.property.name.as_str(),
            "toLocaleString" | "toLocaleDateString" | "toLocaleTimeString"
        )
    }

    /// Scopes formatter calls (`formatNumber`, `formatDateTime`,
    /// `formatRelativeTime`, `formatList`, `.toLocale*String()`, and
    /// `Intl.*Format`) inside a handler under the nearest enclosing `lang`.
    fn scope_handler_formatter_call(&mut self, expr: &mut Expression<'a>) {
        if self.scoping_locale || self.cx.scope.script_locales.is_empty() {
            return;
        }
        let is_undef_or_null = |e: &Expression<'a>| match e.get_inner_expression() {
            Expression::NullLiteral(_) => true,
            Expression::Identifier(id) => id.name == "undefined",
            _ => false,
        };
        match expr {
            Expression::NewExpression(new_expr) => {
                if !self.is_intl_constructor_callee(&new_expr.callee) {
                    return;
                }
                if new_expr.arguments.is_empty() {
                    if let Some(locale_js) = self.scoped_handler_locale() {
                        new_expr.arguments.push(Argument::from(locale_js));
                    }
                } else if new_expr
                    .arguments
                    .first()
                    .and_then(|a| a.as_expression())
                    .is_some_and(is_undef_or_null)
                {
                    if let Some(locale_js) = self.scoped_handler_locale() {
                        if let Some(first) = new_expr.arguments.first_mut() {
                            *first = Argument::from(locale_js);
                        }
                    }
                }
            }
            Expression::CallExpression(call) => {
                let direct_fn: Option<&'static str> = match call.callee.get_inner_expression() {
                    Expression::Identifier(id)
                        if !self.is_local(id) && self.binding(id).is_none() =>
                    {
                        match id.name.as_str() {
                            "formatNumber" => Some("formatNumber"),
                            "formatDateTime" => Some("formatDateTime"),
                            "formatList" => Some("formatList"),
                            "formatRelativeTime" => Some("formatRelativeTime"),
                            _ => None,
                        }
                    }
                    Expression::StaticMemberExpression(mem) => {
                        let is_aether = matches!(
                            mem.object.get_inner_expression(),
                            Expression::Identifier(id) if self.is_global_ident(id, "Aether")
                        );
                        if !is_aether {
                            None
                        } else {
                            match mem.property.name.as_str() {
                                "formatNumber" => Some("formatNumber"),
                                "formatDateTime" => Some("formatDateTime"),
                                "formatList" => Some("formatList"),
                                "formatRelativeTime" => Some("formatRelativeTime"),
                                _ => None,
                            }
                        }
                    }
                    _ => None,
                };
                if let Some(fn_name) = direct_fn {
                    let opt_idx = if fn_name == "formatRelativeTime" { 2usize } else { 1usize };
                    let call_span = call.span;
                    if call.arguments.len() < opt_idx
                        || call.arguments.iter().any(|a| matches!(a, Argument::SpreadElement(_)))
                    {
                        return;
                    }
                    if call.arguments.len() > opt_idx + 1 {
                        if call
                            .arguments
                            .get(opt_idx)
                            .and_then(|a| a.as_expression())
                            .is_some_and(is_undef_or_null)
                        {
                            if let Some(locale_js) = self.scoped_handler_locale() {
                                if let Some(slot) = call.arguments.get_mut(opt_idx) {
                                    *slot = Argument::from(locale_js);
                                }
                            }
                        }
                        return;
                    }
                    if call.arguments.len() == opt_idx {
                        let Some(locale_js) = self.scoped_handler_locale() else {
                            return;
                        };
                        let opts = self.object_lit([("locale", locale_js)]);
                        call.arguments.push(Argument::from(opts));
                        return;
                    }
                    let Some(arg_expr) =
                        call.arguments.get(opt_idx).and_then(|a| a.as_expression())
                    else {
                        return;
                    };
                    if is_undef_or_null(arg_expr) {
                        let Some(locale_js) = self.scoped_handler_locale() else {
                            return;
                        };
                        let opts = self.object_lit([("locale", locale_js)]);
                        if let Some(slot) = call.arguments.get_mut(opt_idx) {
                            *slot = Argument::from(opts);
                        }
                        return;
                    }
                    if let Expression::ObjectExpression(obj) = arg_expr.get_inner_expression() {
                        let mut has_locale = false;
                        let mut has_dynamic_key = false;
                        for prop in &obj.properties {
                            match prop {
                                ObjectPropertyKind::SpreadProperty(_) => {
                                    has_dynamic_key = true;
                                }
                                ObjectPropertyKind::ObjectProperty(p) => {
                                    let key_name = match &p.key {
                                        PropertyKey::StaticIdentifier(id) if !p.computed => {
                                            Some(id.name.as_str())
                                        }
                                        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                        _ => None,
                                    };
                                    match key_name {
                                        Some("locale") => has_locale = true,
                                        Some(_) => {}
                                        None => has_dynamic_key = true,
                                    }
                                }
                            }
                        }
                        if has_locale {
                            return;
                        }
                        if has_dynamic_key {
                            self.cx.push_scoped_locale_skipped(fn_name, call_span);
                            return;
                        }
                        let Some(locale_js) = self.scoped_handler_locale() else {
                            return;
                        };
                        let prop = self.object_prop("locale", locale_js);
                        if let Some(Expression::ObjectExpression(obj_mut)) =
                            call.arguments.get_mut(opt_idx).and_then(|a| a.as_expression_mut())
                        {
                            obj_mut.properties.push(prop);
                        }
                        return;
                    }
                    if let Expression::StringLiteral(s) = arg_expr.get_inner_expression() {
                        let preset = s.value.as_str().to_string();
                        if preset.trim_start().starts_with('{') {
                            self.cx.push_scoped_locale_skipped(fn_name, call_span);
                            return;
                        }
                        let Some(locale_js) = self.scoped_handler_locale() else {
                            return;
                        };
                        let opts = if preset.trim().is_empty() {
                            self.object_lit([("locale", locale_js)])
                        } else {
                            let preset_lit = self.sh.str_lit(&preset);
                            self.object_lit([("preset", preset_lit), ("locale", locale_js)])
                        };
                        if let Some(slot) = call.arguments.get_mut(opt_idx) {
                            *slot = Argument::from(opts);
                        }
                        return;
                    }
                    self.cx.push_scoped_locale_skipped(fn_name, call_span);
                    return;
                }
                if self.is_locale_first_arg_callee(&call.callee) {
                    if call.arguments.is_empty() {
                        if let Some(locale_js) = self.scoped_handler_locale() {
                            call.arguments.push(Argument::from(locale_js));
                        }
                    } else if call
                        .arguments
                        .first()
                        .and_then(|a| a.as_expression())
                        .is_some_and(is_undef_or_null)
                    {
                        if let Some(locale_js) = self.scoped_handler_locale() {
                            if let Some(first) = call.arguments.first_mut() {
                                *first = Argument::from(locale_js);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ---- HTML safety ------------------------------------------------------------------

    /// A string property key that has to be a template is a computed key.
    fn make_key_safe(&self, key: &mut PropertyKey<'a>, computed: &mut bool) {
        if let PropertyKey::StringLiteral(s) = key {
            if needs_template(s.value.as_str()) {
                let value = s.value.as_str();
                *key = PropertyKey::from(self.sh.template_string(value));
                *computed = true;
            }
        }
    }
}

/// What a state write folded to, in the position it was met.
enum Folded<'a> {
    Statement(Statement<'a>),
    Expression(Expression<'a>),
}

impl<'a> Folded<'a> {
    fn into_statement(self, sh: Shapes<'a>) -> Option<Statement<'a>> {
        Some(match self {
            Folded::Statement(s) => s,
            Folded::Expression(e) => sh.expr_stmt(e),
        })
    }

    fn into_expression(self) -> Option<Expression<'a>> {
        match self {
            Folded::Expression(e) => Some(e),
            Folded::Statement(_) => None,
        }
    }
}

/// Removes every TypeScript wrapper and every parenthesis around `expr`, in
/// place: `(x as T)!`, `<T>x`, `x satisfies T`, `f<T>` and `(x)` are all `x`
/// to the printer, which parenthesizes from precedence.
pub(super) fn unwrap_wrappers<'a>(expr: &mut Expression<'a>) {
    loop {
        match expr {
            Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSInstantiationExpression(_) => {}
            _ => return,
        }
        expr.replace_with(|taken| match taken {
            Expression::ParenthesizedExpression(p) => p.unbox().expression,
            Expression::TSAsExpression(e) => e.unbox().expression,
            Expression::TSSatisfiesExpression(e) => e.unbox().expression,
            Expression::TSTypeAssertion(e) => e.unbox().expression,
            Expression::TSNonNullExpression(e) => e.unbox().expression,
            Expression::TSInstantiationExpression(e) => e.unbox().expression,
            other => other,
        });
    }
}

/// True when `expr` is a side-effect-free index expression (identifier,
/// literal, or unary/binary arithmetic over them) that can be safely evaluated
/// twice when rewriting `arr[idx].prop = val`.
fn is_pure_index_expr(expr: &Expression<'_>) -> bool {
    match expr.get_inner_expression() {
        Expression::Identifier(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::UnaryExpression(u) => {
            matches!(u.operator, UnaryOperator::UnaryPlus | UnaryOperator::UnaryNegation)
                && is_pure_index_expr(&u.argument)
        }
        Expression::BinaryExpression(b) => {
            is_pure_index_expr(&b.left) && is_pure_index_expr(&b.right)
        }
        _ => false,
    }
}

/// The bare name an assignment target writes, under any TypeScript wrapper.
fn simple_target_identifier<'t, 'a>(
    target: &'t SimpleAssignmentTarget<'a>,
) -> Option<&'t IdentifierReference<'a>> {
    let expr: &'t Expression<'a> = match target {
        SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => return Some(id),
        SimpleAssignmentTarget::TSAsExpression(e) => &e.expression,
        SimpleAssignmentTarget::TSSatisfiesExpression(e) => &e.expression,
        SimpleAssignmentTarget::TSNonNullExpression(e) => &e.expression,
        SimpleAssignmentTarget::TSTypeAssertion(e) => &e.expression,
        _ => return None,
    };
    match expr.get_inner_expression() {
        Expression::Identifier(id) => Some(id),
        _ => None,
    }
}

/// A TypeScript wrapper in target position, unwrapped to the target inside
/// it (`(count as number) = 1` writes `count`). A wrapper around anything
/// that is not a name or member cannot be assigned and is left as written.
fn unwrap_target<'a>(target: &mut SimpleAssignmentTarget<'a>, sh: Shapes<'a>) {
    loop {
        let wrapped: &Expression<'a> = match &*target {
            SimpleAssignmentTarget::TSAsExpression(e) => &e.expression,
            SimpleAssignmentTarget::TSSatisfiesExpression(e) => &e.expression,
            SimpleAssignmentTarget::TSNonNullExpression(e) => &e.expression,
            SimpleAssignmentTarget::TSTypeAssertion(e) => &e.expression,
            _ => return,
        };
        if !matches!(
            wrapped.get_inner_expression(),
            Expression::Identifier(_)
                | Expression::StaticMemberExpression(_)
                | Expression::ComputedMemberExpression(_)
                | Expression::PrivateFieldExpression(_)
        ) {
            return;
        }
        target.replace_with(|taken| {
            let mut inner = match taken {
                SimpleAssignmentTarget::TSAsExpression(e) => e.unbox().expression,
                SimpleAssignmentTarget::TSSatisfiesExpression(e) => e.unbox().expression,
                SimpleAssignmentTarget::TSNonNullExpression(e) => e.unbox().expression,
                SimpleAssignmentTarget::TSTypeAssertion(e) => e.unbox().expression,
                other => return other,
            };
            unwrap_wrappers(&mut inner);
            match inner {
                Expression::Identifier(id) => {
                    SimpleAssignmentTarget::AssignmentTargetIdentifier(id)
                }
                Expression::StaticMemberExpression(m) => {
                    SimpleAssignmentTarget::StaticMemberExpression(m)
                }
                Expression::ComputedMemberExpression(m) => {
                    SimpleAssignmentTarget::ComputedMemberExpression(m)
                }
                Expression::PrivateFieldExpression(m) => {
                    SimpleAssignmentTarget::PrivateFieldExpression(m)
                }
                // Excluded by the check above; a placeholder name keeps the
                // tree well formed rather than trusting that.
                _ => SimpleAssignmentTarget::new_assignment_target_identifier(
                    SPAN,
                    sh.text("undefined"),
                    &sh,
                ),
            }
        });
    }
}

/// Whether a statement survives into the script: type-only and `declare`d
/// declarations, overload signatures and module syntax have no run-time
/// meaning (and are SyntaxErrors in a `<script>`).
fn keeps_statement(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::TSTypeAliasDeclaration(_)
        | Statement::TSInterfaceDeclaration(_)
        | Statement::TSImportEqualsDeclaration(_)
        | Statement::ImportDeclaration(_)
        | Statement::ExportAllDeclaration(_)
        | Statement::ExportDefaultDeclaration(_)
        | Statement::ExportNamedDeclaration(_)
        | Statement::ExportFromDeclaration(_)
        | Statement::TSExportAssignment(_)
        | Statement::TSNamespaceExportDeclaration(_) => false,
        Statement::TSNamespaceDeclaration(n) => !n.declare,
        Statement::TSGlobalDeclaration(g) => !g.declare,
        Statement::TSExternalModuleDeclaration(m) => !m.declare,
        Statement::VariableDeclaration(d) => !d.declare,
        Statement::FunctionDeclaration(f) => f.body.is_some() && !f.declare,
        Statement::ClassDeclaration(c) => !c.declare,
        _ => true,
    }
}

/// The snapshot analysis sees a name the way the fold will rewrite it: a
/// state value is one the fold reads from the store (not a local of the
/// script, not shadowed by a prop or constant), a setter one whose call the
/// fold turns into a store write.
impl snapshot::StateNames for Fold<'_, '_> {
    fn read_key(&self, ident: &IdentifierReference<'_>) -> Option<String> {
        if self.is_local(ident) || self.is_substituted(ident.name.as_str()) {
            return None;
        }
        match self.binding(ident)? {
            Binding::StateValue { key } => Some(key.clone()),
            _ => None,
        }
    }

    fn writer_key(&self, ident: &IdentifierReference<'_>) -> Option<String> {
        if self.is_local(ident) || self.is_substituted(ident.name.as_str()) {
            return None;
        }
        match self.binding(ident)? {
            Binding::StateSetter { key } => Some(key.clone()),
            _ => None,
        }
    }
}

/// The symbols a fragment declares, by `BindingIdentifier`.
struct DeclaredSymbols<'s> {
    module: ModuleId,
    out: &'s mut HashSet<SymbolKey>,
}

impl<'a> Visit<'a> for DeclaredSymbols<'_> {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(symbol) = it.symbol_id.get() {
            self.out.insert((self.module, symbol));
        }
    }
}

impl<'c, 'a> VisitMut<'a> for Fold<'c, 'a> {
    fn visit_expression(&mut self, expr: &mut Expression<'a>) {
        self.tick(expr.span());
        if self.overflowed() {
            return;
        }
        unwrap_wrappers(expr);
        self.refuse_dynamic_code(expr);

        let resolved = match &*expr {
            Expression::Identifier(ident) => self.resolve_identifier(ident),
            _ => None,
        };
        if let Some(new) = resolved {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_stripped_constant_read(expr) {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_namespace_member(expr) {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_custom_hook_member(expr) {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_state_write_expression(expr) {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_setter_call(expr) {
            *expr = new;
            return;
        }
        if let Some(new) = self.fold_i18n_call(expr) {
            *expr = new;
            return;
        }
        if let Expression::StaticMemberExpression(mem) = &*expr {
            // `dims.width` / `dims.height` on a whole `useWindowDimensions()`
            // result: the viewport key's store read, as a destructured
            // `width` is. (A bare `dims` becomes the prelude's
            // `useWindowDimensions()` call in `resolve_identifier`.)
            let dims_key = match mem.object.get_inner_expression() {
                Expression::Identifier(id)
                    if !self.is_local(id) && !self.is_substituted(id.name.as_str()) =>
                {
                    match self.binding(id) {
                        Some(Binding::StateValue { key }) => {
                            crate::expr::lower::window_dimensions_member(
                                key,
                                mem.property.name.as_str(),
                            )
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(sys_key) = dims_key {
                *expr = self.state_read(sys_key);
                return;
            }
            if let Expression::Identifier(id) = mem.object.get_inner_expression() {
                if !self.is_local(id)
                    && matches!(self.binding(id), Some(Binding::StateValue { key }) if key == "sys.auth")
                {
                    match mem.property.name.as_str() {
                        "status" => {
                            *expr = self.state_read("sys.auth.status");
                            return;
                        }
                        "account" => {
                            *expr = self.state_read("sys.auth.account");
                            return;
                        }
                        "accounts" => {
                            *expr = self.state_read("sys.auth.accounts");
                            return;
                        }
                        prop @ ("signIn" | "signOut" | "switchAccount" | "refresh") => {
                            *expr = self.sh.optional_path(self.sh.ident("Aether"), ["auth", prop]);
                            return;
                        }
                        _ => {}
                    }
                }
                if !self.is_local(id)
                    && matches!(self.binding(id), Some(Binding::StateValue { key }) if key == "sys.notifications")
                {
                    match mem.property.name.as_str() {
                        "permission" => {
                            *expr = self.state_read("sys.notifications.permission");
                            return;
                        }
                        "registered" => {
                            *expr = self.state_read("sys.notifications.registered");
                            return;
                        }
                        prop @ ("requestPermission" | "register" | "unregister") => {
                            *expr = self
                                .sh
                                .optional_path(self.sh.ident("Aether"), ["notifications", prop]);
                            return;
                        }
                        _ => {}
                    }
                }
            }
            if mem.property.name == "language" {
                let is_nav = match mem.object.get_inner_expression() {
                    Expression::Identifier(id) => {
                        id.name == "navigator" && !self.is_local(id) && self.binding(id).is_none()
                    }
                    Expression::StaticMemberExpression(sub) if sub.property.name == "navigator" => {
                        matches!(
                            sub.object.get_inner_expression(),
                            Expression::Identifier(id)
                                if id.name == "window"
                                    && !self.is_local(id)
                                    && self.binding(id).is_none()
                        )
                    }
                    _ => false,
                };
                if is_nav {
                    *expr = self.state_read("sys.deviceLocale");
                    return;
                }
            } else if mem.property.name == "ready" {
                let is_i18n = matches!(
                    mem.object.get_inner_expression(),
                    Expression::Identifier(id)
                        if !self.is_local(id)
                            && (matches!(self.binding(id), Some(Binding::I18n))
                                || ((id.name == "i18n" || id.name == "i18next")
                                    && self.binding(id).is_none()))
                );
                if is_i18n {
                    *expr = self.sh.bool_lit(true);
                    return;
                }
            } else if mem.property.name == "i18n" {
                let is_whole_i18n = matches!(
                    mem.object.get_inner_expression(),
                    Expression::Identifier(id)
                        if !self.is_local(id) && matches!(self.binding(id), Some(Binding::I18n))
                );
                if is_whole_i18n {
                    *expr = self.sh.member(self.sh.ident("Aether"), "i18n", false);
                    return;
                }
            } else if mem.property.name == "t" {
                let is_i18n = match mem.object.get_inner_expression() {
                    Expression::Identifier(id) => {
                        !self.is_local(id)
                            && (matches!(self.binding(id), Some(Binding::I18n))
                                || ((id.name == "i18n" || id.name == "i18next")
                                    && self.binding(id).is_none()))
                    }
                    Expression::StaticMemberExpression(sub) if sub.property.name == "i18n" => {
                        matches!(
                            sub.object.get_inner_expression(),
                            Expression::Identifier(id)
                                if !self.is_local(id)
                                    && (matches!(self.binding(id), Some(Binding::I18n))
                                        || (id.name == "Aether" && self.binding(id).is_none()))
                        )
                    }
                    _ => false,
                };
                if is_i18n {
                    self.cx.record_i18n_scope_escape(&I18nScope::default(), mem.span);
                    *expr = self.sh.member(
                        self.sh.member(self.sh.ident("Aether"), "i18n", false),
                        "t",
                        false,
                    );
                    return;
                }
            }
        }

        match expr {
            Expression::StringLiteral(s) => {
                if needs_template(s.value.as_str()) {
                    let value = s.value.as_str();
                    *expr = self.sh.template_string(value);
                }
                return;
            }
            Expression::RegExpLiteral(regex) => {
                // The printer copies a pattern as written; `<` that opens
                // `</script` or `<!--` is spelled `\x3c`, which every regular
                // expression grammar reads as `<`.
                let text = regex.regex.pattern.text.as_str();
                let lower = text.to_ascii_lowercase();
                if lower.contains("</script") || lower.contains("<!--") {
                    let mut out = String::with_capacity(text.len() + 8);
                    for (i, c) in text.char_indices() {
                        let rest = lower[i..].as_bytes();
                        if c == '<' && (rest.starts_with(b"</script") || rest.starts_with(b"<!--"))
                        {
                            out.push_str("\\x3c");
                        } else {
                            out.push(c);
                        }
                    }
                    regex.regex.pattern.text = Str::from(self.sh.text(&out));
                    regex.raw = None;
                }
                return;
            }
            Expression::JSXElement(_) | Expression::JSXFragment(_) if self.project_markup => {
                *expr = self.sh.null_lit();
                return;
            }
            Expression::JSXElement(_) | Expression::JSXFragment(_) => {
                let span = expr.span();
                self.fallback(
                    "JSX cannot be evaluated inside a script handler or helper. Return data from the helper and render it in the component's JSX instead.".to_owned(),
                    span,
                );
                *expr = self.sh.undefined();
                return;
            }
            Expression::CallExpression(call) => call.type_arguments = None,
            Expression::NewExpression(new) => new.type_arguments = None,
            Expression::TaggedTemplateExpression(tagged) => tagged.type_arguments = None,
            _ => {}
        }
        walk_mut::walk_expression(self, expr);
        if matches!(self.kind, ScriptKind::Handler) {
            self.scope_handler_formatter_call(expr);
        }
    }

    fn visit_statement(&mut self, stmt: &mut Statement<'a>) {
        self.tick(stmt.span());
        if self.overflowed() {
            return;
        }
        let replacement = match stmt {
            Statement::ExpressionStatement(es) => self.fold_expression_statement(es),
            Statement::WithStatement(with) => {
                let span = with.span;
                self.fallback(
                    "`with` statements are not supported in scripts because property accesses inside `with` cannot be resolved statically against state, props, or helpers. Access properties explicitly (e.g. `obj.count`).".to_owned(),
                    span,
                );
                None
            }
            _ => None,
        };
        if let Some(new) = replacement {
            *stmt = new;
            return;
        }
        walk_mut::walk_statement(self, stmt);
    }

    fn visit_statements(&mut self, stmts: &mut ArenaVec<'a, Statement<'a>>) {
        for stmt in stmts.iter_mut() {
            if matches!(stmt, Statement::ExportDeclaration(_)) {
                stmt.replace_with(|taken| match taken {
                    Statement::ExportDeclaration(export) => {
                        Statement::from(export.unbox().declaration)
                    }
                    other => other,
                });
            }
            if self.module != ModuleId::ROUTE
                && matches!(stmt, Statement::ExportDefaultDeclaration(_))
            {
                let default_sym =
                    self.cx.graph.modules[self.module.index()].symbols.default_symbol();
                let alloc = self.cx.allocator;
                let sh = self.sh;
                stmt.replace_with(|taken| match taken {
                    Statement::ExportDefaultDeclaration(export) => {
                        let export = export.unbox();
                        let span = export.span;
                        match export.declaration {
                            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(
                                mut func,
                            ) => {
                                if func.id.is_none() {
                                    func.id = Some(modules::synthetic_default_id(
                                        span,
                                        default_sym,
                                        alloc,
                                    ));
                                }
                                Statement::FunctionDeclaration(func)
                            }
                            oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(
                                mut cls,
                            ) => {
                                if cls.id.is_none() {
                                    cls.id = Some(modules::synthetic_default_id(
                                        span,
                                        default_sym,
                                        alloc,
                                    ));
                                }
                                Statement::ClassDeclaration(cls)
                            }
                            oxc_ast::ast::ExportDefaultDeclarationKind::TSInterfaceDeclaration(
                                decl,
                            ) => Statement::TSInterfaceDeclaration(decl),
                            expr => {
                                let expr = expr.into_expression();
                                let id =
                                    BindingPattern::BindingIdentifier(oxc_allocator::Box::new_in(
                                        modules::synthetic_default_id(span, default_sym, alloc),
                                        &sh,
                                    ));
                                sh.const_decl(id, expr)
                            }
                        }
                    }
                    other => other,
                });
            }
            match stmt {
                Statement::TSEnumDeclaration(e) => {
                    let (name, span) = (e.id.name.to_string(), e.span);
                    self.fallback(format!("`enum {name}` is TypeScript syntax the script tier does not compile; use an object literal."), span);
                }
                Statement::TSNamespaceDeclaration(n) if !n.declare => {
                    let (name, span) = (n.id.name.to_string(), n.span);
                    self.fallback(
                        format!("`namespace {name}` is TypeScript syntax the script tier does not compile; use an object literal or module-level declarations."),
                        span,
                    );
                }
                _ => {}
            }
        }
        stmts.retain(|stmt| keeps_statement(stmt));
        walk_mut::walk_statements(self, stmts);
    }

    fn visit_function(&mut self, func: &mut Function<'a>, flags: ScopeFlags) {
        func.type_parameters = None;
        func.return_type = None;
        func.this_param = None;
        func.declare = false;
        self.functions += 1;
        self.with_live_reads(|fold| walk_mut::walk_function(fold, func, flags));
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        arrow.type_parameters = None;
        arrow.return_type = None;
        self.with_live_reads(|fold| walk_mut::walk_arrow_function_expression(fold, arrow));
    }

    fn visit_function_body(&mut self, body: &mut FunctionBody<'a>) {
        for directive in body.directives.iter_mut() {
            self.visit_directive(directive);
        }
        self.visit_snapshotted(&mut body.statements);
    }

    fn visit_formal_parameter(&mut self, param: &mut FormalParameter<'a>) {
        param.type_annotation = None;
        param.optional = false;
        param.accessibility = None;
        param.readonly = false;
        param.r#override = false;
        param.decorators.clear();
        walk_mut::walk_formal_parameter(self, param);
    }

    fn visit_formal_parameter_rest(&mut self, rest: &mut FormalParameterRest<'a>) {
        rest.type_annotation = None;
        rest.decorators.clear();
        walk_mut::walk_formal_parameter_rest(self, rest);
    }

    fn visit_variable_declarator(&mut self, declarator: &mut VariableDeclarator<'a>) {
        declarator.type_annotation = None;
        declarator.definite = false;
        walk_mut::walk_variable_declarator(self, declarator);
    }

    fn visit_catch_parameter(&mut self, param: &mut CatchParameter<'a>) {
        param.type_annotation = None;
        walk_mut::walk_catch_parameter(self, param);
    }

    fn visit_class(&mut self, class: &mut Class<'a>) {
        class.type_parameters = None;
        class.implements.clear();
        class.decorators.clear();
        class.r#abstract = false;
        class.declare = false;
        if let Some(heritage) = &mut class.heritage {
            heritage.type_arguments = None;
        }
        walk_mut::walk_class(self, class);
    }

    fn visit_class_body(&mut self, body: &mut ClassBody<'a>) {
        body.body.retain(|element| match element {
            ClassElement::TSIndexSignature(_) => false,
            ClassElement::MethodDefinition(method) => method.value.body.is_some(),
            ClassElement::PropertyDefinition(property) => !property.declare,
            _ => true,
        });
        walk_mut::walk_class_body(self, body);
    }

    fn visit_method_definition(&mut self, method: &mut MethodDefinition<'a>) {
        method.accessibility = None;
        method.r#override = false;
        method.optional = false;
        method.decorators.clear();
        self.make_key_safe(&mut method.key, &mut method.computed);
        walk_mut::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &mut PropertyDefinition<'a>) {
        property.type_annotation = None;
        property.declare = false;
        property.r#override = false;
        property.optional = false;
        property.definite = false;
        property.readonly = false;
        property.accessibility = None;
        property.decorators.clear();
        self.make_key_safe(&mut property.key, &mut property.computed);
        walk_mut::walk_property_definition(self, property);
    }

    fn visit_accessor_property(&mut self, property: &mut AccessorProperty<'a>) {
        property.type_annotation = None;
        property.r#override = false;
        property.definite = false;
        property.accessibility = None;
        property.decorators.clear();
        self.make_key_safe(&mut property.key, &mut property.computed);
        walk_mut::walk_accessor_property(self, property);
    }

    fn visit_object_property(&mut self, property: &mut ObjectProperty<'a>) {
        // Shorthand is expanded: the value may not be spelled by its name
        // in the script.
        property.shorthand = false;
        self.make_key_safe(&mut property.key, &mut property.computed);
        walk_mut::walk_object_property(self, property);
    }

    fn visit_binding_property(&mut self, property: &mut BindingProperty<'a>) {
        if property.shorthand && matches!(property.key, PropertyKey::StringLiteral(_)) {
            property.shorthand = false;
        }
        self.make_key_safe(&mut property.key, &mut property.computed);
        walk_mut::walk_binding_property(self, property);
    }

    fn visit_template_literal(&mut self, template: &mut TemplateLiteral<'a>) {
        for quasi in template.quasis.iter_mut() {
            if let Some(escaped) = self.sh.escape_quasi(quasi.value.raw.as_str()) {
                quasi.value.raw = Str::from(escaped);
            }
        }
        walk_mut::walk_template_literal(self, template);
    }

    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        unwrap_target(target, self.sh);
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) = target {
            self.check_assignment_name(ident);
            if let Some(emitted) = self.mutable_helper_name(ident) {
                *target = self.sh.helper_assignment_target(emitted);
                return;
            }
            self.visit_identifier_reference(ident);
            return;
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target_property(&mut self, property: &mut AssignmentTargetProperty<'a>) {
        if let AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(ident_prop) = property {
            self.check_assignment_name(&ident_prop.binding);
            if let Some(emitted) = self.mutable_helper_name(&ident_prop.binding) {
                let sh = self.sh;
                let key_name = ident_prop.binding.name.as_str();
                let key = if aether_web_ssr::js::is_identifier_name(key_name) {
                    PropertyKey::new_static_identifier(SPAN, sh.text(key_name), &sh)
                } else {
                    PropertyKey::from(sh.str_lit(key_name))
                };
                let target = AssignmentTarget::from(sh.helper_assignment_target(emitted));
                let binding = if let Some(init) = &mut ident_prop.init {
                    self.visit_expression(init);
                    let default = init.take_in(&sh);
                    AssignmentTargetMaybeDefault::new_assignment_target_with_default(
                        SPAN, target, default, &sh,
                    )
                } else {
                    AssignmentTargetMaybeDefault::from(target)
                };
                *property = AssignmentTargetProperty::new_assignment_target_property_property(
                    SPAN, key, binding, false, &sh,
                );
                return;
            }
            self.visit_identifier_reference(&mut ident_prop.binding);
            if let Some(init) = &mut ident_prop.init {
                self.visit_expression(init);
            }
            return;
        }
        walk_mut::walk_assignment_target_property(self, property);
    }

    /// In the module, a reference to a hoisted declaration is spelled with
    /// the name the declaration claimed in the module's block ([`Helpers`]):
    /// its own, or `name$N` when another declaration had it first -- and,
    /// through an import, the imported declaration's (`fmtA` -> `fmt`).
    fn visit_identifier_reference(&mut self, ident: &mut IdentifierReference<'a>) {
        if !matches!(self.kind, ScriptKind::Module) || self.is_local(ident) {
            return;
        }
        let Some(key) = self.symbol_of(ident) else {
            return;
        };
        let cx: &'c Lowerer<'a> = self.cx;
        if let Some(emitted) = cx.emitted_name(key) {
            if emitted != ident.name.as_str() {
                ident.name = self.sh.text(emitted).into();
            }
        }
    }

    /// In the module, a hoisted declaration declares the name it claimed.
    fn visit_binding_identifier(&mut self, ident: &mut BindingIdentifier<'a>) {
        if !matches!(self.kind, ScriptKind::Module) {
            return;
        }
        let Some(symbol) = ident.symbol_id.get() else {
            return;
        };
        if let Some(emitted) = self.cx.helpers.emitted.get(&(self.module, symbol)) {
            if emitted != ident.name.as_str() {
                ident.name = self.sh.text(emitted).into();
            }
        }
    }
}
