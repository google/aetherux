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

//! A repeater's `.filter(...)` and `.slice(...)`: the predicate and
//! bound the compiler turns into a query (`resolve_repeater_filter`,
//! `parse_filter_predicate`) or a CEL filter over the collection.
//! Moved verbatim from `repeater.rs`.

use super::*;

/// Removes the noise an author wraps a value in to make a comparison safe:
/// `.toLowerCase()`, `.trim()`, `(x || '')`, `(x ?? '')`. Matching is defined as
/// case-insensitive on both ends, so all of this is already implied and none of
/// it changes what the filter means.
pub(in crate::lower) fn strip_text_normalizers<'e>(expr: &'e Expression<'e>) -> &'e Expression<'e> {
    let mut cur = expr.without_parentheses();
    loop {
        if let Some(call) = as_call_expression(cur) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if call.arguments.is_empty()
                    && matches!(method, "toLowerCase" | "toUpperCase" | "trim" | "toString")
                {
                    cur = mem.object().without_parentheses();
                    continue;
                }
            }
            return cur;
        }
        match cur {
            Expression::LogicalExpression(log)
                if matches!(log.operator, LogicalOperator::Or | LogicalOperator::Coalesce)
                    && is_empty_string_literal(&log.right) =>
            {
                cur = log.left.without_parentheses();
            }
            _ => return cur,
        }
    }
}

pub(in crate::lower) fn flatten_or_terms<'e>(
    expr: &'e Expression<'e>,
    out: &mut Vec<&'e Expression<'e>>,
) {
    match expr.without_parentheses() {
        Expression::LogicalExpression(log) if log.operator == LogicalOperator::Or => {
            flatten_or_terms(&log.left, out);
            flatten_or_terms(&log.right, out);
        }
        other => out.push(other),
    }
}

/// The name the query is read from: a bare identifier, or a `state.x` /
/// `props.x` access. Anything else is not a state read and so cannot become a
/// `FilterInfo.query_state_key`.
pub(in crate::lower) fn resolve_query_binding<'e>(expr: &'e Expression<'e>) -> Option<String> {
    let stripped = strip_text_normalizers(expr);
    if let Expression::Identifier(id) = stripped {
        return Some(id.name.to_string());
    }
    match as_static_member(stripped) {
        Some((Expression::Identifier(obj), prop)) if obj.name == "state" || obj.name == "props" => {
            Some(prop.to_string())
        }
        _ => None,
    }
}

