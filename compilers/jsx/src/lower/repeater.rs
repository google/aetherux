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

//! Repeaters: a `.map` call in render position and the collection it walks --
//! the collection root, the `filter` predicate and `slice` bound the compiler
//! can turn into a query (`resolve_repeater_filter`, `parse_filter_predicate`)
//! and the bound-text lowering of any other call (plan item 1.16). Moved
//! verbatim from `lower.rs` (Stage 2.1) into a child module, so
//! `use super::*` sees every private field and helper; the only edits were
//! `pub(super)` on the moved declarations.
//!
//! The filter, unrolling and render-callback halves live in the
//! `filter`, `unroll` and `callback` child modules; build-time constant
//! evaluation lives in `lower/static_eval.rs`.

use super::*;

mod callback;
mod filter;
mod unroll;

pub(super) use callback::*;
pub(super) use filter::*;

/// A call expression, whether or not it is reached through an optional chain.
pub(super) fn as_call_expression<'e>(expr: &'e Expression<'e>) -> Option<&'e CallExpression<'e>> {
    match expr.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Some(call),
            _ => None,
        },
        _ => None,
    }
}

/// A dotted property access, whether or not it is reached through an optional
/// chain. Returns the object and the property name.
pub(super) fn as_static_member<'e>(
    expr: &'e Expression<'e>,
) -> Option<(&'e Expression<'e>, &'e str)> {
    match expr.without_parentheses() {
        Expression::StaticMemberExpression(mem) => {
            Some((mem.object.without_parentheses(), mem.property.name.as_str()))
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => {
                Some((mem.object.without_parentheses(), mem.property.name.as_str()))
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn is_empty_string_literal<'e>(expr: &'e Expression<'e>) -> bool {
    matches!(expr.without_parentheses(), Expression::StringLiteral(s) if s.value.is_empty())
}

/// `xs` when `expr` is a copy of it, `[...xs]`: the same items in the same order.
pub(super) fn single_spread_copy<'e>(expr: &'e Expression<'e>) -> Option<&'e Expression<'e>> {
    let Expression::ArrayExpression(arr) = expr.without_parentheses() else { return None };
    match arr.elements.as_slice() {
        [ArrayExpressionElement::SpreadElement(spread)] => Some(&spread.argument),
        _ => None,
    }
}

pub(super) fn resolve_collection_root_oxc_expr<'e>(expr: &'e Expression<'e>) -> String {
    let unwrapped = expr.without_parentheses();
    if let Some(inner) = single_spread_copy(unwrapped) {
        return resolve_collection_root_oxc_expr(inner);
    }
    match unwrapped {
        Expression::Identifier(ident) => ident.name.to_string(),
        Expression::StaticMemberExpression(mem) => {
            let prop = mem.property.name.as_str();
            match mem.object.without_parentheses() {
                Expression::Identifier(id) if id.name == "props" || id.name == "state" => {
                    prop.to_string()
                }
                obj_expr => {
                    let parent = resolve_collection_root_oxc_expr(obj_expr);
                    if parent.is_empty() {
                        prop.to_string()
                    } else {
                        format!("{}.{}", parent, prop)
                    }
                }
            }
        }
        Expression::CallExpression(call) => {
            if let Some(mem) = call.callee.as_member_expression() {
                let method = mem.static_property_name().unwrap_or("");
                if matches!(method, "filter" | "slice" | "sort" | "concat" | "reverse") {
                    return resolve_collection_root_oxc_expr(mem.object());
                }
            }
            String::new()
        }
        Expression::LogicalExpression(logical) => {
            let left = resolve_collection_root_oxc_expr(&logical.left);
            if !left.is_empty() {
                left
            } else {
                resolve_collection_root_oxc_expr(&logical.right)
            }
        }
        Expression::ConditionalExpression(cond) => {
            let cons = resolve_collection_root_oxc_expr(&cond.consequent);
            if !cons.is_empty() {
                cons
            } else {
                resolve_collection_root_oxc_expr(&cond.alternate)
            }
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => {
                if let Some(mem) = call.callee.as_member_expression() {
                    let method = mem.static_property_name().unwrap_or("");
                    if matches!(method, "filter" | "slice" | "sort" | "concat" | "reverse") {
                        return resolve_collection_root_oxc_expr(mem.object());
                    }
                }
                String::new()
            }
            ChainElement::StaticMemberExpression(mem) => {
                let prop = mem.property.name.as_str();
                match mem.object.without_parentheses() {
                    Expression::Identifier(id) if id.name == "props" || id.name == "state" => {
                        prop.to_string()
                    }
                    obj_expr => {
                        let parent = resolve_collection_root_oxc_expr(obj_expr);
                        if parent.is_empty() {
                            prop.to_string()
                        } else {
                            format!("{}.{}", parent, prop)
                        }
                    }
                }
            }
            _ => String::new(),
        },
        _ => String::new(),
    }
}

impl<'a> Lowerer<'a> {
    /// The store path a repeater's collection expression reads -- `items`,
    /// `data.rows` -- through the props and constants that name it.
    pub(super) fn resolve_collection_root_expr(&self, expr: &'a Expression<'a>) -> String {
        self.resolve_collection_root_expr_in(expr, self.scope.view)
    }

    /// [`Self::resolve_collection_root_expr`] for an expression written at
    /// `view`: a name followed out of a prop is read on at the call site.
    fn resolve_collection_root_expr_in(&self, expr: &'a Expression<'a>, view: View) -> String {
        let unwrapped = expr.without_parentheses();
        if let Some(inner) = single_spread_copy(unwrapped) {
            return self.resolve_collection_root_expr_in(inner, view);
        }
        match unwrapped {
            Expression::Identifier(ident) => {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                    self.bound_in(ident.name.as_str(), view)
                {
                    let resolved = self.resolve_collection_root_expr_in(bound_expr, view);
                    if !resolved.is_empty() {
                        return resolved;
                    }
                }
                if let Some((_, Binding::StateValue { key })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    return key.clone();
                }
                ident.name.to_string()
            }
            Expression::StaticMemberExpression(mem) => {
                let prop = mem.property.name.as_str();
                match mem.object.without_parentheses() {
                    Expression::Identifier(id) if id.name == "props" || id.name == "state" => {
                        prop.to_string()
                    }
                    obj_expr => {
                        let parent = self.resolve_collection_root_expr_in(obj_expr, view);
                        if parent.is_empty() {
                            prop.to_string()
                        } else {
                            format!("{}.{}", parent, prop)
                        }
                    }
                }
            }
            Expression::CallExpression(call) => {
                if let Some(mem) = call.callee.as_member_expression() {
                    let method = mem.static_property_name().unwrap_or("");
                    if matches!(method, "filter" | "slice" | "sort" | "concat" | "reverse") {
                        return self.resolve_collection_root_expr_in(mem.object(), view);
                    }
                }
                String::new()
            }
            Expression::LogicalExpression(logical) => {
                let left = self.resolve_collection_root_expr_in(&logical.left, view);
                if !left.is_empty() {
                    left
                } else {
                    self.resolve_collection_root_expr_in(&logical.right, view)
                }
            }
            Expression::ConditionalExpression(cond) => {
                let cons = self.resolve_collection_root_expr_in(&cond.consequent, view);
                if !cons.is_empty() {
                    cons
                } else {
                    self.resolve_collection_root_expr_in(&cond.alternate, view)
                }
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    if let Some(mem) = call.callee.as_member_expression() {
                        let method = mem.static_property_name().unwrap_or("");
                        if matches!(method, "filter" | "slice" | "sort" | "concat" | "reverse") {
                            return self.resolve_collection_root_expr_in(mem.object(), view);
                        }
                    }
                    String::new()
                }
                ChainElement::StaticMemberExpression(mem) => {
                    let prop = mem.property.name.as_str();
                    match mem.object.without_parentheses() {
                        Expression::Identifier(id) if id.name == "props" || id.name == "state" => {
                            prop.to_string()
                        }
                        obj_expr => {
                            let parent = self.resolve_collection_root_expr_in(obj_expr, view);
                            if parent.is_empty() {
                                prop.to_string()
                            } else {
                                format!("{}.{}", parent, prop)
                            }
                        }
                    }
                }
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    /// Whether the method chain of `expr` (through `.filter` / `.slice` / `.map`, parentheses,
    /// `[...xs]` copies and the local names it is built from) reorders or extends its collection:
    /// `.sort`, `.toSorted`, `.reverse`, `.toReversed`, `.concat`.
    fn chain_reorders_collection(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let unwrapped = expr.without_parentheses();
        if let Some(inner) = single_spread_copy(unwrapped) {
            return self.chain_reorders_collection(inner, view, depth + 1);
        }
        if let Expression::Identifier(ident) = unwrapped {
            return match self.bound_in(ident.name.as_str(), view) {
                Some(Bound { value: BoundValue::Expression(bound), view: bound_view }) => {
                    self.chain_reorders_collection(bound, bound_view, depth + 1)
                }
                _ => false,
            };
        }
        let call_opt = match unwrapped {
            Expression::CallExpression(call) => Some(&**call),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => Some(&**call),
                _ => None,
            },
            _ => None,
        };
        let Some(call) = call_opt else { return false };
        let Some(mem) = call.callee.as_member_expression() else { return false };
        match mem.static_property_name().unwrap_or("") {
            "sort" | "toSorted" | "reverse" | "toReversed" | "concat" => true,
            "filter" | "slice" | "map" => {
                self.chain_reorders_collection(mem.object(), view, depth + 1)
            }
            _ => false,
        }
    }

    fn strip_repeater_filter_chain(mut expr: &'a Expression<'a>) -> &'a Expression<'a> {
        loop {
            let unwrapped = expr.without_parentheses();
            let call_opt = match unwrapped {
                Expression::CallExpression(call) => Some(call),
                Expression::ChainExpression(chain) => match &chain.expression {
                    ChainElement::CallExpression(call) => Some(call),
                    _ => None,
                },
                _ => None,
            };
            if let Some(call) = call_opt {
                if let Some(mem) = call.callee.as_member_expression() {
                    let method = mem.static_property_name().unwrap_or("");
                    if matches!(method, "filter" | "slice" | "sort" | "concat" | "reverse") {
                        expr = mem.object();
                        continue;
                    }
                }
            }
            return unwrapped;
        }
    }

    fn collection_path_needs_cel_derivation(
        &self,
        array_expr: &'a Expression<'a>,
        array_path: &str,
    ) -> bool {
        if array_path.is_empty() {
            return true;
        }
        let base = Self::strip_repeater_filter_chain(array_expr);
        if let Some((obj_expr, _)) = as_static_member(base) {
            if !matches!(obj_expr, Expression::Identifier(id) if id.name == "props" || id.name == "state")
                && self.resolve_collection_root_expr(obj_expr).is_empty()
            {
                return true;
            }
        }
        let root_seg = array_path.split('.').next().unwrap_or("");
        if !root_seg.is_empty()
            && !root_seg.starts_with("__ae_")
            && matches!(
                self.binding_named_within(root_seg, self.scope.view.body),
                Some((_, Binding::BodyConst | Binding::ModuleValue { .. }))
            )
            && !self.state.initial.contains_key(root_seg)
            && !self.state.mount_defaults.contains_key(root_seg)
            && !self.state.repeater_scoped.contains_key(root_seg)
            && !self.state.entity_bindings.contains_key(array_path)
            && !self.state.derived_bindings.iter().any(|d| d.key == root_seg)
            && !self.walk.repeater_items.iter().any(|r| r.item_var == root_seg)
            && !self.screen.resources().iter().any(|r| r.id().to_str() == Ok(root_seg))
        {
            return true;
        }
        false
    }

    /// Lowers a call in render position under `parent`: `.map` over a
    /// collection is a repeater, its template beneath; any other call
    /// (`expr`, which is `call` or the chain around it) renders what it
    /// returns.
    pub(super) fn lower_call_expression(
        &mut self,
        parent: &mut Parent<'_, '_>,
        expr: &'a Expression<'a>,
        call: &'a CallExpression<'a>,
    ) -> Result<(), CompileError> {
        let member_opt = call.callee.as_member_expression();
        if let Some(mem) = member_opt {
            if mem.static_property_name() == Some("map") {
                let array_expr = mem.object().without_parentheses();
                if self.try_unroll_static_object_map(parent, array_expr, call)? {
                    return Ok(());
                }
                if self.try_unroll_static_array_map(parent, array_expr, call)? {
                    return Ok(());
                }
                // `items.slice().sort(cmp).map(...)`, `[...items].reverse().map(...)`,
                // `a.concat(b).map(...)`: a repeater binds a collection by its root, which would
                // render `items` unsorted (or without `b`). A constant list the compiler could not
                // unroll (`CONST.filter((x) => x.stops === stopsState)`) is in no state for a
                // repeater to read. Either collection is computed as a whole -- in CEL when it can
                // be, else in the script module -- and its filters with it. A constant list needs
                // an inline callback for that: the repeater's template is the callback's markup
                // (`ITEMS.map(Row)` stays refused rather than rendering nothing).
                let inline_callback =
                    call.arguments.first().and_then(|a| a.as_expression()).is_some_and(|a| {
                        matches!(
                            a.without_parentheses(),
                            Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                        )
                    });
                let static_root =
                    inline_callback && self.static_map_source_root(array_expr).is_some();
                let whole_key = if static_root
                    || self.chain_reorders_collection(array_expr, self.scope.view, 0)
                {
                    self.try_materialize_repeater_cel_collection(array_expr).or_else(|| {
                        self.derive_state_expression(None, array_expr, self.scope.view, true)
                    })
                } else {
                    None
                };
                if whole_key.is_none() {
                    self.refuse_static_map_left_to_repeater(array_expr, call);
                }
                let mut array_path = match &whole_key {
                    Some(key) => key.clone(),
                    None => self.resolve_collection_root_expr(array_expr),
                };
                if whole_key.is_none()
                    && self.collection_path_needs_cel_derivation(array_expr, &array_path)
                {
                    let base_coll = Self::strip_repeater_filter_chain(array_expr);
                    if let Some(derived_key) =
                        self.try_materialize_repeater_cel_collection(base_coll)
                    {
                        array_path = derived_key;
                    }
                }

                let mut iter_var = "item".to_string();
                // Only a callback that declares an index parameter binds one
                // (`items.map((item, i) => ...)`). An unused default index
                // makes renderers track every row's position, so the web
                // runtime rebinds every row after an insertion or removal.
                let mut index_var = String::new();
                let mut callback_expr: Option<RenderCallback<'a>> = None;

                if let Some(first_arg) = call.arguments.first().and_then(|a| a.as_expression()) {
                    match first_arg.without_parentheses() {
                        Expression::ArrowFunctionExpression(arrow) => {
                            if let Some(p0) = arrow.params.items.first() {
                                if let BindingPattern::BindingIdentifier(id) = &p0.pattern {
                                    iter_var = id.name.to_string();
                                } else {
                                    iter_var = "_item".to_string();
                                }
                            }
                            if let Some(p1) = arrow.params.items.get(1) {
                                if let BindingPattern::BindingIdentifier(id) = &p1.pattern {
                                    index_var = id.name.to_string();
                                }
                            }
                            callback_expr =
                                self.render_callback_value_for_item(arrow, &iter_var, array_expr);
                        }
                        // `items.map(function (item) { return … })`: the
                        // same template. (It used to be skipped, leaving an
                        // empty repeater and nothing said.)
                        Expression::FunctionExpression(func) => {
                            if let Some(p0) = func.params.items.first() {
                                if let BindingPattern::BindingIdentifier(id) = &p0.pattern {
                                    iter_var = id.name.to_string();
                                } else {
                                    iter_var = "_item".to_string();
                                }
                            }
                            if let Some(p1) = func.params.items.get(1) {
                                if let BindingPattern::BindingIdentifier(id) = &p1.pattern {
                                    index_var = id.name.to_string();
                                }
                            }
                            callback_expr =
                                self.render_callback_function_for_item(func, &iter_var, array_expr);
                        }
                        _ => {}
                    }
                }

                let filter = if whole_key.is_some() {
                    None
                } else {
                    self.resolve_repeater_filter(array_expr, call.span.start, &iter_var, &index_var)
                };
                if matches!(filter, Some(RepeaterFilterSpec::Predicate { used_index: true, .. }))
                    && index_var.is_empty()
                {
                    index_var = "_index".to_string();
                }

                return self.emit(parent, |cx, node| {
                    cx.walk.current_span = call.span;
                    cx.walk.current_tag_kind = crate::span_table::TAG_KIND_EACH;
                    cx.assign_next_node_id(node);
                    node.set_type(NodeType::Each);

                    let mut rep = node.repeater_mut();
                    rep.set_items_state_key(&array_path);
                    rep.set_item_variable_name(&iter_var);
                    rep.set_index_variable_name(&index_var);
                    let mut filter_pred: Option<ProtoExpr> = None;
                    match filter {
                        Some(RepeaterFilterSpec::Query {
                            query_key,
                            fields,
                            match_mode,
                            max_results,
                        }) => {
                            let mut f = rep.filter_mut();
                            f.set_query_state_key(&query_key);
                            for field in &fields {
                                f.match_fields_mut().push(field.as_str());
                            }
                            if match_mode != FilterMatchMode::Substring {
                                f.set_match_mode(match_mode);
                            }
                            if let Some(max_res) = max_results {
                                f.set_max_results(max_res);
                            }
                        }
                        Some(RepeaterFilterSpec::Predicate { pred, .. }) => {
                            filter_pred = Some(pred);
                        }
                        None => {}
                    }

                    if let Some(cb) = callback_expr {
                        let key_opt = cx.render_callback_key(&cb);
                        if let Some(key) = &key_opt {
                            node.repeater_mut().set_key(key.clone());
                            let str_key = if (key.has_const_expr()
                                && key.const_expr().has_string_value())
                                || (key.has_call_expr()
                                    && key.call_expr().function().to_str() == Ok("String"))
                            {
                                key.clone()
                            } else {
                                let mut out = ProtoExpr::new();
                                let mut call = out.call_expr_mut();
                                call.set_function("String");
                                call.args_mut().push(key.clone());
                                out
                            };
                            cx.walk.repeater_keys.push(str_key);
                        }
                        let mut child_parent = Parent::Node(node);
                        let start = child_parent.mark();
                        cx.walk.repeater_items.push(RepeaterItemScope {
                            item_var: iter_var.clone(),
                            index_var: index_var.clone(),
                            items_state_key: array_path.clone(),
                        });
                        let res = cx.lower_render_callback(&mut child_parent, cb);
                        cx.walk.repeater_items.pop();
                        if key_opt.is_some() {
                            cx.walk.repeater_keys.pop();
                        }
                        res?;
                        if let Some(pred) = filter_pred {
                            if child_parent.rendered_since(start) {
                                child_parent.guard_since(start, pred);
                            }
                        }
                    }
                    Ok(())
                });
            }
        }

        // Any other call renders what it returns: text bound to the call
        // (`{items.join(", ")}`, `{total.toFixed(2)}`), which the binding
        // language lowers or refuses (AE1058) -- a call to a component
        // (1.14) among the refused. It used to become an empty `Box`, with
        // nothing said (1.16).
        if self.try_lower_platform_select_jsx(parent, call)? {
            return Ok(());
        }
        if self.try_lower_jsx_call_expression(parent, call)? {
            return Ok(());
        }
        self.bound_text_node(parent, expr);
        Ok(())
    }

    /// Lowers `Platform.select({ ios: <A/>, android: <B/>, default: <C/> })` in JSX
    /// child position when any branch is JSX markup, guarding each branch's emitted
    /// nodes with its `sys.platform` condition.
    fn try_lower_platform_select_jsx(
        &mut self,
        parent: &mut Parent<'_, '_>,
        call: &'a CallExpression<'a>,
    ) -> Result<bool, CompileError> {
        let Some((callee_obj, method)) = as_static_member(&call.callee) else {
            return Ok(false);
        };
        if method != "select" || call.arguments.len() != 1 {
            return Ok(false);
        }
        let is_platform = match callee_obj.without_parentheses() {
            Expression::Identifier(id) => id.name == "Platform" && self.bound(&id.name).is_none(),
            Expression::StaticMemberExpression(sub) if sub.property.name == "Platform" => {
                matches!(
                    sub.object.without_parentheses(),
                    Expression::Identifier(id) if id.name == "Aether" && self.bound(&id.name).is_none()
                )
            }
            _ => false,
        };
        if !is_platform {
            return Ok(false);
        }
        let Some(arg_expr) = call.arguments[0].as_expression() else {
            return Ok(false);
        };
        let Expression::ObjectExpression(obj) = arg_expr.without_parentheses() else {
            return Ok(false);
        };
        let mut ios: Option<&'a Expression<'a>> = None;
        let mut android: Option<&'a Expression<'a>> = None;
        let mut web: Option<&'a Expression<'a>> = None;
        let mut native: Option<&'a Expression<'a>> = None;
        let mut aether: Option<&'a Expression<'a>> = None;
        let mut default: Option<&'a Expression<'a>> = None;
        let mut has_jsx = false;
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                return Ok(false);
            };
            let Some(key) = p.key.static_name() else {
                return Ok(false);
            };
            if self.expr_contains_jsx(&p.value) {
                has_jsx = true;
            }
            match key.as_ref() {
                "ios" => ios = Some(&p.value),
                "android" => android = Some(&p.value),
                "web" => web = Some(&p.value),
                "native" => native = Some(&p.value),
                "aether" => aether = Some(&p.value),
                "default" => default = Some(&p.value),
                _ => {}
            }
        }
        if !has_jsx {
            return Ok(false);
        }
        let plat_eq = |p: aether_style_kv::Platform| {
            cel_binary(
                "_==_",
                ident_expr(crate::expr::lower::KEY_SYS_PLATFORM),
                crate::expr::lower::cel_platform(p),
            )
        };
        let plat_ne = |p: aether_style_kv::Platform| {
            cel_binary(
                "_!=_",
                ident_expr(crate::expr::lower::KEY_SYS_PLATFORM),
                crate::expr::lower::cel_platform(p),
            )
        };
        let mut emit_branch = |this: &mut Self,
                               branch: &'a Expression<'a>,
                               cond: Option<ProtoExpr>|
         -> Result<(), CompileError> {
            match branch.without_parentheses() {
                Expression::Identifier(id) if id.name == "undefined" => return Ok(()),
                Expression::UnaryExpression(u)
                    if u.operator == oxc_syntax::operator::UnaryOperator::Void =>
                {
                    return Ok(())
                }
                _ => {}
            }
            let start = parent.mark();
            this.lower_jsx_expression(parent, branch)?;
            if let Some(c) = cond {
                if parent.rendered_since(start) {
                    parent.guard_since(start, c);
                }
            }
            Ok(())
        };
        if let Some(b) = ios {
            emit_branch(self, b, Some(plat_eq(aether_style_kv::Platform::Ios)))?;
        }
        if let Some(b) = android {
            emit_branch(self, b, Some(plat_eq(aether_style_kv::Platform::Android)))?;
        }
        if let Some(b) = web {
            emit_branch(self, b, Some(plat_eq(aether_style_kv::Platform::Web)))?;
        }
        if let Some(b) = native {
            let native_cond = match (ios.is_none(), android.is_none()) {
                (true, true) => Some(cel_binary(
                    "_||_",
                    plat_eq(aether_style_kv::Platform::Ios),
                    plat_eq(aether_style_kv::Platform::Android),
                )),
                (true, false) => Some(plat_eq(aether_style_kv::Platform::Ios)),
                (false, true) => Some(plat_eq(aether_style_kv::Platform::Android)),
                (false, false) => None,
            };
            if let Some(c) = native_cond {
                emit_branch(self, b, Some(c))?;
            }
        }
        if let Some(b) = aether.or(default) {
            let covered_ios = ios.is_some() || native.is_some();
            let covered_android = android.is_some() || native.is_some();
            let covered_web = web.is_some();
            if !(covered_ios && covered_android && covered_web) {
                let mut negs: Vec<ProtoExpr> = Vec::new();
                if covered_ios {
                    negs.push(plat_ne(aether_style_kv::Platform::Ios));
                }
                if covered_android {
                    negs.push(plat_ne(aether_style_kv::Platform::Android));
                }
                if covered_web {
                    negs.push(plat_ne(aether_style_kv::Platform::Web));
                }
                let def_cond = negs.into_iter().reduce(|acc, c| cel_binary("_&&_", acc, c));
                emit_branch(self, b, def_cond)?;
            }
        }
        Ok(true)
    }

    pub(super) fn expr_contains_jsx(&self, expr: &'a Expression<'a>) -> bool {
        if self.is_jsx_like(expr) {
            return true;
        }
        match expr.without_parentheses() {
            Expression::Identifier(id) => {
                if let Some(Bound { value: BoundValue::Expression(inner), .. }) =
                    self.bound(id.name.as_str())
                {
                    if !std::ptr::eq(inner, expr) {
                        return self.expr_contains_jsx(inner);
                    }
                }
                false
            }
            Expression::LogicalExpression(log) => {
                self.expr_contains_jsx(&log.left) || self.expr_contains_jsx(&log.right)
            }
            Expression::ConditionalExpression(cond) => {
                self.expr_contains_jsx(&cond.consequent) || self.expr_contains_jsx(&cond.alternate)
            }
            _ => false,
        }
    }
}
