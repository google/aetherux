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

//! The script tier on the oxc AST (refactor plan Stage 4): handler payloads
//! and the route's script module, built by folding a copy of the source
//! tree and printed by `oxc_codegen`.
//!
//! A handler the native commands cannot express, and every helper function
//! and module constant an expression may reach, is re-emitted as JavaScript
//! that runs where the client executes scripts: on the web a handler as the
//! body of a `Function` and the module as an inline `<script type="module">`
//! (or both inside the sandbox iframe), on Android and iOS both inside the
//! Boa engine the core embeds. None of those places has the component's
//! locals, so every name that will not exist there is rewritten first,
//! against the one store contract every executor defines: a state value
//! into `Aether.read("k")`, a setter call into `Aether.write("k", v)`, a
//! `useRef` binding into `Aether.ref("id")`, a prop or constant into the
//! expression it was bound to, and in a handler payload a helper into
//! `Aether.helpers.name`, where the module publishes it. The rewrite is the
//! *fold* (`script/fold.rs`), a `VisitMut` over a copy of the fragment that
//! keeps the semantic ids, so a name the script binds itself is known by
//! its symbol and never rewritten. The shapes the fold builds are AST nodes
//! (`script/shapes.rs`); the printer (`script/emit.rs`) decides
//! parentheses, quotes and the escapes an inline `<script>` needs.
//!
//! The module is text in three pieces: the static head
//! (`src/prelude_head.js`), the React Native shims (`src/prelude.js`), then
//! one printed program -- the router aliases, the camera requests, the
//! setters and the developer's block.
//!
//! This file is the entry: [`Lowerer::handler_script`] and
//! [`Lowerer::module_script`], the handler-specific rules -- parameter
//! binding, the `preventDefault` drop, the bare helper name -- that sit on
//! top of the fold, and the two pieces the mount-effect lowering
//! (`lower/mount.rs`) asks of the script tier: an expression folded for the
//! module while its body is still open ([`Lowerer::module_expression`]) and
//! the `__ae_mount_N` wrapper pair ([`Lowerer::mount_wrapper`]).

use super::*;
use fold::{Fallback, Fold, ParamValue};
use oxc_allocator::Vec as ArenaVec;
use oxc_ast_visit::VisitMut;

mod emit;
mod fold;
pub(crate) mod host_functions;
mod shapes;
mod standalone;
use shapes::Shapes;
pub(crate) use standalone::bundle_script;

/// Where a script runs, which decides what a setter or helper name is: the
/// module's own `const` or declaration, or -- in a handler payload, which
/// runs outside the module's scope -- the spelling through `Aether`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ScriptKind {
    Handler,
    Module,
}

/// A statement of the script module with the module (file) it was parsed
/// in: reference and symbol ids are per module, so the fold resolves each
/// statement against its own file's scoping.
pub(super) type ModuleStatement<'a> = (ModuleId, &'a Statement<'a>);

impl<'a> Lowerer<'a> {
    /// The payload of an event handler: `expr` (an arrow or function
    /// expression, or a helper's name) folded in the current view and module
    /// and printed. The runtime runs the text as the body of an ordinary
    /// function, so an `async` handler's statements -- where `await` is
    /// legal -- are wrapped in an async function that is called at once.
    pub(super) fn handler_script(&mut self, expr: &'a Expression<'a>, trigger: &str) -> String {
        let mut fold = Fold::new(self, ScriptKind::Handler, self.walk.module, self.scope.view);
        let body = fold.handler_payload(expr, trigger);
        let text = emit::program_text(fold.sh, body, 0);
        let hoisted = std::mem::take(&mut fold.hoisted_hook_fns);
        let (fallbacks, overflow, nodes) = fold.into_findings();
        self.record_script_findings(fallbacks, overflow, nodes);
        self.record_hoisted_hook_fns(hoisted);
        text
    }

    /// `Action.trusted_web_script` for a handler that lowered to typed
    /// commands: the handler's payload when the handler *is* a helper of the
    /// script module -- a bare reference (`onClick={swapRows}`) or an arrow
    /// whose one statement calls one (`() => remove(row.id)`) -- printed as
    /// any script payload is (`Aether.helpers.swapRows(event);`). A trusted
    /// web route, which loads the module anyway, runs it in place of the
    /// commands; every other client keeps the commands.
    ///
    /// The two encodings are the same handler: the commands were lowered
    /// from the helper's own body (the typed tier inlines the helper it
    /// calls), and the module's copy of that body is the same source
    /// folded by the same rules that write every script payload -- state
    /// reads to `Aether.read`, setters to `Aether.write` -- so both run the
    /// author's statements against the one store.
    ///
    /// `None` when the handler is anything else, when it is lowered inside
    /// an inlined component instance (whose helpers close over per-instance
    /// props, while the module holds one copy), and when the fold reports
    /// anything it could not make faithful or runs out of node budget: the
    /// commands then stay the only encoding, and nothing is reported, since
    /// the handler itself lowered cleanly.
    pub(super) fn trusted_web_helper_script(
        &mut self,
        expr: &'a Expression<'a>,
        trigger: &str,
    ) -> Option<String> {
        if !self.walk.instances.is_empty() {
            return None;
        }
        let mut fold = Fold::new(self, ScriptKind::Handler, self.walk.module, self.scope.view);
        if !fold.is_helper_handler(expr) {
            return None;
        }
        let body = fold.handler_payload(expr, trigger);
        let text = emit::program_text(fold.sh, body, 0);
        let (fallbacks, overflow, _nodes) = fold.into_findings();
        if !fallbacks.is_empty() || overflow.is_some() || text.trim().is_empty() {
            return None;
        }
        Some(text)
    }

