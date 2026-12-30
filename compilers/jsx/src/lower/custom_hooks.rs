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

//! Custom hook inlining: a call to a component-local `useX()` hook is
//! expanded in place, binding what it returns to the caller's names
//! (`try_inline_custom_hook`, `bind_custom_hook_output`). Split out of
//! `lower/hooks.rs`; a child module for the same reason as `tests`.

use super::*;

pub(super) struct HoistedHookFn<'a> {
    pub(super) hoisted_name: String,
    pub(super) stmt: Statement<'a>,
    pub(super) fn_view: View,
    pub(super) fn_module: ModuleId,
    pub(super) fn_expr: &'a Expression<'a>,
}

pub(super) enum HoistClaim<'a> {
    AlreadyEmitted(String),
    EmitNow {
        hoisted_name: String,
        fn_view: View,
        fn_module: ModuleId,
        fn_expr: &'a Expression<'a>,
    },
}

struct CustomHookFn<'a> {
    view: View,
    module: ModuleId,
    expr: &'a Expression<'a>,
    hoisted_name: String,
}

/// Lazily hoisted JS-tier functions defined inside inlined custom hooks
/// (`use*`). Registered while a custom hook body is lowered (outside repeater
/// templates) and folded once on first JS reference into `script_module` /
/// `Aether.helpers` so multiple call sites share a single function definition
/// instead of duplicating the compiled body at every call site.
///
/// Only the `'static` `claimed` set sits behind `RefCell` so `Lowerer<'a>`
/// stays covariant in `'a`.
#[derive(Default)]
pub(super) struct CustomHookHelpers<'a> {
    entries: Vec<CustomHookFn<'a>>,
    by_body_expr: HashMap<(BodyId, usize), usize>,
    body_instances: HashMap<BodyId, String>,
    used_names: HashSet<String>,
    claimed: RefCell<HashSet<usize>>,
    statements: Vec<Statement<'a>>,
    names: Vec<String>,
}

impl<'a> CustomHookHelpers<'a> {
    pub(super) fn register_body_instance(&mut self, body: BodyId, inst: String) {
        self.body_instances.insert(body, inst);
    }

    pub(super) fn register(
        &mut self,
        body: BodyId,
        view: View,
        module: ModuleId,
        expr: &'a Expression<'a>,
        local_name: &str,
    ) {
        let (callable, _) = modules::unwrap_callable_expr(expr);
        if expr_uses_this(callable) {
            return;
        }
        let ptr = callable as *const Expression<'a> as usize;
        if self.by_body_expr.contains_key(&(body, ptr)) {
            return;
        }
        let Some(inst) = self.body_instances.get(&body) else {
            return;
        };
        let safe_local: String = local_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '$' { c } else { '_' })
            .collect();
        let safe_local = if safe_local.is_empty() { "fn" } else { safe_local.as_str() };
        let base = format!("__ae_hook_{inst}__{safe_local}");
        let hoisted_name = if self.used_names.insert(base.clone()) {
            base
        } else {
            let mut n = 2usize;
            loop {
                let cand = format!("{base}_{n}");
                if self.used_names.insert(cand.clone()) {
                    break cand;
                }
                n += 1;
            }
        };
        let idx = self.entries.len();
        self.entries.push(CustomHookFn { view, module, expr: callable, hoisted_name });
        self.by_body_expr.insert((body, ptr), idx);
    }

    pub(super) fn claim_for_hoist(&self, body: BodyId, ptr: usize) -> Option<HoistClaim<'a>> {
        let &idx = self.by_body_expr.get(&(body, ptr))?;
        let entry = self.entries.get(idx)?;
        if !self.claimed.borrow_mut().insert(idx) {
            return Some(HoistClaim::AlreadyEmitted(entry.hoisted_name.clone()));
        }
        Some(HoistClaim::EmitNow {
            hoisted_name: entry.hoisted_name.clone(),
            fn_view: entry.view,
            fn_module: entry.module,
            fn_expr: entry.expr,
        })
    }

    pub(super) fn push_hoisted(&mut self, hoisted_name: String, stmt: Statement<'a>) {
        self.statements.push(stmt);
        self.names.push(hoisted_name);
    }

    pub(super) fn take_statements_and_names(&mut self) -> (Vec<Statement<'a>>, Vec<String>) {
        (std::mem::take(&mut self.statements), std::mem::take(&mut self.names))
    }

    pub(super) fn has_statements(&self) -> bool {
        !self.statements.is_empty()
    }

    pub(super) fn truncate_bodies(&mut self, bodies_mark: usize) {
        self.by_body_expr.retain(|&(body, _), _| body.index() < bodies_mark);
        self.body_instances.retain(|&body, _| body.index() < bodies_mark);
    }
}

