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

    pub(super) fn extract_static_int_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<isize> {
        match expr.get_inner_expression() {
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

    fn expr_to_bound_in(&self, expr: &'a Expression<'a>, view: View) -> Bound<'a> {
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
