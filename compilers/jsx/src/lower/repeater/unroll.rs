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

//! Compile-time unrolling of a `.map` over a static array or object:
//! one row of markup per element, with each row's bindings and any
//! static `.filter(...)` applied at build time. Moved verbatim from
//! `repeater.rs`.

use super::*;

impl<'a> Lowerer<'a> {
    /// Unrolls `Object.keys(STATIC).map(...)`, `Object.values(STATIC).map(...)`,
    /// or `Object.entries(STATIC).map(...)` at compile time when `STATIC`
    /// resolves to a known object literal or `PropMap`.
    pub(in crate::lower) fn try_unroll_static_object_map(
        &mut self,
        parent: &mut Parent<'_, '_>,
        array_expr: &'a Expression<'a>,
        map_call: &'a CallExpression<'a>,
    ) -> Result<bool, CompileError> {
        let Some(inner_call) = as_call_expression(array_expr) else {
            return Ok(false);
        };
        let Some((Expression::Identifier(obj_ident), method)) =
            as_static_member(&inner_call.callee)
        else {
            return Ok(false);
        };
        if obj_ident.name != "Object"
            || !matches!(method, "keys" | "values" | "entries")
            || inner_call.arguments.len() != 1
        {
            return Ok(false);
        }
        let Some(arg_expr) = inner_call.arguments[0].as_expression() else {
            return Ok(false);
        };
        let Some(entries) = self.resolve_static_object_entries(arg_expr, self.scope.view) else {
            return Ok(false);
        };
        let Some(first_arg) = map_call.arguments.first().and_then(|a| a.as_expression()) else {
            return Ok(false);
        };
        let (params, expr_body, stmts) = match first_arg.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow))
            }
            Expression::FunctionExpression(func) => {
                let Some(body) = &func.body else { return Ok(false) };
                (&func.params, None, body.statements.as_slice())
            }
            _ => return Ok(false),
        };

        for (idx, (key, val_bound)) in entries.iter().enumerate() {
            let mut locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
            if let Some(p1) = params.items.get(1) {
                if let BindingPattern::BindingIdentifier(id) = &p1.pattern {
                    locals.insert(
                        id.name.as_str(),
                        FrameBinding::own(BoundValue::Number(idx as f64)),
                    );
                }
            }
            if let Some(p0) = params.items.first() {
                self.bind_unrolled_object_map_item(
                    &p0.pattern,
                    method,
                    key,
                    *val_bound,
                    &mut locals,
                );
            }
            self.push_body_frame(locals);
            let res = if let Some(markup) = expr_body {
                self.lower_jsx_expression(parent, markup)
            } else if let Some(cb) = self.render_callback_return(stmts) {
                self.lower_unrolled_callback(parent, cb)
            } else {
                Ok(())
            };
            self.pop_frame();
            res?;
        }
        Ok(true)
    }

    /// Unrolls `STATIC_ARRAY.map(...)` (including optional `.filter(...)`,
    /// `.slice(...)`, `.reverse()`, `.concat(...)` on a static array, or a
    /// conditional expression choosing between static arrays) at compile time
    /// when `STATIC_ARRAY` resolves to a compile-time array literal, constant,
    /// or static prop. A filter decided at compile time drops its rows; one
    /// decided at runtime guards them, which leaves the rows after it without
    /// a build-time position, so a callback that reads its index there is
    /// refused (AE1058) rather than shown a wrong number.
    pub(in crate::lower) fn try_unroll_static_array_map(
        &mut self,
        parent: &mut Parent<'_, '_>,
        array_expr: &'a Expression<'a>,
        map_call: &'a CallExpression<'a>,
    ) -> Result<bool, CompileError> {
        self.try_unroll_static_array_map_in(parent, array_expr, self.scope.view, map_call, 8)
    }

    fn resolve_bound_expr_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> (&'a Expression<'a>, View) {
        let mut cur_expr = expr;
        let mut cur_view = view;
        for _ in 0..depth {
            let Expression::Identifier(ident) = cur_expr.get_inner_expression() else {
                break;
            };
            if let Some(bound) = self.bound_in(ident.name.as_str(), cur_view) {
                if let BoundValue::Expression(inner) = bound.value {
                    if !std::ptr::eq(inner, cur_expr) {
                        cur_expr = inner;
                        cur_view = bound.view;
                        continue;
                    }
                }
                break;
            }
            if self.is_callback_local(ident.name.as_str(), cur_view) {
                break;
            }
            if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                self.binding_named_within(ident.name.as_str(), cur_view.body)
            {
                cur_expr = init_expr;
                cur_view = View { frame: None, body: Some(body) };
                continue;
            }
            break;
        }
        (cur_expr, cur_view)
    }

    /// Whether `expr` is a list `.map(...)` can unroll at compile time: a
    /// static array source, a chain of `.filter(...)` / `.slice(...)` /
    /// `.reverse()` / `.sort(...)` / `.concat(...)` / `[...arr]` over one,
    /// or a condition (possibly behind a constant) whose every branch is one.
    pub(in crate::lower) fn can_unroll_static_array_source(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        if self.resolve_static_array_elements_within(expr, view, depth).is_some() {
            return true;
        }
        let (resolved, resolved_view) = self.resolve_bound_expr_in(expr, view, depth);
        match resolved.get_inner_expression() {
            Expression::ConditionalExpression(cond) => {
                self.can_unroll_static_array_source(&cond.consequent, resolved_view, depth - 1)
                    && self.can_unroll_static_array_source(
                        &cond.alternate,
                        resolved_view,
                        depth - 1,
                    )
            }
            Expression::ArrayExpression(arr) => {
                !arr.elements.is_empty()
                    && arr.elements.iter().all(|elem| match elem {
                        ArrayExpressionElement::SpreadElement(s) => self
                            .can_unroll_static_array_source(&s.argument, resolved_view, depth - 1),
                        ArrayExpressionElement::Elision(_) => false,
                        _ => elem.as_expression().is_some(),
                    })
            }
            Expression::CallExpression(call) => {
                let Some(mem) = call.callee.as_member_expression() else { return false };
                match mem.static_property_name() {
                    Some("filter") if call.arguments.len() == 1 => {
                        let Some(pred) = call.arguments[0].as_expression() else { return false };
                        let (pred_expr, pred_view) =
                            self.resolve_bound_expr_in(pred, resolved_view, depth - 1);
                        self.unrolled_filter(pred_expr, pred_view).is_some()
                            && self.can_unroll_static_array_source(
                                mem.object(),
                                resolved_view,
                                depth - 1,
                            )
                    }
                    Some("slice") if call.arguments.len() <= 2 => {
                        call.arguments.iter().all(|a| {
                            a.as_expression()
                                .and_then(|e| self.extract_static_int_in(e, resolved_view))
                                .is_some()
                        }) && self.can_unroll_static_array_source(
                            mem.object(),
                            resolved_view,
                            depth - 1,
                        )
                    }
                    Some("reverse" | "toReversed") if call.arguments.is_empty() => {
                        self.can_unroll_static_array_source(mem.object(), resolved_view, depth - 1)
                    }
                    Some("sort" | "toSorted") if call.arguments.len() <= 1 => {
                        let cmp_ok = match call.arguments.first() {
                            None => true,
                            Some(arg) => arg
                                .as_expression()
                                .map(|e| {
                                    let (ce, _) =
                                        self.resolve_bound_expr_in(e, resolved_view, depth - 1);
                                    matches!(
                                        ce.get_inner_expression(),
                                        Expression::ArrowFunctionExpression(_)
                                            | Expression::FunctionExpression(_)
                                    )
                                })
                                .unwrap_or(false),
                        };
                        cmp_ok
                            && self.can_unroll_static_array_source(
                                mem.object(),
                                resolved_view,
                                depth - 1,
                            )
                    }
                    Some("concat") => {
                        self.can_unroll_static_array_source(mem.object(), resolved_view, depth - 1)
                            && call.arguments.iter().all(|arg| {
                                let Some(arg_expr) = arg.as_expression() else { return false };
                                if self.can_unroll_static_array_source(
                                    arg_expr,
                                    resolved_view,
                                    depth - 1,
                                ) {
                                    return true;
                                }
                                let bound = self.expr_to_bound_in(arg_expr, resolved_view);
                                match bound.value {
                                    BoundValue::Expression(e) => matches!(
                                        e.get_inner_expression(),
                                        Expression::ObjectExpression(_)
                                    ),
                                    BoundValue::Local => false,
                                    _ => true,
                                }
                            })
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn try_unroll_static_array_map_in(
        &mut self,
        parent: &mut Parent<'_, '_>,
        array_expr: &'a Expression<'a>,
        array_view: View,
        map_call: &'a CallExpression<'a>,
        depth: usize,
    ) -> Result<bool, CompileError> {
        if depth == 0 {
            return Ok(false);
        }
        // Top-level conditional choosing between two unrollable array sources:
        // lower each branch under its own guard so per-branch indices `(row, rIdx)`
        // remain `0..branch.len()` without needing a runtime index refusal.
        let (resolved, resolved_view) = self.resolve_bound_expr_in(array_expr, array_view, depth);
        if let Expression::ConditionalExpression(cond) = resolved.get_inner_expression() {
            if let Some(truthy) =
                self.within_view(resolved_view, |this| this.static_truthiness(&cond.test))
            {
                let chosen = if truthy { &cond.consequent } else { &cond.alternate };
                return self.try_unroll_static_array_map_in(
                    parent,
                    chosen,
                    resolved_view,
                    map_call,
                    depth - 1,
                );
            }
            let test = self.within_view(resolved_view, |this| this.to_proto_cel(&cond.test));
            if let Some(t) = crate::expr::const_fold::const_truthiness(&test) {
                let chosen = if t { &cond.consequent } else { &cond.alternate };
                return self.try_unroll_static_array_map_in(
                    parent,
                    chosen,
                    resolved_view,
                    map_call,
                    depth - 1,
                );
            }
            if self.can_unroll_static_array_source(&cond.consequent, resolved_view, depth - 1)
                && self.can_unroll_static_array_source(&cond.alternate, resolved_view, depth - 1)
            {
                let not_test = cel_not(test.clone());
                let start = parent.mark();
                let ok_then = self.under_guard(&test, |this| {
                    this.try_unroll_static_array_map_in(
                        parent,
                        &cond.consequent,
                        resolved_view,
                        map_call,
                        depth - 1,
                    )
                })?;
                if !ok_then {
                    return Ok(false);
                }
                let split = parent.mark();
                let ok_else = self.under_guard(&not_test, |this| {
                    this.try_unroll_static_array_map_in(
                        parent,
                        &cond.alternate,
                        resolved_view,
                        map_call,
                        depth - 1,
                    )
                })?;
                if !ok_else {
                    return Ok(false);
                }
                parent.guard_since(split, not_test);
                parent.guard_between(start, split, test);
                return Ok(true);
            }
            return Ok(false);
        }

        let Some(rows) = self.resolve_static_array_rows(array_expr, array_view, depth) else {
            return Ok(false);
        };
        let Some(first_arg) = map_call.arguments.first().and_then(|a| a.as_expression()) else {
            return Ok(false);
        };
        let (params, expr_body, stmts) = match first_arg.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => {
                (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow))
            }
            Expression::FunctionExpression(func) => {
                let Some(body) = &func.body else { return Ok(false) };
                (&func.params, None, body.statements.as_slice())
            }
            _ => return Ok(false),
        };

        let index_param = params.items.get(1).and_then(|p| match &p.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id),
            _ => None,
        });
        if let Some(id) = index_param {
            if rows.iter().any(|row| row.guard.is_some()) && self.is_symbol_read(id) {
                // The rows after a runtime filter have no build-time position: leave the list
                // to the runtime repeater, which numbers the rows that remain.
                return Ok(false);
            }
        }

        for (map_idx, row) in rows.into_iter().enumerate() {
            let val_bound = row.value;
            let filter_guard = row.guard;
            let mut locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
            if let Some(id) = index_param {
                locals.insert(
                    id.name.as_str(),
                    FrameBinding::own(BoundValue::Number(map_idx as f64)),
                );
            }
            if let Some(p0) = params.items.first() {
                self.bind_unrolled_array_map_item(&p0.pattern, val_bound, &mut locals);
            }
            self.push_body_frame(locals);
            let start = parent.mark();
            let res = match &filter_guard {
                Some(pred_cel) => self.under_guard(pred_cel, |this| {
                    this.lower_unrolled_row(parent, expr_body, stmts)
                }),
                None => self.lower_unrolled_row(parent, expr_body, stmts),
            };
            if let Some(pred_cel) = filter_guard {
                if parent.rendered_since(start) {
                    parent.guard_since(start, pred_cel);
                }
            }
            self.pop_frame();
            res?;
        }
        Ok(true)
    }

    /// Reports (AE1058) a `.map(...)` whose list is a compile-time constant
    /// but which [`Self::try_unroll_static_array_map`] could not unroll --
    /// its callback is not an inline function, or a step of the chain is
    /// not one the compiler evaluates. The repeater it falls back to reads
    /// the list from state, where a constant never is, so it would render
    /// nothing and say nothing.
    pub(in crate::lower) fn refuse_static_map_left_to_repeater(
        &self,
        array_expr: &'a Expression<'a>,
        map_call: &'a CallExpression<'a>,
    ) {
        let Some(root) = self.static_map_source_root(array_expr) else { return };
        self.refuse_binding(
            "a `.map(...)` over a constant list that cannot be unrolled at compile time".to_owned(),
            root.span(),
            map_call.span,
            Some(
                "Pass an inline callback (`LIST.map((item) => <Row … />)`), with at most one \
                 inline `.filter(...)` right before the `.map(...)`; or keep the list in \
                 `useState`."
                    .to_owned(),
            ),
        );
    }

    /// The compile-time constant list at the root of the `.map(...)` source `array_expr` (through
    /// its method chain), if it is one: a repeater cannot read it from state.
    pub(in crate::lower) fn static_map_source_root(
        &self,
        array_expr: &'a Expression<'a>,
    ) -> Option<&'a Expression<'a>> {
        let mut root = array_expr;
        while let Some(call) = as_call_expression(root) {
            let mem = call.callee.as_member_expression()?;
            root = mem.object();
        }
        self.can_unroll_static_array_source(root, self.scope.view, 8).then_some(root)
    }

    /// Lowers one unrolled row: the callback's expression body, or what its
    /// statements return.
    fn lower_unrolled_row(
        &mut self,
        parent: &mut Parent<'_, '_>,
        expr_body: Option<&'a Expression<'a>>,
        stmts: &'a [Statement<'a>],
    ) -> Result<(), CompileError> {
        if let Some(markup) = expr_body {
            self.lower_jsx_expression(parent, markup)
        } else if let Some(cb) = self.render_callback_return(stmts) {
            self.lower_unrolled_callback(parent, cb)
        } else {
            Ok(())
        }
    }

    /// Whether the parameter `id` is read anywhere in its function.
    fn is_symbol_read(&self, id: &BindingIdentifier<'a>) -> bool {
        let Some(symbol) = id.symbol_id.get() else { return true };
        let module = self.body_module(self.scope.view.body);
        let scoping = &self.graph.modules[module.index()].scoping;
        if symbol.index() >= scoping.symbols_len() {
            return true;
        }
        scoping.get_resolved_references(symbol).next().is_some()
    }

    /// The predicate of a `.filter(...)` on a static array, in a form
    /// [`Self::eval_unrolled_filter`] can apply per row: a callback whose
    /// body is an expression or a pure statement block (`const`/`let`,
    /// `if`/`switch`, `return`), or the global `Boolean`.
    fn unrolled_filter(
        &self,
        pred_expr: &'a Expression<'a>,
        pred_view: View,
    ) -> Option<UnrolledFilter<'a>> {
        if let Expression::Identifier(id) = pred_expr.get_inner_expression() {
            let name = id.name.as_str();
            return (name == "Boolean"
                && self.bound_in(name, pred_view).is_none()
                && !self.is_callback_local(name, pred_view)
                && self.binding_named_within(name, pred_view.body).is_none())
            .then_some(UnrolledFilter::Truthy);
        }
        let (params, consts, body) = extract_unrolled_filter_callback(pred_expr)?;
        Some(UnrolledFilter::Callback { params, consts, body, view: pred_view })
    }

    /// Applies `filter` to the row `val_bound` at position `idx`:
    /// `Ok(keep)` when decided at compile time, `Err(guard)` when only the
    /// runtime can say, `None` when the row cannot be judged at all (the
    /// caller then leaves the `.map(...)` to the repeater).
    fn eval_unrolled_filter(
        &mut self,
        filter: &UnrolledFilter<'a>,
        idx: usize,
        val_bound: Bound<'a>,
    ) -> Option<Result<bool, ProtoExpr>> {
        let (f_params, f_consts, f_body, pred_view) = match filter {
            UnrolledFilter::Truthy => return bound_truthiness(val_bound.value).map(Ok),
            UnrolledFilter::Callback { params, consts, body, view } => {
                (*params, consts, *body, *view)
            }
        };
        self.within_view(pred_view, |this| {
            let mut f_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
            if let Some(BindingPattern::BindingIdentifier(id)) =
                f_params.items.get(1).map(|p| &p.pattern)
            {
                f_locals
                    .insert(id.name.as_str(), FrameBinding::own(BoundValue::Number(idx as f64)));
            }
            if let Some(p0) = f_params.items.first() {
                this.bind_unrolled_array_map_item(&p0.pattern, val_bound, &mut f_locals);
            }
            for var_decl in f_consts {
                for decl in &var_decl.declarations {
                    let Some(init) = &decl.init else { continue };
                    match &decl.id {
                        BindingPattern::BindingIdentifier(id) => {
                            this.classify(id.symbol_id.get(), Binding::BodyConst);
                            f_locals.insert(
                                id.name.as_str(),
                                FrameBinding::own(BoundValue::Expression(init)),
                            );
                        }
                        pat => this.bind_destructured_locals(pat, init, &mut f_locals),
                    }
                }
            }
            this.push_body_frame(f_locals);
            let out = match f_body {
                UnrolledFilterBody::Expr(expr) => match this.static_truthiness(expr) {
                    Some(b) => Some(Ok(b)),
                    None => {
                        let cel = this.to_proto_cel(expr);
                        if cel.has_const_expr() && cel.const_expr().has_bool_value() {
                            Some(Ok(cel.const_expr().bool_value()))
                        } else {
                            Some(Err(cel))
                        }
                    }
                },
                UnrolledFilterBody::Block { stmts, span } => {
                    match this.try_lower_callback_block("filter", stmts, span) {
                        Ok(cel) => {
                            if let Some(b) = crate::expr::const_fold::const_truthiness(&cel) {
                                Some(Ok(b))
                            } else {
                                Some(Err(cel))
                            }
                        }
                        Err(_) => None,
                    }
                }
            };
            this.pop_frame();
            out
        })
    }

    fn resolve_static_array_rows(
        &mut self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<Vec<UnrolledRow<'a>>> {
        if depth == 0 {
            return None;
        }
        if let Some(elems) = self.resolve_static_array_elements_within(expr, view, depth) {
            return Some(
                elems.into_iter().map(|value| UnrolledRow { value, guard: None }).collect(),
            );
        }
        let (resolved, resolved_view) = self.resolve_bound_expr_in(expr, view, depth);
        if !std::ptr::eq(resolved, expr) {
            return self.resolve_static_array_rows(resolved, resolved_view, depth - 1);
        }
        match resolved.get_inner_expression() {
            Expression::ArrayExpression(arr) => {
                let mut out = Vec::with_capacity(arr.elements.len());
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(spread) => {
                            let inner = self.resolve_static_array_rows(
                                &spread.argument,
                                resolved_view,
                                depth - 1,
                            )?;
                            out.extend(inner);
                        }
                        ArrayExpressionElement::Elision(_) => return None,
                        _ => {
                            let el_expr = elem.as_expression()?;
                            out.push(UnrolledRow {
                                value: self.expr_to_bound_in(el_expr, resolved_view),
                                guard: None,
                            });
                        }
                    }
                }
                Some(out)
            }
            Expression::ConditionalExpression(cond) => {
                if let Some(truthy) =
                    self.within_view(resolved_view, |this| this.static_truthiness(&cond.test))
                {
                    let chosen = if truthy { &cond.consequent } else { &cond.alternate };
                    return self.resolve_static_array_rows(chosen, resolved_view, depth - 1);
                }
                let test = self
                    .within_view(resolved_view, |this| this.try_to_proto_cel(&cond.test))
                    .ok()?;
                if let Some(t) = crate::expr::const_fold::const_truthiness(&test) {
                    let chosen = if t { &cond.consequent } else { &cond.alternate };
                    return self.resolve_static_array_rows(chosen, resolved_view, depth - 1);
                }
                let then_rows =
                    self.resolve_static_array_rows(&cond.consequent, resolved_view, depth - 1)?;
                let else_rows =
                    self.resolve_static_array_rows(&cond.alternate, resolved_view, depth - 1)?;
                Some(merge_conditional_rows(test, then_rows, else_rows))
            }
            Expression::CallExpression(call) => {
                let mem = call.callee.as_member_expression()?;
                match mem.static_property_name() {
                    Some("filter") if call.arguments.len() == 1 => {
                        let pred = call.arguments[0].as_expression()?;
                        let (pred_expr, pred_view) =
                            self.resolve_bound_expr_in(pred, resolved_view, depth - 1);
                        let filter = self.unrolled_filter(pred_expr, pred_view)?;
                        let inner_rows =
                            self.resolve_static_array_rows(mem.object(), resolved_view, depth - 1)?;
                        let mut out = Vec::with_capacity(inner_rows.len());
                        for (idx, row) in inner_rows.into_iter().enumerate() {
                            match self.eval_unrolled_filter(&filter, idx, row.value)? {
                                Ok(false) => {}
                                Ok(true) => out.push(row),
                                Err(cel) => out.push(UnrolledRow {
                                    value: row.value,
                                    guard: Some(and_opt_guard(row.guard, cel)),
                                }),
                            }
                        }
                        Some(out)
                    }
                    Some("slice") if call.arguments.len() <= 2 => {
                        let inner_rows =
                            self.resolve_static_array_rows(mem.object(), resolved_view, depth - 1)?;
                        let len = inner_rows.len() as isize;
                        let resolve_idx = |arg: &Argument<'a>| -> Option<usize> {
                            let e = arg.as_expression()?;
                            let idx = self.extract_static_int_in(e, resolved_view)?;
                            let clamped = if idx < 0 { (len + idx).max(0) } else { idx.min(len) };
                            Some(clamped as usize)
                        };
                        let start = match call.arguments.first() {
                            Some(a) => resolve_idx(a)?,
                            None => 0,
                        };
                        let end = match call.arguments.get(1) {
                            Some(a) => resolve_idx(a)?,
                            None => inner_rows.len(),
                        };
                        let end = end.max(start).min(inner_rows.len());
                        if inner_rows.iter().all(|r| r.guard.is_none()) {
                            return Some(inner_rows[start..end].to_vec());
                        }
                        if start == 0 && end >= inner_rows.len() {
                            return Some(inner_rows);
                        }
                        Some(slice_guarded_rows(inner_rows, start, end))
                    }
                    Some("reverse" | "toReversed") if call.arguments.is_empty() => {
                        let mut inner_rows =
                            self.resolve_static_array_rows(mem.object(), resolved_view, depth - 1)?;
                        inner_rows.reverse();
                        Some(inner_rows)
                    }
                    Some("sort" | "toSorted") if call.arguments.len() <= 1 => {
                        let mut inner_rows =
                            self.resolve_static_array_rows(mem.object(), resolved_view, depth - 1)?;
                        self.try_sort_unrolled_rows(
                            &mut inner_rows,
                            call.arguments.first(),
                            resolved_view,
                            depth - 1,
                        )?;
                        Some(inner_rows)
                    }
                    Some("concat") => {
                        let mut inner_rows =
                            self.resolve_static_array_rows(mem.object(), resolved_view, depth - 1)?;
                        for arg in &call.arguments {
                            let arg_expr = arg.as_expression()?;
                            if let Some(more) =
                                self.resolve_static_array_rows(arg_expr, resolved_view, depth - 1)
                            {
                                inner_rows.extend(more);
                                continue;
                            }
                            let bound = self.expr_to_bound_in(arg_expr, resolved_view);
                            let scalar = match bound.value {
                                BoundValue::Expression(e) => matches!(
                                    e.get_inner_expression(),
                                    Expression::ObjectExpression(_)
                                ),
                                BoundValue::Local => false,
                                _ => true,
                            };
                            if !scalar {
                                return None;
                            }
                            inner_rows.push(UnrolledRow { value: bound, guard: None });
                        }
                        Some(inner_rows)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn try_sort_unrolled_rows(
        &mut self,
        rows: &mut [UnrolledRow<'a>],
        cmp_arg: Option<&'a Argument<'a>>,
        view: View,
        depth: usize,
    ) -> Option<()> {
        let Some(arg) = cmp_arg else {
            rows.sort_by(|a, b| compare_default_bounds(a.value.value, b.value.value));
            return Some(());
        };
        let arg_expr = arg.as_expression()?;
        let (cmp_expr, cmp_view) = self.resolve_bound_expr_in(arg_expr, view, depth);
        let (params, expr_body, stmts, span) = match cmp_expr.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => {
                (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow), arrow.span)
            }
            Expression::FunctionExpression(func) => {
                (&func.params, None, func.body.as_ref()?.statements.as_slice(), func.span)
            }
            _ => return None,
        };
        let p0 = params.items.first()?;
        let p1 = params.items.get(1)?;
        let len = rows.len();
        let mut order: Vec<usize> = (0..len).collect();
        let mut failed = false;
        order.sort_by(|&i, &j| {
            if i == j || failed {
                return std::cmp::Ordering::Equal;
            }
            let diff = self.within_view(cmp_view, |this| {
                let mut locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
                this.bind_unrolled_array_map_item(&p0.pattern, rows[i].value, &mut locals);
                this.bind_unrolled_array_map_item(&p1.pattern, rows[j].value, &mut locals);
                this.push_body_frame(locals);
                let lowered = match expr_body {
                    Some(e) => this.try_to_proto_cel(e).ok(),
                    None => this.try_lower_callback_block("sort", stmts, span).ok(),
                };
                this.pop_frame();
                lowered
                    .and_then(|cel| eval_cel_number_with_initial_state(&cel, &this.state.initial))
            });
            match diff {
                Some(d) if d < 0.0 => std::cmp::Ordering::Less,
                Some(d) if d > 0.0 => std::cmp::Ordering::Greater,
                Some(_) => std::cmp::Ordering::Equal,
                None => {
                    failed = true;
                    std::cmp::Ordering::Equal
                }
            }
        });
        if failed {
            return None;
        }
        let sorted: Vec<UnrolledRow<'a>> = order.into_iter().map(|i| rows[i].clone()).collect();
        rows.clone_from_slice(&sorted);
        Some(())
    }

    fn bind_dotted_static_subentries(
        &self,
        name: &str,
        val_bound: Bound<'a>,
        locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let BoundValue::Expression(val_expr) = val_bound.value else {
            return;
        };
        if let Some(sub) = self.resolve_static_object_entries(val_expr, val_bound.view) {
            for (sub_k, sub_v) in sub {
                let dotted = self.allocator.alloc_str(&format!("{name}.{sub_k}"));
                locals.insert(dotted, FrameBinding::written_at(sub_v));
            }
        } else if let Some(sub_elems) =
            self.resolve_static_array_elements_within(val_expr, val_bound.view, 4)
        {
            for (i, sub_v) in sub_elems.into_iter().enumerate() {
                let dotted = self.allocator.alloc_str(&format!("{name}.{i}"));
                locals.insert(dotted, FrameBinding::written_at(sub_v));
            }
        }
    }

    fn bind_unrolled_array_map_item(
        &mut self,
        pat: &'a BindingPattern<'a>,
        val_bound: Bound<'a>,
        locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        match pat {
            BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str();
                locals.insert(name, FrameBinding::written_at(val_bound));
                self.bind_dotted_static_subentries(name, val_bound, locals);
            }
            BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_) => {
                if let BoundValue::Expression(val_expr) = val_bound.value {
                    self.within_view(val_bound.view, |this| {
                        this.bind_destructured_locals(pat, val_expr, locals);
                    });
                    let snapshot: Vec<(&'a str, Bound<'a>)> = locals
                        .iter()
                        .filter_map(|(&k, fb)| {
                            matches!(fb.value, BoundValue::Expression(_)).then_some((
                                k,
                                Bound { value: fb.value, view: fb.view.unwrap_or(val_bound.view) },
                            ))
                        })
                        .collect();
                    for (k, b) in snapshot {
                        self.bind_dotted_static_subentries(k, b, locals);
                    }
                }
            }
            BindingPattern::AssignmentPattern(assign) => {
                self.bind_unrolled_array_map_item(&assign.left, val_bound, locals);
            }
        }
    }

    fn bind_unrolled_object_map_item(
        &mut self,
        pat: &'a BindingPattern<'a>,
        method: &str,
        key: &'a str,
        val_bound: Bound<'a>,
        locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        match method {
            "keys" => {
                if let BindingPattern::BindingIdentifier(id) = pat {
                    locals.insert(id.name.as_str(), FrameBinding::own(BoundValue::String(key)));
                }
            }
            "values" => match pat {
                BindingPattern::BindingIdentifier(id) => {
                    let name = id.name.as_str();
                    locals.insert(name, FrameBinding::written_at(val_bound));
                    if let BoundValue::Expression(val_expr) = val_bound.value {
                        if let Some(sub) =
                            self.resolve_static_object_entries(val_expr, val_bound.view)
                        {
                            for (sub_k, sub_v) in sub {
                                let dotted = self.allocator.alloc_str(&format!("{name}.{sub_k}"));
                                locals.insert(dotted, FrameBinding::written_at(sub_v));
                            }
                        }
                    }
                }
                BindingPattern::ObjectPattern(_) => {
                    if let BoundValue::Expression(val_expr) = val_bound.value {
                        self.within_view(val_bound.view, |this| {
                            this.bind_destructured_locals(pat, val_expr, locals);
                        });
                    }
                }
                _ => {}
            },
            "entries" => match pat {
                BindingPattern::ArrayPattern(arr_pat) => {
                    if let Some(Some(el0)) = arr_pat.elements.first() {
                        if let BindingPattern::BindingIdentifier(id) = el0 {
                            locals.insert(
                                id.name.as_str(),
                                FrameBinding::own(BoundValue::String(key)),
                            );
                        }
                    }
                    if let Some(Some(el1)) = arr_pat.elements.get(1) {
                        self.bind_unrolled_object_map_item(el1, "values", key, val_bound, locals);
                    }
                }
                BindingPattern::BindingIdentifier(id) => {
                    let name = id.name.as_str();
                    let k0 = self.allocator.alloc_str(&format!("{name}.0"));
                    let k1 = self.allocator.alloc_str(&format!("{name}.1"));
                    locals.insert(k0, FrameBinding::own(BoundValue::String(key)));
                    locals.insert(k1, FrameBinding::written_at(val_bound));
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[derive(Clone)]
struct UnrolledRow<'a> {
    value: Bound<'a>,
    guard: Option<ProtoExpr>,
}

/// A `.filter(...)` predicate on a static array, as
/// [`Lowerer::eval_unrolled_filter`] applies it to each row.
enum UnrolledFilter<'a> {
    /// `(item, index) => …`: its parameters, the `const`s before its
    /// `return`, the returned expression or block, and the view it was written in.
    Callback {
        params: &'a FormalParameters<'a>,
        consts: Vec<&'a VariableDeclaration<'a>>,
        body: UnrolledFilterBody<'a>,
        view: View,
    },
    /// `.filter(Boolean)`: keeps the truthy rows.
    Truthy,
}

#[derive(Clone, Copy)]
enum UnrolledFilterBody<'a> {
    Expr(&'a Expression<'a>),
    Block { stmts: &'a [Statement<'a>], span: Span },
}