impl<'a> Lowerer<'a> {
    fn register_custom_hook_fn(
        &mut self,
        body: BodyId,
        view: View,
        module: ModuleId,
        expr: &'a Expression<'a>,
        local_name: &str,
    ) {
        if self.walk.in_repeater > 0 {
            return;
        }
        self.helpers.custom_hook_fns.register(body, view, module, expr, local_name);
    }

    fn register_returned_hook_fns(
        &mut self,
        body: BodyId,
        view: View,
        module: ModuleId,
        expr: &'a Expression<'a>,
        fallback_name: &str,
        depth: usize,
    ) {
        if depth == 0 || self.walk.in_repeater > 0 {
            return;
        }
        let (unwrapped, _) = modules::unwrap_callable_expr(expr);
        match unwrapped {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                let name = if fallback_name.is_empty() { "fn" } else { fallback_name };
                self.register_custom_hook_fn(body, view, module, unwrapped, name);
            }
            Expression::ObjectExpression(obj) => {
                for prop in &obj.properties {
                    let ObjectPropertyKind::ObjectProperty(p) = prop else {
                        continue;
                    };
                    if p.computed || p.method {
                        continue;
                    }
                    let key = match &p.key {
                        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                        PropertyKey::Identifier(id) => Some(id.name.as_str()),
                        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                        _ => None,
                    };
                    if let Some(k) = key {
                        let next_name = if fallback_name.is_empty() {
                            k.to_string()
                        } else {
                            format!("{fallback_name}_{k}")
                        };
                        self.register_returned_hook_fns(
                            body,
                            view,
                            module,
                            &p.value,
                            &next_name,
                            depth - 1,
                        );
                    }
                }
            }
            Expression::ArrayExpression(arr) => {
                for (i, elem) in arr.elements.iter().enumerate() {
                    if let Some(e) = elem.as_expression() {
                        let next_name = if fallback_name.is_empty() {
                            format!("item_{i}")
                        } else {
                            format!("{fallback_name}_{i}")
                        };
                        self.register_returned_hook_fns(
                            body,
                            view,
                            module,
                            e,
                            &next_name,
                            depth - 1,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// Resolves a member path directly through a custom hook's return object
    /// or tuple without synthesizing new AST nodes or detaching methods that
    /// rely on `this`.
    pub(super) fn resolve_custom_hook_member(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        path: &[PathSeg<'a>],
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        if depth == 0 {
            return None;
        }
        let unwrapped = expr.without_parentheses();
        let Some((seg, rest)) = path.split_first() else {
            return Some((expr, view));
        };
        if let Expression::Identifier(id) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(id.name.as_str(), view)
            {
                if !(std::ptr::eq(bound_expr, expr) && bound_view == view) {
                    return self.resolve_custom_hook_member(
                        bound_expr,
                        bound_view,
                        path,
                        depth - 1,
                    );
                }
            }
        }
        match (unwrapped, seg) {
            (Expression::ObjectExpression(obj), PathSeg::Prop(key)) => {
                let mut found: Option<(&'a Expression<'a>, View)> = None;
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            if p.computed {
                                return None;
                            }
                            let k = match &p.key {
                                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                _ => None,
                            };
                            if k == Some(*key) {
                                if p.method || expr_uses_this(&p.value) {
                                    return None;
                                }
                                found = Some((&p.value, view));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            let mut spread_entries = Vec::new();
                            if !self.expand_spread_props(
                                &spread.argument,
                                view,
                                &mut spread_entries,
                            ) {
                                return None;
                            }
                            for (k, bound, _) in spread_entries {
                                if k == *key {
                                    if let BoundValue::Expression(e) = bound.value {
                                        if expr_uses_this(e) {
                                            return None;
                                        }
                                        found = Some((e, bound.view));
                                    }
                                }
                            }
                        }
                    }
                }
                let (prop_expr, prop_view) = found?;
                self.resolve_custom_hook_member(prop_expr, prop_view, rest, depth - 1)
            }
            (Expression::ArrayExpression(arr), PathSeg::Index(i)) => {
                let elem = arr.elements.get(*i)?.as_expression()?;
                self.resolve_custom_hook_member(elem, view, rest, depth - 1)
            }
            _ => None,
        }
    }

    pub(super) fn record_hoisted_hook_fns(&mut self, hoisted: Vec<HoistedHookFn<'a>>) {
        for item in hoisted {
            self.helpers.custom_hook_fns.push_hoisted(item.hoisted_name, item.stmt);
            self.demand_reads(item.fn_module, true, |reads| {
                oxc_ast_visit::Visit::visit_expression(reads, item.fn_expr);
            });
        }
    }

    /// Removes inlined custom-hook declarations from the script module's
    /// statement lists and drops their stripped names from `export_function_names`
    /// and `helpers.names` so the module does not emit dead
    /// `Aether.helpers["useX"] = useX` publish assignments.
    pub(super) fn strip_inlined_custom_hooks(
        &mut self,
        helper_statements: &mut Vec<&'a Statement<'a>>,
        export_function_names: &mut Vec<String>,
    ) {
        if self.walk.inlined_custom_hooks.is_empty() {
            return;
        }
        let mut removed_names: HashSet<String> = HashSet::new();
        let collect_names = |stmt: &Statement<'a>, out: &mut HashSet<String>| {
            let decl = match stmt {
                Statement::ExportDeclaration(e) => Some(&e.declaration),
                other => other.as_declaration(),
            };
            match decl {
                Some(Declaration::FunctionDeclaration(f)) => {
                    if let Some(id) = &f.id {
                        out.insert(id.name.to_string());
                    }
                }
                Some(Declaration::VariableDeclaration(vd)) => {
                    for d in &vd.declarations {
                        for id in d.id.get_binding_identifiers() {
                            out.insert(id.name.to_string());
                        }
                    }
                }
                _ => {}
            }
        };
        helper_statements.retain(|stmt| {
            if self.walk.inlined_custom_hooks.contains(&(ModuleId::ROUTE, stmt.span())) {
                collect_names(stmt, &mut removed_names);
                false
            } else {
                true
            }
        });
        self.helpers.module_statements.retain(|(m, stmt)| {
            if self.walk.inlined_custom_hooks.contains(&(*m, stmt.span())) {
                collect_names(stmt, &mut removed_names);
                false
            } else {
                true
            }
        });
        self.helpers.statements.retain(|(m, stmt)| {
            if self.walk.inlined_custom_hooks.contains(&(*m, stmt.span())) {
                collect_names(stmt, &mut removed_names);
                false
            } else {
                true
            }
        });
        if !removed_names.is_empty() {
            export_function_names.retain(|n| !removed_names.contains(n));
            self.helpers.names.retain(|n| !removed_names.contains(n));
        }
    }
    /// Whether `name` follows the React custom hook naming convention (`use`
    /// followed by an uppercase ASCII letter) and is not a built-in framework
    /// hook.
    pub(super) fn is_custom_hook_name(name: &str) -> bool {
        name.strip_prefix("use")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase())
            && !validate::is_framework_supplied_name(name)
    }

    /// Resolves a path of object keys / array indices into a custom hook's
    /// return expression in `view`.
    fn resolve_hook_return_leaf(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        path: &[PathSeg<'a>],
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        if depth == 0 {
            return None;
        }
        let unwrapped = expr.without_parentheses();
        if !path.is_empty() {
            if let Expression::Identifier(id) = unwrapped {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                    self.bound_in(id.name.as_str(), view)
                {
                    if !(std::ptr::eq(bound_expr, expr) && bound_view == view) {
                        return self.resolve_hook_return_leaf(
                            bound_expr,
                            bound_view,
                            path,
                            depth - 1,
                        );
                    }
                }
            }
        }
        let Some((seg, rest)) = path.split_first() else {
            return Some((expr, view));
        };
        match (unwrapped, seg) {
            (Expression::ObjectExpression(obj), PathSeg::Prop(key)) => {
                let mut found: Option<(&'a Expression<'a>, View)> = None;
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            if p.computed {
                                return None;
                            }
                            let k = match &p.key {
                                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                _ => None,
                            };
                            if k == Some(*key) {
                                found = Some((&p.value, view));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            let mut spread_entries = Vec::new();
                            if !self.expand_spread_props(
                                &spread.argument,
                                view,
                                &mut spread_entries,
                            ) {
                                return None;
                            }
                            for (k, bound, _) in spread_entries {
                                if k == *key {
                                    if let BoundValue::Expression(e) = bound.value {
                                        found = Some((e, bound.view));
                                    }
                                }
                            }
                        }
                    }
                }
                let (prop_expr, prop_view) = found?;
                self.resolve_hook_return_leaf(prop_expr, prop_view, rest, depth - 1)
            }
            (Expression::ArrayExpression(arr), PathSeg::Index(i)) => {
                let elem = arr.elements.get(*i)?.as_expression()?;
                self.resolve_hook_return_leaf(elem, view, rest, depth - 1)
            }
            _ if Self::is_replayable(expr) => Some((self.synth_path_expr(expr, path), view)),
            _ => None,
        }
    }

