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

//! Build-time evaluation of constants: the elements of a static array,
//! the entries of a static object, an integer literal, a member read
//! into either (`static_member_of`), and the JavaScript truth value of
//! a value known at compile time (`bound_truthiness`). Repeater unrolling,
//! component props and the script folder all read constants through it.
//! Moved verbatim from `repeater.rs`.

use super::*;
use oxc_syntax::operator::BinaryOperator;

impl<'a> Lowerer<'a> {
    pub(crate) fn resolve_static_array_elements(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<Vec<Bound<'a>>> {
        self.resolve_static_array_elements_within(expr, view, 8)
    }

    pub(super) fn resolve_static_array_elements_within(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<Vec<Bound<'a>>> {
        if depth == 0 {
            return None;
        }
        match expr.get_inner_expression() {
            Expression::ArrayExpression(arr) => {
                let mut out: Vec<Bound<'a>> = Vec::with_capacity(arr.elements.len());
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(spread) => {
                            let inner = self.resolve_static_array_elements_within(
                                &spread.argument,
                                view,
                                depth - 1,
                            )?;
                            out.extend(inner);
                        }
                        ArrayExpressionElement::Elision(_) => return None,
                        _ => {
                            let el_expr = elem.as_expression()?;
                            out.push(self.expr_to_bound_in(el_expr, view));
                        }
                    }
                }
                Some(out)
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    match bound.value {
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.resolve_static_array_elements_within(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    }
                } else if self.is_callback_local(ident.name.as_str(), view) {
                    None
                } else if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    self.resolve_static_array_elements_within(init_expr, module_view, depth - 1)
                } else {
                    None
                }
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some((body, init_expr)) = self.resolve_namespace_value_init(mem, view.body) {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_array_elements_within(
                        init_expr,
                        module_view,
                        depth - 1,
                    );
                }
                let (prop_expr, prop_view) = self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    depth - 1,
                )?;
                self.resolve_static_array_elements_within(prop_expr, prop_view, depth - 1)
            }
            Expression::CallExpression(call) => {
                if let Some(items) = self.resolve_static_index_range(call, view) {
                    return Some(items);
                }
                if let Some(mem) = call.callee.as_member_expression() {
                    match mem.static_property_name() {
                        Some("slice") if call.arguments.len() <= 2 => {
                            let items = self.resolve_static_array_elements_within(
                                mem.object(),
                                view,
                                depth - 1,
                            )?;
                            let len = items.len() as isize;
                            let resolve_idx = |arg: &Argument<'a>| -> Option<usize> {
                                let e = arg.as_expression()?;
                                let idx = self.extract_static_int_in(e, view)?;
                                let clamped =
                                    if idx < 0 { (len + idx).max(0) } else { idx.min(len) };
                                Some(clamped as usize)
                            };
                            let start = match call.arguments.first() {
                                Some(a) => resolve_idx(a)?,
                                None => 0,
                            };
                            let end = match call.arguments.get(1) {
                                Some(a) => resolve_idx(a)?,
                                None => items.len(),
                            };
                            let end = end.max(start).min(items.len());
                            return Some(items[start..end].to_vec());
                        }
                        Some("reverse" | "toReversed") if call.arguments.is_empty() => {
                            let mut items = self.resolve_static_array_elements_within(
                                mem.object(),
                                view,
                                depth - 1,
                            )?;
                            items.reverse();
                            return Some(items);
                        }
                        Some("concat") => {
                            let mut items = self.resolve_static_array_elements_within(
                                mem.object(),
                                view,
                                depth - 1,
                            )?;
                            for arg in &call.arguments {
                                let arg_expr = arg.as_expression()?;
                                if let Some(more) = self.resolve_static_array_elements_within(
                                    arg_expr,
                                    view,
                                    depth - 1,
                                ) {
                                    items.extend(more);
                                    continue;
                                }
                                // A non-array argument is appended as one
                                // element; one that may be an array at
                                // runtime (state, a prop) has no static
                                // length, so the whole list is not static.
                                let bound = self.expr_to_bound_in(arg_expr, view);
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
                                items.push(bound);
                            }
                            return Some(items);
                        }
                        _ => {}
                    }
                }
                let (ret_expr, ret_view) =
                    self.expand_helper_call_return_expr(call, view, None, depth - 1)?;
                if std::ptr::eq(ret_expr, expr) {
                    return None;
                }
                self.resolve_static_array_elements_within(ret_expr, ret_view, depth - 1)
            }
            _ => None,
        }
    }

    /// The elements of an index range written with `Array`: `Array.from({ length: n }, (_, i) =>
    /// f(i))` (each `f(i)` an integer the compiler can fold, or `undefined` without a mapper) and
    /// `Array(n).keys()` (`[...Array(n).keys()]`), where `n` folds to a small integer. These are
    /// how a fixed count becomes a list: `Array.from({ length: modes.length }, (_, i) => i)`.
    fn resolve_static_index_range(
        &self,
        call: &'a CallExpression<'a>,
        view: View,
    ) -> Option<Vec<Bound<'a>>> {
        const MAX_LEN: isize = 1000;
        let mem = call.callee.as_member_expression()?;
        let is_array_ident = |e: &Expression<'_>| matches!(e.get_inner_expression(), Expression::Identifier(id) if id.name == "Array");
        let bound = |n: f64| Bound { value: BoundValue::Number(n), view };
        match mem.static_property_name()? {
            "from" if is_array_ident(mem.object()) && (1..=2).contains(&call.arguments.len()) => {
                let Expression::ObjectExpression(obj) =
                    call.arguments[0].as_expression()?.get_inner_expression()
                else {
                    return None;
                };
                let len_expr = obj.properties.iter().find_map(|p| match p {
                    ObjectPropertyKind::ObjectProperty(prop)
                        if prop.key.static_name().as_deref() == Some("length") =>
                    {
                        Some(&prop.value)
                    }
                    _ => None,
                })?;
                let len = self.extract_static_int_in(len_expr, view)?.max(0);
                if len > MAX_LEN || obj.properties.len() != 1 {
                    return None;
                }
                let Some(mapper) = call.arguments.get(1) else {
                    return Some(
                        (0..len).map(|_| Bound { value: BoundValue::Null, view }).collect(),
                    );
                };
                let Expression::ArrowFunctionExpression(arrow) =
                    mapper.as_expression()?.get_inner_expression()
                else {
                    return None;
                };
                let body = arrow.body.as_expression()?;
                let index_name = match arrow.params.items.get(1).map(|p| &p.pattern) {
                    Some(BindingPattern::BindingIdentifier(id)) => Some(id.name.as_str()),
                    None => None,
                    Some(_) => return None,
                };
                if arrow.params.items.len() > 2 || arrow.params.rest.is_some() {
                    return None;
                }
                (0..len)
                    .map(|i| {
                        self.fold_index_expr(body, index_name, i, view).map(|v| bound(v as f64))
                    })
                    .collect()
            }
            "keys" if call.arguments.is_empty() => {
                let Expression::CallExpression(inner) = mem.object().get_inner_expression() else {
                    return None;
                };
                if !is_array_ident(&inner.callee) || inner.arguments.len() != 1 {
                    return None;
                }
                let len =
                    self.extract_static_int_in(inner.arguments[0].as_expression()?, view)?.max(0);
                (len <= MAX_LEN).then(|| (0..len).map(|i| bound(i as f64)).collect())
            }
            _ => None,
        }
    }

    /// Folds an index mapper's body for index `i`: the index itself, integers the compiler can
    /// fold, and `+`, `-`, `*` of those.
    fn fold_index_expr(
        &self,
        expr: &'a Expression<'a>,
        index_name: Option<&str>,
        i: isize,
        view: View,
    ) -> Option<isize> {
        match expr.get_inner_expression() {
            Expression::Identifier(id) if Some(id.name.as_str()) == index_name => Some(i),
            Expression::BinaryExpression(bin) => {
                let l = self.fold_index_expr(&bin.left, index_name, i, view)?;
                let r = self.fold_index_expr(&bin.right, index_name, i, view)?;
                match bin.operator {
                    BinaryOperator::Addition => l.checked_add(r),
                    BinaryOperator::Subtraction => l.checked_sub(r),
                    BinaryOperator::Multiplication => l.checked_mul(r),
                    _ => None,
                }
            }
            _ => self.extract_static_int_in(expr, view),
        }
    }

    pub(super) fn extract_static_int_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<isize> {
        match expr.get_inner_expression() {
            // `list.length` of a list the compiler resolves.
            Expression::StaticMemberExpression(mem) if mem.property.name == "length" => self
                .resolve_static_array_elements_within(&mem.object, view, 8)
                .map(|items| items.len() as isize),
            Expression::BinaryExpression(bin)
                if matches!(
                    bin.operator,
                    BinaryOperator::Addition | BinaryOperator::Subtraction | BinaryOperator::Multiplication
                ) =>
            {
                let l = self.extract_static_int_in(&bin.left, view)?;
                let r = self.extract_static_int_in(&bin.right, view)?;
                match bin.operator {
                    BinaryOperator::Addition => l.checked_add(r),
                    BinaryOperator::Subtraction => l.checked_sub(r),
                    _ => l.checked_mul(r),
                }
            }
            // `Math.max(0, n)` / `Math.min(a, b)` of integers the compiler folds.
            Expression::CallExpression(call)
                if !call.arguments.is_empty()
                    && call.callee.as_member_expression().is_some_and(|m| {
                        matches!(m.object().get_inner_expression(), Expression::Identifier(id) if id.name == "Math")
                            && matches!(m.static_property_name(), Some("max" | "min"))
                    }) =>
            {
                let is_max = call
                    .callee
                    .as_member_expression()
                    .and_then(|m| m.static_property_name())
                    == Some("max");
                let mut vals = Vec::with_capacity(call.arguments.len());
                for a in &call.arguments {
                    vals.push(self.extract_static_int_in(a.as_expression()?, view)?);
                }
                if is_max { vals.into_iter().max() } else { vals.into_iter().min() }
            }
            Expression::NumericLiteral(n) if n.value.is_finite() && n.value.fract() == 0.0 => {
                Some(n.value as isize)
            }
            Expression::UnaryExpression(u)
                if u.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation =>
            {
                self.extract_static_int_in(&u.argument, view).map(|v| -v)
            }
            Expression::UnaryExpression(u)
                if u.operator == oxc_syntax::operator::UnaryOperator::UnaryPlus =>
            {
                self.extract_static_int_in(&u.argument, view)
            }
            Expression::Identifier(id) => {
                if let Some(bound) = self.bound_in(id.name.as_str(), view) {
                    match bound.value {
                        BoundValue::Number(n) if n.is_finite() && n.fract() == 0.0 => {
                            Some(n as isize)
                        }
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.extract_static_int_in(inner, bound.view)
                        }
                        _ => None,
                    }
                } else if !self.is_callback_local(id.name.as_str(), view) {
                    if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                        self.binding_named_within(id.name.as_str(), view.body)
                    {
                        let module_view = View { frame: None, body: Some(body) };
                        self.extract_static_int_in(init_expr, module_view)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub(crate) fn resolve_static_object_entries(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<Vec<(&'a str, Bound<'a>)>> {
        self.resolve_static_object_entries_within(expr, view, 8)
    }

    /// [`Self::resolve_static_object_entries`] following at most `depth`
    /// names or spreads: module constants can name each other in a cycle.
    fn resolve_static_object_entries_within(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<Vec<(&'a str, Bound<'a>)>> {
        if depth == 0 {
            return None;
        }
        match expr.get_inner_expression() {
            Expression::ObjectExpression(obj) => {
                let mut entries: Vec<(&'a str, Bound<'a>)> = Vec::new();
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let key = p.key.static_name()?;
                            let key_str = self.allocator.alloc_str(&key);
                            let val_bound = self.expr_to_bound_in(&p.value, view);
                            if let Some(existing) = entries.iter_mut().find(|(k, _)| *k == key_str)
                            {
                                existing.1 = val_bound;
                            } else {
                                entries.push((key_str, val_bound));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            let inner = self.resolve_static_object_entries_within(
                                &spread.argument,
                                view,
                                depth - 1,
                            )?;
                            for (k, v) in inner {
                                if let Some(existing) = entries.iter_mut().find(|(ek, _)| *ek == k)
                                {
                                    existing.1 = v;
                                } else {
                                    entries.push((k, v));
                                }
                            }
                        }
                    }
                }
                Some(entries)
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    match bound.value {
                        BoundValue::PropMap(props) => Some(props.to_vec()),
                        BoundValue::Expression(inner) => {
                            self.resolve_static_object_entries_within(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    }
                } else if self.is_callback_local(ident.name.as_str(), view) {
                    // A render callback's parameter: a value per row,
                    // whatever module constant shares its name.
                    None
                } else if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    self.resolve_static_object_entries_within(init_expr, module_view, depth - 1)
                } else {
                    None
                }
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some((body, init_expr)) = self.resolve_namespace_value_init(mem, view.body) {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_object_entries_within(
                        init_expr,
                        module_view,
                        depth - 1,
                    );
                }
                let (prop_expr, prop_view) = self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    depth - 1,
                )?;
                self.resolve_static_object_entries_within(prop_expr, prop_view, depth - 1)
            }
            Expression::CallExpression(call) => {
                let (ret_expr, ret_view) =
                    self.expand_helper_call_return_expr(call, view, None, depth - 1)?;
                if std::ptr::eq(ret_expr, expr) {
                    return None;
                }
                self.resolve_static_object_entries_within(ret_expr, ret_view, depth - 1)
            }
            _ => None,
        }
    }

    pub(super) fn expr_to_bound_in(&self, expr: &'a Expression<'a>, view: View) -> Bound<'a> {
        match expr.get_inner_expression() {
            Expression::StringLiteral(s) => {
                Bound { value: BoundValue::String(s.value.as_str()), view }
            }
            Expression::NumericLiteral(n) => Bound { value: BoundValue::Number(n.value), view },
            Expression::BooleanLiteral(b) => Bound { value: BoundValue::Bool(b.value), view },
            Expression::NullLiteral(_) => Bound { value: BoundValue::Null, view },
            Expression::JSXElement(el) => Bound { value: BoundValue::JsxElement(el), view },
            Expression::JSXFragment(frag) => Bound { value: BoundValue::JsxFragment(frag), view },
            Expression::Identifier(id) => {
                if let Some(b) = self.bound_in(id.name.as_str(), view) {
                    b
                } else {
                    Bound { value: BoundValue::Expression(expr), view }
                }
            }
            _ => Bound { value: BoundValue::Expression(expr), view },
        }
    }

    pub(super) fn static_truthiness_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<bool> {
        self.static_truthiness_in_depth(expr, view, 8)
    }

    fn static_truthiness_in_depth(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<bool> {
        match expr.get_inner_expression() {
            Expression::BooleanLiteral(b) => Some(b.value),
            Expression::StringLiteral(s) => Some(!s.value.is_empty()),
            Expression::NumericLiteral(n) => Some(n.value != 0.0 && !n.value.is_nan()),
            Expression::NullLiteral(_) => Some(false),
            Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => Some(true),
            Expression::Identifier(id) => {
                if let Some(b) = self.bound_in(id.name.as_str(), view) {
                    if let Some(t) = bound_truthiness(b.value) {
                        return Some(t);
                    }
                    if let BoundValue::Expression(e) = b.value {
                        if super::components::is_function_valued(Some(e)) {
                            return Some(true);
                        }
                        if depth > 0 {
                            return self.static_truthiness_in_depth(e, b.view, depth - 1);
                        }
                    }
                }
                if self.find_helper_ast_in(id.name.as_str(), view).is_some() {
                    return Some(true);
                }
                None
            }
            Expression::UnaryExpression(u)
                if u.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.static_truthiness_in_depth(&u.argument, view, depth).map(|b| !b)
            }
            Expression::LogicalExpression(log) => {
                let l = self.static_truthiness_in_depth(&log.left, view, depth)?;
                match log.operator {
                    LogicalOperator::And => {
                        if !l {
                            Some(false)
                        } else {
                            self.static_truthiness_in_depth(&log.right, view, depth)
                        }
                    }
                    LogicalOperator::Or => {
                        if l {
                            Some(true)
                        } else {
                            self.static_truthiness_in_depth(&log.right, view, depth)
                        }
                    }
                    LogicalOperator::Coalesce => None,
                }
            }
            Expression::BinaryExpression(bin) => {
                let lb = self.expr_to_bound_in(&bin.left, view);
                let rb = self.expr_to_bound_in(&bin.right, view);
                let eq = match (lb.value, rb.value) {
                    (BoundValue::String(a), BoundValue::String(b)) => Some(a == b),
                    (BoundValue::Number(a), BoundValue::Number(b)) => Some(a == b),
                    (BoundValue::Bool(a), BoundValue::Bool(b)) => Some(a == b),
                    (BoundValue::Null, BoundValue::Null) => Some(true),
                    (
                        BoundValue::String(_)
                        | BoundValue::Number(_)
                        | BoundValue::Bool(_)
                        | BoundValue::Null,
                        BoundValue::String(_)
                        | BoundValue::Number(_)
                        | BoundValue::Bool(_)
                        | BoundValue::Null,
                    ) => Some(false),
                    _ => None,
                }?;
                match bin.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::Equality => Some(eq),
                    BinaryOperator::StrictInequality | BinaryOperator::Inequality => Some(!eq),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// One fixed step of a member read: `.name` / `["name"]`, or `[0]`.
#[derive(Clone, Copy)]
pub(super) enum StaticSeg<'s> {
    Key(&'s str),
    Index(usize),
}

impl<'a> Lowerer<'a> {
    /// What `bound[seg]` is at build time, when `bound` is a constant
    /// object or array: a named entry (the last of a duplicated key, as in
    /// JavaScript), an element, or an array's `length`. `None` when `bound`
    /// is not such a constant or has no such entry.
    pub(super) fn static_member_of(
        &self,
        bound: Bound<'a>,
        seg: StaticSeg<'_>,
    ) -> Option<Bound<'a>> {
        let BoundValue::Expression(e) = bound.value else { return None };
        if let Some(elems) = self.resolve_static_array_elements(e, bound.view) {
            return match seg {
                StaticSeg::Index(i) => elems.get(i).copied(),
                StaticSeg::Key("length") => {
                    Some(Bound { value: BoundValue::Number(elems.len() as f64), view: bound.view })
                }
                StaticSeg::Key(_) => None,
            };
        }
        let StaticSeg::Key(name) = seg else { return None };
        let entries = self.resolve_static_object_entries(e, bound.view)?;
        entries.into_iter().rev().find(|(k, _)| *k == name).map(|(_, v)| v)
    }

    pub(super) fn bound_to_jsx_attribute_value(
        &self,
        bound: Bound<'a>,
        span: Span,
    ) -> Option<&'a JSXAttributeValue<'a>> {
        let builder = AstBuilder::new(self.allocator);
        let val = match bound.value {
            BoundValue::String(s) => JSXAttributeValue::new_string_literal(
                span,
                self.allocator.alloc_str(s),
                None,
                &builder,
            ),
            BoundValue::Number(n) => JSXAttributeValue::new_expression_container(
                span,
                JSXExpression::from(Expression::new_numeric_literal(
                    span,
                    n,
                    None,
                    NumberBase::Decimal,
                    &builder,
                )),
                &builder,
            ),
            BoundValue::Bool(b) => JSXAttributeValue::new_expression_container(
                span,
                JSXExpression::from(Expression::new_boolean_literal(span, b, &builder)),
                &builder,
            ),
            BoundValue::Null => JSXAttributeValue::new_expression_container(
                span,
                JSXExpression::from(Expression::new_null_literal(span, &builder)),
                &builder,
            ),
            BoundValue::JsxElement(el) => JSXAttributeValue::Element(oxc_allocator::Box::new_in(
                el.clone_in(self.allocator),
                &builder,
            )),
            BoundValue::JsxFragment(frag) => JSXAttributeValue::Fragment(
                oxc_allocator::Box::new_in(frag.clone_in(self.allocator), &builder),
            ),
            BoundValue::Expression(expr) => JSXAttributeValue::new_expression_container(
                span,
                JSXExpression::from(expr.clone_in(self.allocator)),
                &builder,
            ),
            BoundValue::JsxChildren(_) | BoundValue::Local | BoundValue::PropMap(_) => return None,
        };
        Some(self.allocator.alloc(val))
    }

    pub(super) fn bound_member(&self, mem: &StaticMemberExpression<'a>) -> Option<Bound<'a>> {
        let Expression::Identifier(obj) = mem.object.without_parentheses() else { return None };
        self.bound(&format!("{}.{}", obj.name, mem.property.name))
    }

    pub(super) fn eval_helper_stmts_flow(
        &self,
        stmts: &'a [Statement<'a>],
        subs: &mut HashMap<&'a str, &'a Expression<'a>>,
        helper_view: View,
        caller_view: View,
    ) -> HelperFlow<'a> {
        for (idx, stmt) in stmts.iter().enumerate() {
            match self.eval_helper_stmt_flow(
                stmt,
                &stmts[idx + 1..],
                subs,
                helper_view,
                caller_view,
            ) {
                HelperFlow::Continue => {}
                other => return other,
            }
        }
        HelperFlow::Continue
    }

    fn eval_helper_stmt_flow(
        &self,
        stmt: &'a Statement<'a>,
        remaining_stmts: &'a [Statement<'a>],
        subs: &mut HashMap<&'a str, &'a Expression<'a>>,
        helper_view: View,
        caller_view: View,
    ) -> HelperFlow<'a> {
        match stmt {
            Statement::VariableDeclaration(var_decl)
                if matches!(
                    var_decl.kind,
                    VariableDeclarationKind::Const
                        | VariableDeclarationKind::Let
                        | VariableDeclarationKind::Var
                ) =>
            {
                for decl in &var_decl.declarations {
                    let subst_init = match &decl.init {
                        Some(init) => {
                            self.substitute_expr_ident(init, subs, helper_view, caller_view)
                        }
                        None => self.alloc_null_expr(decl.span),
                    };
                    match &decl.id {
                        BindingPattern::BindingIdentifier(id) => {
                            subs.insert(id.name.as_str(), subst_init);
                        }
                        pattern => {
                            let base_val = self.bound_value_of(subst_init);
                            for b in collect_pattern_bindings(pattern) {
                                if b.is_rest {
                                    return HelperFlow::Unsupported;
                                }
                                let projected = self.project_bound_value(&base_val, &b.path);
                                let val_expr = match projected {
                                    Some(BoundValue::Null) | None if b.default.is_some() => {
                                        let Some(def) = b.default else {
                                            return HelperFlow::Unsupported;
                                        };
                                        self.substitute_expr_ident(
                                            def,
                                            subs,
                                            helper_view,
                                            caller_view,
                                        )
                                    }
                                    Some(val) => {
                                        let Some(be) = self.bound_value_to_expr(val, decl.span)
                                        else {
                                            return HelperFlow::Unsupported;
                                        };
                                        be
                                    }
                                    None => return HelperFlow::Unsupported,
                                };
                                subs.insert(b.name, val_expr);
                            }
                        }
                    }
                }
                HelperFlow::Continue
            }
            Statement::ExpressionStatement(expr_stmt) => {
                if let Expression::AssignmentExpression(assign) =
                    expr_stmt.expression.without_parentheses()
                {
                    if assign.operator == AssignmentOperator::Assign {
                        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left {
                            if subs.contains_key(id.name.as_str()) {
                                let rhs = self.substitute_expr_ident(
                                    &assign.right,
                                    subs,
                                    helper_view,
                                    caller_view,
                                );
                                subs.insert(id.name.as_str(), rhs);
                                return HelperFlow::Continue;
                            }
                        }
                    }
                }
                HelperFlow::Unsupported
            }
            Statement::BlockStatement(block) => {
                self.eval_helper_stmts_flow(&block.body, subs, helper_view, caller_view)
            }
            Statement::IfStatement(if_stmt) => {
                let test_expr =
                    self.substitute_expr_ident(&if_stmt.test, subs, helper_view, caller_view);
                if let Some(truthy) = self.static_truthiness_in(test_expr, caller_view) {
                    return if truthy {
                        self.eval_helper_stmt_flow(
                            &if_stmt.consequent,
                            &[],
                            subs,
                            helper_view,
                            caller_view,
                        )
                    } else if let Some(alt) = &if_stmt.alternate {
                        self.eval_helper_stmt_flow(alt, &[], subs, helper_view, caller_view)
                    } else {
                        HelperFlow::Continue
                    };
                }
                let mut then_subs = subs.clone();
                let then_flow = self.eval_helper_stmt_flow(
                    &if_stmt.consequent,
                    &[],
                    &mut then_subs,
                    helper_view,
                    caller_view,
                );
                let mut else_subs = subs.clone();
                let else_flow = if let Some(alt) = &if_stmt.alternate {
                    self.eval_helper_stmt_flow(alt, &[], &mut else_subs, helper_view, caller_view)
                } else {
                    HelperFlow::Continue
                };
                let builder = AstBuilder::new(self.allocator);
                let make_cond = |then_e: &'a Expression<'a>,
                                 else_e: &'a Expression<'a>|
                 -> &'a Expression<'a> {
                    if std::ptr::eq(then_e, else_e) {
                        return then_e;
                    }
                    self.allocator.alloc(Expression::new_conditional_expression(
                        if_stmt.span,
                        test_expr.clone_in_with_semantic_ids(self.allocator),
                        then_e.clone_in_with_semantic_ids(self.allocator),
                        else_e.clone_in_with_semantic_ids(self.allocator),
                        &builder,
                    ))
                };
                match (then_flow, else_flow) {
                    (HelperFlow::Unsupported, _) | (_, HelperFlow::Unsupported) => {
                        HelperFlow::Unsupported
                    }
                    (HelperFlow::Return(t_ret), HelperFlow::Return(e_ret)) => {
                        HelperFlow::Return(make_cond(t_ret, e_ret))
                    }
                    (HelperFlow::Return(t_ret), HelperFlow::Continue) => {
                        match self.eval_helper_stmts_flow(
                            remaining_stmts,
                            &mut else_subs,
                            helper_view,
                            caller_view,
                        ) {
                            HelperFlow::Return(e_ret) => {
                                HelperFlow::Return(make_cond(t_ret, e_ret))
                            }
                            _ => HelperFlow::Unsupported,
                        }
                    }
                    (HelperFlow::Continue, HelperFlow::Return(e_ret)) => {
                        match self.eval_helper_stmts_flow(
                            remaining_stmts,
                            &mut then_subs,
                            helper_view,
                            caller_view,
                        ) {
                            HelperFlow::Return(t_ret) => {
                                HelperFlow::Return(make_cond(t_ret, e_ret))
                            }
                            _ => HelperFlow::Unsupported,
                        }
                    }
                    (HelperFlow::Continue, HelperFlow::Continue) => {
                        let names: Vec<&'a str> = subs.keys().copied().collect();
                        for name in names {
                            let Some(&orig_e) = subs.get(name) else {
                                continue;
                            };
                            let then_e = then_subs.get(name).copied().unwrap_or(orig_e);
                            let else_e = else_subs.get(name).copied().unwrap_or(orig_e);
                            if !std::ptr::eq(then_e, orig_e) || !std::ptr::eq(else_e, orig_e) {
                                subs.insert(name, make_cond(then_e, else_e));
                            }
                        }
                        HelperFlow::Continue
                    }
                }
            }
            Statement::SwitchStatement(sw) => {
                self.eval_helper_switch_flow(sw, remaining_stmts, subs, helper_view, caller_view)
            }
            Statement::ReturnStatement(ret) => match &ret.argument {
                Some(arg) => HelperFlow::Return(self.substitute_expr_ident(
                    arg,
                    subs,
                    helper_view,
                    caller_view,
                )),
                None => HelperFlow::Unsupported,
            },
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => HelperFlow::Continue,
            _ => HelperFlow::Unsupported,
        }
    }

    fn eval_helper_switch_flow(
        &self,
        sw: &'a SwitchStatement<'a>,
        remaining_stmts: &'a [Statement<'a>],
        subs: &mut HashMap<&'a str, &'a Expression<'a>>,
        helper_view: View,
        caller_view: View,
    ) -> HelperFlow<'a> {
        fn strip_break<'s, 'a>(stmts: &'s [Statement<'a>]) -> &'s [Statement<'a>] {
            match stmts.last() {
                Some(Statement::BreakStatement(_)) => &stmts[..stmts.len() - 1],
                _ => stmts,
            }
        }
        let disc = self.substitute_expr_ident(&sw.discriminant, subs, helper_view, caller_view);
        let builder = AstBuilder::new(self.allocator);
        let mut groups: Vec<(Vec<&'a Expression<'a>>, &'a [Statement<'a>])> = Vec::new();
        let mut pending_tests: Vec<&'a Expression<'a>> = Vec::new();
        let mut default_stmts: Option<&'a [Statement<'a>]> = None;

        for case in &sw.cases {
            match &case.test {
                Some(t) => {
                    let t_sub = self.substitute_expr_ident(t, subs, helper_view, caller_view);
                    let eq = self.allocator.alloc(Expression::new_binary_expression(
                        sw.span,
                        disc.clone_in_with_semantic_ids(self.allocator),
                        BinaryOperator::StrictEquality,
                        t_sub.clone_in_with_semantic_ids(self.allocator),
                        &builder,
                    ));
                    pending_tests.push(eq);
                }
                None => {
                    if !pending_tests.is_empty() {
                        return HelperFlow::Unsupported;
                    }
                    default_stmts = Some(strip_break(&case.consequent));
                    continue;
                }
            }
            if !case.consequent.is_empty() {
                groups.push((std::mem::take(&mut pending_tests), strip_break(&case.consequent)));
            }
        }
        if !pending_tests.is_empty() {
            return HelperFlow::Unsupported;
        }

        // Fast path when the discriminant is statically decided at compile time.
        let mut all_prev_false = true;
        for (tests, body) in &groups {
            let mut any_true = false;
            let mut all_false = true;
            for &eq_expr in tests {
                match self.static_truthiness_in(eq_expr, caller_view) {
                    Some(true) => any_true = true,
                    Some(false) => {}
                    None => all_false = false,
                }
            }
            if all_prev_false && any_true {
                return self.eval_helper_stmts_flow(body, subs, helper_view, caller_view);
            }
            if !all_false {
                all_prev_false = false;
            }
        }
        if all_prev_false {
            return match default_stmts {
                Some(def_body) => {
                    self.eval_helper_stmts_flow(def_body, subs, helper_view, caller_view)
                }
                None => HelperFlow::Continue,
            };
        }

        // Dynamic discriminant: fold returning or mutating switch cases into nested ternaries.
        if default_stmts.is_none()
            && remaining_stmts.is_empty()
            && groups.len() >= 2
            && groups.iter().all(|(_, b)| {
                matches!(
                    b.last(),
                    Some(Statement::ReturnStatement(r))
                        if matches!(
                            r.argument.as_ref().map(|e| e.without_parentheses()),
                            Some(Expression::ObjectExpression(_))
                        )
                )
            })
        {
            if let Some((_, last_body)) = groups.pop() {
                default_stmts = Some(last_body);
            }
        }
        let mut acc_subs = subs.clone();
        let mut acc_flow = match default_stmts {
            Some(def_body) => {
                self.eval_helper_stmts_flow(def_body, &mut acc_subs, helper_view, caller_view)
            }
            None => HelperFlow::Continue,
        };
        if matches!(acc_flow, HelperFlow::Unsupported) {
            return HelperFlow::Unsupported;
        }
        if matches!(acc_flow, HelperFlow::Continue) && !remaining_stmts.is_empty() {
            // Evaluate remaining_stmts only once if needed by a returning case.
        }
        for (tests, body) in groups.into_iter().rev() {
            let Some((&first_eq, rest_eqs)) = tests.split_first() else {
                return HelperFlow::Unsupported;
            };
            let cond_expr = rest_eqs.iter().fold(first_eq, |acc, &eq| {
                self.allocator.alloc(Expression::new_logical_expression(
                    sw.span,
                    acc.clone_in_with_semantic_ids(self.allocator),
                    LogicalOperator::Or,
                    eq.clone_in_with_semantic_ids(self.allocator),
                    &builder,
                ))
            });
            let mut branch_subs = subs.clone();
            let branch_flow =
                self.eval_helper_stmts_flow(body, &mut branch_subs, helper_view, caller_view);
            let make_cond =
                |then_e: &'a Expression<'a>, else_e: &'a Expression<'a>| -> &'a Expression<'a> {
                    if std::ptr::eq(then_e, else_e) {
                        return then_e;
                    }
                    self.allocator.alloc(Expression::new_conditional_expression(
                        sw.span,
                        cond_expr.clone_in_with_semantic_ids(self.allocator),
                        then_e.clone_in_with_semantic_ids(self.allocator),
                        else_e.clone_in_with_semantic_ids(self.allocator),
                        &builder,
                    ))
                };
            match (branch_flow, acc_flow) {
                (HelperFlow::Unsupported, _) | (_, HelperFlow::Unsupported) => {
                    return HelperFlow::Unsupported;
                }
                (HelperFlow::Return(t_ret), HelperFlow::Return(e_ret)) => {
                    acc_flow = HelperFlow::Return(make_cond(t_ret, e_ret));
                }
                (HelperFlow::Return(t_ret), HelperFlow::Continue) => {
                    match self.eval_helper_stmts_flow(
                        remaining_stmts,
                        &mut acc_subs,
                        helper_view,
                        caller_view,
                    ) {
                        HelperFlow::Return(e_ret) => {
                            acc_flow = HelperFlow::Return(make_cond(t_ret, e_ret));
                        }
                        _ => return HelperFlow::Unsupported,
                    }
                }
                (HelperFlow::Continue, HelperFlow::Return(e_ret)) => {
                    match self.eval_helper_stmts_flow(
                        remaining_stmts,
                        &mut branch_subs,
                        helper_view,
                        caller_view,
                    ) {
                        HelperFlow::Return(t_ret) => {
                            acc_flow = HelperFlow::Return(make_cond(t_ret, e_ret));
                        }
                        _ => return HelperFlow::Unsupported,
                    }
                }
                (HelperFlow::Continue, HelperFlow::Continue) => {
                    let names: Vec<&'a str> = subs.keys().copied().collect();
                    for name in names {
                        let Some(&orig_e) = subs.get(name) else {
                            continue;
                        };
                        let then_e = branch_subs.get(name).copied().unwrap_or(orig_e);
                        let else_e = acc_subs.get(name).copied().unwrap_or(orig_e);
                        if !std::ptr::eq(then_e, orig_e) || !std::ptr::eq(else_e, orig_e) {
                            acc_subs.insert(name, make_cond(then_e, else_e));
                        }
                    }
                    acc_flow = HelperFlow::Continue;
                }
            }
        }
        if matches!(acc_flow, HelperFlow::Continue) {
            *subs = acc_subs;
        }
        acc_flow
    }

    pub(super) fn bound_value_to_expr(
        &self,
        val: BoundValue<'a>,
        span: Span,
    ) -> Option<&'a Expression<'a>> {
        let builder = AstBuilder::new(self.allocator);
        match val {
            BoundValue::Expression(e) => Some(e),
            BoundValue::String(s) => Some(self.allocator.alloc(Expression::new_string_literal(
                span,
                self.allocator.alloc_str(s),
                None,
                &builder,
            ))),
            BoundValue::Number(n) => Some(self.allocator.alloc(Expression::new_numeric_literal(
                span,
                n,
                None,
                NumberBase::Decimal,
                &builder,
            ))),
            BoundValue::Bool(b) => {
                Some(self.allocator.alloc(Expression::new_boolean_literal(span, b, &builder)))
            }
            BoundValue::Null => Some(self.alloc_null_expr(span)),
            BoundValue::JsxElement(el) => Some(self.allocator.alloc(Expression::JSXElement(
                oxc_allocator::Box::new_in(el.clone_in(self.allocator), &builder),
            ))),
            BoundValue::JsxFragment(frag) => Some(self.allocator.alloc(Expression::JSXFragment(
                oxc_allocator::Box::new_in(frag.clone_in(self.allocator), &builder),
            ))),
            BoundValue::JsxChildren(_) | BoundValue::Local | BoundValue::PropMap(_) => None,
        }
    }

    pub(super) fn alloc_null_expr(&self, span: Span) -> &'a Expression<'a> {
        let builder = AstBuilder::new(self.allocator);
        self.allocator.alloc(Expression::new_null_literal(span, &builder))
    }

    pub(super) fn substitute_expr_ident(
        &self,
        expr: &'a Expression<'a>,
        subs: &HashMap<&'a str, &'a Expression<'a>>,
        helper_view: View,
        caller_view: View,
    ) -> &'a Expression<'a> {
        use oxc_ast_visit::{walk_mut, VisitMut};
        struct SubstIdent<'b, 'a> {
            lowerer: &'b Lowerer<'a>,
            subs: HashMap<&'a str, &'a Expression<'a>>,
            helper_view: View,
            caller_view: View,
        }
        impl<'b, 'a> VisitMut<'a> for SubstIdent<'b, 'a> {
            fn visit_expression(&mut self, expr: &mut Expression<'a>) {
                match expr {
                    Expression::Identifier(ident) => {
                        let name = ident.name.as_str();
                        if let Some(&rep) = self.subs.get(name) {
                            *expr = rep.clone_in_with_semantic_ids(self.lowerer.allocator);
                            return;
                        }
                        if self.helper_view != self.caller_view {
                            if let Some(bound) = self.lowerer.bound_in(name, self.helper_view) {
                                if let Some(be) =
                                    self.lowerer.bound_value_to_expr(bound.value, ident.span)
                                {
                                    *expr = be.clone_in_with_semantic_ids(self.lowerer.allocator);
                                    return;
                                }
                            }
                            if let Some((_, Binding::ModuleValue { init: Some(init_expr) })) =
                                self.lowerer.binding_named_within(name, self.helper_view.body)
                            {
                                *expr =
                                    init_expr.clone_in_with_semantic_ids(self.lowerer.allocator);
                                return;
                            }
                        }
                        return;
                    }
                    Expression::ArrowFunctionExpression(arrow) => {
                        let saved = self.subs.clone();
                        for p in &arrow.params.items {
                            for b in collect_pattern_bindings(&p.pattern) {
                                self.subs.remove(b.name);
                            }
                        }
                        walk_mut::walk_arrow_function_expression(self, arrow);
                        self.subs = saved;
                        return;
                    }
                    Expression::FunctionExpression(func) => {
                        let saved = self.subs.clone();
                        if let Some(id) = &func.id {
                            self.subs.remove(id.name.as_str());
                        }
                        for p in &func.params.items {
                            for b in collect_pattern_bindings(&p.pattern) {
                                self.subs.remove(b.name);
                            }
                        }
                        walk_mut::walk_function(
                            self,
                            func,
                            oxc_syntax::scope::ScopeFlags::Function,
                        );
                        self.subs = saved;
                        return;
                    }
                    _ => {}
                }
                walk_mut::walk_expression(self, expr);
            }

            fn visit_object_property(&mut self, prop: &mut ObjectProperty<'a>) {
                if prop.computed {
                    walk_mut::walk_property_key(self, &mut prop.key);
                }
                self.visit_expression(&mut prop.value);
                if prop.shorthand {
                    let key_name = match &prop.key {
                        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                        PropertyKey::Identifier(id) => Some(id.name.as_str()),
                        _ => None,
                    };
                    let same_ident = matches!(
                        (&prop.value, key_name),
                        (Expression::Identifier(id), Some(k)) if id.name.as_str() == k
                    );
                    if !same_ident {
                        prop.shorthand = false;
                    }
                }
            }
        }
        let mut copy = expr.clone_in_with_semantic_ids(self.allocator);
        let mut visitor =
            SubstIdent { lowerer: self, subs: subs.clone(), helper_view, caller_view };
        visitor.visit_expression(&mut copy);
        self.allocator.alloc(copy)
    }
}

