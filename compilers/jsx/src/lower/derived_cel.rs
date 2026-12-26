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

//! Screen-level declarative CEL `DerivedBinding` materialization, dead-binding
//! pruning, and exact UPB wire-depth diagnostics (`AE1056`).

use super::*;
use crate::expr::lower::proto_expr_wire_depth;
use expr_rust_proto::ExprView;
use layout_rust_proto::{ActionView, CommandView, SvgElementView};

type SavedI18nProbeState = (
    BTreeMap<String, aether_common::i18n_message::I18nMessage>,
    Vec<AetherDiagnostic>,
    HashSet<(String, u32, u32, String)>,
    ExtractedI18nUsage,
);

struct DeepestExprHit {
    total_wire_depth: usize,
    expr_wire_depth: usize,
    enclosing_wire_depth: usize,
    fingerprint: u64,
    enclosing_node_id: String,
    context_label: String,
}

impl<'a> Lowerer<'a> {
    /// Materializes a pure CEL component-body expression into a screen-level
    /// `UIScreen.derived_bindings` entry (`__ae_derived_cel_*`) once its wire
    /// message depth reaches `28` (~13+ nested CEL calls/selects), preventing
    /// chained `const` and `let` formulas from growing past the 100-message
    /// protobuf wire recursion cap (`AE1056`) while keeping shallow screens
    /// byte-identical.
    pub(super) fn try_materialize_cel_derived_binding(
        &mut self,
        name: &'a str,
        symbol: Option<SymbolId>,
        init: &'a Expression<'a>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) -> bool {
        const CEL_DERIVED_WIRE_DEPTH_THRESHOLD: usize = 28;

        if self.walk.in_repeater > 0
            || self.walk.in_loop_body > 0
            || self.walk.handler_event.is_some()
            || !self.walk.handler_cel_locals.is_empty()
        {
            return false;
        }
        let unwrapped = init.without_parentheses();
        if self.is_stylesheet(symbol)
            || components::is_function_valued(Some(unwrapped))
            || self.is_component_initializer(name, Some(unwrapped))
            || matches!(
                unwrapped.get_inner_expression(),
                Expression::ObjectExpression(_)
                    | Expression::ArrayExpression(_)
                    | Expression::NewExpression(_)
                    | Expression::JSXElement(_)
                    | Expression::JSXFragment(_)
                    | Expression::RegExpLiteral(_)
            )
        {
            return false;
        }

        self.push_body_frame(local_scope.clone());
        let probed = self.probe_cel_for_derived_const(
            init,
            self.scope.view,
            CEL_DERIVED_WIRE_DEPTH_THRESHOLD,
        );
        let Some((cel, inlined_helpers_added, component_date_diag, scoped_locale_skipped)) = probed
        else {
            self.pop_frame();
            return false;
        };

        // Never hoist compile-time static literals, static collections, or
        // unrollable array sources that `.map(...)` or property lookups fold at
        // compile time.
        if self.initial_state_json(init).is_some()
            || self.resolve_static_array_elements(init, self.scope.view).is_some()
            || self.resolve_static_object_entries(init, self.scope.view).is_some()
            || self.can_unroll_static_array_source(init, self.scope.view, 8)
        {
            self.pop_frame();
            return false;
        }
        let known_numeric = self.known_numeric_within(init, 8, self.scope.view);
        self.pop_frame();

        self.state.cel_derivation_count += 1;
        let n = self.state.cel_derivation_count;
        let hint: String =
            name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        // Every CEL derived binding key starts with `__ae_derived_cel_` (even
        // inside an inlined child component instance) so `aether.ts` skips
        // `__ae_derive` self-re-entry (`startsWith("__ae_derived_")`) while
        // `sandbox.ts` forwards host-evaluated updates to untrusted iframes.
        let key = match (self.walk.instances.last(), hint.as_str()) {
            (Some(inst), h) if !h.is_empty() => format!("__ae_derived_cel_{inst}__{h}_{n}"),
            (Some(inst), _) => format!("__ae_derived_cel_{inst}__{n}"),
            (None, h) if !h.is_empty() => format!("__ae_derived_cel_{h}_{n}"),
            (None, _) => format!("__ae_derived_cel_{n}"),
        };

        let mut cel_deps = Vec::new();
        let mut raw_state_deps = Vec::new();
        Self::collect_expr_derived_and_state_deps(
            &cel.as_view(),
            &mut Vec::new(),
            &mut cel_deps,
            &mut raw_state_deps,
        );
        let mut state_deps = raw_state_deps;
        for dep_key in &cel_deps {
            if let Some(prev) = self.state.derived_bindings.iter().find(|d| &d.key == dep_key) {
                for sdep in &prev.state_deps {
                    if !state_deps.iter().any(|existing| existing == sdep) {
                        state_deps.push(sdep.clone());
                    }
                }
            }
        }

        self.state.cel_derived_ast.insert(key.clone(), (init, self.scope.view));
        self.state.derived_bindings.push(super::hooks::DerivedBindingEntry {
            key: key.clone(),
            expr: cel,
            cel_deps,
            state_deps,
            known_numeric,
            module_id: self.walk.module,
            span: init.span(),
            inlined_helpers_added,
            component_date_diag,
            scoped_locale_skipped,
        });

        // Keep `symbol` classified as `BodyConst` (ensuring `let x;` assigned in
        // a branch also gets `BodyConst` rather than `None` or `StateValue`).
        if let Some(sym) = symbol {
            if self.module().symbols.get(sym).is_none() {
                self.classify(Some(sym), Binding::BodyConst);
            }
        }
        let synth = self.alloc_ident_expr(&key, init.span());
        local_scope.insert(name, FrameBinding::own(BoundValue::Expression(synth)));
        true
    }