fn extract_unrolled_filter_callback<'e>(
    pred_expr: &'e Expression<'e>,
) -> Option<(&'e FormalParameters<'e>, Vec<&'e VariableDeclaration<'e>>, UnrolledFilterBody<'e>)> {
    let (params, expr_body, stmts, span) = match pred_expr.get_inner_expression() {
        Expression::ArrowFunctionExpression(arrow) => {
            (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow), arrow.span)
        }
        Expression::FunctionExpression(func) => {
            (&func.params, None, func.body.as_ref()?.statements.as_slice(), func.span)
        }
        _ => return None,
    };
    if let Some(body) = expr_body {
        return Some((params, Vec::new(), UnrolledFilterBody::Expr(body)));
    }
    let mut consts = Vec::new();
    for stmt in stmts {
        match stmt {
            Statement::VariableDeclaration(var_decl)
                if var_decl.kind == VariableDeclarationKind::Const
                    && var_decl.declarations.iter().all(|d| d.init.is_some()) =>
            {
                consts.push(var_decl.as_ref());
            }
            Statement::ReturnStatement(ret) => {
                return Some((params, consts, UnrolledFilterBody::Expr(ret.argument.as_ref()?)));
            }
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            _ => {
                return Some((params, Vec::new(), UnrolledFilterBody::Block { stmts, span }));
            }
        }
    }
    None
}

