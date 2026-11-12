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
    /// static array source, or a condition (possibly behind a constant)
    /// whose every branch is one.
    pub(in crate::lower) fn can_unroll_static_array_source(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        if self.resolve_static_array_map_source(expr, view, depth).is_some() {
            return true;
        }
        let (resolved, resolved_view) = self.resolve_bound_expr_in(expr, view, depth);
        if let Expression::ConditionalExpression(cond) = resolved.get_inner_expression() {
            return self.can_unroll_static_array_source(&cond.consequent, resolved_view, depth - 1)
                && self.can_unroll_static_array_source(&cond.alternate, resolved_view, depth - 1);
        }
        false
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
        let Some((elements, filter_opt)) =
            self.resolve_static_array_map_source(array_expr, array_view, depth)
        else {
            let (resolved, resolved_view) =
                self.resolve_bound_expr_in(array_expr, array_view, depth);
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
                    && self.can_unroll_static_array_source(
                        &cond.alternate,
                        resolved_view,
                        depth - 1,
                    )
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
            }
            return Ok(false);
        };
        let filter = match filter_opt {
            Some((pred_expr, pred_view)) => {
                let Some(parsed) = self.unrolled_filter(pred_expr, pred_view) else {
                    return Ok(false);
                };
                Some(parsed)
            }
            None => None,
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

        // The rows that survive the filter, each with the runtime guard it
        // still needs (`None` when the filter kept it at compile time).
        let mut rows: Vec<(Bound<'a>, Option<ProtoExpr>)> = Vec::with_capacity(elements.len());
        for (idx, val_bound) in elements.iter().enumerate() {
            match &filter {
                None => rows.push((*val_bound, None)),
                Some(f) => match self.eval_unrolled_filter(f, idx, *val_bound) {
                    Some(Ok(false)) => {}
                    Some(Ok(true)) => rows.push((*val_bound, None)),
                    Some(Err(cel)) => rows.push((*val_bound, Some(cel))),
                    None => return Ok(false),
                },
            }
        }
        let index_param = params.items.get(1).and_then(|p| match &p.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id),
            _ => None,
        });
        if let Some(id) = index_param {
            if rows.iter().any(|(_, guard)| guard.is_some()) && self.is_symbol_read(id) {
                self.refuse_binding(
                    "the index of a `.map(...)` row after a `.filter(...)` decided at runtime"
                        .to_owned(),
                    id.span,
                    map_call.span,
                    Some(
                        "Read a field of the item instead of its position, or keep the list in \
                         `useState` so the repeater numbers the rows that remain."
                            .to_owned(),
                    ),
                );
            }
        }

        for (map_idx, (val_bound, filter_guard)) in rows.into_iter().enumerate() {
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
        let mut root = array_expr;
        while let Some(call) = as_call_expression(root) {
            let Some(mem) = call.callee.as_member_expression() else { return };
            root = mem.object();
        }
        if !self.can_unroll_static_array_source(root, self.scope.view, 8) {
            return;
        }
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
    /// body is `const`s and a `return` (or an expression), or the global
    /// `Boolean`.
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
        Some(self.within_view(pred_view, |this| {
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
            let out = match this.static_truthiness(f_body) {
                Some(b) => Ok(b),
                None => {
                    let cel = this.to_proto_cel(f_body);
                    if cel.has_const_expr() && cel.const_expr().has_bool_value() {
                        Ok(cel.const_expr().bool_value())
                    } else {
                        Err(cel)
                    }
                }
            };
            this.pop_frame();
            out
        }))
    }

    fn resolve_static_array_map_source(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<(Vec<Bound<'a>>, Option<(&'a Expression<'a>, View)>)> {
        if depth == 0 {
            return None;
        }
        if let Some(elems) = self.resolve_static_array_elements_within(expr, view, depth) {
            return Some((elems, None));
        }
        let unwrapped = expr.get_inner_expression();
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                if !std::ptr::eq(bound_expr, expr) {
                    return self.resolve_static_array_map_source(bound_expr, bound_view, depth - 1);
                }
            }
            return None;
        }
        let call = as_call_expression(unwrapped)?;
        let mem = call.callee.as_member_expression()?;
        if mem.static_property_name() == Some("filter") && call.arguments.len() == 1 {
            let pred = call.arguments[0].as_expression()?;
            let (pred_expr, pred_view) = match pred.get_inner_expression() {
                Expression::Identifier(ident) => {
                    if let Some(Bound {
                        value: BoundValue::Expression(bound_pred),
                        view: bound_view,
                    }) = self.bound_in(ident.name.as_str(), view)
                    {
                        (bound_pred, bound_view)
                    } else {
                        (pred, view)
                    }
                }
                _ => (pred, view),
            };
            let elems = self.resolve_static_array_elements_within(mem.object(), view, depth - 1)?;
            return Some((elems, Some((pred_expr, pred_view))));
        }
        None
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

/// A `.filter(...)` predicate on a static array, as
/// [`LowerCtx::eval_unrolled_filter`] applies it to each row.
enum UnrolledFilter<'a> {
    /// `(item, index) => …`: its parameters, the `const`s before its
    /// `return`, the returned expression, and the view it was written in.
    Callback {
        params: &'a FormalParameters<'a>,
        consts: Vec<&'a VariableDeclaration<'a>>,
        body: &'a Expression<'a>,
        view: View,
    },
    /// `.filter(Boolean)`: keeps the truthy rows.
    Truthy,
}

fn extract_unrolled_filter_callback<'e>(
    pred_expr: &'e Expression<'e>,
) -> Option<(&'e FormalParameters<'e>, Vec<&'e VariableDeclaration<'e>>, &'e Expression<'e>)> {
    let (params, expr_body, stmts) = match pred_expr.get_inner_expression() {
        Expression::ArrowFunctionExpression(arrow) => {
            (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow))
        }
        Expression::FunctionExpression(func) => {
            (&func.params, None, func.body.as_ref()?.statements.as_slice())
        }
        _ => return None,
    };
    if let Some(body) = expr_body {
        return Some((params, Vec::new(), body));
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
                return Some((params, consts, ret.argument.as_ref()?));
            }
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            _ => return None,
        }
    }
    None
}