    /// The route's script module: an IIFE that binds the prelude, the router
    /// aliases and the setters (`const setX = (v) => Aether.write("x", v)`)
    /// the program names, runs the developer's helper functions and
    /// constants in a block of their own, and publishes each name in
    /// `promoted_names` on `Aether.helpers`. `outside_words` are the
    /// identifier words of everything else the screen carries (its tree,
    /// bindings and payloads), which decide whether the module installs the
    /// global `useRouter` / `useNavigate` a payload may call. Printed
    /// compact ([`emit::compact_program_text`]).
    ///
    /// The developer's declarations live in a nested block because
    /// everything before it is a `const` in the IIFE's scope -- `g`,
    /// `Aether`, the `__ae_*` handles, the RN shims, the aliases and the
    /// setters -- and a helper with one of those names spliced into the
    /// same scope would be a redeclaration: a SyntaxError that took the
    /// whole module down. In the block the same declaration shadows, which
    /// is what a developer who wrote `function useTheme()` meant. The
    /// publish runs inside the block so that it sees block-scoped
    /// declarations, and through `__ae_g` so that a developer's `g` does
    /// not break it.
    pub(super) fn module_script(
        &mut self,
        statements: &[ModuleStatement<'a>],
        promoted_names: &[String],
        outside_words: &std::collections::HashSet<String>,
    ) -> String {
        // The mount-effect wrappers, already folded where their bodies were
        // lowered (`lower/mount.rs`): appended after the developer's
        // declarations and published on `Aether.helpers` only -- nothing but
        // the lifecycle actions names them, so they are not installed on
        // the global object as the developer's names are.
        let mount_statements = std::mem::take(&mut self.helpers.mount_statements);
        let mount_names = std::mem::take(&mut self.helpers.mount_names);
        let (pre_hook_statements, mut custom_hook_names) =
            self.helpers.custom_hook_fns.take_statements_and_names();
        let state_init_statements = std::mem::take(&mut self.helpers.state_init_statements);
        let derivation_statements = std::mem::take(&mut self.helpers.derivation_statements);
        let derives = !derivation_statements.is_empty();
        let mut fold = Fold::new(self, ScriptKind::Module, ModuleId::ROUTE, View::default());
        let sh = fold.sh;

        let mut rest = sh.vec();
        // Each lowered alias bound to what its hook returns: `useRouter()`
        // yields the router object and `useNavigate()` a navigate function,
        // so `const nav = useNavigate(); nav('/x')` needs `__ae_navigate`.
        // Every alias gets a binding, the conventional `router` and
        // `navigate` spellings included: nothing installs those names on
        // `g`, and the hook call itself was lowered away, so an unbound
        // alias would be a ReferenceError at `router.push`.
        // Each name once, in name order, the later declaration of a name
        // shared by two components winning (`bindings_named`). An inlined
        // component's setter is per instance and gets no `const`: the fold
        // spells it where it is used (`module_bindings_named`).
        let mut aliases: std::collections::BTreeMap<String, RouterHookKind> =
            std::collections::BTreeMap::new();
        let mut camera_requests: std::collections::BTreeMap<String, Option<String>> =
            std::collections::BTreeMap::new();
        let mut setters: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for (name, binding) in self.module_bindings_named() {
            match binding {
                Binding::Router(kind) => {
                    aliases.insert(name.to_owned(), *kind);
                }
                Binding::CameraPermissionRequest { target_state_key } => {
                    camera_requests.insert(name.to_owned(), target_state_key.clone());
                }
                Binding::StateSetter { key } => {
                    setters.insert(name.to_owned(), key.clone());
                }
                _ => {}
            }
        }
        for (request, permission_key) in camera_requests {
            // const REQ = async () => { const r = await __ae_request_camera_permission();
            // [Aether.write(K, r);] return r; };
            let mut body = sh.vec();
            let ask = sh.call(sh.ident("__ae_request_camera_permission"), [], false);
            body.push(sh.const_named("r", sh.await_expr(ask)));
            if let Some(key) = permission_key {
                body.push(sh.expr_stmt(sh.write(&key, sh.ident("r"))));
            }
            body.push(sh.return_stmt(sh.ident("r")));
            rest.push(sh.const_named(&request, sh.arrow_block(true, [], body)));
        }

        let mut block = sh.vec();
        let module_stmt_count = self.helpers.module_statements.len();
        let eval_order = self.module_evaluation_order();
        for m in eval_order {
            for &(module, stmt) in &statements[..module_stmt_count] {
                if module == m {
                    let copy = stmt.clone_in_with_semantic_ids(self.allocator);
                    fold.collect_locals_stmt(&copy, module, true);
                    fold.module = module;
                    fold.project_markup =
                        self.helpers.projected.contains(&(module, stmt.span().start));
                    let mut one = sh.vec_from([copy]);
                    fold.visit_statements(&mut one);
                    for folded in one {
                        block.extend(self.guarded_statement(sh, module, stmt, folded));
                    }
                }
            }
            if let Some(ns_stmt) = self.namespace_object_stmt(sh, m) {
                block.push(ns_stmt);
            }
        }
        let mut comp_block = sh.vec();
        for &(module, stmt) in &statements[module_stmt_count..] {
            let copy = stmt.clone_in_with_semantic_ids(self.allocator);
            fold.collect_locals_stmt(&copy, module, true);
            fold.module = module;
            fold.project_markup = self.helpers.projected.contains(&(module, stmt.span().start));
            let mut one = sh.vec_from([copy]);
            fold.visit_statements(&mut one);
            for folded in one {
                comp_block.extend(self.guarded_statement(sh, module, stmt, folded));
            }
        }
        let newly_hoisted = std::mem::take(&mut fold.hoisted_hook_fns);
        let (mut fallbacks, mut overflow, mut nodes) = fold.into_findings();
        let prev_mod_len = self.helpers.module_statements.len();
        for item in &newly_hoisted {
            self.demand_reads(item.fn_module, true, |reads| {
                oxc_ast_visit::Visit::visit_expression(reads, item.fn_expr);
            });
        }
        let extra_mod_stmts: Vec<ModuleStatement<'a>> =
            self.helpers.module_statements[prev_mod_len..].to_vec();
        let mut newly_hoisted_stmts = sh.vec();
        if extra_mod_stmts.is_empty() {
            for item in newly_hoisted {
                newly_hoisted_stmts.push(item.stmt);
                custom_hook_names.push(item.hoisted_name);
            }
        } else {
            let mut extra_fold =
                Fold::new(self, ScriptKind::Module, ModuleId::ROUTE, View::default());
            extra_fold.nodes = nodes;
            for &(module, stmt) in &extra_mod_stmts {
                let copy = stmt.clone_in_with_semantic_ids(self.allocator);
                extra_fold.collect_locals_stmt(&copy, module, true);
                extra_fold.module = module;
                extra_fold.project_markup =
                    self.helpers.projected.contains(&(module, stmt.span().start));
                let mut one = sh.vec_from([copy]);
                extra_fold.visit_statements(&mut one);
                for folded in one {
                    block.extend(self.guarded_statement(sh, module, stmt, folded));
                }
            }
            for item in newly_hoisted {
                extra_fold.module = item.fn_module;
                extra_fold.view = item.fn_view;
                let folded = extra_fold.folded_copy(item.fn_expr);
                newly_hoisted_stmts.push(sh.const_named(&item.hoisted_name, folded));
                custom_hook_names.push(item.hoisted_name);
            }
            let (ef, eo, en) = extra_fold.into_findings();
            fallbacks.extend(ef);
            if overflow.is_none() {
                overflow = eo;
            }
            nodes = en;
        }
        block.extend(pre_hook_statements);
        block.extend(newly_hoisted_stmts);
        block.extend(comp_block);
        for stmt in mount_statements {
            block.push(stmt);
        }
        // try { Object.assign(__ae_g.Aether.helpers, {a, b, __ae_mount_1}); } catch (e) {}
        //
        // One publish for every name something outside the module reaches
        // (`promoted_names`, chosen by the caller) and every mount-effect or
        // hoisted canvas-draw wrapper. Only `Aether.helpers`: every executor
        // resolves helpers and canvas draw callbacks there (the web runtime,
        // the sandbox frame, Boa), so the module installs nothing on the
        // global object -- where a developer's `C` or `N` would clobber a
        // page global and hoisted names would leak across routes.
        let helpers =
            || sh.member(sh.member(sh.ident("__ae_g"), "Aether", false), "helpers", false);
        // A name the block does not visibly declare at its top level (a
        // declaration nested deeper, or one the module did not emit) would
        // throw a ReferenceError inside the object literal and take every
        // other name's publish with it, so each such name keeps a publish of
        // its own: `try { __ae_g.Aether.helpers["k"] = k; } catch (e) {}`.
        let declared = top_level_declared_names(&block);
        let mutable_declared = top_level_mutable_declared_names(&block);
        let (published, undeclared): (Vec<&str>, Vec<&str>) = promoted_names
            .iter()
            .chain(custom_hook_names.iter())
            .chain(mount_names.iter())
            .map(String::as_str)
            .partition(|name| declared.contains(*name));
        let (mutable_published, immutable_published): (Vec<&str>, Vec<&str>) =
            published.into_iter().partition(|name| mutable_declared.contains(*name));
        if !immutable_published.is_empty() {
            let assign = sh.call(
                sh.member(sh.ident("Object"), "assign", false),
                [helpers(), sh.object_of_bindings(immutable_published)],
                false,
            );
            block.push(sh.try_swallow(sh.vec_from([sh.expr_stmt(assign)])));
        }
        if !mutable_published.is_empty() {
            let define = sh.call(
                sh.member(sh.ident("Object"), "defineProperties", false),
                [helpers(), sh.mutable_helper_descriptors(mutable_published)],
                false,
            );
            block.push(sh.try_swallow(sh.vec_from([sh.expr_stmt(define)])));
        }
        for name in undeclared {
            let publish = sh.assign_computed(helpers(), sh.str_lit(name), sh.ident(name));
            block.push(sh.try_swallow(sh.vec_from([sh.expr_stmt(publish)])));
        }
        for stmt in state_init_statements {
            block.push(stmt);
        }
        if !derivation_statements.is_empty() {
            let mut derive_body = sh.vec();
            for stmt in derivation_statements {
                derive_body.push(stmt);
            }
            block.push(sh.const_named("__ae_derive", sh.arrow_block(false, [], derive_body)));
            let publish =
                sh.assign_computed(helpers(), sh.str_lit("__ae_derive"), sh.ident("__ae_derive"));
            block.push(sh.try_swallow(sh.vec_from([sh.expr_stmt(publish)])));
            block.push(sh.expr_stmt(sh.call(sh.ident("__ae_derive"), [], false)));
        }
        rest.push(sh.block(block));
        let program = emit::compact_program_text(sh, rest);
        // The aliases and setters the program names; the folded program
        // spells most setter calls `Aether.write` directly, so most screens
        // need none. They are module consts: nothing outside the IIFE can
        // see them, so one the program does not name is dead.
        let words = identifier_words(&program);
        let mut decls = sh.vec();
        for (name, kind) in &aliases {
            if words.contains(name.as_str()) {
                let handle = match kind {
                    RouterHookKind::Router => "__ae_router",
                    RouterHookKind::Navigate => "__ae_navigate",
                };
                decls.push(sh.const_named(name, sh.ident(handle)));
            }
        }
        for (name, full_key) in &setters {
            if words.contains(name.as_str()) {
                decls.push(sh.const_named(name, sh.setter(full_key)));
            }
        }
        let decls =
            if decls.is_empty() { String::new() } else { emit::compact_program_text(sh, decls) };
        // Only the prelude pieces the program names, and the pieces they
        // name in turn ([`prelude_for`]): a module that uses no router and no
        // React Native API carries neither.
        let prelude = prelude_for(&format!("{decls}{program}"), outside_words);
        let mut text = String::with_capacity(prelude.len() + decls.len() + program.len() + 32);
        text.push_str("(function(){");
        text.push_str(&prelude);
        text.push_str(&decls);
        text.push_str(&program);
        text.push_str("})();");

        self.record_script_findings(fallbacks, overflow, nodes);
        // A top-level statement that needs a host fails here and not on the
        // client, so nothing derived after one is certain at build time.
        if derives && self.opts.trusted && self.helpers.effects.is_empty() {
            // First paint: the derived keys this module computes for certain
            // from the compiled state are seeded with their values. Only a
            // trusted route's code is ever run by the compiler.
            crate::prerender::seed_derived_state(&text, &mut self.state.initial);
        }
        text
    }

    /// `folded`, the emitted form of the module statement `stmt`. On a screen
    /// with top-level statements, one of them, and a declaration that can
    /// throw, is guarded by a `try` of its own.
    fn guarded_statement(
        &self,
        sh: Shapes<'a>,
        module: ModuleId,
        stmt: &'a Statement<'a>,
        folded: Statement<'a>,
    ) -> ArenaVec<'a, Statement<'a>> {
        if self.helpers.effects.is_empty() {
            return sh.vec_from([folded]);
        }
        let key = (module, stmt.span().start);
        if self.helpers.var_effects.contains(&key) {
            // A function of its own keeps its `var` from meeting a `const` of
            // the same name in a block around it, which is a syntax error.
            let call = sh.call(sh.arrow_block(false, [], sh.vec_from([folded])), [], false);
            return sh.vec_from([sh.try_report(sh.expr_stmt(call))]);
        }
        if self.helpers.effects.contains(&key) {
            return sh.vec_from([sh.try_report(folded)]);
        }
        let scoping = &self.graph.modules[module.index()].scoping;
        if !top_level::declaration_can_throw(stmt, scoping) {
            return sh.vec_from([folded]);
        }
        // `let x; try { x = .. }`: the name outlives the `try` and stays in
        // the module's block.
        let mut out = sh.vec();
        match folded {
            Statement::VariableDeclaration(decl)
                if decl
                    .declarations
                    .iter()
                    .all(|d| matches!(d.id, BindingPattern::BindingIdentifier(_))) =>
            {
                for declarator in decl.unbox().declarations {
                    let BindingPattern::BindingIdentifier(id) = &declarator.id else { continue };
                    let name = id.name.as_str();
                    out.push(sh.let_uninit(name));
                    if let Some(init) = declarator.init {
                        out.push(sh.try_report(sh.expr_stmt(sh.assign_named(name, init))));
                    }
                }
            }
            Statement::ClassDeclaration(mut class) if class.id.is_some() => {
                let name = class.id.as_ref().map_or("", |id| id.name.as_str());
                out.push(sh.let_uninit(name));
                class.r#type = ClassType::ClassExpression;
                let value = Expression::ClassExpression(class);
                out.push(sh.try_report(sh.expr_stmt(sh.assign_named(name, value))));
            }
            other => out.push(other),
        }
        out
    }

    /// Has `__ae_derive` write the module's `name` to the state key `key`,
    /// before the values that may be derived from it.
    pub(super) fn record_derived_name(&mut self, key: &str, name: &str) {
        self.state.initial.entry(key.to_owned()).or_insert(serde_json::Value::Null);
        let sh = Shapes::new(self.allocator);
        // A value state cannot hold must not take the others with it.
        let stmt = sh.try_report(sh.expr_stmt(sh.write(key, sh.ident(name))));
        self.helpers.derivation_statements.insert(0, stmt);
    }

    /// `const __ae_ns_N = { get a() { return a; }, get sub() { return __ae_ns_M; } }`:
    /// module N's namespace object. Each entry is a getter, as ES namespace
    /// objects are live and lazy: an entry naming a declaration that an
    /// import cycle orders after this statement is read only when used (not
    /// in its TDZ here), and an `export let` stays live.
    fn namespace_object_stmt(&self, sh: Shapes<'a>, module: ModuleId) -> Option<Statement<'a>> {
        let ns_name = self.helpers.namespace_names.get(&module)?;
        let info = &self.graph.modules[module.index()];
        let mut entries: Vec<(&str, &str)> = Vec::new();
        for (&export_name, &target_key) in &info.export_targets {
            if let Some(emitted) = self.emitted_name(target_key) {
                entries.push((export_name, emitted));
            }
        }
        for (&export_name, &child_mod) in &info.exported_namespaces {
            if let Some(child_name) = self.helpers.namespace_names.get(&child_mod) {
                entries.push((export_name, child_name.as_str()));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(b.0));
        entries.dedup_by(|a, b| a.0 == b.0);
        let props = sh.vec_from(entries.into_iter().map(|(k, v)| {
            let key = if aether_web_ssr::js::is_identifier_name(k) {
                PropertyKey::new_static_identifier(SPAN, sh.text(k), &sh)
            } else {
                PropertyKey::from(sh.str_lit(k))
            };
            let body = FunctionBody::boxed(
                SPAN,
                sh.vec::<Directive<'a>>(),
                sh.vec_from([sh.return_stmt(sh.ident(v))]),
                &sh,
            );
            let params = FormalParameters::boxed(
                SPAN,
                FormalParameterKind::UniqueFormalParameters,
                sh.vec(),
                None,
                &sh,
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
                params,
                None,
                Some(body),
                &sh,
            );
            ObjectPropertyKind::new_object_property(
                SPAN,
                PropertyKind::Get,
                key,
                getter,
                false,
                false,
                false,
                &sh,
            )
        }));
        let obj = Expression::new_object_expression(SPAN, props, &sh);
        Some(sh.const_named(ns_name, obj))
    }

    /// Records what a fold reported: every AE2106 finding (reported when
    /// the program is finished, once per distinct module, span and message),
    /// the first node-budget overflow (fatal at the same point), and the
    /// screen's node count for the next fold to continue from.
    fn record_script_findings(
        &mut self,
        fallbacks: Vec<Fallback>,
        overflow: Option<(ModuleId, Span)>,
        nodes: u32,
    ) {
        self.audit.script_fallbacks.extend(fallbacks.into_iter().map(|finding| ScriptFallback {
            module: finding.module,
            message: finding.message,
            span: finding.span,
        }));
        if self.budget.script_overflow.is_none() {
            self.budget.script_overflow = overflow;
        }
        self.budget.script_nodes = nodes;
    }

    /// `expr` folded for the script module -- state reads and writes, refs,
    /// props and constants rewritten as the module spells them -- in the
    /// current view and module. For a fragment the lowering itself lifts
    /// into the module, such as a mount effect's setup function
    /// (`lower/mount.rs`): folded while the body it was written in is still
    /// open, so the body's constants and the call's props resolve, which
    /// they no longer do once the module is assembled.
    pub(super) fn module_expression(&mut self, expr: &'a Expression<'a>) -> Expression<'a> {
        self.module_expression_in(expr, self.scope.view)
    }

    pub(super) fn module_expression_in(
        &mut self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Expression<'a> {
        let module =
            view.body.map(|b| self.scope.bodies[b.index()].module).unwrap_or(self.walk.module);
        let mut fold = Fold::new(self, ScriptKind::Module, module, view);
        let folded = fold.folded_copy(expr);
        let hoisted = std::mem::take(&mut fold.hoisted_hook_fns);
        let (fallbacks, overflow, nodes) = fold.into_findings();
        self.record_script_findings(fallbacks, overflow, nodes);
        self.record_hoisted_hook_fns(hoisted);
        folded
    }

    /// Allocates a synthesized identifier expression in `self.allocator`.
    pub(super) fn alloc_ident_expr(&self, name: &str, span: Span) -> &'a Expression<'a> {
        let sh = Shapes::new(self.allocator);
        let mut expr = sh.ident(name);
        if let Expression::Identifier(id) = &mut expr {
            id.span = span;
        }
        self.allocator.alloc(expr)
    }

    /// Allocates an IIFE `(<callee>)()` in `self.allocator` for a complex `useMemo` callback.
    pub(super) fn alloc_iife_call(
        &self,
        callee: &'a Expression<'a>,
        span: Span,
    ) -> &'a Expression<'a> {
        let sh = Shapes::new(self.allocator);
        let callee_copy = callee.clone_in_with_semantic_ids(self.allocator);
        let mut call = sh.call(callee_copy, [], false);
        if let Expression::CallExpression(c) = &mut call {
            c.span = span;
        }
        self.allocator.alloc(call)
    }

    /// Lowers a dynamic `useState(initExpr)` initializer that could not be
    /// folded to static JSON at compile time into a one-time boot statement in
    /// `script_module`, run when the module loads and before `__ae_derive`
    /// (`if (Aether.read("<key>") == null) Aether.write("<key>", <folded>);`).
    pub(super) fn try_record_state_boot_initializer(
        &mut self,
        key: &str,
        expr: &'a Expression<'a>,
    ) -> bool {
        let Some(stmt) = self.state_initializer_stmt(key, expr) else {
            return false;
        };
        self.helpers.state_init_statements.push(stmt);
        self.helpers.script_used = true;
        true
    }

    /// [`Self::try_record_state_boot_initializer`] for an instance that
    /// mounts under a condition: the statement becomes a module function,
    /// `__ae_init_N`, published on `Aether.helpers` with the mount-effect
    /// wrappers, which the instance's lifecycle scope calls on mount. Returns
    /// the script that calls it.
    pub(super) fn record_mount_state_initializer(
        &mut self,
        key: &str,
        expr: &'a Expression<'a>,
    ) -> Option<String> {
        let stmt = self.state_initializer_stmt(key, expr)?;
        self.helpers.mount_count += 1;
        let name = format!("__ae_init_{}", self.helpers.mount_count);
        let sh = Shapes::new(self.allocator);
        let func = sh.const_named(&name, sh.arrow_block(false, [], sh.vec_from([stmt])));
        self.helpers.mount_statements.push(func);
        let script = self.helper_call_script(&name);
        self.helpers.mount_names.push(name);
        Some(script)
    }

    /// The statement that initializes state `key` from `expr` when it holds
    /// nothing: `if (Aether.read("<key>") == null) Aether.write("<key>",
    /// <folded>);`. `None` when scripting is off, inside a repeater row, or
    /// when `expr` does not fold for the module.
    fn state_initializer_stmt(
        &mut self,
        key: &str,
        expr: &'a Expression<'a>,
    ) -> Option<Statement<'a>> {
        if !self.opts.scripting || self.walk.in_repeater > 0 {
            return None;
        }
        let target_expr: &'a Expression<'a> = match expr.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                if arrow.r#async || !arrow.params.items.is_empty() || arrow.params.rest.is_some() {
                    return None;
                }
                if let Some(ret) = arrow_return_value(arrow) {
                    ret
                } else {
                    self.alloc_iife_call(expr, expr.span())
                }
            }
            Expression::FunctionExpression(func) => {
                if func.r#async
                    || func.generator
                    || !func.params.items.is_empty()
                    || func.params.rest.is_some()
                {
                    return None;
                }
                let single_ret = func.body.as_ref().and_then(|fb| match fb.statements.as_slice() {
                    [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
                    _ => None,
                });
                if let Some(ret) = single_ret {
                    ret
                } else {
                    self.alloc_iife_call(expr, expr.span())
                }
            }
            other => other,
        };