fn cel_binary_call(function: &str, lhs: ProtoExpr, rhs: ProtoExpr) -> ProtoExpr {
    crate::expr::lower::cel_binary(function, lhs, rhs)
}

fn and_opt_guard(existing: Option<ProtoExpr>, added: ProtoExpr) -> ProtoExpr {
    match existing {
        None => added,
        Some(prev) => cel_binary_call("_&&_", prev, added),
    }
}

fn same_bound_element(a: &Bound<'_>, b: &Bound<'_>) -> bool {
    if a.view != b.view {
        return false;
    }
    match (a.value, b.value) {
        (BoundValue::Expression(ea), BoundValue::Expression(eb)) => std::ptr::eq(ea, eb),
        (BoundValue::String(sa), BoundValue::String(sb)) => sa == sb,
        (BoundValue::Number(na), BoundValue::Number(nb)) => na == nb,
        (BoundValue::Bool(ba), BoundValue::Bool(bb)) => ba == bb,
        (BoundValue::Null, BoundValue::Null) => true,
        _ => false,
    }
}

fn merge_conditional_rows<'a>(
    test: ProtoExpr,
    then_rows: Vec<UnrolledRow<'a>>,
    else_rows: Vec<UnrolledRow<'a>>,
) -> Vec<UnrolledRow<'a>> {
    let not_test = cel_not(test.clone());
    if then_rows.len() == else_rows.len()
        && then_rows
            .iter()
            .zip(else_rows.iter())
            .all(|(t, e)| same_bound_element(&t.value, &e.value))
    {
        return then_rows
            .into_iter()
            .zip(else_rows)
            .map(|(t, e)| {
                let guard = match (t.guard, e.guard) {
                    (None, None) => None,
                    (Some(gt), None) => Some(cel_binary_call("_||_", not_test.clone(), gt)),
                    (None, Some(ge)) => Some(cel_binary_call("_||_", test.clone(), ge)),
                    (Some(gt), Some(ge)) => Some(cel_binary_call(
                        "_||_",
                        cel_binary_call("_&&_", test.clone(), gt),
                        cel_binary_call("_&&_", not_test.clone(), ge),
                    )),
                };
                UnrolledRow { value: t.value, guard }
            })
            .collect();
    }
    let mut out = Vec::with_capacity(then_rows.len() + else_rows.len());
    for row in then_rows {
        out.push(UnrolledRow {
            value: row.value,
            guard: Some(and_opt_guard(row.guard, test.clone())),
        });
    }
    for row in else_rows {
        out.push(UnrolledRow {
            value: row.value,
            guard: Some(and_opt_guard(row.guard, not_test.clone())),
        });
    }
    out
}