    /// Attempts to inline a user-defined custom hook call (`use*`) at the top
    /// level of a component (or parent custom hook) body.
    pub(super) fn try_inline_custom_hook(
        &mut self,
        binding_pat: Option<&'a BindingPattern<'a>>,
        init: &'a Expression<'a>,
        caller_locals: &mut HashMap<&'a str, FrameBinding<'a>>,
        mount_effects: &mut Vec<MountEffect<'a>>,
    ) -> bool {
        let Expression::CallExpression(call) = init.without_parentheses() else {
            return false;
        };
        let callee_name = match call.callee.without_parentheses() {
            Expression::Identifier(ident) => ident.name.as_str(),
            _ => return false,
        };
        if !Self::is_custom_hook_name(callee_name) {
            return false;
        }
        let Some(helper) = self.find_helper_ast(callee_name) else {
            return false;
        };
        let Some(hook_scope) = helper.scope_id else {
            return false;
        };
        let home_mod = self.body_module(helper.view.body);
        let declared_name = if helper.declared.is_empty() { callee_name } else { helper.declared };

        let hook_key = (home_mod, declared_name.to_string());
        if self.walk.inlining_hooks.contains(&hook_key) {
            let span = call.span;
            let file = self.walk.file_path.to_string_lossy().to_string();
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::RecursiveComponent,
                format!("Recursive custom hook `{declared_name}` cannot be inlined at compile time."),
                file,
            )
            .with_explanation(
                "Aether inlines custom hooks statically at compile time. Direct or mutual recursion in custom hooks has no static termination bound.",
            )
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
            self.sink.push(diag);
            return true;
        }