    /// Materializes a computed repeater collection expression (such as
    /// `grid[rowIdx]` or `currentQuestion.options` where `currentQuestion =
    /// questions[currentIndex]`) into a screen-level `UIScreen.derived_bindings` entry
    /// (`__ae_derived_cel_rep_*`) when `resolve_collection_root_expr` does not resolve to a direct
    /// runtime store path.
    pub(super) fn try_materialize_repeater_cel_collection(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<String> {
        let probed = self.probe_cel_for_derived_const(expr, self.scope.view, 0);
        let (cel, inlined_helpers_added, component_date_diag, scoped_locale_skipped) = probed?;

        self.state.cel_derivation_count += 1;
        let n = self.state.cel_derivation_count;
        let key = match self.walk.instances.last() {
            Some(inst) => format!("__ae_derived_cel_{inst}__rep_{n}"),
            None => format!("__ae_derived_cel_rep_{n}"),
        };

        let mut cel_deps = Vec::new();
        let mut raw_state_deps = Vec::new();
        Self::collect_expr_derived_and_state_deps(
            &cel.as_view(),
            &mut Vec::new(),
            &mut cel_deps,
            &mut raw_state_deps,
        );
        let mut state_deps = raw_state_deps;
        for dep_key in &cel_deps {
            if let Some(prev) = self.state.derived_bindings.iter().find(|d| &d.key == dep_key) {
                for sdep in &prev.state_deps {
                    if !state_deps.iter().any(|existing| existing == sdep) {
                        state_deps.push(sdep.clone());
                    }
                }
            }
        }

        self.state.cel_derived_ast.insert(key.clone(), (expr, self.scope.view));
        self.state.derived_bindings.push(super::hooks::DerivedBindingEntry {
            key: key.clone(),
            expr: cel,
            cel_deps,
            state_deps,
            known_numeric: None,
            module_id: self.walk.module,
            span: expr.span(),
            inlined_helpers_added,
            component_date_diag,
            scoped_locale_skipped,
        });

        Some(key)
    }

    fn snapshot_i18n_probe_state(&self) -> Option<SavedI18nProbeState> {
        let state = self.i18n.borrow();
        if state.messages.is_empty()
            && state.diagnostics.is_empty()
            && state.usage.referenced_keys.is_empty()
            && state.usage.referenced_prefixes.is_empty()
        {
            return None;
        }
        Some((
            state.messages.clone(),
            state.diagnostics.clone(),
            state.seen_diagnostics.clone(),
            state.usage.clone(),
        ))
    }

    fn restore_i18n_probe_state(&self, saved: Option<SavedI18nProbeState>) {
        let mut state = self.i18n.borrow_mut();
        match saved {
            Some((messages, diagnostics, seen_diagnostics, usage)) => {
                state.messages = messages;
                state.diagnostics = diagnostics;
                state.seen_diagnostics = seen_diagnostics;
                state.usage = usage;
            }
            None => {
                state.messages.clear();
                state.diagnostics.clear();
                state.seen_diagnostics.clear();
                state.usage = ExtractedI18nUsage::default();
            }
        }
    }

    /// Speculatively lowers `expr` to CEL with an isolated budget, returning
    /// `Some` only when `expr` is a pure screen-level CEL expression (no unbound
    /// identifiers, outer callback locals, `$event`, or `unknown` placeholders)
    /// whose protobuf wire depth reaches `min_wire_depth`.
    ///
    /// Leaves zero side effects on `self` when returning `None`, and defers
    /// helper/warning side effects until dead-binding pruning confirms liveness.
    pub(super) fn probe_cel_for_derived_const(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        min_wire_depth: usize,
    ) -> Option<(ProtoExpr, Vec<String>, Option<AetherDiagnostic>, Vec<(String, Span)>)> {
        let saved_inlined = self.audit.inlined_helpers.borrow().clone();
        let saved_i18n = self.snapshot_i18n_probe_state();
        let probe_budget = LowerBudget::new();
        let ctx = LowerCtx::with_frames(&self.scope.frames, view, self, &probe_budget);
        let lowered = oxc_expr_to_proto_cel(expr, ctx);

        let Ok(proto) = lowered else {
            *self.audit.inlined_helpers.borrow_mut() = saved_inlined;
            self.restore_i18n_probe_state(saved_i18n);
            return None;
        };
        if probe_budget.overflow().is_some()
            || probe_budget.saw_non_screen_binding()
            || Self::expr_has_unknown_or_event(&proto.as_view())
            || proto_expr_wire_depth(&proto.as_view()) < min_wire_depth
        {
            *self.audit.inlined_helpers.borrow_mut() = saved_inlined;
            self.restore_i18n_probe_state(saved_i18n);
            return None;
        }

        let inlined_helpers_added: Vec<String> = {
            let mut current = self.audit.inlined_helpers.borrow_mut();
            let added: Vec<String> = current.difference(&saved_inlined).cloned().collect();
            *current = saved_inlined;
            added
        };

        let component_date_diag = if probe_budget.take_component_date() {
            let span = expr.span();
            let file = self.walk.file_path.to_string_lossy().to_string();
            Some(
                AetherDiagnostic::warning_code(
                    DiagnosticCode::ComponentDateReadAsUtc,
                    "`new Date(year, month, ...)` is read in UTC here, not in the device's time zone.",
                    file,
                )
                .with_explanation(
                    "Multi-argument `new Date(y, m, ...)` lowers to UTC across all clients for cross-platform consistency, whereas JavaScript evaluates it in the local time zone.",
                )
                .with_suggested_fix(
                    "Use `new Date(Date.UTC(year, month, ...))` for UTC, or pass a timestamp or ISO-8601 string with a timezone offset.",
                )
                .with_span(self.resolve_source_span(
                    span.start as usize,
                    span.end.saturating_sub(span.start) as usize,
                )),
            )
        } else {
            None
        };
        let scoped_locale_skipped = probe_budget.take_scoped_locale_skipped();

        Some((proto, inlined_helpers_added, component_date_diag, scoped_locale_skipped))
    }

    pub(super) fn cel_derived_known_numeric(&self, key: &str) -> Option<&'static str> {
        if !key.starts_with("__ae_derived_cel_") {
            return None;
        }
        self.state
            .derived_bindings
            .iter()
            .rev()
            .find(|e| e.key == key)
            .and_then(|e| e.known_numeric)
    }

    pub(super) fn observe_lowered_proto_cel(&self, expr: &Expression<'a>, proto: &ProtoExpr) {
        let view = proto.as_view();
        if proto_expr_wire_depth(&view) >= 16 {
            let fp = Self::expr_wire_fingerprint(&view);
            self.budget
                .expr_spans
                .borrow_mut()
                .entry(fp)
                .or_insert((self.walk.module, expr.span()));
        }
    }