        struct BootInitDisqualifier<'b, 'a> {
            lowerer: &'b Lowerer<'a>,
            view: View,
            disqualified: bool,
        }
        impl<'b, 'a> oxc_ast_visit::Visit<'a> for BootInitDisqualifier<'b, 'a> {
            fn visit_await_expression(&mut self, _: &AwaitExpression<'a>) {
                self.disqualified = true;
            }
            fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
                self.disqualified = true;
            }
            fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
                self.disqualified = true;
            }
            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
                if !self.disqualified && self.lowerer.is_callback_local(it.name.as_str(), self.view)
                {
                    self.disqualified = true;
                }
            }
        }
        let view = self.scope.view;
        let mut check = BootInitDisqualifier { lowerer: self, view, disqualified: false };
        oxc_ast_visit::Visit::visit_expression(&mut check, target_expr);
        if check.disqualified {
            return None;
        }

        let module =
            view.body.map(|b| self.scope.bodies[b.index()].module).unwrap_or(self.walk.module);
        let mut fold = Fold::new(self, ScriptKind::Module, module, view);
        let folded = fold.folded_copy(target_expr);
        let (fallbacks, overflow, nodes) = fold.into_findings();
        if !fallbacks.is_empty() || overflow.is_some() {
            return None;
        }
        self.record_script_findings(fallbacks, overflow, nodes);
        self.demand_derived_reads_in(target_expr, view, 0);

        let sh = Shapes::new(self.allocator);
        // No once-flag on the global object: the module runs once per route
        // load, and a flag on `globalThis` would outlive the route and skip
        // the initializer when the route (or another route with a state key
        // of the same name) loads again in the same window. The null check
        // alone keeps a value the store already holds (restored or seeded).
        // Loose `==` so a key the store does not hold (`undefined`) is
        // initialized too.
        let is_null = sh.binary(sh.read(key), BinaryOperator::Equality, sh.null_lit());
        Some(sh.if_stmt(is_null, sh.expr_stmt(sh.write(key, folded))))
    }

    /// Automatic `script_module` state derivation (Phase 4): when an expression
    /// in a component-body `const` / `useMemo` or JSX binding cannot be lowered
    /// to CEL at compile time (e.g., it calls a recursive or multi-statement
    /// helper, a class instance method, or a complex `useMemo`), hoists the
    /// computation into `__ae_derive` inside `UIScreen.script_module` writing
    /// to a synthetic state key `__ae_derived_*`, and returns that state key.
    ///
    /// `unconditional` derives whatever the binding is, unless something in it
    /// disqualifies it: a binding that CEL refused (every such binding runs as
    /// JavaScript rather than being refused), or a `useMemo`. Without it -- a
    /// body `const` evaluated where it is declared -- only an expression with
    /// a target CEL never expresses (a helper, a class instance, `Object.*`,
    /// ...) derives there; the rest derives where a binding reads it, if one
    /// does.
    pub(super) fn derive_state_expression(
        &mut self,
        name_hint: Option<&str>,
        expr: &'a Expression<'a>,
        view: View,
        unconditional: bool,
    ) -> Option<String> {
        if !self.opts.scripting
            || self.walk.handler_event.is_some()
            || !self.walk.handler_cel_locals.is_empty()
        {
            return None;
        }
        let frame_epoch = view.frame.map(|f| self.scope.frames[f.index()].epoch());
        let cache_key = (
            expr as *const Expression<'a> as usize,
            frame_epoch,
            view.body,
            self.walk.instances.last().cloned(),
        );
        if name_hint.is_none() {
            if let Some(existing) = self.helpers.derived_exprs.get(&cache_key) {
                return Some(existing.clone());
            }
        }
        if !self.can_derive_state_expression(expr, view, unconditional) {
            return None;
        }
        self.demand_derived_reads_in(expr, view, 0);
        let folded = self.module_expression_in(expr, view);
        self.helpers.derivation_count += 1;
        let n = self.helpers.derivation_count;
        let key = match (self.walk.instances.last(), name_hint) {
            (Some(inst), Some(hint)) if !hint.is_empty() => {
                format!("__ae_derived_{inst}__{hint}_{n}")
            }
            (Some(inst), _) => format!("__ae_derived_{inst}__{n}"),
            (None, Some(hint)) if !hint.is_empty() => format!("__ae_derived_{hint}_{n}"),
            (None, _) => format!("__ae_derived_{n}"),
        };
        self.state.initial.entry(key.clone()).or_insert(serde_json::Value::Null);
        let sh = Shapes::new(self.allocator);
        let stmt = sh.expr_stmt(sh.write(&key, folded));
        self.helpers.derivation_statements.push(stmt);
        if name_hint.is_none() {
            self.helpers.derived_exprs.insert(cache_key, key.clone());
        }
        Some(key)
    }

    fn demand_derived_reads_in(&mut self, expr: &'a Expression<'a>, view: View, depth: usize) {
        if depth > 16 {
            return;
        }
        let module =
            view.body.map(|b| self.scope.bodies[b.index()].module).unwrap_or(self.walk.module);
        self.demand_reads(module, true, |reads| {
            oxc_ast_visit::Visit::visit_expression(reads, expr);
        });
        struct IdentCollector<'a>(Vec<&'a str>);
        impl<'a> oxc_ast_visit::Visit<'a> for IdentCollector<'a> {
            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
                self.0.push(it.name.as_str());
            }
        }
        let mut idents = IdentCollector(Vec::new());
        oxc_ast_visit::Visit::visit_expression(&mut idents, expr);
        for name in idents.0 {
            if let Some(Bound { value: BoundValue::Expression(sub_expr), view: sub_view }) =
                self.bound_in(name, view)
            {
                let is_self = sub_view == view
                    && matches!(
                        sub_expr.get_inner_expression(),
                        Expression::Identifier(id) if id.name.as_str() == name
                    );
                if !is_self && !std::ptr::eq(sub_expr, expr) {
                    self.demand_derived_reads_in(sub_expr, sub_view, depth + 1);
                }
            }
        }
    }

    fn can_derive_state_expression(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        unconditional: bool,
    ) -> bool {
        struct EligibilityCheck<'b, 'a> {
            lowerer: &'b Lowerer<'a>,
            view: View,
            depth: usize,
            disqualified: bool,
            has_complex_target: bool,
        }
        impl<'b, 'a> EligibilityCheck<'b, 'a> {
            fn check_sub_expr(&mut self, sub_expr: &'a Expression<'a>, sub_view: View) {
                if self.disqualified || self.depth >= 16 {
                    return;
                }
                let prev_view = self.view;
                self.view = sub_view;
                self.depth += 1;
                oxc_ast_visit::Visit::visit_expression(self, sub_expr);
                self.depth -= 1;
                self.view = prev_view;
            }

            fn is_custom_object_root(&self, obj: &Expression<'a>) -> bool {
                match obj.get_inner_expression() {
                    Expression::Identifier(id) => {
                        let name = id.name.as_str();
                        if matches!(
                            name,
                            "Math"
                                | "Number"
                                | "String"
                                | "Boolean"
                                | "Object"
                                | "Array"
                                | "JSON"
                                | "Date"
                                | "RegExp"
                                | "Promise"
                                | "Symbol"
                                | "BigInt"
                                | "Intl"
                                | "Reflect"
                                | "Proxy"
                                | "Error"
                                | "WeakMap"
                                | "WeakSet"
                                | "console"
                                | "window"
                                | "document"
                                | "globalThis"
                                | "navigator"
                                | "location"
                                | "localStorage"
                                | "sessionStorage"
                                | "React"
                                | "Aether"
                        ) {
                            return false;
                        }
                        if name.starts_with("__ae_derived_") {
                            return true;
                        }
                        if let Some(bound) = self.lowerer.bound_in(name, self.view) {
                            if let BoundValue::Expression(sub_expr) = bound.value {
                                match sub_expr.get_inner_expression() {
                                    Expression::NewExpression(_)
                                    | Expression::CallExpression(_)
                                    | Expression::ObjectExpression(_) => return true,
                                    Expression::Identifier(sub_id)
                                        if sub_id.name.as_str().starts_with("__ae_derived_") =>
                                    {
                                        return true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        matches!(
                            self.lowerer.binding_named_within(name, self.view.body),
                            Some((_, Binding::ModuleValue { .. } | Binding::Helper))
                        )
                    }
                    Expression::NewExpression(new_expr) => {
                        self.is_custom_class_callee(&new_expr.callee)
                            || matches!(
                                new_expr.callee.get_inner_expression(),
                                Expression::Identifier(id) if matches!(id.name.as_str(), "Map" | "Set")
                            )
                    }
                    Expression::StaticMemberExpression(mem) => {
                        self.lowerer.resolve_expr_namespace(&mem.object, self.view.body).is_some()
                            || self.is_custom_object_root(&mem.object)
                    }
                    Expression::CallExpression(_) => true,
                    _ => false,
                }
            }

            fn is_custom_class_callee(&self, callee: &Expression<'a>) -> bool {
                match callee.get_inner_expression() {
                    Expression::Identifier(id) => {
                        let name = id.name.as_str();
                        if matches!(
                            name,
                            "Date"
                                | "RegExp"
                                | "Map"
                                | "Set"
                                | "WeakMap"
                                | "WeakSet"
                                | "Error"
                                | "TypeError"
                                | "RangeError"
                                | "SyntaxError"
                                | "Promise"
                                | "Array"
                                | "Object"
                                | "Number"
                                | "String"
                                | "Boolean"
                                | "URL"
                                | "URLSearchParams"
                                | "Headers"
                                | "Request"
                                | "Response"
                                | "AbortController"
                        ) {
                            return false;
                        }
                        matches!(
                            self.lowerer.binding_named_within(name, self.view.body),
                            Some((_, Binding::ModuleValue { .. } | Binding::Helper))
                        )
                    }
                    Expression::StaticMemberExpression(mem) => {
                        self.lowerer.resolve_expr_namespace(&mem.object, self.view.body).is_some()
                    }
                    _ => false,
                }
            }
        }
        impl<'b, 'a> oxc_ast_visit::Visit<'a> for EligibilityCheck<'b, 'a> {
            fn visit_await_expression(&mut self, _: &AwaitExpression<'a>) {
                self.disqualified = true;
            }
            fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
                self.disqualified = true;
            }
            fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
                self.disqualified = true;
            }
            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
                if self.disqualified {
                    return;
                }
                let name = it.name.as_str();
                // A repeater row or render-callback parameter has a value
                // per row, which a module-level `__ae_derive` cannot see
                // (and every row would share one derived key). `bound_in`
                // says `None` for one, so ask the frames directly.
                if self.lowerer.is_callback_local(name, self.view) {
                    self.disqualified = true;
                    return;
                }
                if let Some(bound) = self.lowerer.bound_in(name, self.view) {
                    if let BoundValue::Expression(sub_expr) = bound.value {
                        let is_self = bound.view == self.view
                            && matches!(
                                sub_expr.get_inner_expression(),
                                Expression::Identifier(id) if id.name.as_str() == name
                            );
                        if !is_self {
                            self.check_sub_expr(sub_expr, bound.view);
                            return;
                        }
                    }
                }
                match self.lowerer.binding_named_within(name, self.view.body) {
                    Some((
                        _,
                        Binding::Component { .. }
                        | Binding::ComponentExpr
                        | Binding::I18n
                        | Binding::I18nT(_),
                    )) => {
                        self.disqualified = true;
                    }
                    Some((body, Binding::ModuleValue { init: Some(init) })) => {
                        self.check_sub_expr(init, View { frame: None, body: Some(body) });
                    }
                    _ => {}
                }
            }
            fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
                if self.disqualified {
                    return;
                }
                if let Some(ns_mod) =
                    self.lowerer.resolve_expr_namespace(&it.object, self.view.body)
                {
                    if matches!(
                        self.lowerer.resolve_namespace_member(ns_mod.0, it.property.name.as_str()),
                        Named::Component
                    ) {
                        self.disqualified = true;
                        return;
                    }
                }
                oxc_ast_visit::walk::walk_static_member_expression(self, it);
            }
            fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
                if self.disqualified {
                    return;
                }
                let callee = it.callee.get_inner_expression();
                match callee {
                    Expression::Identifier(id) => {
                        let name = id.name.as_str();
                        if self.lowerer.is_clsx_ident(name, self.view)
                            || matches!(
                                self.lowerer.binding_named_within(name, self.view.body),
                                Some((_, Binding::Helper))
                            )
                        {
                            self.has_complex_target = true;
                        } else if let Some(Bound {
                            value: BoundValue::Expression(b_expr), ..
                        }) = self.lowerer.bound_in(name, self.view)
                        {
                            if matches!(
                                modules::unwrap_callable_expr(b_expr).0,
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            ) {
                                self.has_complex_target = true;
                            }
                        }
                    }
                    Expression::StaticMemberExpression(mem) => {
                        if let Some(ns_mod) =
                            self.lowerer.resolve_expr_namespace(&mem.object, self.view.body)
                        {
                            if matches!(
                                self.lowerer
                                    .resolve_namespace_member(ns_mod.0, mem.property.name.as_str()),
                                Named::Component
                            ) {
                                self.disqualified = true;
                                return;
                            }
                            self.has_complex_target = true;
                        } else if self.is_custom_object_root(&mem.object) {
                            self.has_complex_target = true;
                        } else if let Expression::Identifier(obj_id) =
                            mem.object.get_inner_expression()
                        {
                            let prop = mem.property.name.as_str();
                            if (obj_id.name.as_str() == "Object"
                                && matches!(
                                    prop,
                                    "keys" | "values" | "entries" | "fromEntries" | "assign"
                                ))
                                || (obj_id.name.as_str() == "Array" && prop == "from")
                            {
                                self.has_complex_target = true;
                            }
                        }
                    }
                    _ => {
                        if matches!(
                            modules::unwrap_callable_expr(callee).0,
                            Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                        ) {
                            self.has_complex_target = true;
                        }
                    }
                }
                oxc_ast_visit::walk::walk_call_expression(self, it);
            }
            fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
                if self.disqualified {
                    return;
                }
                if self.is_custom_class_callee(&it.callee)
                    || matches!(
                        it.callee.get_inner_expression(),
                        Expression::Identifier(id) if matches!(id.name.as_str(), "Map" | "Set")
                    )
                {
                    self.has_complex_target = true;
                }
                oxc_ast_visit::walk::walk_new_expression(self, it);
            }
            fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
                if self.disqualified {
                    return;
                }
                if it.operator == oxc_syntax::operator::UnaryOperator::Typeof {
                    self.has_complex_target = true;
                }
                oxc_ast_visit::walk::walk_unary_expression(self, it);
            }
            fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
                if self.disqualified {
                    return;
                }
                if matches!(
                    it.operator,
                    oxc_syntax::operator::BinaryOperator::Instanceof
                        | oxc_syntax::operator::BinaryOperator::In
                ) {
                    self.has_complex_target = true;
                }
                oxc_ast_visit::walk::walk_binary_expression(self, it);
            }
            fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
                if self.disqualified {
                    return;
                }
                if it.properties.iter().any(|p| match p {
                    ObjectPropertyKind::SpreadProperty(_) => true,
                    ObjectPropertyKind::ObjectProperty(prop) => prop.computed,
                }) {
                    self.has_complex_target = true;
                }
                oxc_ast_visit::walk::walk_object_expression(self, it);
            }
        }
        let mut checker = EligibilityCheck {
            lowerer: self,
            view,
            depth: 0,
            disqualified: false,
            has_complex_target: unconditional,
        };
        oxc_ast_visit::Visit::visit_expression(&mut checker, expr);
        !checker.disqualified && checker.has_complex_target
    }

    /// Hoists an inline `<canvas draw={(ctx, frame, state, props) => ...} />`
    /// callback into the script module as `__ae_canvas_draw_<salt>_<N>` (salted
    /// by the root route module's source hash so distinct routes never share a
    /// draw symbol, without touching `file_path`) and returns its published name.
    pub(super) fn hoist_canvas_draw_fn(&mut self, expr: &'a Expression<'a>) -> String {
        self.demand_derived_reads_in(expr, self.scope.view, 0);
        let folded = self.module_expression(expr);
        self.helpers.mount_count += 1;
        let n = self.helpers.mount_count;
        let salt =
            aether_common::hash62_32(self.graph.modules[ModuleId::ROUTE.index()].source.as_bytes());
        let name = format!("__ae_canvas_draw_{salt}_{n}");
        let sh = Shapes::new(self.allocator);
        let stmt = sh.const_named(&name, folded);
        self.helpers.mount_statements.push(stmt);
        self.helpers.mount_names.push(name.clone());
        name
    }

    /// `Aether.helpers.name();` -- the payload of an action that calls a
    /// function the module publishes.
    pub(super) fn helper_call_script(&self, name: &str) -> String {
        let sh = Shapes::new(self.allocator);
        let call = sh.expr_stmt(sh.call(sh.helper(name), [], false));
        emit::program_text(sh, sh.vec_from([call]), 0)
    }

    /// The script module's wrapper pair for the mount effects of one
    /// component body (`lower/mount.rs`), the `n`th in the screen. `setups`
    /// are the folded setup functions in source order, each with whether it
    /// can return a cleanup. Returns the declarations to append to the
    /// module's block and the names the lifecycle actions call: the run
    /// function, and the teardown when any setup may clean up.
    ///
    /// ```js
    /// let __ae_mount_1_cleanup;
    /// function __ae_mount_1() {
    ///   const __ae_r = (() => { /* the setup */ })();
    ///   if (typeof __ae_r === "function") __ae_mount_1_cleanup = __ae_r;
    /// }
    /// function __ae_mount_1_teardown() {
    ///   const __ae_c = __ae_mount_1_cleanup;
    ///   __ae_mount_1_cleanup = undefined;
    ///   if (typeof __ae_c === "function") __ae_c();
    /// }
    /// ```
    ///
    /// The setup runs as the function it was written as, called at once,
    /// so a cleanup it returns closes over its locals as it did in React.
    /// The cleanup is held in a module binding, taken and cleared by the
    /// teardown, so a node that appears again re-runs the setup and never
    /// runs one cleanup twice. Several setups that may clean up collect
    /// their cleanups in order and the teardown runs them in that order, as
    /// React runs one component's cleanups. A setup that cannot return a
    /// function is called and not captured. The wrapper's own names are
    /// `__ae_`-prefixed so that a setup naming a module binding `r` or `c`
    /// does not meet the wrapper's local instead.
    pub(super) fn mount_wrapper(
        &self,
        n: u32,
        setups: Vec<(Expression<'a>, bool)>,
    ) -> (Vec<Statement<'a>>, Vec<String>) {
        let sh = Shapes::new(self.allocator);
        let run = format!("__ae_mount_{n}");
        let cleanup = format!("__ae_mount_{n}_cleanup");
        let teardown = format!("__ae_mount_{n}_teardown");
        let capturing = setups.iter().filter(|(_, may_cleanup)| *may_cleanup).count();
        let several = capturing > 1;

        let mut body = sh.vec();
        if several {
            // const __ae_cleanups = [];
            body.push(sh.const_named("__ae_cleanups", sh.array([])));
        }
        let mut captured = 0u32;
        for (setup, may_cleanup) in setups {
            let call = sh.call(setup, [], false);
            if !may_cleanup {
                body.push(sh.expr_stmt(call));
                continue;
            }
            captured += 1;
            if several {
                // const __ae_rK = setup();
                // if (typeof __ae_rK === "function") __ae_cleanups.push(__ae_rK);
                let r = format!("__ae_r{captured}");
                body.push(sh.const_named(&r, call));
                let push = sh.call(
                    sh.member(sh.ident("__ae_cleanups"), "push", false),
                    [sh.ident(&r)],
                    false,
                );
                body.push(sh.if_stmt(sh.typeof_is(sh.ident(&r), "function"), sh.expr_stmt(push)));
            } else {
                // const __ae_r = setup();
                // if (typeof __ae_r === "function") __ae_mount_N_cleanup = __ae_r;
                body.push(sh.const_named("__ae_r", call));
                let keep = sh.assign_named(&cleanup, sh.ident("__ae_r"));
                body.push(
                    sh.if_stmt(sh.typeof_is(sh.ident("__ae_r"), "function"), sh.expr_stmt(keep)),
                );
            }
        }
        if several {
            // __ae_mount_N_cleanup = () => __ae_cleanups.forEach((__ae_c) => __ae_c());
            let each = sh.arrow_expr(["__ae_c"], sh.call(sh.ident("__ae_c"), [], false));
            let run_all =
                sh.call(sh.member(sh.ident("__ae_cleanups"), "forEach", false), [each], false);
            body.push(sh.expr_stmt(sh.assign_named(&cleanup, sh.arrow_expr([], run_all))));
        }

        let mut out = Vec::with_capacity(3);
        let mut names = vec![run.clone()];
        if capturing > 0 {
            out.push(sh.let_uninit(&cleanup));
        }
        out.push(sh.function_decl(&run, body));
        if capturing > 0 {
            // const __ae_c = __ae_mount_N_cleanup;
            // __ae_mount_N_cleanup = undefined;
            // if (typeof __ae_c === "function") __ae_c();
            let mut down = sh.vec();
            down.push(sh.const_named("__ae_c", sh.ident(&cleanup)));
            down.push(sh.expr_stmt(sh.assign_named(&cleanup, sh.undefined())));
            let call = sh.call(sh.ident("__ae_c"), [], false);
            down.push(sh.if_stmt(sh.typeof_is(sh.ident("__ae_c"), "function"), sh.expr_stmt(call)));
            out.push(sh.function_decl(&teardown, down));
            names.push(teardown);
        }
        (out, names)
    }

    /// The fatal report for a script that crossed [`limits::MAX_SCRIPT_NODES`],
    /// if one did: `Err` to return from the compile.
    pub(super) fn report_script_overflow(&mut self) -> Result<(), CompileError> {
        let Some((module, span)) = self.budget.script_overflow.take() else {
            return Ok(());
        };
        let message = format!(
            "The screen's scripts expand to more than {} nodes once props and constants are substituted; this script crossed the limit.",
            limits::MAX_SCRIPT_NODES
        );
        let explanation = "Inlining props and constants expanded this screen's scripts past the node limit. Store shared values in `useState` or compute them in a helper function instead of chaining large constant expressions.";
        let previous = self.enter_module(module);
        let error = self.fatal_at(DiagnosticCode::NestingLimitExceeded, message, span, explanation);
        self.enter_module(previous);
        Err(error)
    }
}