pub(super) enum HelperFlow<'a> {
    Continue,
    Return(&'a Expression<'a>),
    Unsupported,
}

/// The JavaScript truth value of a value known at compile time; `None` for
/// one only the runtime knows.
pub(super) fn bound_truthiness(value: BoundValue<'_>) -> Option<bool> {
    match value {
        BoundValue::String(s) => Some(!s.is_empty()),
        BoundValue::Number(n) => Some(n != 0.0 && !n.is_nan()),
        BoundValue::Bool(b) => Some(b),
        BoundValue::Null => Some(false),
        BoundValue::JsxElement(_)
        | BoundValue::JsxFragment(_)
        | BoundValue::JsxChildren(_)
        | BoundValue::PropMap(_) => Some(true),
        BoundValue::Expression(e) => matches!(
            e.get_inner_expression(),
            Expression::ObjectExpression(_)
                | Expression::ArrayExpression(_)
                | Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
        )
        .then_some(true),
        BoundValue::Local => None,
    }
}

/// Static values of expressions and attributes, and what is known about an
/// expression at compile time (`known_numeric`, `static_truthiness`). Moved
/// verbatim from `element.rs`.
impl<'a> Lowerer<'a> {
    /// The text a static expression stands for -- a literal, a name bound to
    /// one, an image import, a literal array or object as JSON -- borrowed
    /// from the source wherever the source spells it the same way.
    pub(super) fn extract_static_expr_value(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<Cow<'a, str>> {
        self.extract_static_expr_value_in(expr, self.scope.view)
    }