    fn collect_expr_derived_and_state_deps(
        expr: &ExprView<'_>,
        bound_vars: &mut Vec<String>,
        cel_deps: &mut Vec<String>,
        state_deps: &mut Vec<String>,
    ) {
        let mut record_key = |raw: &str| {
            let clean = raw.strip_prefix("state.").unwrap_or(raw);
            if clean.is_empty()
                || bound_vars.iter().any(|b| {
                    clean == b.as_str()
                        || clean.strip_prefix(b.as_str()).is_some_and(|r| r.starts_with('.'))
                })
            {
                return;
            }
            if clean.starts_with("__ae_derived_cel_") {
                let root = clean.split('.').next().unwrap_or(clean);
                if !cel_deps.iter().any(|k| k == root) {
                    cel_deps.push(root.to_owned());
                }
            } else if !clean.starts_with('$')
                && !clean.starts_with("_ae_")
                && !clean.starts_with("__ae")
                && !matches!(clean, "state" | "Aether" | "props" | "i18n")
                && !state_deps.iter().any(|k| k == clean)
            {
                state_deps.push(clean.to_owned());
            }
        };

        if expr.has_ident_expr() {
            let name = expr.ident_expr().name().to_str().unwrap_or("");
            record_key(name);
            return;
        }
        if expr.has_select_expr() {
            let s = expr.select_expr();
            if s.has_operand() {
                let op = s.operand();
                if op.has_ident_expr()
                    && matches!(op.ident_expr().name().to_str(), Ok("state" | "Aether"))
                {
                    let field = s.field().to_str().unwrap_or("");
                    record_key(field);
                    return;
                }
                Self::collect_expr_derived_and_state_deps(&op, bound_vars, cel_deps, state_deps);
            }
            return;
        }
        if expr.has_call_expr() {
            let c = expr.call_expr();
            if c.has_target() {
                Self::collect_expr_derived_and_state_deps(
                    &c.target(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            for arg in c.args() {
                Self::collect_expr_derived_and_state_deps(&arg, bound_vars, cel_deps, state_deps);
            }
            return;
        }
        if expr.has_list_expr() {
            for el in expr.list_expr().elements() {
                Self::collect_expr_derived_and_state_deps(&el, bound_vars, cel_deps, state_deps);
            }
            return;
        }
        if expr.has_struct_expr() {
            for entry in expr.struct_expr().entries() {
                if entry.has_map_key() {
                    Self::collect_expr_derived_and_state_deps(
                        &entry.map_key(),
                        bound_vars,
                        cel_deps,
                        state_deps,
                    );
                }
                if entry.has_value() {
                    Self::collect_expr_derived_and_state_deps(
                        &entry.value(),
                        bound_vars,
                        cel_deps,
                        state_deps,
                    );
                }
            }
            return;
        }
        if expr.has_comprehension_expr() {
            let comp = expr.comprehension_expr();
            if comp.has_iter_range() {
                Self::collect_expr_derived_and_state_deps(
                    &comp.iter_range(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            if comp.has_accu_init() {
                Self::collect_expr_derived_and_state_deps(
                    &comp.accu_init(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            let base = bound_vars.len();
            bound_vars.push(comp.iter_var().to_str().unwrap_or("").to_owned());
            bound_vars.push(comp.accu_var().to_str().unwrap_or("").to_owned());
            if comp.has_loop_condition() {
                Self::collect_expr_derived_and_state_deps(
                    &comp.loop_condition(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            if comp.has_loop_step() {
                Self::collect_expr_derived_and_state_deps(
                    &comp.loop_step(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            if comp.has_result() {
                Self::collect_expr_derived_and_state_deps(
                    &comp.result(),
                    bound_vars,
                    cel_deps,
                    state_deps,
                );
            }
            bound_vars.truncate(base);
        }
    }

    pub(super) fn collect_cel_derived_ident_deps(expr: &ExprView<'_>, out: &mut Vec<String>) {
        let mut ignored_state = Vec::new();
        Self::collect_expr_derived_and_state_deps(expr, &mut Vec::new(), out, &mut ignored_state);
    }

    fn expr_has_unknown_or_event(expr: &ExprView<'_>) -> bool {
        if expr.has_ident_expr() {
            let name = expr.ident_expr().name().to_str().unwrap_or("");
            return name == "unknown" || name == "$event" || name.starts_with("$event.");
        }
        if expr.has_select_expr() {
            let s = expr.select_expr();
            return s.has_operand() && Self::expr_has_unknown_or_event(&s.operand());
        }
        if expr.has_call_expr() {
            let c = expr.call_expr();
            if c.has_target() && Self::expr_has_unknown_or_event(&c.target()) {
                return true;
            }
            return c.args().iter().any(|arg| Self::expr_has_unknown_or_event(&arg));
        }
        if expr.has_list_expr() {
            return expr
                .list_expr()
                .elements()
                .iter()
                .any(|el| Self::expr_has_unknown_or_event(&el));
        }
        if expr.has_struct_expr() {
            return expr.struct_expr().entries().iter().any(|entry| {
                (entry.has_map_key() && Self::expr_has_unknown_or_event(&entry.map_key()))
                    || (entry.has_value() && Self::expr_has_unknown_or_event(&entry.value()))
            });
        }
        if expr.has_comprehension_expr() {
            let comp = expr.comprehension_expr();
            return (comp.has_iter_range() && Self::expr_has_unknown_or_event(&comp.iter_range()))
                || (comp.has_accu_init() && Self::expr_has_unknown_or_event(&comp.accu_init()))
                || (comp.has_loop_condition()
                    && Self::expr_has_unknown_or_event(&comp.loop_condition()))
                || (comp.has_loop_step() && Self::expr_has_unknown_or_event(&comp.loop_step()))
                || (comp.has_result() && Self::expr_has_unknown_or_event(&comp.result()));
        }
        false
    }

    /// Visits every `Expr` reachable inside `act` with its exact UPB enclosing
    /// message depth (`act_depth` = wire depth of `act` itself).
    pub(super) fn visit_action_exprs<F>(
        act: &ActionView<'_>,
        act_depth: usize,
        node_id: &str,
        on_expr: &mut F,
    ) where
        F: FnMut(&ExprView<'_>, usize, &str, String),
    {
        if act.has_commands_ref() {
            on_expr(&act.commands_ref(), act_depth, node_id, "action `commands_ref`".to_owned());
        }
        if act.has_once_key() {
            on_expr(&act.once_key(), act_depth, node_id, "action `once` key".to_owned());
        }
        for cmd in act.commands() {
            Self::visit_command_exprs(&cmd, act_depth + 1, node_id, on_expr);
        }
    }

    /// Visits every `Expr` reachable inside `cmd` with its exact UPB enclosing
    /// message depth (`cmd_depth` = wire depth of `cmd` itself).
    pub(super) fn visit_command_exprs<F>(
        cmd: &CommandView<'_>,
        cmd_depth: usize,
        node_id: &str,
        on_expr: &mut F,
    ) where
        F: FnMut(&ExprView<'_>, usize, &str, String),
    {
        if cmd.has_once_key() {
            on_expr(&cmd.once_key(), cmd_depth, node_id, "command `once` key".to_owned());
        }
        let p_depth = cmd_depth + 1;
        if cmd.has_set_state_params() {
            let p = cmd.set_state_params();
            if p.has_key_expr() {
                on_expr(&p.key_expr(), p_depth, node_id, "`SetState` key".to_owned());
            }
            if p.has_value_expr() {
                on_expr(
                    &p.value_expr(),
                    p_depth,
                    node_id,
                    format!("`SetState` value for `{}`", p.key().to_str().unwrap_or("")),
                );
            }
        }
        if cmd.has_navigate_params() {
            let p = cmd.navigate_params();
            if p.has_screen_id_expr() {
                on_expr(&p.screen_id_expr(), p_depth, node_id, "`Navigate` URL".to_owned());
            }
        }
        if cmd.has_delayed_command_params() {
            let p = cmd.delayed_command_params();
            if p.has_delay_ms_expr() {
                on_expr(&p.delay_ms_expr(), p_depth, node_id, "timer delay".to_owned());
            }
            if p.has_command() {
                Self::visit_command_exprs(&p.command(), p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_parallel_command_params() {
            let p = cmd.parallel_command_params();
            for sub in p.commands().iter().chain(p.on_success().iter()).chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_server_action_params() {
            let p = cmd.server_action_params();
            if p.has_optimistic_state() {
                on_expr(&p.optimistic_state(), p_depth, node_id, "optimistic state".to_owned());
            }
            if p.has_url_expr() {
                on_expr(&p.url_expr(), p_depth, node_id, "server action URL".to_owned());
            }
            if p.has_params_expr() {
                on_expr(&p.params_expr(), p_depth, node_id, "server action params".to_owned());
            }
            if p.has_headers_expr() {
                on_expr(&p.headers_expr(), p_depth, node_id, "server action headers".to_owned());
            }
            if p.has_body_expr() {
                on_expr(&p.body_expr(), p_depth, node_id, "server action body".to_owned());
            }
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_fetch_resource_params() {
            let p = cmd.fetch_resource_params();
            if p.has_url_expr() {
                on_expr(&p.url_expr(), p_depth, node_id, "`FetchResource` URL".to_owned());
            }
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_invalidate_resources_params() {
            let p = cmd.invalidate_resources_params();
            if p.has_tag_pattern_expr() {
                on_expr(
                    &p.tag_pattern_expr(),
                    p_depth,
                    node_id,
                    "`InvalidateResources` tag".to_owned(),
                );
            }
        }
        if cmd.has_focus_node_params() {
            let p = cmd.focus_node_params();
            if p.has_target_node_id_expr() {
                on_expr(
                    &p.target_node_id_expr(),
                    p_depth,
                    node_id,
                    "`FocusNode` target".to_owned(),
                );
            }
        }
        if cmd.has_blur_node_params() {
            let p = cmd.blur_node_params();
            if p.has_target_node_id_expr() {
                on_expr(&p.target_node_id_expr(), p_depth, node_id, "`BlurNode` target".to_owned());
            }
        }
        if cmd.has_scroll_into_view_params() {
            let p = cmd.scroll_into_view_params();
            if p.has_target_node_id_expr() {
                on_expr(
                    &p.target_node_id_expr(),
                    p_depth,
                    node_id,
                    "`ScrollIntoView` target".to_owned(),
                );
            }
        }
        if cmd.has_scroll_node_params() {
            let p = cmd.scroll_node_params();
            if p.has_item_index_expr() {
                on_expr(&p.item_index_expr(), p_depth, node_id, "`ScrollNode` index".to_owned());
            }
            if p.has_target_node_id_expr() {
                on_expr(
                    &p.target_node_id_expr(),
                    p_depth,
                    node_id,
                    "`ScrollNode` target".to_owned(),
                );
            }
            if p.has_x_expr() {
                on_expr(&p.x_expr(), p_depth, node_id, "`ScrollNode` x".to_owned());
            }
            if p.has_y_expr() {
                on_expr(&p.y_expr(), p_depth, node_id, "`ScrollNode` y".to_owned());
            }
        }
        if cmd.has_media_control_params() {
            let p = cmd.media_control_params();
            if p.has_target_node_id_expr() {
                on_expr(&p.target_node_id_expr(), p_depth, node_id, "media target".to_owned());
            }
            if p.has_seek_time_seconds_expr() {
                on_expr(
                    &p.seek_time_seconds_expr(),
                    p_depth,
                    node_id,
                    "media seek time".to_owned(),
                );
            }
            if p.has_muted_expr() {
                on_expr(&p.muted_expr(), p_depth, node_id, "media muted".to_owned());
            }
            if p.has_volume_expr() {
                on_expr(&p.volume_expr(), p_depth, node_id, "media volume".to_owned());
            }
            if p.has_playback_rate_expr() {
                on_expr(
                    &p.playback_rate_expr(),
                    p_depth,
                    node_id,
                    "media playback rate".to_owned(),
                );
            }
        }
        if cmd.has_dialog_params() {
            let p = cmd.dialog_params();
            if p.has_message_expr() {
                on_expr(&p.message_expr(), p_depth, node_id, "dialog message".to_owned());
            }
            if p.has_title_expr() {
                on_expr(&p.title_expr(), p_depth, node_id, "dialog title".to_owned());
            }
            for sub in p.on_confirm().iter().chain(p.on_cancel().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_toggle_class_params() {
            let p = cmd.toggle_class_params();
            if p.has_target_node_id_expr() {
                on_expr(
                    &p.target_node_id_expr(),
                    p_depth,
                    node_id,
                    "`ToggleClass` target".to_owned(),
                );
            }
            if p.has_class_name_expr() {
                on_expr(&p.class_name_expr(), p_depth, node_id, "`ToggleClass` class".to_owned());
            }
        }
        if cmd.has_set_metadata_params() {
            let p = cmd.set_metadata_params();
            if p.has_title_expr() {
                on_expr(&p.title_expr(), p_depth, node_id, "document title".to_owned());
            }
        }
        if cmd.has_clipboard_params() {
            let p = cmd.clipboard_params();
            if p.has_text_expr() {
                on_expr(&p.text_expr(), p_depth, node_id, "clipboard text".to_owned());
            }
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_share_params() {
            let p = cmd.share_params();
            if p.has_title_expr() {
                on_expr(&p.title_expr(), p_depth, node_id, "share title".to_owned());
            }
            if p.has_text_expr() {
                on_expr(&p.text_expr(), p_depth, node_id, "share text".to_owned());
            }
            if p.has_url_expr() {
                on_expr(&p.url_expr(), p_depth, node_id, "share URL".to_owned());
            }
            if p.has_dialog_title_expr() {
                on_expr(&p.dialog_title_expr(), p_depth, node_id, "share dialog title".to_owned());
            }
            for sf in p.files() {
                if sf.has_filename_expr() {
                    on_expr(
                        &sf.filename_expr(),
                        p_depth + 1,
                        node_id,
                        "share file name".to_owned(),
                    );
                }
                if sf.has_mime_type_expr() {
                    on_expr(
                        &sf.mime_type_expr(),
                        p_depth + 1,
                        node_id,
                        "share file MIME type".to_owned(),
                    );
                }
                if sf.has_data_expr() {
                    on_expr(&sf.data_expr(), p_depth + 1, node_id, "share file data".to_owned());
                }
                if sf.has_url_expr() {
                    on_expr(&sf.url_expr(), p_depth + 1, node_id, "share file URL".to_owned());
                }
            }
        }
        if cmd.has_camera_params() {
            let p = cmd.camera_params();
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_batch_params() {
            for sub in cmd.batch_params().commands() {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_set_locale_params() {
            let p = cmd.set_locale_params();
            if p.has_locale_expr() {
                on_expr(&p.locale_expr(), p_depth, node_id, "`SetLocale` tag".to_owned());
            }
        }
        if cmd.has_patch_entities_params() {
            let p = cmd.patch_entities_params();
            for patch in p.patches() {
                if patch.has_entity_id_expr() {
                    on_expr(
                        &patch.entity_id_expr(),
                        p_depth + 1,
                        node_id,
                        "entity patch id".to_owned(),
                    );
                }
                for field in patch.fields() {
                    if field.has_value_expr() {
                        on_expr(
                            &field.value_expr(),
                            p_depth + 2,
                            node_id,
                            "entity patch field".to_owned(),
                        );
                    }
                }
            }
        }
        if cmd.has_invoke_host_function_params() {
            let p = cmd.invoke_host_function_params();
            for (k, val) in p.args() {
                let k_str = k.to_str().unwrap_or("");
                on_expr(&val, p_depth + 1, node_id, format!("host call arg `{k_str}`"));
            }
        }
        if cmd.has_conditional_params() {
            let p = cmd.conditional_params();
            if p.has_condition() {
                on_expr(&p.condition(), p_depth, node_id, "handler condition".to_owned());
            }
            for sub in p.then_commands().iter().chain(p.else_commands().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_set_timer_params() {
            let p = cmd.set_timer_params();
            if p.has_timer_id_expr() {
                on_expr(&p.timer_id_expr(), p_depth, node_id, "timer id".to_owned());
            }
            if p.has_interval_ms_expr() {
                on_expr(&p.interval_ms_expr(), p_depth, node_id, "timer interval".to_owned());
            }
            for sub in p.commands() {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_cancel_timer_params() {
            let p = cmd.cancel_timer_params();
            if p.has_timer_id_expr() {
                on_expr(&p.timer_id_expr(), p_depth, node_id, "`CancelTimer` id".to_owned());
            }
        }
        if cmd.has_for_each_params() {
            let p = cmd.for_each_params();
            if p.has_list_expr() {
                on_expr(&p.list_expr(), p_depth, node_id, "`ForEach` list".to_owned());
            }
            for sub in p.commands() {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_let_params() {
            let p = cmd.let_params();
            for b in p.bindings() {
                if b.has_value_expr() {
                    on_expr(
                        &b.value_expr(),
                        p_depth + 1,
                        node_id,
                        "handler local binding".to_owned(),
                    );
                }
            }
            for sub in p.commands() {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_auth_params() {
            let p = cmd.auth_params();
            if p.has_account_id_expr() {
                on_expr(&p.account_id_expr(), p_depth, node_id, "auth account id".to_owned());
            }
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
        if cmd.has_notifications_params() {
            let p = cmd.notifications_params();
            for sub in p.on_success().iter().chain(p.on_error().iter()) {
                Self::visit_command_exprs(&sub, p_depth + 1, node_id, on_expr);
            }
        }
    }

    fn visit_svg_exprs<N, F>(
        svg: SvgElementView<'_>,
        svg_depth: usize,
        owner_node_id: &str,
        on_container: &mut N,
        on_expr: &mut F,
    ) where
        N: FnMut(usize, &str),
        F: FnMut(&ExprView<'_>, usize, &str, String),
    {
        on_container(svg_depth, owner_node_id);
        let expr_fields: [(&str, Option<ExprView<'_>>); 34] = [
            ("x", svg.has_x().then(|| svg.x())),
            ("y", svg.has_y().then(|| svg.y())),
            ("width", svg.has_width().then(|| svg.width())),
            ("height", svg.has_height().then(|| svg.height())),
            ("x1", svg.has_x1().then(|| svg.x1())),
            ("y1", svg.has_y1().then(|| svg.y1())),
            ("x2", svg.has_x2().then(|| svg.x2())),
            ("y2", svg.has_y2().then(|| svg.y2())),
            ("cx", svg.has_cx().then(|| svg.cx())),
            ("cy", svg.has_cy().then(|| svg.cy())),
            ("r", svg.has_r().then(|| svg.r())),
            ("rx", svg.has_rx().then(|| svg.rx())),
            ("ry", svg.has_ry().then(|| svg.ry())),
            ("d", svg.has_d().then(|| svg.d())),
            ("points", svg.has_points().then(|| svg.points())),
            ("fill", svg.has_fill().then(|| svg.fill())),
            ("stroke", svg.has_stroke().then(|| svg.stroke())),
            ("strokeWidth", svg.has_stroke_width().then(|| svg.stroke_width())),
            ("strokeDasharray", svg.has_stroke_dasharray().then(|| svg.stroke_dasharray())),
            ("opacity", svg.has_opacity().then(|| svg.opacity())),
            ("transform", svg.has_transform().then(|| svg.transform())),
            ("text", svg.has_text_content().then(|| svg.text_content())),
            ("strokeDashoffset", svg.has_stroke_dashoffset().then(|| svg.stroke_dashoffset())),
            ("fillOpacity", svg.has_fill_opacity().then(|| svg.fill_opacity())),
            ("strokeOpacity", svg.has_stroke_opacity().then(|| svg.stroke_opacity())),
            ("fontSize", svg.has_font_size().then(|| svg.font_size())),
            ("offset", svg.has_offset().then(|| svg.offset())),
            ("stopColor", svg.has_stop_color().then(|| svg.stop_color())),
            ("stopOpacity", svg.has_stop_opacity().then(|| svg.stop_opacity())),
            ("progress", svg.has_progress().then(|| svg.progress())),
            ("playbackSpeed", svg.has_playback_speed().then(|| svg.playback_speed())),
            ("progressStart", svg.has_progress_start().then(|| svg.progress_start())),
            ("progressEnd", svg.has_progress_end().then(|| svg.progress_end())),
            ("playbackState", svg.has_playback_state().then(|| svg.playback_state())),
        ];
        for (attr, opt_expr) in expr_fields {
            if let Some(e) = opt_expr {
                on_expr(&e, svg_depth, owner_node_id, format!("SVG `{attr}` binding"));
            }
        }
        for child in svg.children() {
            Self::visit_svg_exprs(child, svg_depth + 1, owner_node_id, on_container, on_expr);
        }
    }

    fn visit_node_exprs<N, F>(
        node: UINodeView<'_>,
        node_depth: usize,
        on_container: &mut N,
        on_expr: &mut F,
    ) where
        N: FnMut(usize, &str),
        F: FnMut(&ExprView<'_>, usize, &str, String),
    {
        let node_id = node.id().to_str().unwrap_or("");
        on_container(node_depth, node_id);

        for b in node.state_bindings() {
            if b.has_ast() {
                let key_str = b.key().to_str().unwrap_or("");
                let label = if !key_str.is_empty() {
                    format!("binding `{key_str}`")
                } else {
                    "state binding".to_owned()
                };
                on_expr(&b.ast(), node_depth + 1, node_id, label);
            }
        }
        if node.has_class_expr() {
            on_expr(&node.class_expr(), node_depth, node_id, "`className` binding".to_owned());
        }
        for o in node.style_overrides() {
            if o.has_value() {
                on_expr(&o.value(), node_depth + 1, node_id, "dynamic `style` property".to_owned());
            }
        }
        if node.has_repeater() {
            let rep = node.repeater();
            if rep.has_key() {
                on_expr(&rep.key(), node_depth + 1, node_id, "repeater `key` binding".to_owned());
            }
        }
        for rule in node.validation_rules() {
            if rule.has_cel_condition() {
                on_expr(
                    &rule.cel_condition(),
                    node_depth + 1,
                    node_id,
                    "validation rule".to_owned(),
                );
            }
        }
        if node.has_canvas_2d() {
            let c = node.canvas_2d();
            if c.has_width() {
                on_expr(&c.width(), node_depth + 1, node_id, "canvas `width`".to_owned());
            }
            if c.has_height() {
                on_expr(&c.height(), node_depth + 1, node_id, "canvas `height`".to_owned());
            }
            if c.has_draw_expr() {
                on_expr(&c.draw_expr(), node_depth + 1, node_id, "canvas `draw`".to_owned());
            }
        }
        if node.has_svg_element() {
            Self::visit_svg_exprs(
                node.svg_element(),
                node_depth + 1,
                node_id,
                on_container,
                on_expr,
            );
        }
        for act in node.actions() {
            Self::visit_action_exprs(&act, node_depth + 1, node_id, on_expr);
        }
        for run in node.styled_runs() {
            for act in run.actions() {
                Self::visit_action_exprs(&act, node_depth + 2, node_id, on_expr);
            }
        }
        for rtc in node.rich_text_components() {
            if rtc.has_style() {
                for act in rtc.style().actions() {
                    Self::visit_action_exprs(&act, node_depth + 3, node_id, on_expr);
                }
            }
        }
        if node.has_truncation_indicator() {
            for run in node.truncation_indicator().styled_runs() {
                for act in run.actions() {
                    Self::visit_action_exprs(&act, node_depth + 3, node_id, on_expr);
                }
            }
        }
        if node.has_hover_style() {
            Self::visit_node_exprs(node.hover_style(), node_depth + 1, on_container, on_expr);
        }
        if node.has_active_style() {
            Self::visit_node_exprs(node.active_style(), node_depth + 1, on_container, on_expr);
        }
        for child in node.children() {
            Self::visit_node_exprs(child, node_depth + 1, on_container, on_expr);
        }
    }

    fn collect_node_direct_derived_keys(node: UINodeView<'_>, live: &mut HashSet<String>) {
        let mut mark = |raw: &str| {
            let clean = raw.strip_prefix("state.").unwrap_or(raw);
            let head = clean.split('.').next().unwrap_or(clean);
            if head.starts_with("__ae_derived_cel_") {
                live.insert(head.to_owned());
            }
        };
        mark(node.input_state_key().to_str().unwrap_or(""));
        mark(node.dialog_visible_key().to_str().unwrap_or(""));
        mark(node.drawer_visible_key().to_str().unwrap_or(""));
        mark(node.scroll_is_loading_key().to_str().unwrap_or(""));
        mark(node.scroll_active_item_state_key().to_str().unwrap_or(""));
        if node.has_repeater() {
            let rep = node.repeater();
            mark(rep.items_state_key().to_str().unwrap_or(""));
            if rep.has_filter() {
                mark(rep.filter().query_state_key().to_str().unwrap_or(""));
            }
        }
        if node.has_hover_style() {
            Self::collect_node_direct_derived_keys(node.hover_style(), live);
        }
        if node.has_active_style() {
            Self::collect_node_direct_derived_keys(node.active_style(), live);
        }
        for child in node.children() {
            Self::collect_node_direct_derived_keys(child, live);
        }
    }

    /// Prunes unused `self.state.derived_bindings` via reverse-topological
    /// reachability over all committed screen expressions before `Phase::Script`,
    /// committing deferred diagnostics and helper metadata only for live entries.
    pub(super) fn prune_and_commit_derived_bindings(&mut self, root_node: UINodeView<'_>) {
        if self.state.derived_bindings.is_empty() {
            return;
        }
        let mut live: HashSet<String> = HashSet::new();
        Self::collect_node_direct_derived_keys(root_node, &mut live);

        let mut mark_expr = |expr: &ExprView<'_>| {
            let mut deps = Vec::new();
            Self::collect_cel_derived_ident_deps(expr, &mut deps);
            for dep in deps {
                live.insert(dep);
            }
        };

        {
            let mut noop_container = |_: usize, _: &str| {};
            let mut on_expr = |e: &ExprView<'_>, _: usize, _: &str, _: String| mark_expr(e);

            Self::visit_node_exprs(root_node, 2, &mut noop_container, &mut on_expr);

            for res in self.screen.resources() {
                if res.has_enabled_expr() {
                    on_expr(&res.enabled_expr(), 2, "", String::new());
                }
                if res.has_fetch_url_expr() {
                    on_expr(&res.fetch_url_expr(), 2, "", String::new());
                }
            }
            for tool in self.screen.agent_tools() {
                if tool.has_result_expr() {
                    on_expr(&tool.result_expr(), 2, "", String::new());
                }
                if tool.has_availability_guard() {
                    on_expr(&tool.availability_guard(), 2, "", String::new());
                }
                if tool.has_on_execute() {
                    Self::visit_action_exprs(&tool.on_execute(), 3, "", &mut on_expr);
                }
            }
            for embed in self.screen.mcp_app_embeds() {
                if embed.has_resource_uri_expr() {
                    on_expr(&embed.resource_uri_expr(), 2, "", String::new());
                }
                if embed.has_input_expr() {
                    on_expr(&embed.input_expr(), 2, "", String::new());
                }
                if embed.has_result_expr() {
                    on_expr(&embed.result_expr(), 2, "", String::new());
                }
                if embed.has_tool_call_result_expr() {
                    on_expr(&embed.tool_call_result_expr(), 2, "", String::new());
                }
                for act in embed.actions() {
                    Self::visit_action_exprs(&act, 3, "", &mut on_expr);
                }
            }
            for (_, list) in self.screen.command_table() {
                for cmd in list.commands() {
                    Self::visit_command_exprs(&cmd, 4, "", &mut on_expr);
                }
            }
            for scope in self.screen.lifecycle_scopes() {
                if scope.has_guard() {
                    on_expr(&scope.guard(), 2, "", String::new());
                }
                for act in scope.on_mount().iter().chain(scope.on_unmount().iter()) {
                    Self::visit_action_exprs(&act, 3, "", &mut on_expr);
                }
                for w in scope.watchers() {
                    for dep in w.deps() {
                        on_expr(&dep, 3, "", String::new());
                    }
                    for cmd in w.commands().iter().chain(w.on_cleanup().iter()) {
                        Self::visit_command_exprs(&cmd, 4, "", &mut on_expr);
                    }
                }
            }
            for (_, (_, compiled)) in &self.state.media_queries {
                on_expr(&compiled.fallback_cel().as_view(), 2, "", String::new());
            }
            for (_, (_, entity_id_expr)) in &self.state.entity_bindings {
                on_expr(&entity_id_expr.as_view(), 2, "", String::new());
            }
        }

        for entry in self.state.derived_bindings.iter().rev() {
            if live.contains(&entry.key) {
                for dep in &entry.cel_deps {
                    live.insert(dep.clone());
                }
            }
        }

        let prev_module = self.walk.module;
        let prev_file = self.walk.file_path.clone();
        let all_entries = std::mem::take(&mut self.state.derived_bindings);
        let mut kept = Vec::with_capacity(all_entries.len());
        for entry in all_entries {
            if !live.contains(&entry.key) {
                continue;
            }
            if !entry.inlined_helpers_added.is_empty() {
                let mut inlined = self.audit.inlined_helpers.borrow_mut();
                for name in &entry.inlined_helpers_added {
                    inlined.insert(name.clone());
                }
            }
            if let Some(diag) = entry.component_date_diag.clone() {
                self.budget.component_dates.borrow_mut().push(diag);
            }
            if !entry.scoped_locale_skipped.is_empty() {
                self.walk.module = entry.module_id;
                self.walk.file_path = self.graph.modules[entry.module_id.index()].path.clone();
                for (fn_name, span) in &entry.scoped_locale_skipped {
                    self.push_scoped_locale_skipped(fn_name, *span);
                }
            }
            if self.opts.scripting {
                Self::observe_expr_words(&entry.expr.as_view(), self.outside_words.get_mut());
            }
            let fp = Self::expr_wire_fingerprint(&entry.expr.as_view());
            self.budget.expr_spans.borrow_mut().entry(fp).or_insert((entry.module_id, entry.span));
            kept.push(entry);
        }
        self.walk.module = prev_module;
        self.walk.file_path = prev_file;
        self.state.derived_bindings = kept;
    }

    /// Writes surviving `DerivedBindingEntry` records to
    /// `UIScreen.derived_bindings` in topological order.
    pub(super) fn emit_screen_derived_bindings(&mut self) {
        if self.state.derived_bindings.is_empty() {
            return;
        }
        for entry in std::mem::take(&mut self.state.derived_bindings) {
            let mut db = layout_rust_proto::DerivedBinding::new();
            db.set_key(&entry.key);
            db.set_expr(entry.expr);
            self.screen.derived_bindings_mut().push(db);
        }
    }

    /// Structural 64-bit FNV-1a fingerprint of a `ProtoExpr` for mapping a wire
    /// expression back to the TSX `Span` that lowered it.
    pub(super) fn expr_wire_fingerprint(expr: &ExprView<'_>) -> u64 {
        fn mix(h: &mut u64, bytes: &[u8]) {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x100000001b3);
            }
        }
        fn walk(expr: &ExprView<'_>, h: &mut u64) {
            if expr.has_const_expr() {
                let c = expr.const_expr();
                mix(h, &[1]);
                if c.has_null_value() {
                    mix(h, &[0]);
                } else if c.has_int64_value() {
                    mix(h, &[1]);
                    mix(h, &c.int64_value().to_le_bytes());
                } else if c.has_uint64_value() {
                    mix(h, &[2]);
                    mix(h, &c.uint64_value().to_le_bytes());
                } else if c.has_double_value() {
                    mix(h, &[3]);
                    mix(h, &c.double_value().to_bits().to_le_bytes());
                } else if c.has_bool_value() {
                    mix(h, &[4, c.bool_value() as u8]);
                } else if c.has_string_value() {
                    mix(h, &[5]);
                    mix(h, c.string_value().as_bytes());
                }
                return;
            }
            if expr.has_ident_expr() {
                mix(h, &[2]);
                mix(h, expr.ident_expr().name().as_bytes());
                return;
            }
            if expr.has_select_expr() {
                let s = expr.select_expr();
                mix(h, &[3, s.test_only() as u8]);
                mix(h, s.field().as_bytes());
                if s.has_operand() {
                    walk(&s.operand(), h);
                }
                return;
            }
            if expr.has_call_expr() {
                let c = expr.call_expr();
                mix(h, &[4]);
                mix(h, c.function().as_bytes());
                mix(h, &(c.args().len() as u32).to_le_bytes());
                if c.has_target() {
                    walk(&c.target(), h);
                }
                for arg in c.args() {
                    walk(&arg, h);
                }
                return;
            }
            if expr.has_list_expr() {
                mix(h, &[5]);
                for el in expr.list_expr().elements() {
                    walk(&el, h);
                }
                return;
            }
            if expr.has_struct_expr() {
                let st = expr.struct_expr();
                mix(h, &[6]);
                mix(h, st.message_name().as_bytes());
                for entry in st.entries() {
                    mix(h, entry.field_key().as_bytes());
                    if entry.has_map_key() {
                        walk(&entry.map_key(), h);
                    }
                    if entry.has_value() {
                        walk(&entry.value(), h);
                    }
                }
                return;
            }
            if expr.has_comprehension_expr() {
                let comp = expr.comprehension_expr();
                mix(h, &[7]);
                mix(h, comp.iter_var().as_bytes());
                mix(h, comp.accu_var().as_bytes());
                if comp.has_iter_range() {
                    walk(&comp.iter_range(), h);
                }
                if comp.has_accu_init() {
                    walk(&comp.accu_init(), h);
                }
                if comp.has_loop_condition() {
                    walk(&comp.loop_condition(), h);
                }
                if comp.has_loop_step() {
                    walk(&comp.loop_step(), h);
                }
                if comp.has_result() {
                    walk(&comp.result(), h);
                }
            }
        }
        let mut h: u64 = 0xcbf29ce484222325;
        walk(expr, &mut h);
        h
    }

    fn resolve_module_span(&self, module_id: ModuleId, span: Span) -> (String, SourceSpan) {
        let m = &self.graph.modules[module_id.index()];
        let file = m.path.to_string_lossy().to_string();
        let start = span.start as usize;
        let len = span.end.saturating_sub(span.start) as usize;
        (file, m.line_index.resolve_span(start, len))
    }

    fn resolve_node_id_span(&self, node_id: &str) -> Option<(String, SourceSpan)> {
        if node_id.is_empty() {
            return None;
        }
        let seq = self.span_table.lookup_seq(node_id)?;
        let entry = self.span_table.nodes.get(seq - 1)?;
        let m = self.graph.modules.get(entry.module_id as usize)?;
        let start = entry.span_start as usize;
        let len = entry.span_end.saturating_sub(entry.span_start) as usize;
        Some((m.path.to_string_lossy().to_string(), m.line_index.resolve_span(start, len)))
    }

    /// Diagnoses a canonical serialization nesting-limit failure (`> 100` nested
    /// protobuf messages) with exact UPB wire-depth accounting and source span
    /// attribution (`AE1056`).
    pub(super) fn build_nesting_limit_diagnostic(&self) -> AetherDiagnostic {
        let mut deepest_node: (usize, String) = (1, String::new());
        let mut deepest_expr: Option<DeepestExprHit> = None;

        {
            let mut on_container = |depth: usize, node_id: &str| {
                if depth > deepest_node.0 {
                    deepest_node = (depth, node_id.to_owned());
                }
            };
            let mut on_expr = |expr: &ExprView<'_>,
                               enclosing_wire_depth: usize,
                               enclosing_node_id: &str,
                               context_label: String| {
                let expr_wire_depth = proto_expr_wire_depth(expr);
                let total_wire_depth = enclosing_wire_depth + expr_wire_depth;
                let replace = match &deepest_expr {
                    None => true,
                    Some(cur) => {
                        total_wire_depth > cur.total_wire_depth
                            || (total_wire_depth == cur.total_wire_depth
                                && expr_wire_depth > cur.expr_wire_depth)
                    }
                };
                if replace {
                    deepest_expr = Some(DeepestExprHit {
                        total_wire_depth,
                        expr_wire_depth,
                        enclosing_wire_depth,
                        fingerprint: Self::expr_wire_fingerprint(expr),
                        enclosing_node_id: enclosing_node_id.to_owned(),
                        context_label,
                    });
                }
            };

            // UIScreen itself is wire depth 1.
            for db in self.screen.derived_bindings() {
                if db.has_expr() {
                    let key = db.key().to_str().unwrap_or("");
                    on_expr(&db.expr(), 2, "", format!("derived binding `{key}`"));
                }
            }
            for eb in self.screen.entity_bindings() {
                if eb.has_entity_id_expr() {
                    on_expr(&eb.entity_id_expr(), 2, "", "entity binding id".to_owned());
                }
            }
            for mq in self.screen.media_queries() {
                if mq.has_fallback() {
                    on_expr(&mq.fallback(), 2, "", "`useMedia` fallback".to_owned());
                }
            }
            for res in self.screen.resources() {
                if res.has_enabled_expr() {
                    on_expr(&res.enabled_expr(), 2, "", "resource `enabled`".to_owned());
                }
                if res.has_fetch_url_expr() {
                    on_expr(&res.fetch_url_expr(), 2, "", "resource `url`".to_owned());
                }
            }
            for tool in self.screen.agent_tools() {
                if tool.has_result_expr() {
                    on_expr(&tool.result_expr(), 2, "", "agent tool `result`".to_owned());
                }
                if tool.has_availability_guard() {
                    on_expr(
                        &tool.availability_guard(),
                        2,
                        "",
                        "agent tool `availability`".to_owned(),
                    );
                }
                if tool.has_on_execute() {
                    Self::visit_action_exprs(&tool.on_execute(), 3, "", &mut on_expr);
                }
            }
            for embed in self.screen.mcp_app_embeds() {
                if embed.has_resource_uri_expr() {
                    on_expr(&embed.resource_uri_expr(), 2, "", "MCP embed `uri`".to_owned());
                }
                if embed.has_input_expr() {
                    on_expr(&embed.input_expr(), 2, "", "MCP embed `input`".to_owned());
                }
                if embed.has_result_expr() {
                    on_expr(&embed.result_expr(), 2, "", "MCP embed `result`".to_owned());
                }
                if embed.has_tool_call_result_expr() {
                    on_expr(
                        &embed.tool_call_result_expr(),
                        2,
                        "",
                        "MCP embed `toolCallResult`".to_owned(),
                    );
                }
                for act in embed.actions() {
                    Self::visit_action_exprs(&act, 3, "", &mut on_expr);
                }
            }
            for (_, list) in self.screen.command_table() {
                for cmd in list.commands() {
                    Self::visit_command_exprs(&cmd, 4, "", &mut on_expr);
                }
            }
            for scope in self.screen.lifecycle_scopes() {
                if scope.has_guard() {
                    on_expr(&scope.guard(), 2, "", "lifecycle guard".to_owned());
                }
                for act in scope.on_mount().iter().chain(scope.on_unmount().iter()) {
                    Self::visit_action_exprs(&act, 3, "", &mut on_expr);
                }
                for w in scope.watchers() {
                    for dep in w.deps() {
                        on_expr(&dep, 3, "", "effect dependency".to_owned());
                    }
                    for cmd in w.commands().iter().chain(w.on_cleanup().iter()) {
                        Self::visit_command_exprs(&cmd, 4, "", &mut on_expr);
                    }
                }
            }
            if self.screen.has_root() {
                Self::visit_node_exprs(self.screen.root(), 2, &mut on_container, &mut on_expr);
            }
        }

        let default_file = self.walk.file_path.to_string_lossy().to_string();
        if let Some(hit) = &deepest_expr {
            if hit.expr_wire_depth >= 24 && hit.total_wire_depth >= deepest_node.0 {
                let resolved = self
                    .budget
                    .expr_spans
                    .borrow()
                    .get(&hit.fingerprint)
                    .copied()
                    .map(|(m, sp)| self.resolve_module_span(m, sp))
                    .or_else(|| self.resolve_node_id_span(&hit.enclosing_node_id));
                let (file, span_opt) = match resolved {
                    Some((f, sp)) => (f, Some(sp)),
                    None => (default_file, None),
                };
                let message = format!(
                    "The compiled screen could not be serialized: {} expands to {} nested protobuf expression messages inside a container at wire depth {} (total {} nested messages, wire format limit is 100).",
                    hit.context_label,
                    hit.expr_wire_depth,
                    hit.enclosing_wire_depth,
                    hit.total_wire_depth,
                );
                let mut diag = AetherDiagnostic::fatal_code(
                    DiagnosticCode::NestingLimitExceeded,
                    message,
                    file,
                )
                .with_explanation(
                    "Each nested CEL call or member access adds 2 protobuf messages on the wire (`Expr` + `Expr.Call` / `Expr.Select`). Combined with the enclosing layout depth, this expression exceeded the wire format's 100-message recursion cap.",
                )
                .with_suggested_fix(
                    "Split deeply nested inline math, ternary, or string expressions into intermediate `const` variables in the component body so Aether can materialize shallow derived bindings.",
                );
                if let Some(sp) = span_opt {
                    diag = diag.with_span(sp);
                }
                return diag;
            }
        }

        let best_total = deepest_expr
            .as_ref()
            .map(|h| h.total_wire_depth.max(deepest_node.0))
            .unwrap_or(deepest_node.0);
        let node_span = deepest_expr
            .as_ref()
            .filter(|h| h.total_wire_depth >= deepest_node.0)
            .and_then(|h| self.resolve_node_id_span(&h.enclosing_node_id))
            .or_else(|| self.resolve_node_id_span(&deepest_node.1));
        let (file, span_opt) = match node_span {
            Some((f, sp)) => (f, Some(sp)),
            None => (default_file, None),
        };
        let message = format!(
            "The compiled screen could not be serialized. Layout nodes and attached bindings reach {} nested protobuf messages against the wire format's limit of 100; flatten the JSX container hierarchy.",
            best_total,
        );
        let mut diag =
            AetherDiagnostic::fatal_code(DiagnosticCode::NestingLimitExceeded, message, file)
                .with_explanation(limits::LimitKind::Element.explanation())
                .with_suggested_fix(
                    "Reduce deeply nested `<Box>` / wrapper elements or extract subviews with flatter container hierarchies.",
                );
        if let Some(sp) = span_opt {
            diag = diag.with_span(sp);
        }
        diag
    }
}