impl<'c, 'a> Fold<'c, 'a> {
    /// Whether a handler is a helper of the script module: its bare name,
    /// or a synchronous arrow whose body is one call of one, by name
    /// (`() => remove(row.id)`, `(e) => { pick(e); }`). See
    /// [`Lowerer::trusted_web_helper_script`].
    fn is_helper_handler(&self, expr: &Expression<'a>) -> bool {
        let calls_helper = |expr: &Expression<'a>| match expr.get_inner_expression() {
            Expression::CallExpression(call) if !call.optional => matches!(
                call.callee.get_inner_expression(),
                Expression::Identifier(id) if self.helper_name_of(id).is_some()
            ),
            _ => false,
        };
        match expr.get_inner_expression() {
            Expression::Identifier(id) => self.helper_name_of(id).is_some(),
            Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
                ArrowFunctionBody::FunctionBody(block) => match block.statements.as_slice() {
                    [Statement::ExpressionStatement(stmt)] => calls_helper(&stmt.expression),
                    _ => false,
                },
                single => single.as_expression().is_some_and(calls_helper),
            },
            _ => false,
        }
    }

    /// A copy of `expr` as it folds: the copy's own declarations are the
    /// script's locals, every other name resolves as the fold's rules say.
    fn folded_copy(&mut self, expr: &'a Expression<'a>) -> Expression<'a> {
        let mut copy = expr.clone_in_with_semantic_ids(self.cx.allocator);
        fold::unwrap_wrappers(&mut copy);
        self.collect_locals_expr(&copy, self.module);
        self.visit_expression(&mut copy);
        copy
    }

    /// The statements of a handler payload. An arrow or function
    /// expression contributes its body, with its first parameter bound to
    /// what the runtime hands the payload ([`Self::bind_handler_params`])
    /// and its `preventDefault` / `stopPropagation` calls on that event
    /// dropped (the runtime makes them itself); a bare name -- a helper's,
    /// a setter's, a query's `refetch`, a prop bound to a function -- is a
    /// call to what it stands for, passing what the trigger hands the
    /// handler (`Aether.helpers.name(event);`; a helper used to be called
    /// with no arguments, and any other name was left uncalled); anything
    /// else is the expression as it folds.
    fn handler_payload(
        &mut self,
        expr: &'a Expression<'a>,
        trigger: &str,
    ) -> ArenaVec<'a, Statement<'a>> {
        let sh = self.sh;
        if let Some(hoisted_name) = self.maybe_hoist_custom_hook_fn(self.view, expr) {
            let handed = param_value_for_trigger(trigger);
            let returns_value = matches!(trigger, "onExecute" | "onToolCall");
            let arg = self.param_expr(&handed);
            let call = sh.call(sh.helper(&hoisted_name), [arg], false);
            return sh.vec_from([if returns_value {
                sh.return_stmt(call)
            } else {
                sh.expr_stmt(call)
            }]);
        }
        let mut copy = expr.clone_in_with_semantic_ids(self.cx.allocator);
        fold::unwrap_wrappers(&mut copy);
        self.collect_locals_expr(&copy, self.module);
        let is_async = match &copy {
            Expression::ArrowFunctionExpression(arrow) => arrow.r#async,
            Expression::FunctionExpression(func) => func.r#async,
            _ => false,
        };

        let mut out = sh.vec();
        // What the trigger hands a handler: the value for a value callback
        // (`onChangeText`, `onValueChange`), `event?.args` for an agent tool's
        // `execute`, the event otherwise -- the same rule `bind_handler_params`
        // applies to an arrow's first parameter.
        let handed = param_value_for_trigger(trigger);
        let returns_value = matches!(trigger, "onExecute" | "onToolCall");
        let bare_name =
            matches!(copy, Expression::Identifier(_) | Expression::StaticMemberExpression(_));
        let bare_helper = match &copy {
            Expression::Identifier(ident) => self.helper_name_of(ident),
            _ => None,
        };
        match copy {
            Expression::Identifier(_) if bare_helper.is_some() => {
                let arg = self.param_expr(&handed);
                let name = bare_helper.unwrap_or_default();
                let call = sh.call(sh.helper(name), [arg], false);
                out.push(if returns_value { sh.return_stmt(call) } else { sh.expr_stmt(call) });
            }
            // Any other bare name or member reference -- a setter, a query's
            // `refetch`, a prop or constant bound to a function, a namespace or
            // object method -- is the handler itself, so what it stands for is
            // called, with what the trigger hands it.
            mut callee if bare_name => {
                self.visit_expression(&mut callee);
                let arg = self.param_expr(&handed);
                let call = sh.call(callee, [arg], false);
                out.push(if returns_value { sh.return_stmt(call) } else { sh.expr_stmt(call) });
            }
            Expression::ArrowFunctionExpression(arrow) => {
                let ArrowFunctionExpression { params, body, .. } = arrow.unbox();
                self.bind_handler_params(params.unbox(), trigger, &mut out);
                match body {
                    ArrowFunctionBody::FunctionBody(block) => {
                        let stmts = block.unbox().statements;
                        self.handler_statements(stmts, true, &mut out);
                    }
                    single => {
                        // An expression body is the payload's one statement (or
                        // `return` when the trigger consumes the handler's value).
                        let stmts = match Expression::try_from(single) {
                            Ok(value) => sh.vec_from([if returns_value {
                                sh.return_stmt(value)
                            } else {
                                sh.expr_stmt(value)
                            }]),
                            Err(_) => sh.vec(),
                        };
                        self.handler_statements(stmts, false, &mut out);
                    }
                }
            }
            Expression::FunctionExpression(func) if func.body.is_some() => {
                let Function { params, body, .. } = func.unbox();
                self.bind_handler_params(params.unbox(), trigger, &mut out);
                let stmts = body.map(|block| block.unbox().statements).unwrap_or_else(|| sh.vec());
                stmts_without_event_defaults(self, stmts, &mut out);
            }
            mut other => {
                self.visit_expression(&mut other);
                out.push(sh.expr_stmt(other));
            }
        }

        if is_async {
            let run = sh.call(sh.arrow_block(true, [], out), [], false);
            return sh.vec_from([if returns_value {
                sh.return_stmt(run)
            } else {
                sh.expr_stmt(run)
            }]);
        }
        out
    }

    /// An arrow handler's body into `out`: the event's own
    /// `preventDefault` / `stopPropagation` statements dropped when the body
    /// was a block (`drop_defaults`) and has other statements to run, then the
    /// statements as they fold. When `preventDefault` / `stopPropagation` is
    /// the handler's entire body (`onClick={e => { e.stopPropagation(); }}`),
    /// keep it so the action is not stripped as an empty script.
    fn handler_statements(
        &mut self,
        mut stmts: ArenaVec<'a, Statement<'a>>,
        drop_defaults: bool,
        out: &mut ArenaVec<'a, Statement<'a>>,
    ) {
        let has_other_stmt = stmts.iter().any(|stmt| {
            !matches!(stmt, Statement::EmptyStatement(_)) && !self.is_event_default_call(stmt)
        });
        if drop_defaults && has_other_stmt {
            stmts.retain(|stmt| !self.is_event_default_call(stmt));
        }
        self.visit_snapshotted(&mut stmts);
        for stmt in stmts {
            out.push(stmt);
        }
    }

    /// Binds a handler's parameters for its payload. The runtime calls the
    /// payload with the DOM event as `event` and keeps the normalized event
    /// on `Aether.$event`, so the first parameter stands for what the
    /// trigger hands it: the value for a value callback (`onChangeText`,
    /// `onValueChange`), the event otherwise. A plain name is bound to that
    /// by its symbol; a destructuring pattern (or a name with a default) is
    /// declared from it in a statement that opens the payload. Later
    /// parameters receive nothing at runtime and keep their own names, which
    /// are locals of the payload already. The binding is by position, not
    /// by name, so `(evt) => evt.preventDefault()` works the same as
    /// `(e) => e.preventDefault()`.
    fn bind_handler_params(
        &mut self,
        params: FormalParameters<'a>,
        trigger: &str,
        out: &mut ArenaVec<'a, Statement<'a>>,
    ) {
        let value = param_value_for_trigger(trigger);
        let FormalParameters { items, .. } = params;
        let Some(first) = items.into_iter().next() else {
            return;
        };
        let FormalParameter { pattern, initializer, .. } = first;
        match (pattern, initializer) {
            (BindingPattern::BindingIdentifier(id), None) => {
                if let Some(symbol) = id.symbol_id.get() {
                    self.params.push(((self.module, symbol), value));
                }
            }
            (mut pattern, initializer) => {
                self.visit_binding_pattern(&mut pattern);
                let source = self.param_expr(&value);
                let sh = self.sh;
                let declaration = match initializer {
                    Some(default) => {
                        // const [pattern = default] = [source];
                        let mut default = default.unbox();
                        self.visit_expression(&mut default);
                        let element =
                            BindingPattern::new_assignment_pattern(SPAN, pattern, default, &sh);
                        let target = BindingPattern::new_array_pattern(
                            SPAN,
                            sh.vec_from([Some(element)]),
                            None,
                            &sh,
                        );
                        sh.const_decl(target, sh.array([source]))
                    }
                    None => sh.const_decl(pattern, source),
                };
                out.push(declaration);
            }
        }
    }

    /// `X.preventDefault()` / `X.stopPropagation()` where `X` is the
    /// handler's own event: `$event`, or the first parameter when it is
    /// bound to the event (not to a value callback's value). Only on the
    /// event: a call on any other object is kept.
    fn is_event_default_call(&self, stmt: &Statement<'a>) -> bool {
        let Statement::ExpressionStatement(statement) = stmt else {
            return false;
        };
        let Expression::CallExpression(call) = statement.expression.get_inner_expression() else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = call.callee.get_inner_expression() else {
            return false;
        };
        if !matches!(member.property.name.as_str(), "preventDefault" | "stopPropagation") {
            return false;
        }
        let Expression::Identifier(object) = member.object.get_inner_expression() else {
            return false;
        };
        object.name.as_str() == "$event"
            || matches!(
                self.symbol_of(object).and_then(|key| self.param_value(key)),
                Some(ParamValue::Event)
            )
    }
}