        if let Some(stmt_span) = helper.stmt_span {
            self.walk.inlined_custom_hooks.insert((home_mod, stmt_span));
        }
        crate::expr::lower::Resolve::note_helper_inlined(
            self,
            callee_name,
            declared_name,
            helper.view.body,
        );

        let caller_view = self.scope.view;
        let caller_frame_view = if caller_locals.is_empty() {
            caller_view
        } else {
            let temp_frame = self.push_body_frame(caller_locals.clone());
            self.scope.view = caller_view;
            View { frame: Some(temp_frame), body: caller_view.body }
        };

        let inst = self.next_instance_path(declared_name);
        let inst_name = inst.clone();
        self.walk.instances.push(inst);
        self.walk.inlining_hooks.push(hook_key);
        let prev_module = self.enter_module(home_mod);
        if home_mod != ModuleId::ROUTE {
            // An imported custom hook whose body contains JSX is classified as
            // `Binding::Component` rather than `Binding::Helper`, so the early
            // route `demand_reads` skipped its body. Demand its module reads
            // before lowering its body or folding any handlers/effects inside it
            // so colliding private helpers and mutable `let`/`var` bindings in
            // `home_mod` claim `$N` names first.
            self.demand_reads(home_mod, true, |reads| {
                oxc_ast_visit::Visit::visit_formal_parameters(reads, helper.params);
                if let Some(expr) = helper.body_expr {
                    oxc_ast_visit::Visit::visit_expression(reads, expr);
                }
                if let Some(stmts) = helper.body_stmts {
                    for stmt in stmts {
                        oxc_ast_visit::Visit::visit_statement(reads, stmt);
                    }
                }
            });
        }