fn cel_int(val: i64) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    out.const_expr_mut().set_int64_value(val);
    out
}

fn cel_cond(cond: ProtoExpr, t: ProtoExpr, f: ProtoExpr) -> ProtoExpr {
    crate::expr::lower::cel_ternary(cond, t, f)
}

fn slice_guarded_rows<'a>(
    rows: Vec<UnrolledRow<'a>>,
    start: usize,
    end: usize,
) -> Vec<UnrolledRow<'a>> {
    if start >= end || start >= rows.len() {
        return Vec::new();
    }
    let total = rows.len();
    let mut out = Vec::new();
    let mut prev_guards: Vec<Option<ProtoExpr>> = Vec::with_capacity(total);
    for (idx, row) in rows.into_iter().enumerate() {
        let cur_guard = row.guard.clone();
        if idx >= start {
            let need_lower = start > 0;
            let need_upper = end < total && idx >= end;
            let extra_guard = if need_lower || need_upper {
                let mut sum = cel_int(0);
                for pg in &prev_guards {
                    let term = match pg {
                        None => cel_int(1),
                        Some(g) => cel_cond(g.clone(), cel_int(1), cel_int(0)),
                    };
                    sum = cel_binary_call("_+_", sum, term);
                }
                let lower =
                    need_lower.then(|| cel_binary_call("_>=_", sum.clone(), cel_int(start as i64)));
                let upper = need_upper.then(|| cel_binary_call("_<_", sum, cel_int(end as i64)));
                match (lower, upper) {
                    (Some(l), Some(u)) => Some(cel_binary_call("_&&_", l, u)),
                    (Some(l), None) => Some(l),
                    (None, Some(u)) => Some(u),
                    (None, None) => None,
                }
            } else {
                None
            };
            let combined = match extra_guard {
                Some(eg) => Some(and_opt_guard(row.guard, eg)),
                None => row.guard,
            };
            out.push(UnrolledRow { value: row.value, guard: combined });
        }
        prev_guards.push(cur_guard);
    }
    out
}