fn param_value_for_trigger(trigger: &str) -> ParamValue {
    match event_root_for_trigger(trigger) {
        "$event" => ParamValue::Event,
        "$event.args" => ParamValue::EventArgs,
        _ => ParamValue::EventValue,
    }
}

/// The names `stmts` declare at their own level: `var` / `let` / `const`
/// bindings (every name a pattern binds), functions and classes. What the
/// publish may name in one object literal ([`Lowerer::module_script`]).
fn top_level_declared_names(stmts: &[Statement<'_>]) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    for stmt in stmts {
        match stmt {
            Statement::VariableDeclaration(decl) => {
                for declarator in &decl.declarations {
                    for id in declarator.id.get_binding_identifiers() {
                        names.insert(id.name.to_string());
                    }
                }
            }
            Statement::FunctionDeclaration(func) => {
                if let Some(id) = &func.id {
                    names.insert(id.name.to_string());
                }
            }
            Statement::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    names.insert(id.name.to_string());
                }
            }
            _ => {}
        }
    }
    names
}

/// The top-level mutable (`let` / `var`) names `stmts` declare, so
/// [`Lowerer::module_script`] publishes them on `Aether.helpers` as live
/// getter/setter accessors rather than one-time `Object.assign` copies.
fn top_level_mutable_declared_names(stmts: &[Statement<'_>]) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    for stmt in stmts {
        if let Statement::VariableDeclaration(decl) = stmt {
            if decl.kind != VariableDeclarationKind::Const {
                for declarator in &decl.declarations {
                    for id in declarator.id.get_binding_identifiers() {
                        names.insert(id.name.to_string());
                    }
                }
            }
        }
    }
    names
}