    /// [`Self::extract_static_expr_value`] for an expression written at
    /// `view`: a value followed out of a prop or constant is read where it
    /// was written.
    pub(super) fn extract_static_expr_value_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<Cow<'a, str>> {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
            Expression::NumericLiteral(n) => Some(number_text(n)),
            Expression::BooleanLiteral(b) => Some(bool_text(b.value)),
            Expression::Identifier(ident) => {
                if let Some(img_path) = self.image_import(ident.name.as_str()) {
                    return Some(Cow::Owned(img_path.to_owned()));
                }
                match self.bound_in(ident.name.as_str(), view)? {
                    Bound { value: BoundValue::String(s), .. } => Some(Cow::Borrowed(s)),
                    Bound { value: BoundValue::Number(n), .. } => Some(Cow::Owned(n.to_string())),
                    Bound { value: BoundValue::Bool(b), .. } => Some(bool_text(b)),
                    Bound { value: BoundValue::Expression(e), view } => {
                        self.extract_static_expr_value_in(e, view)
                    }
                    _ => None,
                }
            }
            Expression::StaticMemberExpression(mem) => {
                if let Expression::Identifier(obj_id) = mem.object.without_parentheses() {
                    if mem.property.name.as_str() == "src" {
                        if let Some(img_path) = self.image_import(obj_id.name.as_str()) {
                            return Some(Cow::Owned(img_path.to_owned()));
                        }
                    }
                }
                None
            }
            Expression::ArrayExpression(_) | Expression::ObjectExpression(_) => {
                literal_json(unwrapped)
                    .map(|jv| Cow::Owned(serde_json::to_string(&jv).unwrap_or_default()))
            }
            _ => None,
        }
    }

    /// The value of a numeric literal, signed or not, written in place or
    /// reached through a constant (local, module-level or imported) or a prop.
    /// JavaScript has no negative literal, so the parser hands `-0.35` over as
    /// a unary expression. `-0` is `0`, as it prints. `None` for any other
    /// operator (`!flag`) or operand (`-x`), which stays a binding.
    pub(super) fn static_number(&self, expr: &'a Expression<'a>, view: View) -> Option<f64> {
        self.static_number_within(expr, view, 8)
    }

    /// [`Self::static_number`], following at most `depth` names: module
    /// constants can name each other in a cycle.
    fn static_number_within(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<f64> {
        if depth == 0 {
            return None;
        }
        match expr.get_inner_expression() {
            Expression::NumericLiteral(n) => Some(n.value),
            Expression::UnaryExpression(_) => {
                let n = literal_json(expr)?.as_f64()?;
                Some(if n == 0.0 { 0.0 } else { n })
            }
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if let Some(bound) = self.bound_in(name, view) {
                    return match bound.value {
                        BoundValue::Number(n) => Some(n),
                        BoundValue::Expression(e) => {
                            self.static_number_within(e, bound.view, depth - 1)
                        }
                        _ => None,
                    };
                }
                if self.is_callback_local(name, view) {
                    return None;
                }
                match self.binding_named_within(name, view.body)? {
                    (body, Binding::ModuleValue { init: Some(init) }) => self.static_number_within(
                        init,
                        View { frame: None, body: Some(body) },
                        depth - 1,
                    ),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn extract_static_template_literal(
        &self,
        tpl: &TemplateLiteral<'a>,
    ) -> Option<String> {
        self.extract_static_template_literal_in(tpl, self.scope.view)
    }

    /// [`Self::extract_static_template_literal`] for a literal written at `view`.
    pub(super) fn extract_static_template_literal_in(
        &self,
        tpl: &TemplateLiteral<'a>,
        view: View,
    ) -> Option<String> {
        let mut out = String::new();
        for (i, quasi) in tpl.quasis.iter().enumerate() {
            out.push_str(
                quasi.value.cooked.as_ref().map_or(quasi.value.raw.as_str(), |c| c.as_str()),
            );
            if i < tpl.expressions.len() {
                if let Some(static_val) =
                    self.extract_static_expr_value_in(&tpl.expressions[i], view)
                {
                    out.push_str(&static_val);
                } else {
                    return None;
                }
            }
        }
        Some(out)
    }

    pub(super) fn expr_to_initial_json(&self, expr: &Expression<'a>) -> serde_json::Value {
        self.expr_to_initial_json_in(expr, self.scope.view)
    }

    /// [`Self::expr_to_initial_json`] for an expression written at `view`.
    pub(super) fn expr_to_initial_json_in(
        &self,
        expr: &Expression<'a>,
        view: View,
    ) -> serde_json::Value {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(s) => serde_json::Value::String(s.value.to_string()),
            Expression::NumericLiteral(n) => json_number(n.value),
            Expression::BooleanLiteral(b) => serde_json::Value::Bool(b.value),
            Expression::NullLiteral(_) => serde_json::Value::Null,
            Expression::ArrayExpression(arr) => {
                let elements: Vec<serde_json::Value> = arr
                    .elements
                    .iter()
                    .filter_map(|el| {
                        el.as_expression().map(|e| self.expr_to_initial_json_in(e, view))
                    })
                    .collect();
                serde_json::Value::Array(elements)
            }
            Expression::ObjectExpression(obj) => {
                let mut map = serde_json::Map::new();
                for prop in &obj.properties {
                    if let ObjectPropertyKind::ObjectProperty(p) = prop {
                        let key_name = match &p.key {
                            PropertyKey::StaticIdentifier(ident) => Some(ident.name.to_string()),
                            PropertyKey::Identifier(ident) => Some(ident.name.to_string()),
                            PropertyKey::StringLiteral(str_lit) => Some(str_lit.value.to_string()),
                            _ => None,
                        };
                        if let Some(k) = key_name {
                            map.insert(k, self.expr_to_initial_json_in(&p.value, view));
                        }
                    }
                }
                serde_json::Value::Object(map)
            }
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if let Some(init_val) = self.state.initial.get(name) {
                    return init_val.clone();
                }
                if let Some((_, Binding::StateValue { key })) =
                    self.binding_named_within(name, view.body)
                {
                    if let Some(init_val) = self.state.initial.get(key) {
                        return init_val.clone();
                    }
                }
                match self.bound_in(name, view) {
                    Some(Bound { value: BoundValue::String(s), .. }) => {
                        serde_json::Value::String(s.to_owned())
                    }
                    Some(Bound { value: BoundValue::Number(n), .. }) => serde_json::json!(n),
                    Some(Bound { value: BoundValue::Bool(b), .. }) => serde_json::Value::Bool(b),
                    Some(Bound { value: BoundValue::Expression(e), view }) => {
                        self.expr_to_initial_json_in(e, view)
                    }
                    _ => serde_json::Value::Null,
                }
            }
            Expression::LogicalExpression(logical) => {
                let left = self.expr_to_initial_json_in(&logical.left, view);
                let is_truthy =
                    !matches!(&left, serde_json::Value::Null | serde_json::Value::Bool(false))
                        && left.as_f64() != Some(0.0)
                        && left.as_str() != Some("");
                let keep_left = match logical.operator {
                    LogicalOperator::Or => is_truthy,
                    LogicalOperator::Coalesce => !left.is_null(),
                    LogicalOperator::And => !is_truthy,
                };
                if keep_left {
                    left
                } else {
                    self.expr_to_initial_json_in(&logical.right, view)
                }
            }
            Expression::ConditionalExpression(cond) => {
                let t = self.expr_to_initial_json_in(&cond.test, view);
                let is_truthy =
                    !matches!(&t, serde_json::Value::Null | serde_json::Value::Bool(false))
                        && t.as_f64() != Some(0.0)
                        && t.as_str() != Some("");
                let branch = if is_truthy { &cond.consequent } else { &cond.alternate };
                self.expr_to_initial_json_in(branch, view)
            }
            _ => serde_json::Value::Null,
        }
    }

    pub(super) fn is_static_expr(&self, expr: &Expression<'a>) -> bool {
        self.is_static_expr_in(expr, self.scope.view)
    }

    /// [`Self::is_static_expr`] for an expression written at `view`.
    pub(super) fn is_static_expr_in(&self, expr: &Expression<'a>, view: View) -> bool {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::Identifier(ident) => matches!(
                self.bound_in(ident.name.as_str(), view).map(|bound| bound.value),
                Some(
                    BoundValue::String(_)
                        | BoundValue::Number(_)
                        | BoundValue::Bool(_)
                        | BoundValue::Null
                )
            ),
            Expression::ArrayExpression(arr) => arr.elements.iter().all(|el| match el {
                ArrayExpressionElement::SpreadElement(_) => false,
                ArrayExpressionElement::Elision(_) => true,
                _ => el.as_expression().map_or(false, |e| self.is_static_expr_in(e, view)),
            }),
            Expression::ObjectExpression(obj) => obj.properties.iter().all(|p| match p {
                ObjectPropertyKind::ObjectProperty(prop) => {
                    self.is_static_expr_in(&prop.value, view)
                }
                _ => false,
            }),
            Expression::TemplateLiteral(tpl) => {
                tpl.expressions.iter().all(|e| self.is_static_expr_in(e, view))
            }
            _ => false,
        }
    }

    /// Reads a statically-known string attribute off a JSX element.
    ///
    /// Only literal forms resolve: an attribute whose value is a dynamic
    /// expression has no compile-time string and yields `None`.
    pub(super) fn static_attribute_value(
        &self,
        elem: &JSXElement<'a>,
        name: &str,
    ) -> Option<Cow<'a, str>> {
        for attr in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(jsx_attr) = attr else {
                continue;
            };
            let attr_name = match &jsx_attr.name {
                JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            if attr_name != name {
                continue;
            }
            return match &jsx_attr.value {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
                    JSXExpression::NumericLiteral(n) => Some(number_text(n)),
                    _ => None,
                },
                _ => None,
            };
        }
        None
    }

    /// Why `e` is a number whenever it has a value -- "a number", "an
    /// arithmetic result", "a `.length`", "state that starts as a number",
    /// "a numeric constant" -- or `None` when nothing says so. Syntax, plus
    /// what the compiler already knows about names: a prop or constant bound
    /// to a number or to such an expression, and state whose initial value
    /// is a number.
    pub(super) fn known_numeric(&self, e: &'a Expression<'a>) -> Option<&'static str> {
        self.known_numeric_within(e, 8, self.scope.view)
    }

    /// [`Self::known_numeric`] for an expression written at `view`,
    /// following at most `depth` names (constants can name each other in a
    /// cycle).
    pub(super) fn known_numeric_within(
        &self,
        e: &'a Expression<'a>,
        depth: usize,
        view: View,
    ) -> Option<&'static str> {
        use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
        if depth == 0 {
            return None;
        }
        match e.get_inner_expression() {
            Expression::NumericLiteral(_) => Some("a number"),
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::UnaryNegation
                | UnaryOperator::UnaryPlus
                | UnaryOperator::BitwiseNot => Some("an arithmetic result"),
                _ => None,
            },
            Expression::BinaryExpression(bin) => match bin.operator {
                BinaryOperator::Subtraction
                | BinaryOperator::Multiplication
                | BinaryOperator::Division
                | BinaryOperator::Remainder
                | BinaryOperator::Exponential => Some("an arithmetic result"),
                // `+` concatenates as soon as either side is a string.
                BinaryOperator::Addition
                    if self.known_numeric_within(&bin.left, depth, view).is_some()
                        && self.known_numeric_within(&bin.right, depth, view).is_some() =>
                {
                    Some("an arithmetic result")
                }
                _ => None,
            },
            Expression::StaticMemberExpression(mem)
                if matches!(mem.property.name.as_str(), "length" | "size") =>
            {
                Some("a `.length`")
            }
            Expression::CallExpression(call) => match call.callee.get_inner_expression() {
                Expression::StaticMemberExpression(mem)
                    if matches!(
                        mem.property.name.as_str(),
                        "indexOf" | "lastIndexOf" | "findIndex"
                    ) =>
                {
                    Some("an index")
                }
                Expression::StaticMemberExpression(mem) if matches!(mem.object.get_inner_expression(), Expression::Identifier(id) if id.name == "Math") => {
                    Some("a `Math` result")
                }
                Expression::Identifier(id)
                    if matches!(id.name.as_str(), "parseInt" | "parseFloat" | "Number") =>
                {
                    Some("a parsed number")
                }
                _ => None,
            },
            Expression::Identifier(id) => {
                let name = id.name.as_str();
                match self.bound_in(name, view) {
                    Some(Bound { value: BoundValue::Number(_), .. }) => {
                        return Some("a numeric constant")
                    }
                    Some(Bound { value: BoundValue::Expression(inner), view }) => {
                        return self.known_numeric_within(inner, depth - 1, view);
                    }
                    Some(_) => return None,
                    None => {}
                }
                let named = self.binding_named_within(name, view.body);
                if let Some((body, Binding::ModuleValue { init: Some(constant) })) = named {
                    let module_scope = View { frame: None, body: Some(body) };
                    return self
                        .known_numeric_within(constant, depth - 1, module_scope)
                        .map(|_| "a numeric constant");
                }
                // A state value by its key; a bare name is its own key.
                let key = match named {
                    Some((_, Binding::StateValue { key })) => key.as_str(),
                    _ => name,
                };
                if let Some(spec) = self.state.repeater_scoped.get(key) {
                    if spec.default_cel.has_const_expr() {
                        let c = spec.default_cel.const_expr();
                        if c.has_int64_value() || c.has_double_value() || c.has_uint64_value() {
                            return Some("state that starts as a number");
                        }
                    }
                }
                if let Some(reason) = self.cel_derived_known_numeric(key) {
                    return Some(reason);
                }
                matches!(self.state.initial.get(key), Some(serde_json::Value::Number(_)))
                    .then_some("state that starts as a number")
            }
            _ => None,
        }
    }

    /// The truth value of a ternary's test when it is decided at compile
    /// time: a name bound to a literal prop or constant -- a string, a
    /// number, a boolean, `null` -- or to markup, which is an object and so
    /// true (`{icon ? <Slot>{icon}</Slot> : null}`).
    pub(super) fn static_truthiness(&self, test: &'a Expression<'a>) -> Option<bool> {
        if let Expression::StaticMemberExpression(m) = test.without_parentheses() {
            if let Some(bound) = self.bound_member(m) {
                if let Some(t) = super::static_eval::bound_truthiness(bound.value) {
                    return Some(t);
                }
            }
        }
        self.static_truthiness_in(test, self.scope.view)
    }
}