fn compare_default_bounds(a: BoundValue<'_>, b: BoundValue<'_>) -> std::cmp::Ordering {
    let to_str = |v: BoundValue<'_>| -> String {
        match v {
            BoundValue::String(s) => s.to_owned(),
            BoundValue::Number(n) => format!("{n}"),
            BoundValue::Bool(b) => format!("{b}"),
            _ => String::new(),
        }
    };
    to_str(a).cmp(&to_str(b))
}

fn eval_cel_number_with_initial_state(
    expr: &ProtoExpr,
    initial: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Option<f64> {
    match eval_cel_json_with_initial_state(expr, initial)? {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn json_truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|d| d != 0.0 && !d.is_nan()),
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

fn eval_cel_json_with_initial_state(
    expr: &ProtoExpr,
    initial: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Option<serde_json::Value> {
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_bool_value() {
            return Some(serde_json::Value::Bool(c.bool_value()));
        }
        if c.has_int64_value() {
            return Some(serde_json::Value::from(c.int64_value()));
        }
        if c.has_uint64_value() {
            return Some(serde_json::Value::from(c.uint64_value()));
        }
        if c.has_double_value() {
            return serde_json::Number::from_f64(c.double_value()).map(serde_json::Value::Number);
        }
        if c.has_string_value() {
            return Some(serde_json::Value::String(c.string_value().to_str().ok()?.to_owned()));
        }
        if c.has_null_value() {
            return Some(serde_json::Value::Null);
        }
        return None;
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        let field = sel.field().to_str().ok()?;
        let op = sel.operand();
        if op.has_ident_expr() && op.ident_expr().name().to_str().ok() == Some("state") {
            return initial.get(field).cloned();
        }
        let base = eval_cel_json_with_initial_state(&op.to_owned(), initial)?;
        return base.get(field).cloned();
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().ok()?;
        let args = call.args();
        match (func, args.len()) {
            ("_?_:_", 3) => {
                let cond = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                let branch = if json_truthy(&cond) { args.get(1)? } else { args.get(2)? };
                return eval_cel_json_with_initial_state(&branch.to_owned(), initial);
            }
            ("!_", 1) => {
                let a = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                return Some(serde_json::Value::Bool(!json_truthy(&a)));
            }
            ("-_", 1) => {
                let a = eval_cel_number_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                return serde_json::Number::from_f64(-a).map(serde_json::Value::Number);
            }
            ("_&&_", 2) => {
                let l = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                if !json_truthy(&l) {
                    return Some(serde_json::Value::Bool(false));
                }
                let r = eval_cel_json_with_initial_state(&args.get(1)?.to_owned(), initial)?;
                return Some(serde_json::Value::Bool(json_truthy(&r)));
            }
            ("_||_", 2) => {
                let l = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                if json_truthy(&l) {
                    return Some(serde_json::Value::Bool(true));
                }
                let r = eval_cel_json_with_initial_state(&args.get(1)?.to_owned(), initial)?;
                return Some(serde_json::Value::Bool(json_truthy(&r)));
            }
            ("_==_", 2) | ("_!=_", 2) => {
                let l = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                let r = eval_cel_json_with_initial_state(&args.get(1)?.to_owned(), initial)?;
                let eq = match (&l, &r) {
                    (serde_json::Value::Number(na), serde_json::Value::Number(nb)) => {
                        na.as_f64() == nb.as_f64()
                    }
                    _ => l == r,
                };
                return Some(serde_json::Value::Bool(if func == "_==_" { eq } else { !eq }));
            }
            ("_-_", 2) | ("_+_", 2) | ("_*_", 2) | ("_/_", 2) => {
                let l = eval_cel_number_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                let r = eval_cel_number_with_initial_state(&args.get(1)?.to_owned(), initial)?;
                let v = match func {
                    "_-_" => l - r,
                    "_+_" => l + r,
                    "_*_" => l * r,
                    "_/_" if r != 0.0 => l / r,
                    _ => return None,
                };
                return serde_json::Number::from_f64(v).map(serde_json::Value::Number);
            }
            ("_<_", 2) | ("_<=_", 2) | ("_>_", 2) | ("_>=_", 2) => {
                let l = eval_cel_json_with_initial_state(&args.get(0)?.to_owned(), initial)?;
                let r = eval_cel_json_with_initial_state(&args.get(1)?.to_owned(), initial)?;
                let ord = match (&l, &r) {
                    (serde_json::Value::Number(na), serde_json::Value::Number(nb)) => {
                        na.as_f64()?.partial_cmp(&nb.as_f64()?)?
                    }
                    (serde_json::Value::String(sa), serde_json::Value::String(sb)) => sa.cmp(sb),
                    _ => return None,
                };
                let b = match func {
                    "_<_" => ord.is_lt(),
                    "_<=_" => ord.is_le(),
                    "_>_" => ord.is_gt(),
                    "_>=_" => ord.is_ge(),
                    _ => false,
                };
                return Some(serde_json::Value::Bool(b));
            }
            _ => {}
        }
    }
    None
}