/// A function handler's block into `out`, with the event's own
/// `preventDefault` / `stopPropagation` statements dropped when the handler
/// has other statements to run.
fn stmts_without_event_defaults<'a>(
    fold: &mut Fold<'_, 'a>,
    mut stmts: ArenaVec<'a, Statement<'a>>,
    out: &mut ArenaVec<'a, Statement<'a>>,
) {
    let has_other_stmt = stmts.iter().any(|stmt| {
        !matches!(stmt, Statement::EmptyStatement(_)) && !fold.is_event_default_call(stmt)
    });
    if has_other_stmt {
        stmts.retain(|stmt| !fold.is_event_default_call(stmt));
    }
    fold.visit_snapshotted(&mut stmts);
    for stmt in stmts {
        out.push(stmt);
    }
}

/// The static head of the script module's prelude (`src/prelude_head.js`),
/// without the file's licence header (everything up to the first blank
/// line).
fn prelude_head() -> &'static str {
    static HEAD: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    HEAD.get_or_init(|| {
        let raw = include_str!("../prelude_head.js");
        raw.split_once("\n\n").map_or(raw, |(_, body)| body)
    })
}

/// The React Native / Expo compatibility shims a script module's prelude
/// draws from (only those it names, [`rn_compat_prelude_for`]), from
/// `src/prelude.js`: `StyleSheet`, `stylex`,
/// `Platform`, `Dimensions`, `Alert`, `useColorScheme`/`useTheme`, `Haptics`,
/// `Clipboard` and the `CameraView` permission stubs. Each binds only when the
/// shell has not installed the name itself, so a runtime implementation wins
/// over the stub. They are `const`s of the module, unlike `useRouter` and
/// `useNavigate` (installed on the global so that a developer's own wrapper
/// shadows them): they are the porting on-ramp for code written against
/// React Native, spelled as the named exports a developer would import, not
/// shadow.
///
/// Camera permission is never invented: until the OS has been asked the
/// answer is `undetermined`, and the request goes to the runtime's camera API.
/// The web runtime's typed `camera` command does the same for the native tier.
///
/// The file's licence header (everything up to the first blank line) is not
/// part of the prelude, and `__AE_KEY_SYS_THEME__` stands for [`KEY_SYS_THEME`]
/// so the key stays defined in one place.
fn rn_compat_prelude() -> &'static str {
    static PRELUDE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PRELUDE.get_or_init(|| {
        let raw = include_str!("../prelude.js");
        let body = raw.split_once("\n\n").map_or(raw, |(_, body)| body);
        body.replace("__AE_KEY_SYS_THEME__", KEY_SYS_THEME)
    })
}