/// The item field a comparison reads, given the predicate's parameter name or
/// destructured/local field bindings.
pub(in crate::lower) fn resolve_item_field<'e>(
    expr: &'e Expression<'e>,
    item_var: Option<&str>,
    field_bindings: &HashMap<&'e str, String>,
) -> Option<String> {
    let stripped = strip_text_normalizers(expr);
    if let Expression::Identifier(id) = stripped {
        if let Some(field) = field_bindings.get(id.name.as_str()) {
            return Some(field.clone());
        }
    }
    match as_static_member(stripped) {
        Some((Expression::Identifier(obj), prop)) => {
            if Some(obj.name.as_str()) == item_var {
                Some(prop.to_string())
            } else if let Some(prefix) = field_bindings.get(obj.name.as_str()) {
                Some(format!("{prefix}.{prop}"))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn collect_filter_pattern_fields<'e>(
    pat: &'e BindingPattern<'e>,
    prefix: Option<&str>,
    out: &mut HashMap<&'e str, String>,
) {
    match pat {
        BindingPattern::ObjectPattern(obj_pat) => {
            for prop in &obj_pat.properties {
                let Some(key) = prop.key.static_name() else {
                    continue;
                };
                let path = match prefix {
                    Some(p) => format!("{p}.{key}"),
                    None => key.to_string(),
                };
                match &prop.value {
                    BindingPattern::BindingIdentifier(id) => {
                        out.insert(id.name.as_str(), path);
                    }
                    BindingPattern::AssignmentPattern(assign) => {
                        if let BindingPattern::BindingIdentifier(id) = &assign.left {
                            out.insert(id.name.as_str(), path);
                        }
                    }
                    nested => collect_filter_pattern_fields(nested, Some(&path), out),
                }
            }
        }
        _ => {}
    }
}

fn extract_filter_body_and_bindings<'e>(
    p0: &'e BindingPattern<'e>,
    expr_body: Option<&'e Expression<'e>>,
    stmts: &'e [Statement<'e>],
) -> Option<(Option<String>, HashMap<&'e str, String>, &'e Expression<'e>)> {
    let mut field_bindings: HashMap<&'e str, String> = HashMap::new();
    let item_var = match p0 {
        BindingPattern::BindingIdentifier(id) => Some(id.name.to_string()),
        BindingPattern::ObjectPattern(_) => {
            collect_filter_pattern_fields(p0, None, &mut field_bindings);
            None
        }
        _ => return None,
    };
    if let Some(body) = expr_body {
        return Some((item_var, field_bindings, body));
    }
    for stmt in stmts {
        match stmt {
            Statement::VariableDeclaration(var_decl)
                if var_decl.kind == VariableDeclarationKind::Const =>
            {
                for decl in &var_decl.declarations {
                    let init = decl.init.as_ref()?.without_parentheses();
                    match &decl.id {
                        BindingPattern::BindingIdentifier(id) => {
                            if let Some(field) =
                                resolve_item_field(init, item_var.as_deref(), &field_bindings)
                            {
                                field_bindings.insert(id.name.as_str(), field);
                            }
                        }
                        BindingPattern::ObjectPattern(_) => {
                            if let Expression::Identifier(init_id) = init {
                                if Some(init_id.name.as_str()) == item_var.as_deref() {
                                    collect_filter_pattern_fields(
                                        &decl.id,
                                        None,
                                        &mut field_bindings,
                                    );
                                } else if let Some(prefix) =
                                    field_bindings.get(init_id.name.as_str()).cloned()
                                {
                                    collect_filter_pattern_fields(
                                        &decl.id,
                                        Some(&prefix),
                                        &mut field_bindings,
                                    );
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Statement::ReturnStatement(ret) => {
                return Some((item_var, field_bindings, ret.argument.as_ref()?));
            }
            _ => return None,
        }
    }
    None
}

pub(in crate::lower) fn set_query_binding_once(slot: &mut Option<String>, value: String) -> bool {
    match slot {
        Some(existing) => *existing == value,
        None => {
            *slot = Some(value);
            true
        }
    }
}

/// A `.filter(...)` predicate reduced to the fields `FilterInfo` can hold.
pub(in crate::lower) struct ParsedFilter {
    query_binding: String,
    match_fields: Vec<String>,
    match_mode: FilterMatchMode,
}

/// How a repeater's collection filter is lowered.
pub(in crate::lower) enum RepeaterFilterSpec {
    /// A single unconditional text-search filter that fits into `RepeaterInfo.filter`
    /// (`FilterInfo`).
    Query {
        query_key: String,
        fields: Vec<String>,
        match_mode: FilterMatchMode,
        max_results: Option<i32>,
    },
    /// A general per-item boolean CEL expression guarded on the repeater's template child(ren)
    /// via `conditional_render`.
    Predicate { pred: ProtoExpr, used_index: bool },
}

/// Reduces a predicate to a query key and the fields it matches against.
///
/// The shape recognised is an `||` chain of case-insensitive substring/prefix/exact tests
/// against one query value, optionally preceded by a `!query` guard. That guard
/// is accepted and then discarded: an absent query already matches everything,
/// so the guard restates the default rather than adding to it.
///
/// Returning `None` means the predicate says something the protocol cannot
/// carry. The caller reports that rather than dropping it quietly.
pub(in crate::lower) fn parse_filter_predicate<'e>(
    pred: &'e Expression<'e>,
) -> Option<ParsedFilter> {
    let (item_var, field_bindings, body) = match pred.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => {
            let p0 = &arrow.params.items.first()?.pattern;
            extract_filter_body_and_bindings(
                p0,
                arrow.body.as_expression(),
                arrow_statements(arrow),
            )?
        }
        Expression::FunctionExpression(func) => {
            let p0 = &func.params.items.first()?.pattern;
            extract_filter_body_and_bindings(p0, None, &func.body.as_ref()?.statements)?
        }
        _ => return None,
    };

    let mut terms: Vec<&Expression> = Vec::new();
    flatten_or_terms(body, &mut terms);

    let mut query_binding: Option<String> = None;
    let mut match_fields: Vec<String> = Vec::new();
    let mut match_mode: FilterMatchMode = FilterMatchMode::Substring;

    for term in terms {
        if let Expression::UnaryExpression(un) = term {
            if un.operator != oxc_syntax::operator::UnaryOperator::LogicalNot {
                return None;
            }
            let ident = resolve_query_binding(&un.argument)?;
            if !set_query_binding_once(&mut query_binding, ident) {
                return None;
            }
            continue;
        }

        if let Expression::BinaryExpression(bin) = term {
            if matches!(
                bin.operator,
                oxc_syntax::operator::BinaryOperator::StrictEquality
                    | oxc_syntax::operator::BinaryOperator::Equality
            ) {
                let (field, ident) = if let (Some(f), Some(q)) = (
                    resolve_item_field(&bin.left, item_var.as_deref(), &field_bindings),
                    resolve_query_binding(&bin.right),
                ) {
                    (f, q)
                } else if let (Some(f), Some(q)) = (
                    resolve_item_field(&bin.right, item_var.as_deref(), &field_bindings),
                    resolve_query_binding(&bin.left),
                ) {
                    (f, q)
                } else {
                    return None;
                };
                if !set_query_binding_once(&mut query_binding, ident) {
                    return None;
                }
                if !match_fields.iter().any(|f| f == &field) {
                    match_fields.push(field);
                }
                match_mode = FilterMatchMode::Exact;
                continue;
            }
        }

        let call = as_call_expression(term)?;
        let mem = call.callee.as_member_expression()?;
        let method = mem.static_property_name()?;
        let mode = match method {
            "includes" => FilterMatchMode::Substring,
            "startsWith" => FilterMatchMode::Prefix,
            _ => return None,
        };
        if call.arguments.len() != 1 {
            return None;
        }
        let needle = call.arguments.first()?.as_expression()?;
        let field = resolve_item_field(mem.object(), item_var.as_deref(), &field_bindings)?;
        let ident = resolve_query_binding(needle)?;
        if !set_query_binding_once(&mut query_binding, ident) {
            return None;
        }
        if !match_fields.iter().any(|f| f == &field) {
            match_fields.push(field);
        }
        match_mode = mode;
    }

    if match_fields.is_empty() {
        return None;
    }
    Some(ParsedFilter { query_binding: query_binding?, match_fields, match_mode })
}

impl<'a> Lowerer<'a> {
    /// The predicate of the `.filter(...)` in a repeater's collection
    /// expression, with the view it was written in -- the caller's, for a
    /// collection passed as a prop -- where its query name resolves.
    pub(in crate::lower) fn find_filter_predicate_scoped(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<(&'a Expression<'a>, View)> {
        self.find_filter_predicate_scoped_in(expr, self.scope.view)
    }

    fn find_filter_predicate_scoped_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<(&'a Expression<'a>, View)> {
        let unwrapped = expr.without_parentheses();
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                return self.find_filter_predicate_scoped_in(bound_expr, view);
            }
        }
        if let Some(call) = as_call_expression(unwrapped) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if method == "filter" {
                    if self.has_any_filter_in(mem.object(), view) {
                        return None;
                    }
                    let pred = call.arguments.first().and_then(|a| a.as_expression())?;
                    if let Expression::Identifier(ident) = pred.without_parentheses() {
                        if let Some(Bound {
                            value: BoundValue::Expression(bound_pred),
                            view: bound_view,
                        }) = self.bound_in(ident.name.as_str(), view)
                        {
                            return Some((bound_pred, bound_view));
                        }
                    }
                    return Some((pred, view));
                }
                if matches!(method, "map" | "slice" | "sort" | "concat" | "reverse") {
                    return self.find_filter_predicate_scoped_in(mem.object(), view);
                }
            }
            return None;
        }
        match unwrapped {
            Expression::LogicalExpression(log) => self
                .find_filter_predicate_scoped_in(&log.left, view)
                .or_else(|| self.find_filter_predicate_scoped_in(&log.right, view)),
            _ => None,
        }
    }

    fn has_any_filter_in(&self, expr: &'a Expression<'a>, view: View) -> bool {
        let unwrapped = expr.get_inner_expression();
        if let Some(inner) = super::single_spread_copy(unwrapped) {
            return self.has_any_filter_in(inner, view);
        }
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                return self.has_any_filter_in(bound_expr, bound_view);
            }
            return false;
        }
        if let Some(call) = as_call_expression(unwrapped) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if method == "filter" {
                    return true;
                }
                if matches!(method, "map" | "slice" | "sort" | "concat" | "reverse") {
                    return self.has_any_filter_in(mem.object(), view);
                }
            }
            return false;
        }
        match unwrapped {
            Expression::LogicalExpression(log) => {
                self.has_any_filter_in(&log.left, view) || self.has_any_filter_in(&log.right, view)
            }
            Expression::ConditionalExpression(cond) => {
                self.has_any_filter_in(&cond.consequent, view)
                    || self.has_any_filter_in(&cond.alternate, view)
            }
            _ => false,
        }
    }

    fn is_empty_array_in(&self, expr: &'a Expression<'a>, view: View) -> bool {
        match expr.get_inner_expression() {
            Expression::ArrayExpression(arr) => arr.elements.is_empty(),
            Expression::Identifier(ident) => {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                    self.bound_in(ident.name.as_str(), view)
                {
                    self.is_empty_array_in(bound_expr, bound_view)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn has_mismatched_conditional_roots_in(&self, expr: &'a Expression<'a>, view: View) -> bool {
        let unwrapped = expr.get_inner_expression();
        if let Some(inner) = super::single_spread_copy(unwrapped) {
            return self.has_mismatched_conditional_roots_in(inner, view);
        }
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                return self.has_mismatched_conditional_roots_in(bound_expr, bound_view);
            }
            return false;
        }
        if let Some(call) = as_call_expression(unwrapped) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if matches!(method, "filter" | "map" | "slice" | "sort" | "concat" | "reverse") {
                    return self.has_mismatched_conditional_roots_in(mem.object(), view);
                }
            }
            return false;
        }
        match unwrapped {
            Expression::LogicalExpression(log) => {
                self.has_mismatched_conditional_roots_in(&log.left, view)
                    || self.has_mismatched_conditional_roots_in(&log.right, view)
            }
            Expression::ConditionalExpression(cond) => {
                if self.has_mismatched_conditional_roots_in(&cond.consequent, view)
                    || self.has_mismatched_conditional_roots_in(&cond.alternate, view)
                {
                    return true;
                }
                if !self.has_any_filter_in(&cond.consequent, view)
                    && !self.has_any_filter_in(&cond.alternate, view)
                {
                    return false;
                }
                let cons_empty = self.is_empty_array_in(&cond.consequent, view);
                let alt_empty = self.is_empty_array_in(&cond.alternate, view);
                if cons_empty && alt_empty {
                    return true;
                }
                if !cons_empty && !alt_empty {
                    let cons_root = self.resolve_collection_root_expr_in(&cond.consequent, view);
                    let alt_root = self.resolve_collection_root_expr_in(&cond.alternate, view);
                    if cons_root.is_empty() || alt_root.is_empty() || cons_root != alt_root {
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// Whether `collection_expr` lowers to a `RepeaterFilterSpec::Query`
    /// whose `FilterInfo.max_results` carries `.slice(0, positive_literal)`.
    pub(in crate::lower) fn is_query_filter_for_slice(
        &self,
        collection_expr: &'a Expression<'a>,
    ) -> bool {
        self.has_any_filter_in(collection_expr, self.scope.view)
            && !self.has_mismatched_conditional_roots_in(collection_expr, self.scope.view)
            && self
                .find_filter_predicate_scoped(collection_expr)
                .is_some_and(|(pred, _)| parse_filter_predicate(pred).is_some())
    }

    pub(in crate::lower) fn find_filter_max_results_scoped(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<i32> {
        self.find_filter_max_results_scoped_in(expr, self.scope.view)
    }

    fn find_filter_max_results_scoped_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<i32> {
        let unwrapped = expr.without_parentheses();
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                return self.find_filter_max_results_scoped_in(bound_expr, view);
            }
        }
        if let Some(call) = as_call_expression(unwrapped) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if method == "slice" && call.arguments.len() == 2 {
                    let arg0 = call.arguments.get(0)?.as_expression()?.without_parentheses();
                    let arg1 = call.arguments.get(1)?.as_expression()?.without_parentheses();
                    if let (Expression::NumericLiteral(n0), Expression::NumericLiteral(n1)) =
                        (arg0, arg1)
                    {
                        if (n0.value as i64) == 0 && (n1.value as i64) > 0 {
                            return Some(n1.value as i32);
                        }
                    }
                }
                if matches!(method, "map" | "slice" | "filter" | "sort" | "concat" | "reverse") {
                    return self.find_filter_max_results_scoped_in(mem.object(), view);
                }
            }
            return None;
        }
        match unwrapped {
            Expression::LogicalExpression(log) => self
                .find_filter_max_results_scoped_in(&log.left, view)
                .or_else(|| self.find_filter_max_results_scoped_in(&log.right, view)),
            _ => None,
        }
    }

    /// Turns a `.filter(...)` on a repeater's collection into a typed
    /// `FilterInfo` or per-item `conditional_render` CEL predicate, or reports
    /// why it could not.
    ///
    /// A filter that is neither carried nor reported is the worst of the three
    /// outcomes -- the list quietly renders unfiltered on every client -- so
    /// every shape this cannot carry is reported.
    pub(in crate::lower) fn resolve_repeater_filter(
        &mut self,
        collection_expr: &'a Expression<'a>,
        span_start: u32,
        iter_var: &str,
        index_var: &str,
    ) -> Option<RepeaterFilterSpec> {
        if !self.has_any_filter_in(collection_expr, self.scope.view) {
            return None;
        }
        if !self.has_mismatched_conditional_roots_in(collection_expr, self.scope.view) {
            if let Some((pred, view)) = self.find_filter_predicate_scoped(collection_expr) {
                if let Some(parsed) = parse_filter_predicate(pred) {
                    // A `useState` binding is its own state key; the other hooks carry a
                    // prefix, which is what the binding's key holds. The query name
                    // resolves where the predicate was written.
                    let key = match self.binding_named_within(&parsed.query_binding, view.body) {
                        Some((_, Binding::StateValue { key })) => key.clone(),
                        _ => parsed.query_binding,
                    };
                    let max_results = self.find_filter_max_results_scoped(collection_expr);
                    return Some(RepeaterFilterSpec::Query {
                        query_key: key,
                        fields: parsed.match_fields,
                        match_mode: parsed.match_mode,
                        max_results,
                    });
                }
            }

            match self.lower_collection_filter_cel_in(
                collection_expr,
                self.scope.view,
                iter_var,
                index_var,
            ) {
                Ok(Some((pred, used_index))) => {
                    return Some(RepeaterFilterSpec::Predicate { pred, used_index });
                }
                Ok(None) => return None,
                Err(_) => {}
            }
        }

        let span = self.resolve_source_span(span_start as usize, 0);
        let file_path_str = self.walk.file_path.display().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::ListFilterNotCarried,
            "This `.filter(...)` is not applied. The list renders with every item.",
            &*file_path_str,
        )
        .with_explanation(
            "List filters compile to a query state key and a list of item fields to match against, or a pure CEL boolean predicate on each item; arbitrary imperative filter predicates cannot run natively on mobile clients.",
        )
        .with_suggested_fix(
            "Write a pure boolean expression on the item (e.g. `.filter((item) => !item.completed)`), or compare one query value against item fields with `includes`, joined by \
             `||`: .filter((item) => item.title.toLowerCase().includes(query.toLowerCase()) \
             || item.source.toLowerCase().includes(query.toLowerCase())). To narrow a \
             list any other way, do it where the data is produced.",
        );
        self.sink.push(diag.with_span(span));
        None
    }

    /// Walks `expr` (following local `const` bindings, `.filter(...)` chains,
    /// and conditional branches) and synthesizes a per-item CEL boolean
    /// condition in terms of `iter_var` / `index_var`.
    ///
    /// Returns:
    /// - `Ok(None)` when `expr` contains no `.filter(...)` calls.
    /// - `Ok(Some((cel, used_index)))` when all `.filter(...)` predicates and branch conditions
    ///   lower cleanly to CEL.
    /// - `Err(span)` when a `.filter(...)` is present but cannot be lowered to CEL.
    fn lower_collection_filter_cel_in(
        &mut self,
        expr: &'a Expression<'a>,
        view: View,
        iter_var: &str,
        index_var: &str,
    ) -> Result<Option<(ProtoExpr, bool)>, Span> {
        let unwrapped = expr.get_inner_expression();
        if let Some(inner) = super::single_spread_copy(unwrapped) {
            return self.lower_collection_filter_cel_in(inner, view, iter_var, index_var);
        }
        if let Expression::Identifier(ident) = unwrapped {
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view: bound_view }) =
                self.bound_in(ident.name.as_str(), view)
            {
                return self
                    .lower_collection_filter_cel_in(bound_expr, bound_view, iter_var, index_var);
            }
            return Ok(None);
        }
        if let Some(call) = as_call_expression(unwrapped) {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if method == "filter" {
                    let base = self.lower_collection_filter_cel_in(
                        mem.object(),
                        view,
                        iter_var,
                        index_var,
                    )?;
                    let Some(pred) = call.arguments.first().and_then(|a| a.as_expression()) else {
                        return Err(call.span);
                    };
                    let (pred_cel, pred_used_index) = self.lower_filter_predicate_cel_in(
                        pred,
                        Some(mem.object()),
                        view,
                        iter_var,
                        index_var,
                    )?;
                    return Ok(Some(match base {
                        Some((base_cel, base_used_index)) => (
                            cel_binary("_&&_", base_cel, pred_cel),
                            base_used_index || pred_used_index,
                        ),
                        None => (pred_cel, pred_used_index),
                    }));
                }
                if matches!(method, "map" | "slice" | "sort" | "concat" | "reverse") {
                    return self.lower_collection_filter_cel_in(
                        mem.object(),
                        view,
                        iter_var,
                        index_var,
                    );
                }
            }
            return Ok(None);
        }
        match unwrapped {
            Expression::LogicalExpression(log) => {
                if let Some(left) =
                    self.lower_collection_filter_cel_in(&log.left, view, iter_var, index_var)?
                {
                    return Ok(Some(left));
                }
                self.lower_collection_filter_cel_in(&log.right, view, iter_var, index_var)
            }
            Expression::ConditionalExpression(cond) => {
                let cons = self.lower_collection_filter_cel_in(
                    &cond.consequent,
                    view,
                    iter_var,
                    index_var,
                )?;
                let alt = self.lower_collection_filter_cel_in(
                    &cond.alternate,
                    view,
                    iter_var,
                    index_var,
                )?;
                let cons_empty = self.is_empty_array_in(&cond.consequent, view);
                let alt_empty = self.is_empty_array_in(&cond.alternate, view);
                if cons.is_none() && alt.is_none() && !cons_empty && !alt_empty {
                    return Ok(None);
                }
                let test_cel =
                    self.try_to_proto_cel_in(&cond.test, view).map_err(|_| cond.test.span())?;
                let bool_const = |val: bool| {
                    let mut e = ProtoExpr::new();
                    e.const_expr_mut().set_bool_value(val);
                    e
                };
                let (cons_cel, cons_idx) = cons.unwrap_or_else(|| (bool_const(!cons_empty), false));
                let (alt_cel, alt_idx) = alt.unwrap_or_else(|| (bool_const(!alt_empty), false));
                Ok(Some((cel_ternary(test_cel, cons_cel, alt_cel), cons_idx || alt_idx)))
            }
            _ => Ok(None),
        }
    }

    fn lower_filter_predicate_cel_in(
        &mut self,
        pred: &'a Expression<'a>,
        collection_expr: Option<&'a Expression<'a>>,
        pred_view: View,
        iter_var: &str,
        index_var: &str,
    ) -> Result<(ProtoExpr, bool), Span> {
        let effective_iter = if iter_var.is_empty() { "item" } else { iter_var };
        let effective_index = if index_var.is_empty() { "_index" } else { index_var };
        let array_path = collection_expr
            .map(|e| self.resolve_collection_root_expr_in(e, pred_view))
            .unwrap_or_default();

        let mut pred = pred.get_inner_expression();
        let mut pred_view = pred_view;
        if let Expression::Identifier(ident) = pred {
            if let Some(Bound { value: BoundValue::Expression(bound_pred), view: bound_view }) =
                self.bound_in(ident.name.as_str(), pred_view)
            {
                pred = bound_pred.get_inner_expression();
                pred_view = bound_view;
            } else if let Some(resolved) =
                crate::expr::lower::Resolve::helper(self, ident.name.as_str(), pred_view.body)
            {
                if resolved.def.params.items.len() > 2 || resolved.def.params.rest.is_some() {
                    return Err(ident.span);
                }
                let used_index = resolved.def.params.items.len() >= 2;
                let call_src = if used_index {
                    format!("{}({}, {})", ident.name, effective_iter, effective_index)
                } else {
                    format!("{}({})", ident.name, effective_iter)
                };
                let Some(call_expr) = self.parse_inline_ts_expr(&call_src) else {
                    return Err(ident.span);
                };
                let cel = self
                    .within_view(pred_view, |this| {
                        let mut repeater_locals: HashMap<&'a str, FrameBinding<'a>> =
                            HashMap::new();
                        repeater_locals.insert(
                            this.allocator.alloc_str(effective_iter),
                            FrameBinding::own(BoundValue::Local),
                        );
                        if used_index {
                            repeater_locals.insert(
                                this.allocator.alloc_str(effective_index),
                                FrameBinding::own(BoundValue::Local),
                            );
                        }
                        this.push_body_frame(repeater_locals);
                        this.walk.repeater_items.push(RepeaterItemScope {
                            item_var: effective_iter.to_string(),
                            index_var: if used_index {
                                effective_index.to_string()
                            } else {
                                String::new()
                            },
                            items_state_key: array_path.clone(),
                        });
                        let res = this.try_to_proto_cel(call_expr);
                        this.walk.repeater_items.pop();
                        this.pop_frame();
                        res
                    })
                    .map_err(|_| ident.span)?;
                return Ok((cel, used_index));
            }
        }

        let (params, expr_body, stmts, span) = match pred {
            Expression::ArrowFunctionExpression(arrow) => {
                (&arrow.params, arrow.body.as_expression(), arrow_statements(arrow), arrow.span)
            }
            Expression::FunctionExpression(func) => {
                let Some(body) = &func.body else {
                    return Err(func.span);
                };
                (&func.params, None, body.statements.as_slice(), func.span)
            }
            _ => return Err(pred.span()),
        };

        let mut param_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        if let Some(p0) = params.items.first() {
            match &p0.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    if let Some(iter_expr) = self.parse_inline_ts_expr(effective_iter) {
                        param_locals.insert(
                            id.name.as_str(),
                            FrameBinding::own(BoundValue::Expression(iter_expr)),
                        );
                    }
                }
                pat => {
                    self.bind_repeater_pattern(pat, effective_iter, &mut param_locals);
                }
            }
        }

        let mut used_index = false;
        if let Some(p1) = params.items.get(1) {
            used_index = true;
            match &p1.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    if let Some(idx_expr) = self.parse_inline_ts_expr(effective_index) {
                        param_locals.insert(
                            id.name.as_str(),
                            FrameBinding::own(BoundValue::Expression(idx_expr)),
                        );
                    }
                }
                pat => {
                    self.bind_repeater_pattern(pat, effective_index, &mut param_locals);
                }
            }
        }

        if let Some(p2) = params.items.get(2) {
            if let Some(arr_expr) = collection_expr {
                match &p2.pattern {
                    BindingPattern::BindingIdentifier(id) => {
                        param_locals.insert(
                            id.name.as_str(),
                            FrameBinding {
                                value: BoundValue::Expression(arr_expr),
                                view: Some(pred_view),
                            },
                        );
                    }
                    pat => {
                        let base_val = BoundValue::Expression(arr_expr);
                        for b in collect_pattern_bindings(pat) {
                            let fb = if !b.is_rest {
                                self.within_view(pred_view, |this| {
                                    this.project_bound_value(&base_val, &b.path)
                                        .map(|value| FrameBinding { value, view: Some(pred_view) })
                                })
                                .or_else(|| {
                                    b.default.map(|d| FrameBinding {
                                        value: self.bound_value_of(d),
                                        view: Some(pred_view),
                                    })
                                })
                                .unwrap_or_else(|| FrameBinding::own(BoundValue::Local))
                            } else {
                                FrameBinding::own(BoundValue::Local)
                            };
                            param_locals.insert(b.name, fb);
                        }
                    }
                }
            }
        }

        if params.items.len() > 3 || params.rest.is_some() {
            return Err(span);
        }

        let mut body_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        let simple_ret: Result<&'a Expression<'a>, Span> = if let Some(expr) = expr_body {
            Ok(expr)
        } else {
            (|| {
                let mut let_symbols: HashMap<&'a str, Option<SymbolId>> = HashMap::new();
                let mut ret_expr: Option<&'a Expression<'a>> = None;
                for stmt in stmts {
                    match stmt {
                        Statement::VariableDeclaration(var_decl)
                            if var_decl.kind == VariableDeclarationKind::Const
                                && var_decl.declarations.iter().all(|d| d.init.is_some()) =>
                        {
                            for decl in &var_decl.declarations {
                                let Some(init) = &decl.init else { continue };
                                let subst_init = self.substitute_let_locals_in_expr(
                                    init,
                                    &body_locals,
                                    &let_symbols,
                                );
                                match &decl.id {
                                    BindingPattern::BindingIdentifier(id) => {
                                        self.classify(id.symbol_id.get(), Binding::BodyConst);
                                        body_locals.insert(
                                            id.name.as_str(),
                                            FrameBinding::own(BoundValue::Expression(subst_init)),
                                        );
                                    }
                                    pat => {
                                        self.bind_destructured_locals(
                                            pat,
                                            subst_init,
                                            &mut body_locals,
                                        );
                                    }
                                }
                            }
                        }
                        Statement::VariableDeclaration(var_decl)
                            if matches!(
                                var_decl.kind,
                                VariableDeclarationKind::Let | VariableDeclarationKind::Var
                            ) =>
                        {
                            for decl in &var_decl.declarations {
                                self.bind_local_let_declarator(
                                    decl,
                                    stmt,
                                    None,
                                    &mut body_locals,
                                    &mut let_symbols,
                                );
                            }
                        }
                        Statement::ExpressionStatement(expr_stmt) => {
                            if !self.try_apply_let_assignment_expr(
                                &expr_stmt.expression,
                                &mut body_locals,
                                &let_symbols,
                            ) {
                                return Err(stmt.span());
                            }
                        }
                        Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                            if !self.try_apply_let_branch_stmt(stmt, &mut body_locals, &let_symbols)
                            {
                                return Err(stmt.span());
                            }
                        }
                        Statement::ReturnStatement(ret) => {
                            ret_expr = ret.argument.as_ref();
                            break;
                        }
                        Statement::EmptyStatement(_)
                        | Statement::TSTypeAliasDeclaration(_)
                        | Statement::TSInterfaceDeclaration(_) => {}
                        _ => return Err(stmt.span()),
                    }
                }
                ret_expr.ok_or(span)
            })()
        };

        let cel = match simple_ret {
            Ok(body_expr) => self
                .within_view(pred_view, |this| {
                    let mut repeater_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
                    repeater_locals.insert(
                        this.allocator.alloc_str(effective_iter),
                        FrameBinding::own(BoundValue::Local),
                    );
                    if used_index {
                        repeater_locals.insert(
                            this.allocator.alloc_str(effective_index),
                            FrameBinding::own(BoundValue::Local),
                        );
                    }
                    this.push_body_frame(repeater_locals);
                    let repeater_view = this.scope.view;
                    this.scope.view = pred_view;
                    for binding in param_locals.values_mut() {
                        if binding.view.is_none() {
                            binding.view = Some(repeater_view);
                        }
                    }
                    this.push_body_frame(param_locals);
                    this.push_body_frame(body_locals);
                    this.walk.repeater_items.push(RepeaterItemScope {
                        item_var: effective_iter.to_string(),
                        index_var: if used_index {
                            effective_index.to_string()
                        } else {
                            String::new()
                        },
                        items_state_key: array_path.clone(),
                    });
                    let res = this.try_to_proto_cel(body_expr);
                    this.walk.repeater_items.pop();
                    this.pop_frame();
                    this.pop_frame();
                    this.pop_frame();
                    res
                })
                .map_err(|_| body_expr.span())?,
            Err(fallback_span) => self.within_view(pred_view, |this| {
                let mut repeater_locals: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
                repeater_locals.insert(
                    this.allocator.alloc_str(effective_iter),
                    FrameBinding::own(BoundValue::Local),
                );
                if used_index {
                    repeater_locals.insert(
                        this.allocator.alloc_str(effective_index),
                        FrameBinding::own(BoundValue::Local),
                    );
                }
                this.push_body_frame(repeater_locals);
                let repeater_view = this.scope.view;
                this.scope.view = pred_view;
                for binding in param_locals.values_mut() {
                    if binding.view.is_none() {
                        binding.view = Some(repeater_view);
                    }
                }
                this.push_body_frame(param_locals);
                this.walk.repeater_items.push(RepeaterItemScope {
                    item_var: effective_iter.to_string(),
                    index_var: if used_index { effective_index.to_string() } else { String::new() },
                    items_state_key: array_path.clone(),
                });
                let res =
                    this.try_lower_callback_block("filter", stmts, span).map_err(|err| match err {
                        crate::expr::lower::LowerError::Unsupported { span: s, .. } => {
                            if s == span {
                                fallback_span
                            } else {
                                s
                            }
                        }
                        crate::expr::lower::LowerError::Budget => fallback_span,
                    });
                this.walk.repeater_items.pop();
                this.pop_frame();
                this.pop_frame();
                res
            })?,
        };

        Ok((cel, used_index))
    }
}