        let mut hook_param_scope: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        for (idx, param) in helper.params.items.iter().enumerate() {
            let arg_opt = call.arguments.get(idx).and_then(|a| a.as_expression());
            match &param.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    self.classify_in(home_mod, id.symbol_id.get(), Binding::Prop);
                    if let Some(arg_expr) = arg_opt {
                        hook_param_scope.insert(
                            id.name.as_str(),
                            FrameBinding::written_at(Bound {
                                value: self.bound_value_of(arg_expr),
                                view: caller_frame_view,
                            }),
                        );
                    } else if let Some(default_expr) = param.initializer.as_deref() {
                        hook_param_scope.insert(
                            id.name.as_str(),
                            FrameBinding::own(self.bound_value_of(default_expr)),
                        );
                    }
                }
                _ => {
                    let base_opt = arg_opt
                        .map(|e| (e, Some(caller_frame_view)))
                        .or_else(|| param.initializer.as_deref().map(|e| (e, None)));
                    for pb in collect_pattern_bindings(&param.pattern) {
                        self.classify_in(home_mod, pb.symbol, Binding::Prop);
                        if let Some((base_expr, base_view_opt)) = base_opt {
                            let lookup_view = base_view_opt.unwrap_or(helper.view);
                            if let Some((leaf_expr, leaf_view)) =
                                self.resolve_hook_return_leaf(base_expr, lookup_view, &pb.path, 8)
                            {
                                let fb = if base_view_opt.is_some() {
                                    FrameBinding::written_at(Bound {
                                        value: self.bound_value_of(leaf_expr),
                                        view: leaf_view,
                                    })
                                } else {
                                    FrameBinding::own(self.bound_value_of(leaf_expr))
                                };
                                hook_param_scope.insert(pb.name, fb);
                                continue;
                            }
                        }
                        if let Some(def_expr) = pb.default {
                            hook_param_scope
                                .insert(pb.name, FrameBinding::own(self.bound_value_of(def_expr)));
                        }
                    }
                }
            }
        }

        let param_frame = if hook_param_scope.is_empty() && helper.view.frame.is_none() {
            None
        } else {
            Some(self.push_frame(hook_param_scope, helper.view.frame, None))
        };
        let hook_body_id = BodyId::new(self.scope.bodies.len());
        self.scope.custom_hook_bodies.insert(hook_body_id);
        if self.walk.in_repeater == 0 {
            self.helpers.custom_hook_fns.register_body_instance(hook_body_id, inst_name);
        }
        self.scope.bodies.push(Body {
            module: home_mod,
            scope: hook_scope,
            parent: helper.view,
            params: param_frame,
            lexical_parent: None,
            active_frame: None,
        });
        if let Some(pf) = param_frame {
            self.scope.frames[pf.index()].set_body(hook_body_id);
        }
        self.scope.view.body = Some(hook_body_id);
        let hook_body_frame = self.push_body_frame(HashMap::new());
        let hook_final_view = View { frame: Some(hook_body_frame), body: Some(hook_body_id) };

        let mut hook_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        let mut ret_expr: Option<&'a Expression<'a>> = helper.body_expr;

        if ret_expr.is_none() {
            if let Some(stmts) = helper.body_stmts {
                for stmt in stmts {
                    match stmt {
                        Statement::VariableDeclaration(var_decl) => {
                            let mut is_inner_hook = false;
                            for decl in &var_decl.declarations {
                                if let Some(decl_init) = &decl.init {
                                    if self.inspect_hook_or_var(&decl.id, decl_init)
                                        || self.try_inline_custom_hook(
                                            Some(&decl.id),
                                            decl_init,
                                            &mut hook_locals,
                                            mount_effects,
                                        )
                                    {
                                        is_inner_hook = true;
                                    }
                                }
                            }
                            if !is_inner_hook {
                                for decl in &var_decl.declarations {
                                    let Some(decl_init) = &decl.init else {
                                        continue;
                                    };
                                    let (callable, _) = modules::unwrap_callable_expr(decl_init);
                                    if matches!(
                                        callable,
                                        Expression::ArrowFunctionExpression(_)
                                            | Expression::FunctionExpression(_)
                                    ) {
                                        if let BindingPattern::BindingIdentifier(id) = &decl.id {
                                            self.classify(id.symbol_id.get(), Binding::BodyConst);
                                            self.register_custom_hook_fn(
                                                hook_body_id,
                                                hook_final_view,
                                                home_mod,
                                                callable,
                                                id.name.as_str(),
                                            );
                                            hook_locals.insert(
                                                id.name.as_str(),
                                                FrameBinding::own(BoundValue::Expression(callable)),
                                            );
                                            continue;
                                        }
                                    }
                                    self.bind_local_const_declarator(
                                        &decl.id,
                                        decl_init,
                                        stmt,
                                        None,
                                        &mut hook_locals,
                                    );
                                }
                            }
                            for (&k, &v) in &hook_locals {
                                self.scope.frames[hook_body_frame.index()].bind(k, v);
                            }
                        }
                        Statement::FunctionDeclaration(func_decl) => {
                            if let Some(id) = &func_decl.id {
                                let fn_expr = self.function_as_expression(func_decl.as_ref());
                                self.classify(id.symbol_id.get(), Binding::BodyConst);
                                self.register_custom_hook_fn(
                                    hook_body_id,
                                    hook_final_view,
                                    home_mod,
                                    fn_expr,
                                    id.name.as_str(),
                                );
                                let fb = FrameBinding::own(BoundValue::Expression(fn_expr));
                                hook_locals.insert(id.name.as_str(), fb);
                                self.scope.frames[hook_body_frame.index()]
                                    .bind(id.name.as_str(), fb);
                            }
                        }
                        Statement::ExpressionStatement(expr_stmt) => {
                            if let Expression::CallExpression(inner_call) =
                                expr_stmt.expression.without_parentheses()
                            {
                                let inner_callee = match &inner_call.callee {
                                    Expression::Identifier(ident) => Some(ident.name.as_str()),
                                    _ => None,
                                };
                                if let Some("useQuery" | "useEntity" | "useEntitySet") =
                                    inner_callee
                                {
                                    self.extract_query_hook(inner_call);
                                } else if self.try_inline_custom_hook(
                                    None,
                                    &expr_stmt.expression,
                                    &mut hook_locals,
                                    mount_effects,
                                ) {
                                    for (&k, &v) in &hook_locals {
                                        self.scope.frames[hook_body_frame.index()].bind(k, v);
                                    }
                                } else {
                                    match self.hook_statement(inner_call) {
                                        HookStatement::Mount(mut effect) => {
                                            effect.view = hook_final_view;
                                            mount_effects.push(effect);
                                        }
                                        HookStatement::Refused { callee, why } => {
                                            self.report_hook_survives(
                                                &callee,
                                                inner_call.span,
                                                why,
                                            );
                                        }
                                        HookStatement::Plain => {}
                                    }
                                }
                            }
                        }
                        Statement::ReturnStatement(ret) => {
                            ret_expr = ret.argument.as_ref();
                            break;
                        }
                        // Control flow is not modeled in an inlined hook any
                        // more than in a component body: an early `return`
                        // inside an `if` would otherwise be silently skipped
                        // in favor of the final one.
                        Statement::IfStatement(_)
                        | Statement::SwitchStatement(_)
                        | Statement::ForStatement(_)
                        | Statement::ForInStatement(_)
                        | Statement::ForOfStatement(_)
                        | Statement::WhileStatement(_)
                        | Statement::DoWhileStatement(_)
                        | Statement::TryStatement(_)
                        | Statement::ThrowStatement(_)
                        | Statement::LabeledStatement(_)
                        | Statement::BlockStatement(_)
                        | Statement::ClassDeclaration(_) => {
                            let owner = format!("custom hook `{declared_name}`");
                            self.report_unsupported_body_statement(
                                &owner,
                                "inlined custom hook bodies",
                                stmt,
                            );
                        }
                        _ => {}
                    }
                }
            }
        }

        if let Some(ret) = ret_expr {
            self.register_returned_hook_fns(hook_body_id, hook_final_view, home_mod, ret, "", 4);
        }

        self.walk.inlining_hooks.pop();
        self.scope.view = caller_view;
        self.enter_module(prev_module);

        let (Some(pat), Some(ret)) = (binding_pat, ret_expr) else {
            self.walk.instances.pop();
            return true;
        };

        let caller_mod = self.walk.module;
        let caller_scoped = !self.walk.instances.is_empty();

        // Direct hook call in return position (`return useState(init)`).
        if let Some(decl) = parse_hook(pat, ret) {
            let prev_mod = self.enter_module(home_mod);
            let saved_v = std::mem::replace(&mut self.scope.view, hook_final_view);
            self.record_hook(decl);
            self.scope.view = saved_v;
            self.enter_module(prev_mod);
            self.walk.instances.pop();
            for pb in collect_pattern_bindings(pat) {
                if let Some(sym) = pb.symbol {
                    if let Some(b) = self.graph.modules[home_mod.index()].symbols.get(sym).cloned()
                    {
                        self.classify_in(caller_mod, Some(sym), b.clone());
                        if let Some(c_body) = caller_view.body {
                            if matches!(b, Binding::StateValue { .. } | Binding::StateSetter { .. })
                            {
                                self.scope.instance_state.insert((c_body, sym), b);
                                self.scope.instance_symbols.insert((caller_mod, sym));
                            }
                        }
                    }
                }
            }
            return true;
        }
        self.walk.instances.pop();

        let bindings = collect_pattern_bindings(pat);
        for binding in bindings {
            if binding.is_rest {
                continue;
            }
            let resolved = self
                .resolve_hook_return_leaf(ret, hook_final_view, &binding.path, 8)
                .or_else(|| binding.default.map(|def| (def, caller_frame_view)));
            let Some((leaf_expr, leaf_view)) = resolved else {
                continue;
            };
            self.bind_custom_hook_output(
                &binding,
                leaf_expr,
                leaf_view,
                caller_mod,
                caller_view.body,
                caller_scoped,
                caller_locals,
            );
        }

        true
    }

    /// Binds one pattern leaf of a caller's custom hook declaration (`const
    /// { count, increment } = useCounter()`) to the resolved return expression
    /// leaf from the custom hook.
    fn bind_custom_hook_output(
        &mut self,
        binding: &PatternBinding<'a>,
        leaf_expr: &'a Expression<'a>,
        leaf_view: View,
        caller_mod: ModuleId,
        caller_body: Option<BodyId>,
        caller_scoped: bool,
        caller_locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let mut cur_expr = leaf_expr;
        let mut cur_view = leaf_view;
        for _ in 0..8 {
            let Expression::Identifier(ident) = cur_expr.without_parentheses() else {
                break;
            };
            if let Some(Bound { value, view: next_view }) =
                self.bound_in(ident.name.as_str(), cur_view)
            {
                match value {
                    BoundValue::Expression(next_expr) => {
                        if std::ptr::eq(next_expr, cur_expr) && next_view == cur_view {
                            break;
                        }
                        cur_expr = next_expr;
                        cur_view = next_view;
                        continue;
                    }
                    other => {
                        self.classify_in(caller_mod, binding.symbol, Binding::BodyConst);
                        caller_locals.insert(
                            binding.name,
                            FrameBinding::written_at(Bound { value: other, view: next_view }),
                        );
                        return;
                    }
                }
            }
            let cur_mod = self.body_module(cur_view.body);
            let found_binding =
                self.binding_of_in_view(cur_mod, ident, cur_view.body).cloned().or_else(|| {
                    self.binding_named_within(ident.name.as_str(), cur_view.body)
                        .map(|(_, b)| b.clone())
                });
            if let Some(hook_binding) = found_binding {
                match &hook_binding {
                    Binding::StateValue { .. } | Binding::StateSetter { .. } => {
                        if let Some(sym) = binding.symbol {
                            if let Some(c_body) = caller_body {
                                self.scope
                                    .instance_state
                                    .insert((c_body, sym), hook_binding.clone());
                                self.scope.instance_symbols.insert((caller_mod, sym));
                            }
                        }
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    Binding::Ref { .. } => {
                        if let Some(caller_sym) = binding.symbol {
                            let table = &self.graph.modules[cur_mod.index()];
                            let inner_sym = ident
                                .reference_id
                                .get()
                                .and_then(|r| table.scoping.get_reference(r).symbol_id())
                                .or_else(|| {
                                    self.declaration_named(ident.name.as_str(), cur_view.body)
                                        .map(|(_, s, _)| s)
                                });
                            if let Some(inner_sym) = inner_sym {
                                self.scope
                                    .aliased_refs
                                    .insert((caller_mod, caller_sym), (cur_mod, inner_sym));
                            }
                        }
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    Binding::Media { .. }
                    | Binding::Dialog { .. }
                    | Binding::Router(_)
                    | Binding::I18n
                    | Binding::I18nReady
                    | Binding::I18nT(_)
                    | Binding::ResourceRefetch { .. }
                    | Binding::CameraPermissionRequest { .. }
                    | Binding::EntityUpdater { .. }
                    | Binding::EntityRemover { .. }
                    | Binding::AuthAction(_)
                    | Binding::NotificationsAction(_) => {
                        let _ = caller_scoped;
                        self.classify_in(caller_mod, binding.symbol, hook_binding);
                        return;
                    }
                    _ => {}
                }
            }
            break;
        }

        if let Some(body) = cur_view.body {
            if self.scope.custom_hook_bodies.contains(&body) {
                let (callable, _) = modules::unwrap_callable_expr(cur_expr);
                if matches!(
                    callable,
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                ) {
                    self.register_custom_hook_fn(
                        body,
                        cur_view,
                        self.body_module(Some(body)),
                        callable,
                        binding.name,
                    );
                }
            }
        }
        self.classify_in(caller_mod, binding.symbol, Binding::BodyConst);
        caller_locals.insert(
            binding.name,
            FrameBinding::written_at(Bound {
                value: self.bound_value_of(cur_expr),
                view: cur_view,
            }),
        );
    }

    /// Emits `AE1112` when a script calls `Aether.read("k")` or
    /// `Aether.write("k", ...)` with a bare literal key `"k"` that is not a
    /// top-level screen state key while one or more instance-scoped state keys
    /// (`<HookOrComponent>_N__k`) exist.
    pub(super) fn audit_unscoped_instance_state_keys(
        &mut self,
        program: &Program<'a>,
        unrendered_route_spans: &[Span],
    ) {
        use oxc_ast_visit::Visit as _;

        let mut scoped_by_leaf: HashMap<String, Vec<String>> = HashMap::new();
        for full_key in self.state.initial.keys() {
            if full_key.contains('.') || full_key.starts_with("__ae_") {
                continue;
            }
            let Some((prefix, leaf)) = full_key.rsplit_once("__") else {
                continue;
            };
            if leaf.is_empty() || prefix.is_empty() {
                continue;
            }
            let has_instance_suffix = prefix.rsplit_once('_').is_some_and(|(head, idx)| {
                !head.is_empty() && !idx.is_empty() && idx.bytes().all(|b| b.is_ascii_digit())
            });
            if !has_instance_suffix {
                continue;
            }
            scoped_by_leaf.entry(leaf.to_owned()).or_default().push(full_key.clone());
        }
        if scoped_by_leaf.is_empty() {
            return;
        }
        for keys in scoped_by_leaf.values_mut() {
            keys.sort();
            keys.dedup();
        }

        #[derive(Default)]
        struct StoreLiteralCallCollector {
            calls: Vec<(&'static str, String, Span)>,
        }
        impl<'v> oxc_ast_visit::Visit<'v> for StoreLiteralCallCollector {
            fn visit_call_expression(&mut self, call: &CallExpression<'v>) {
                if let Expression::StaticMemberExpression(mem) = call.callee.without_parentheses() {
                    let method = match mem.property.name.as_str() {
                        "read" => Some("read"),
                        "write" => Some("write"),
                        _ => None,
                    };
                    let is_aether = match mem.object.without_parentheses() {
                        Expression::Identifier(id) => id.name.as_str() == "Aether",
                        Expression::StaticMemberExpression(parent) => {
                            parent.property.name.as_str() == "Aether"
                                && matches!(
                                    parent.object.without_parentheses(),
                                    Expression::Identifier(id)
                                        if matches!(id.name.as_str(), "window" | "globalThis")
                                )
                        }
                        _ => false,
                    };
                    if let (Some(method), true) = (method, is_aether) {
                        if let Some(first_arg) =
                            call.arguments.first().and_then(|a| a.as_expression())
                        {
                            let lit_key = match first_arg.without_parentheses() {
                                Expression::StringLiteral(s) => Some(s.value.as_str().to_owned()),
                                Expression::TemplateLiteral(tpl) if tpl.expressions.is_empty() => {
                                    tpl.quasis.first().map(|q| {
                                        q.value
                                            .cooked
                                            .as_ref()
                                            .map(|c| c.as_str())
                                            .unwrap_or(q.value.raw.as_str())
                                            .to_owned()
                                    })
                                }
                                _ => None,
                            };
                            if let Some(key) = lit_key {
                                self.calls.push((method, key, first_arg.span()));
                            }
                        }
                    }
                }
                oxc_ast_visit::walk::walk_call_expression(self, call);
            }
        }

        let mut findings: Vec<(ModuleId, &'static str, String, Span)> = Vec::new();
        let mut route_collector = StoreLiteralCallCollector::default();
        route_collector.visit_program(program);
        for (method, key, span) in route_collector.calls {
            if !unrendered_route_spans.iter().any(|s| span.start >= s.start && span.end <= s.end) {
                findings.push((ModuleId::ROUTE, method, key, span));
            }
        }

        let mut imported_mods: Vec<ModuleId> = Vec::new();
        for &(m, _) in &self.walk.inlined {
            if m != ModuleId::ROUTE && !imported_mods.contains(&m) {
                imported_mods.push(m);
            }
        }
        for &(m, _) in &self.helpers.module_statements {
            if m != ModuleId::ROUTE && !imported_mods.contains(&m) {
                imported_mods.push(m);
            }
        }
        for &(m, _) in &self.walk.inlined_custom_hooks {
            if m != ModuleId::ROUTE && !imported_mods.contains(&m) {
                imported_mods.push(m);
            }
        }
        for m in imported_mods {
            let mut mod_collector = StoreLiteralCallCollector::default();
            for &(im, func) in &self.walk.inlined {
                if im == m {
                    mod_collector.visit_function(func, oxc_syntax::scope::ScopeFlags::Function);
                }
            }
            for &(sm, stmt) in &self.helpers.module_statements {
                if sm == m {
                    mod_collector.visit_statement(stmt);
                }
            }
            for stmt in &self.graph.modules[m.index()].program.body {
                if self.walk.inlined_custom_hooks.contains(&(m, stmt.span())) {
                    mod_collector.visit_statement(stmt);
                }
            }
            for (method, key, span) in mod_collector.calls {
                findings.push((m, method, key, span));
            }
        }

        let mut seen: HashSet<(ModuleId, Span)> = HashSet::new();
        for (module, method, key, span) in findings {
            if !seen.insert((module, span)) {
                continue;
            }
            if key.is_empty()
                || key.contains('.')
                || key.contains("__")
                || key.starts_with('_')
                || self.state.initial.contains_key(&key)
            {
                continue;
            }
            let Some(matches) = scoped_by_leaf.get(&key) else {
                continue;
            };
            let msg = if matches.len() == 1 {
                format!(
                    "`Aether.{method}(\"{key}\")` targets an uninitialized top-level key, while `{}` is instance-scoped state declared inside a custom hook or child component.",
                    matches[0]
                )
            } else {
                let joined =
                    matches.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
                format!(
                    "`Aether.{method}(\"{key}\")` targets an uninitialized top-level key, while instance-scoped state keys ({joined}) exist for `{key}`."
                )
            };
            let prev = self.enter_module(module);
            let file = self.walk.file_path.to_string_lossy().to_string();
            let resolved = self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            );
            let diag = AetherDiagnostic::warning_code(
                DiagnosticCode::UnscopedInstanceStateKey,
                msg,
                file,
            )
            .with_explanation(
                "Aether scopes `useState` declared inside custom hooks and child components per call site (`<Name>_N__<var>`) so multiple instances do not overwrite each other. Reading or writing the bare local name via `Aether.read` / `Aether.write` misses that scoped key.",
            )
            .with_suggested_fix(
                "Use the hook's returned state value and setter directly, lift state that must be addressed by a literal string key to the route root, or use `useStorage(\"key\", init)` / `useSession(\"key\", init)` for shared global keys.",
            )
            .with_span(resolved);
            self.push_diagnostic_once(diag);
            self.enter_module(prev);
        }
    }
}

fn expr_uses_this(expr: &Expression<'_>) -> bool {
    struct ThisFinder(bool);
    impl<'a> oxc_ast_visit::Visit<'a> for ThisFinder {
        fn visit_this_expression(&mut self, _: &oxc_ast::ast::ThisExpression) {
            self.0 = true;
        }
    }
    let mut finder = ThisFinder(false);
    oxc_ast_visit::Visit::visit_expression(&mut finder, expr);
    finder.0
}