/// One top-level statement of the prelude ([`prelude_head`] or
/// [`rn_compat_prelude`]): the name it declares (empty for one kept
/// unconditionally), its text as written (with any continuation lines),
/// which is what its dependencies are read from, and the text the module
/// ships, compacted once ([`emit::compact_static_text`]).
struct PreludeShim {
    name: String,
    text: String,
    compact: String,
}

impl PreludeShim {
    fn new(name: String, text: String) -> Self {
        let compact = emit::compact_static_text(&text);
        Self { name, text, compact }
    }
}

/// [`rn_compat_prelude`] split into its top-level `const`s, in order. Each
/// starts on a line indented two spaces (`  const NAME = ...`); deeper
/// lines continue the one before. `src/prelude.js` keeps that layout (it
/// ships verbatim inside the module's IIFE); a shim not in it is never
/// dropped, only kept whole with the shim before it.
fn rn_compat_shims() -> &'static [PreludeShim] {
    static SHIMS: std::sync::OnceLock<Vec<PreludeShim>> = std::sync::OnceLock::new();
    SHIMS.get_or_init(|| {
        let mut shims: Vec<(String, String)> = Vec::new();
        for line in rn_compat_prelude().split_inclusive('\n') {
            if let Some(rest) = line.strip_prefix("  const ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                shims.push((name, line.to_string()));
            } else if let Some(last) = shims.last_mut() {
                last.1.push_str(line);
            }
        }
        shims.into_iter().map(|(name, text)| PreludeShim::new(name, text)).collect()
    })
}

/// The identifier-like words of `text` (strings and comments included, so a
/// shim is kept if in doubt, never dropped).
fn identifier_words(text: &str) -> std::collections::HashSet<&str> {
    let mut words = std::collections::HashSet::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let ident = c.is_ascii_alphanumeric() || c == '_' || c == '$';
        match (start, ident) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                words.insert(&text[s..i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        words.insert(&text[s..]);
    }
    words
}

/// Which of `pieces` the words in `roots` need: a piece named by a root,
/// or by the text of a piece already needed; an unnamed piece always.
fn needed_pieces<'w>(
    pieces: &'w [PreludeShim],
    roots: impl IntoIterator<Item = &'w str>,
) -> Vec<bool> {
    let mut needed: Vec<bool> = pieces.iter().map(|p| p.name.is_empty()).collect();
    let mut pending: Vec<&str> = roots.into_iter().collect();
    for piece in pieces.iter().filter(|p| p.name.is_empty()) {
        pending.extend(identifier_words(&piece.text));
    }
    while let Some(word) = pending.pop() {
        for (i, piece) in pieces.iter().enumerate() {
            if !needed[i] && piece.name == word {
                needed[i] = true;
                pending.extend(identifier_words(&piece.text));
            }
        }
    }
    needed
}

/// [`prelude_head`] split into its statements, one per line: a
/// `const NAME = ...` named `NAME`; an `if (!g.NAME) g.NAME = ...` install
/// named `NAME`, the global it installs; anything else -- and the handles
/// every module uses, `g`, `__ae_g` and `Aether` -- unnamed, so always kept.
fn prelude_head_pieces() -> &'static [PreludeShim] {
    static PIECES: std::sync::OnceLock<Vec<PreludeShim>> = std::sync::OnceLock::new();
    PIECES.get_or_init(|| {
        let mut pieces = Vec::new();
        for line in prelude_head().lines() {
            if line.trim().is_empty() {
                continue;
            }
            let trimmed = line.trim_start();
            let name_after = |prefix: &str| -> Option<String> {
                trimmed.strip_prefix(prefix).map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                        .collect()
                })
            };
            let name = name_after("const ")
                .or_else(|| name_after("if (!g."))
                .filter(|name| !matches!(name.as_str(), "g" | "__ae_g" | "Aether"))
                .unwrap_or_default();
            pieces.push(PreludeShim::new(name, format!("{line}\n")));
        }
        pieces
    })
}

/// The globals a module's prelude installs (`if (!g.useRouter) ...`) for a
/// script outside the module to call: what a handler payload that kept a
/// live `useRouter()` call resolves. Installed when anything on the screen
/// names one.
const PRELUDE_GLOBALS: &[&str] = &["useRouter", "useNavigate", "clsx", "classnames"];

/// The script module's prelude, compact: the pieces of [`prelude_head`] and
/// the React Native shims of [`rn_compat_prelude`] that `program` names, with
/// every piece those name in turn, in prelude order. The router shim
/// (`__ae_navigate`, `__ae_router`, ...) comes only with a module that
/// routes, and the global `useRouter` / `useNavigate` installs only with a
/// screen that names them -- in the module or, through `outside_words`,
/// anywhere else it carries.
fn prelude_for(program: &str, outside_words: &std::collections::HashSet<String>) -> String {
    let shims = rn_compat_shims();
    let shims_needed = needed_pieces(shims, identifier_words(program));
    let mut roots: Vec<&str> = identifier_words(program).into_iter().collect();
    for (shim, needed) in shims.iter().zip(&shims_needed) {
        if *needed {
            roots.extend(identifier_words(&shim.text));
        }
    }
    roots.extend(PRELUDE_GLOBALS.iter().copied().filter(|g| outside_words.contains(*g)));
    let head = prelude_head_pieces();
    let head_needed = needed_pieces(head, roots);
    head.iter()
        .zip(head_needed)
        .chain(shims.iter().zip(shims_needed))
        .filter(|(_, needed)| *needed)
        .map(|(piece, _)| piece.compact.as_str())
        .collect()
}

/// The identifier-like words of `text` the way the screen's protobuf
/// renders it (its `Debug` form): [`identifier_words`] after every escape
/// sequence of a quoted string (`\n`, `\"`, `\303`, `\x41`, `\u00e9`) is
/// read as a separator, so `"a;\nrun()"` yields `run`, not `nrun`.
pub(super) fn debug_text_words(text: &str) -> std::collections::HashSet<String> {
    let mut cleaned = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            cleaned.push(c);
            continue;
        }
        cleaned.push(' ');
        match chars.next() {
            Some('x') | Some('u') | Some('U') => {
                while chars.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    chars.next();
                }
            }
            Some(d) if d.is_ascii_digit() => {
                for _ in 0..2 {
                    if chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        chars.next();
                    }
                }
            }
            _ => {}
        }
    }
    identifier_words(&cleaned).into_iter().map(str::to_string).collect()
}
