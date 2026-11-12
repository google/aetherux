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

//! JSX child-position render helpers / component calls (`{renderBadge(x)}`,
//! `{Price({ cents })}`), static JSX lookup maps & arrays (`{VIEWS[tab]}`,
//! `{STEPS[idx].panel}`, `{VIEWS[tab] ?? <Fallback />}`), nested-JSX detection
//! for `<Text>` / inline containers, and shared bound-value rendering.

use super::{
    cel_binary, cel_int, cel_not, cel_string, cel_unary, collect_pattern_bindings, components,
    ident_expr, limits, modules, Argument, AstBuilder, Binding, BindingIdentifier, BindingPattern,
    Bound, BoundValue, CallExpression, ChainElement, CloneIn, CompileError, DiagnosticCode,
    Expression, FrameBinding, Function, FunctionType, GetSpan, HashMap, HashSet, JSXAttributeItem,
    JSXAttributeName, JSXAttributeValue, LogicalOperator, Lowerer, ModuleId, Parent, PathSeg,
    ProtoExpr, Span, SpreadShape, View,
};

enum StaticLookupSource<'a> {
    Object(Vec<(&'a str, Bound<'a>)>),
    Array(Vec<Bound<'a>>),
}

struct DecomposedJsxLookup<'a> {
    target: &'a Expression<'a>,
    key_expr: &'a Expression<'a>,
    trailing_props: Vec<&'a str>,
    fallback: Option<(LogicalOperator, &'a Expression<'a>)>,
}

impl<'a> Lowerer<'a> {
    /// Renders what a name in render position was bound to, where it was
    /// written: static text for a string or number, nothing for a boolean
    /// or `null`, and markup or an expression in the view it was written in
    /// -- the caller's, for a prop -- so its tags, names and diagnostics
    /// are the caller's. Several children render in place, in order.
    pub(super) fn lower_bound(
        &mut self,
        parent: &mut Parent<'_, '_>,
        bound: Bound<'a>,
    ) -> Result<(), CompileError> {
        match bound.value {
            BoundValue::String(s) => self.text_node(parent, s),
            BoundValue::Number(n) => self.text_node(parent, &n.to_string()),
            // `follow` never returns a callback parameter.
            BoundValue::Bool(_) | BoundValue::Null | BoundValue::Local | BoundValue::PropMap(_) => {
            }
            BoundValue::JsxElement(el) => {
                return self.within_view(bound.view, |this| this.lower_jsx_element(parent, el));
            }
            BoundValue::JsxFragment(frag) => {
                return self.within_view(bound.view, |this| this.lower_jsx_fragment(parent, frag));
            }
            BoundValue::JsxChildren(children) => {
                return self.within_view(bound.view, |this| {
                    for child in children {
                        this.lower_jsx_child(parent, child)?;
                    }
                    Ok(())
                });
            }
            BoundValue::Expression(inner) => {
                return self
                    .within_view(bound.view, |this| this.lower_jsx_expression(parent, inner));
            }
        }
        Ok(())
    }

    /// Synthesizes a CEL boolean expression for HTML5 Constraint Validation
    /// (`checkValidity()`) from an input element's validation attributes,
    /// evaluated against `$event.value`: a static `required`
    /// (`size(value) > 0`) and a static `pattern` (the whole value matches,
    /// or it is empty), on a text-like input (`type` absent or `text`,
    /// `search`, `tel`, `password`). `None` -- `checkValidity()` then has no
    /// typed form -- for anything else that bears on validity.
    pub(super) fn compute_input_validity(
        &self,
        attrs: &'a [JSXAttributeItem<'a>],
    ) -> Option<ProtoExpr> {
        let mut constraints: Vec<ProtoExpr> = Vec::new();
        for item in attrs {
            let JSXAttributeItem::Attribute(attr) = item else {
                return None;
            };
            let JSXAttributeName::Identifier(ident) = &attr.name else {
                continue;
            };
            let static_text = || match &attr.value {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    c.expression.as_expression().and_then(|e| self.static_command_text(e))
                }
                _ => None,
            };
            let static_flag = || match &attr.value {
                None | Some(JSXAttributeValue::StringLiteral(_)) => Some(true),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression().and_then(|e| self.static_command_json(e)) {
                        Some(serde_json::Value::Bool(on)) => Some(on),
                        _ => None,
                    }
                }
                _ => None,
            };
            let value = || ident_expr("$event.value");
            match ident.name.as_str() {
                "type" => {
                    if !matches!(static_text()?.as_str(), "text" | "search" | "tel" | "password") {
                        return None;
                    }
                }
                "required" => {
                    if static_flag()? {
                        let size = cel_unary("size", value());
                        constraints.push(cel_binary("_>_", size, cel_int(0)));
                    }
                }
                "pattern" => {
                    let whole = format!("^(?:{})$", static_text()?);
                    let empty = cel_binary("_==_", cel_unary("size", value()), cel_int(0));
                    let matches = cel_binary("matches", value(), cel_string(&whole));
                    constraints.push(cel_binary("_||_", empty, matches));
                }
                "disabled" | "readOnly" | "readonly" => {
                    if static_flag()? {
                        return None;
                    }
                }
                "minLength" | "minlength" | "maxLength" | "maxlength" | "min" | "max" | "step"
                | "multiple" => return None,
                _ => {}
            }
        }
        let mut iter = constraints.into_iter();
        let Some(first) = iter.next() else {
            let mut always = ProtoExpr::new();
            always.const_expr_mut().set_bool_value(true);
            return Some(always);
        };
        Some(iter.fold(first, |acc, next| cel_binary("_&&_", acc, next)))
    }

    /// Whether `bound` renders JSX markup (directly or through nested static
    /// objects/arrays/expressions).
    pub(super) fn bound_renders_jsx(&self, bound: Bound<'a>, depth: u8) -> bool {
        if depth == 0 {
            return false;
        }
        match bound.value {
            BoundValue::JsxElement(_) | BoundValue::JsxFragment(_) | BoundValue::JsxChildren(_) => {
                true
            }
            BoundValue::PropMap(props) => {
                props.iter().any(|&(_, b)| self.bound_renders_jsx(b, depth - 1))
            }
            BoundValue::Expression(inner) => {
                self.component_choice_in(inner, bound.view, usize::from(depth)).is_some()
                    || self.expr_renders_jsx_in(inner, bound.view, depth - 1)
                    || self.resolve_static_object_entries(inner, bound.view).is_some_and(|sub| {
                        sub.into_iter().any(|(_, sb)| self.bound_renders_jsx(sb, depth - 1))
                    })
                    || self.resolve_static_array_elements(inner, bound.view).is_some_and(|sub| {
                        sub.into_iter().any(|sb| self.bound_renders_jsx(sb, depth - 1))
                    })
            }
            _ => false,
        }
    }

    /// Whether `expr` evaluated at `view` renders JSX nodes rather than a pure
    /// scalar text binding: JSX literals, bindings holding JSX, ternaries /
    /// logical expressions with JSX branches, static JSX lookup maps/arrays,
    /// repeater `.map` calls, `Platform.select` JSX, or JSX render-helper /
    /// component calls (`{renderBadge(x)}`, `{Price({ cents })}`).
    pub(super) fn expr_renders_jsx_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: u8,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        match expr.get_inner_expression() {
            Expression::JSXElement(_) | Expression::JSXFragment(_) => true,
            Expression::Identifier(id) => self
                .bound_in(id.name.as_str(), view)
                .is_some_and(|bound| self.bound_renders_jsx(bound, depth - 1)),
            Expression::ConditionalExpression(cond) => {
                self.expr_renders_jsx_in(&cond.consequent, view, depth - 1)
                    || self.expr_renders_jsx_in(&cond.alternate, view, depth - 1)
            }
            Expression::LogicalExpression(log) => match log.operator {
                LogicalOperator::And => self.expr_renders_jsx_in(&log.right, view, depth - 1),
                LogicalOperator::Or | LogicalOperator::Coalesce => {
                    self.expr_renders_jsx_in(&log.left, view, depth - 1)
                        || self.expr_renders_jsx_in(&log.right, view, depth - 1)
                }
            },
            Expression::StaticMemberExpression(mem) => {
                if let Expression::Identifier(obj_id) = mem.object.without_parentheses() {
                    let full_path = format!("{}.{}", obj_id.name.as_str(), mem.property.name);
                    if let Some(bound) = self.bound_in(&full_path, view) {
                        return self.bound_renders_jsx(bound, depth - 1);
                    }
                }
                self.has_static_jsx_lookup_in(expr, view, depth - 1)
            }
            Expression::ComputedMemberExpression(_) => {
                self.has_static_jsx_lookup_in(expr, view, depth - 1)
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.call_renders_jsx_in(call, view),
                ChainElement::ComputedMemberExpression(_)
                | ChainElement::StaticMemberExpression(_) => {
                    self.has_static_jsx_lookup_in(expr, view, depth - 1)
                }
                _ => false,
            },
            Expression::CallExpression(call) => self.call_renders_jsx_in(call, view),
            _ => false,
        }
    }

    fn call_renders_jsx_in(&self, call: &'a CallExpression<'a>, view: View) -> bool {
        if self.resolve_jsx_callee_in(call, view).is_some() {
            return true;
        }
        if let Expression::StaticMemberExpression(mem) = call.callee.get_inner_expression() {
            let method = mem.property.name.as_str();
            if method == "map" || method == "flatMap" {
                if let Some(cb) = call.arguments.first().and_then(|a| a.as_expression()) {
                    return components::expression_contains_jsx(cb);
                }
            }
            if method == "select" && call.arguments.len() == 1 {
                if let Some(arg) = call.arguments[0].as_expression() {
                    return components::expression_contains_jsx(arg);
                }
            }
        }
        false
    }

    /// Resolves `call.callee` in `view` to `(callee_name, comp_func, module)`
    /// when `call` invokes a JSX-returning render helper or component function
    /// in JSX child position (`{renderBadge(x)}` or `{Price({ cents })}`).
    fn resolve_jsx_callee_in(
        &self,
        call: &'a CallExpression<'a>,
        view: View,
    ) -> Option<(&'a str, &'a Function<'a>, ModuleId)> {
        if call.arguments.iter().any(|arg| matches!(arg, Argument::SpreadElement(_))) {
            return None;
        }
        match call.callee.get_inner_expression() {
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if self.is_callback_local(name, view) {
                    return None;
                }
                if let Some(bound) = self.bound_in(name, view) {
                    if let BoundValue::Expression(fn_expr) = bound.value {
                        let fn_module = self.body_module(bound.view.body);
                        if let Some((choice_name, func, mod_id)) =
                            self.single_component_from_expr(fn_expr, bound.view)
                        {
                            return Some((choice_name, func, mod_id));
                        }
                        if components::is_function_valued(Some(fn_expr))
                            && components::initializer_contains_jsx(Some(fn_expr))
                        {
                            let func = self.expr_to_jsx_function(fn_expr, ident.span, name)?;
                            return Some((name, func, fn_module));
                        }
                    }
                }
                if let Some((_, Binding::Component { func, module })) =
                    self.binding_named_within(name, view.body)
                {
                    if *module == ModuleId::ROUTE
                        && self.components.root.is_some_and(|root| std::ptr::eq(root, *func))
                    {
                        return None;
                    }
                    return Some((name, *func, *module));
                }
                let (func, module) = self.resolve_component_in(name, view)?;
                if components::declaration_contains_jsx(func) {
                    return Some((name, func, module));
                }
                None
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some(ns_mod) = self.resolve_expr_namespace(&mem.object, view.body) {
                    let prop = mem.property.name.as_str();
                    let &(func, module) =
                        self.graph.modules[ns_mod.index()].exported_callables.get(prop)?;
                    if components::declaration_contains_jsx(func) {
                        return Some((prop, func, module));
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn single_component_from_expr(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<(&'a str, &'a Function<'a>, ModuleId)> {
        match self.component_choice_in(expr, view, 8)? {
            components::ComponentChoice::One { name, func, module } => Some((name, func, module)),
            _ => None,
        }
    }

    fn expr_to_jsx_function(
        &self,
        expr: &'a Expression<'a>,
        id_span: Span,
        name: &'a str,
    ) -> Option<&'a Function<'a>> {
        let builder = AstBuilder::new(self.allocator);
        let id = BindingIdentifier::new(id_span, name, &builder);
        let (inner, _) = modules::unwrap_callable_expr(expr);
        match inner {
            Expression::ArrowFunctionExpression(arrow) => {
                Some(modules::arrow_to_function(arrow, Some(id), self.allocator))
            }
            Expression::FunctionExpression(func) => {
                let mut copy = func.as_ref().clone_in_with_semantic_ids(self.allocator);
                copy.r#type = FunctionType::FunctionDeclaration;
                copy.id = Some(id);
                Some(self.allocator.alloc(copy))
            }
            _ => None,
        }
    }

    /// Lowers a direct render-helper or component call in JSX child position
    /// (`{renderBadge(item)}` or `{Price({ cents: 1999 })}`).
    pub(super) fn try_lower_jsx_call_expression(
        &mut self,
        parent: &mut Parent<'_, '_>,
        call: &'a CallExpression<'a>,
    ) -> Result<bool, CompileError> {
        let here = self.scope.view;
        let Some((callee_name, comp_func, module)) = self.resolve_jsx_callee_in(call, here) else {
            return Ok(false);
        };

        if let Some(position) =
            self.walk.inline_stack.iter().position(|&(_, active_module, active)| {
                active_module == module
                    && (std::ptr::eq(active, comp_func)
                        || (comp_func.span != Span::default() && active.span == comp_func.span))
            })
        {
            let cycle: Vec<&str> = self.walk.inline_stack[position..]
                .iter()
                .map(|(name, _, _)| *name)
                .chain(std::iter::once(callee_name))
                .collect();
            let message = format!(
                "Function `{callee_name}` renders itself ({}). Render helpers and components are inlined at compile time and cannot be recursive.",
                cycle.join(" \u{2192} ")
            );
            return Err(self.fatal_at(
                DiagnosticCode::RecursiveComponent,
                message,
                call.span,
                "Components and JSX render helpers are expanded statically at each call site, so recursive trees cannot be compiled. Render repeated structures with `.map()` over data instead.",
            ));
        }
        if self.walk.inline_stack.len() >= limits::MAX_ELEMENT_DEPTH as usize {
            let message = format!(
                "Components are inlined {} levels deep here; the compiler accepts at most {}.",
                self.walk.inline_stack.len() + 1,
                limits::MAX_ELEMENT_DEPTH
            );
            return Err(self.fatal_at(
                DiagnosticCode::NestingLimitExceeded,
                message,
                call.span,
                limits::LimitKind::Element.explanation(),
            ));
        }

        let lexical_next = self.lexical_enclosing_frame(module, comp_func);
        let callee_body = comp_func
            .scope_id
            .get()
            .and_then(|s| self.lexical_enclosing_body(module, s, self.scope.bodies.len()))
            .or_else(|| Some(self.graph.modules[module.index()].root_body));
        let callee_view = View { frame: lexical_next, body: callee_body };

        let mut scope = HashMap::new();
        for (idx, param) in comp_func.params.items.iter().enumerate() {
            let arg_expr = call.arguments.get(idx).and_then(|a| a.as_expression());
            self.bind_positional_jsx_call_param(
                module,
                callee_name,
                &param.pattern,
                arg_expr,
                here,
                callee_view,
                &mut scope,
            );
        }

        let caller_module = self.walk.module.index() as u16;
        let previous_inline_frame = self.walk.inline_frame;
        let previous_span = self.walk.current_span;
        self.walk.inline_frame = self.span_table.push_inline_frame(
            previous_inline_frame,
            caller_module,
            call.span.start,
            call.span.end,
        );
        let previous_module = self.enter_module(module);
        if module != ModuleId::ROUTE {
            self.demand_reads(module, false, |reads| {
                oxc_ast_visit::Visit::visit_function(
                    reads,
                    comp_func,
                    oxc_syntax::scope::ScopeFlags::Function,
                )
            });
        }
        if module != ModuleId::ROUTE
            && !self.walk.inlined.iter().any(|&(m, f)| m == module && std::ptr::eq(f, comp_func))
        {
            self.walk.inlined.push((module, comp_func));
        }
        let params = self.push_lexical_call_frame(scope, lexical_next);
        self.walk.inline_stack.push((callee_name, module, comp_func));
        let instance = self.next_instance_path(callee_name);
        self.walk.instances.push(instance);
        let first = parent.mark();
        let result = self.compile_function_body(comp_func, Some(params), parent);
        self.walk.instances.pop();
        self.walk.inline_stack.pop();
        self.pop_frame();
        self.enter_module(previous_module);
        self.walk.inline_frame = previous_inline_frame;
        self.walk.current_span = previous_span;
        result?;

        parent.for_each_since(first, |node| node.set_lfh(aether_common::LFH_PREFIX));
        Ok(true)
    }

    fn bind_positional_jsx_call_param(
        &mut self,
        module: ModuleId,
        callee_name: &str,
        pattern: &'a BindingPattern<'a>,
        arg_expr: Option<&'a Expression<'a>>,
        caller_view: View,
        callee_view: View,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let is_omitted = arg_expr.is_none_or(|e| {
            matches!(e.without_parentheses(), Expression::Identifier(id) if id.name == "undefined")
        });

        let (inner_pat, top_default) = match pattern {
            BindingPattern::AssignmentPattern(assign) => (&assign.left, Some(&assign.right)),
            other => (other, None),
        };

        let effective_bound = if !is_omitted {
            arg_expr.map(|expr| self.call_arg_to_bound(expr, caller_view))
        } else {
            top_default.map(|def| self.call_arg_to_bound(def, callee_view))
        };

        if let BindingPattern::BindingIdentifier(id) = inner_pat {
            self.classify_in(module, id.symbol_id.get(), Binding::Prop);
            if let Some(Bound { value: BoundValue::PropMap(entries), .. }) = effective_bound {
                for &(k, v) in entries {
                    let dotted = self.allocator.alloc_str(&format!("{}.{}", id.name, k));
                    scope.insert(dotted, FrameBinding::written_at(v));
                }
            }
            let fb = match effective_bound {
                Some(b) => FrameBinding::written_at(b),
                None => FrameBinding::own(BoundValue::Null),
            };
            scope.insert(id.name.as_str(), fb);
            return;
        }

        let bindings = collect_pattern_bindings(inner_pat);
        let top_named_keys: HashSet<&'a str> = bindings
            .iter()
            .filter(|b| !b.is_rest)
            .filter_map(|b| match b.path.first() {
                Some(PathSeg::Prop(k)) => Some(*k),
                _ => None,
            })
            .collect();

        for binding in bindings {
            if binding.is_rest {
                if binding.path.is_empty() {
                    if let Some(Bound { value: BoundValue::PropMap(entries), .. }) = effective_bound
                    {
                        let rest_pairs: Vec<(&'a str, Bound<'a>)> = entries
                            .iter()
                            .copied()
                            .filter(|&(k, _)| !top_named_keys.contains(k))
                            .collect();
                        for &(k, v) in &rest_pairs {
                            let dotted =
                                self.allocator.alloc_str(&format!("{}.{}", binding.name, k));
                            scope.insert(dotted, FrameBinding::written_at(v));
                        }
                        let rest_slice = self.allocator.alloc_slice_copy(&rest_pairs);
                        scope.insert(
                            binding.name,
                            FrameBinding::own(BoundValue::PropMap(rest_slice)),
                        );
                        self.classify_in(module, binding.symbol, Binding::Prop);
                    }
                    continue;
                }
                let previous = self.enter_module(module);
                let span = binding
                    .symbol
                    .map(|symbol| self.module().scoping.symbol_span(symbol))
                    .unwrap_or_else(|| pattern.span());
                self.report_spread_not_carried(
                    SpreadShape::RestParam { tag: callee_name, name: binding.name },
                    span,
                );
                self.enter_module(previous);
                continue;
            }
            let projected = effective_bound.and_then(|passed| {
                self.within_view(passed.view, |this| {
                    this.project_bound_value(&passed.value, &binding.path)
                        .map(|val| (val, passed.view))
                })
            });
            let fb = match projected {
                Some((value, view)) => FrameBinding { value, view: Some(view) },
                None => match binding.default {
                    Some(def) => FrameBinding::written_at(self.call_arg_to_bound(def, callee_view)),
                    None => FrameBinding::own(BoundValue::Null),
                },
            };
            self.classify_in(module, binding.symbol, Binding::Prop);
            scope.insert(binding.name, fb);
        }
    }

    fn call_arg_to_bound(&self, expr: &'a Expression<'a>, view: View) -> Bound<'a> {
        let unwrapped = expr.without_parentheses();
        if matches!(unwrapped, Expression::ObjectExpression(_)) {
            let mut spread_entries = Vec::new();
            if self.expand_spread_props(unwrapped, view, &mut spread_entries) {
                let mut prop_entries: HashMap<&'a str, Bound<'a>> =
                    HashMap::with_capacity(spread_entries.len());
                for (k, bound, _) in spread_entries {
                    prop_entries.insert(k, bound);
                }
                let mut sorted: Vec<(&'a str, Bound<'a>)> = prop_entries.into_iter().collect();
                sorted.sort_by_key(|(k, _)| *k);
                let entries = self.allocator.alloc_slice_copy(&sorted);
                return Bound { value: BoundValue::PropMap(entries), view };
            }
        }
        match unwrapped {
            Expression::JSXElement(el) => Bound { value: BoundValue::JsxElement(el), view },
            Expression::JSXFragment(frag) => Bound { value: BoundValue::JsxFragment(frag), view },
            Expression::StringLiteral(s) => {
                Bound { value: BoundValue::String(s.value.as_str()), view }
            }
            Expression::NumericLiteral(n) => Bound { value: BoundValue::Number(n.value), view },
            Expression::BooleanLiteral(b) => Bound { value: BoundValue::Bool(b.value), view },
            Expression::NullLiteral(_) => Bound { value: BoundValue::Null, view },
            Expression::Identifier(ident) => self
                .bound_in(ident.name.as_str(), view)
                .unwrap_or(Bound { value: BoundValue::Expression(expr), view }),
            _ => Bound { value: BoundValue::Expression(expr), view },
        }
    }

    // =========================================================================
    // Static JSX lookup maps & arrays (`{VIEWS[tab]}`, `{STEPS[idx].panel}`)
    // =========================================================================

    fn decompose_static_jsx_lookup_expr(
        expr: &'a Expression<'a>,
    ) -> Option<DecomposedJsxLookup<'a>> {
        let (core, fallback) = match expr.get_inner_expression() {
            Expression::LogicalExpression(log)
                if matches!(log.operator, LogicalOperator::Coalesce | LogicalOperator::Or) =>
            {
                (&log.left, Some((log.operator, &log.right)))
            }
            other => (other, None),
        };
        let mut trailing_props: Vec<&'a str> = Vec::new();
        let mut cur = core;
        loop {
            match cur.get_inner_expression() {
                Expression::StaticMemberExpression(mem) => {
                    trailing_props.push(mem.property.name.as_str());
                    cur = &mem.object;
                }
                Expression::ComputedMemberExpression(comp) => {
                    trailing_props.reverse();
                    return Some(DecomposedJsxLookup {
                        target: &comp.object,
                        key_expr: &comp.expression,
                        trailing_props,
                        fallback,
                    });
                }
                Expression::ChainExpression(chain) => match &chain.expression {
                    ChainElement::StaticMemberExpression(mem) => {
                        trailing_props.push(mem.property.name.as_str());
                        cur = &mem.object;
                    }
                    ChainElement::ComputedMemberExpression(comp) => {
                        trailing_props.reverse();
                        return Some(DecomposedJsxLookup {
                            target: &comp.object,
                            key_expr: &comp.expression,
                            trailing_props,
                            fallback,
                        });
                    }
                    _ => return None,
                },
                _ => return None,
            }
        }
    }

    fn resolve_lookup_source(
        &self,
        target: &'a Expression<'a>,
        view: View,
    ) -> Option<StaticLookupSource<'a>> {
        if let Some(entries) = self.resolve_static_object_entries(target, view) {
            return Some(StaticLookupSource::Object(entries));
        }
        if let Some(elems) = self.resolve_static_array_elements(target, view) {
            return Some(StaticLookupSource::Array(elems));
        }
        None
    }

    fn project_trailing_props_on_bound(
        &self,
        mut bound: Bound<'a>,
        trailing_props: &[&'a str],
    ) -> Option<Bound<'a>> {
        for &prop in trailing_props {
            bound = match bound.value {
                BoundValue::PropMap(entries) => {
                    entries.iter().rev().find(|&&(k, _)| k == prop).map(|&(_, b)| b)?
                }
                BoundValue::Expression(inner) => {
                    let entries = self.resolve_static_object_entries(inner, bound.view)?;
                    entries.into_iter().rev().find(|(k, _)| *k == prop).map(|(_, b)| b)?
                }
                _ => return None,
            };
        }
        Some(bound)
    }

    fn has_static_jsx_lookup_in(&self, expr: &'a Expression<'a>, view: View, depth: u8) -> bool {
        let Some(DecomposedJsxLookup { target, trailing_props, fallback, .. }) =
            Self::decompose_static_jsx_lookup_expr(expr)
        else {
            return false;
        };
        let Some(source) = self.resolve_lookup_source(target, view) else {
            return false;
        };
        let any_entry_jsx = match source {
            StaticLookupSource::Object(entries) => entries.into_iter().any(|(_, b)| {
                self.project_trailing_props_on_bound(b, &trailing_props)
                    .is_some_and(|pb| self.bound_renders_jsx(pb, depth))
            }),
            StaticLookupSource::Array(elems) => elems.into_iter().any(|b| {
                self.project_trailing_props_on_bound(b, &trailing_props)
                    .is_some_and(|pb| self.bound_renders_jsx(pb, depth))
            }),
        };
        any_entry_jsx || fallback.is_some_and(|(_, fb)| self.expr_renders_jsx_in(fb, view, depth))
    }

    fn bound_triggers_fallback(op: LogicalOperator, bound: Option<Bound<'a>>) -> bool {
        let Some(b) = bound else {
            return true;
        };
        match op {
            LogicalOperator::Coalesce => matches!(b.value, BoundValue::Null),
            LogicalOperator::Or => {
                matches!(super::static_eval::bound_truthiness(b.value), Some(false))
            }
            LogicalOperator::And => false,
        }
    }

    /// Classifies how a lookup table entry `bound` interacts with a `??` / `||`
    /// fallback:
    /// - `None`: the entry always triggers the fallback (never renders on its own).
    /// - `Some(None)`: the entry never triggers the fallback (always active when its key matches).
    /// - `Some(Some(cond))`: the entry is active when `cond` holds at runtime, and falls back when
    ///   `!cond`.
    fn bound_active_cond_for_fallback(
        &mut self,
        op: LogicalOperator,
        bound: Option<Bound<'a>>,
    ) -> Option<Option<ProtoExpr>> {
        let b = bound?;
        if Self::bound_triggers_fallback(op, Some(b)) {
            return None;
        }
        if let BoundValue::Expression(expr) = b.value {
            match expr.without_parentheses() {
                Expression::ConditionalExpression(cond) => {
                    let then_b = self.call_arg_to_bound(&cond.consequent, b.view);
                    let else_b = self.call_arg_to_bound(&cond.alternate, b.view);
                    let then_act = self.bound_active_cond_for_fallback(op, Some(then_b));
                    let else_act = self.bound_active_cond_for_fallback(op, Some(else_b));
                    let test_cel = self.to_proto_cel_in(&cond.test, b.view);
                    return match (then_act, else_act) {
                        (None, None) => None,
                        (Some(None), Some(None)) => Some(None),
                        (Some(t_sub), None) => Some(Some(match t_sub {
                            Some(c) => cel_binary("_&&_", test_cel, c),
                            None => test_cel,
                        })),
                        (None, Some(e_sub)) => {
                            let not_t = cel_not(test_cel);
                            Some(Some(match e_sub {
                                Some(c) => cel_binary("_&&_", not_t, c),
                                None => not_t,
                            }))
                        }
                        (Some(t_sub), Some(e_sub)) => {
                            let t_branch = match t_sub {
                                Some(c) => cel_binary("_&&_", test_cel.clone(), c),
                                None => test_cel.clone(),
                            };
                            let not_t = cel_not(test_cel);
                            let e_branch = match e_sub {
                                Some(c) => cel_binary("_&&_", not_t, c),
                                None => not_t,
                            };
                            Some(Some(cel_binary("_||_", t_branch, e_branch)))
                        }
                    };
                }
                Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                    let right_b = self.call_arg_to_bound(&log.right, b.view);
                    let right_act = self.bound_active_cond_for_fallback(op, Some(right_b))?;
                    let left_cel = self.to_proto_cel_in(&log.left, b.view);
                    return Some(Some(match right_act {
                        Some(c) => cel_binary("_&&_", left_cel, c),
                        None => left_cel,
                    }));
                }
                _ => {}
            }
        }
        Some(None)
    }

    /// Lowers a static JSX lookup map or array indexed in JSX child position:
    /// `{VIEWS[tab]}`, `{STEPS[idx].panel}`, or `{VIEWS[tab] ?? <Fallback />}`.
    /// Returns `Ok(false)` when neither the lookup entries nor the fallback
    /// contain JSX markup so value-only tables continue lowering via CEL `_[_]`.
    pub(super) fn try_lower_static_jsx_lookup(
        &mut self,
        parent: &mut Parent<'_, '_>,
        expr: &'a Expression<'a>,
    ) -> Result<bool, CompileError> {
        let view = self.scope.view;
        let Some(DecomposedJsxLookup { target, key_expr, trailing_props, fallback }) =
            Self::decompose_static_jsx_lookup_expr(expr)
        else {
            return Ok(false);
        };
        let Some(source) = self.resolve_lookup_source(target, view) else {
            return Ok(false);
        };

        match source {
            StaticLookupSource::Object(raw_entries) => {
                let mut projected: Vec<(&'a str, Option<Bound<'a>>)> =
                    Vec::with_capacity(raw_entries.len());
                let mut any_jsx = false;
                for (k, b) in raw_entries {
                    let pb = self.project_trailing_props_on_bound(b, &trailing_props);
                    if let Some(pb_val) = pb {
                        if self.bound_renders_jsx(pb_val, 8) {
                            any_jsx = true;
                        }
                    }
                    projected.push((k, pb));
                }
                if !any_jsx
                    && !fallback.is_some_and(|(_, fb)| self.expr_renders_jsx_in(fb, view, 8))
                {
                    return Ok(false);
                }

                if let Some(static_key) = self.extract_static_expr_value_in(key_expr, view) {
                    let matched = projected
                        .into_iter()
                        .rev()
                        .find(|(k, _)| *k == static_key.as_ref())
                        .and_then(|(_, pb)| pb);
                    if let Some((op, fb_expr)) = fallback {
                        match self.bound_active_cond_for_fallback(op, matched) {
                            None => {
                                self.lower_jsx_expression(parent, fb_expr)?;
                                return Ok(true);
                            }
                            Some(Some(active_cond)) => {
                                if let Some(pb) = matched {
                                    self.lower_bound(parent, pb)?;
                                }
                                let fb_guard = cel_not(active_cond);
                                let start = parent.mark();
                                self.under_guard(&fb_guard, |this| {
                                    this.lower_jsx_expression(parent, fb_expr)
                                })?;
                                if parent.rendered_since(start) {
                                    parent.guard_since(start, fb_guard);
                                }
                                return Ok(true);
                            }
                            Some(None) => {}
                        }
                    }
                    if let Some(pb) = matched {
                        self.lower_bound(parent, pb)?;
                    }
                    return Ok(true);
                }

                let mut key_cel = self.to_proto_cel_in(key_expr, view);
                if projected.iter().any(|(k, _)| k.parse::<f64>().is_ok()) {
                    let mut call_expr = ProtoExpr::new();
                    let mut call = call_expr.call_expr_mut();
                    call.set_function("String");
                    call.args_mut().push(key_cel);
                    key_cel = call_expr;
                }

                let mut non_fallback_conds: Vec<ProtoExpr> = Vec::new();
                for (key_str, pb_opt) in projected {
                    let eq_cond = cel_binary("_==_", key_cel.clone(), cel_string(key_str));
                    if let Some((op, _)) = fallback {
                        match self.bound_active_cond_for_fallback(op, pb_opt) {
                            None => continue,
                            Some(None) => non_fallback_conds.push(eq_cond.clone()),
                            Some(Some(active_cond)) => {
                                non_fallback_conds.push(cel_binary(
                                    "_&&_",
                                    eq_cond.clone(),
                                    active_cond,
                                ));
                            }
                        }
                    }
                    if let Some(pb) = pb_opt {
                        let start = parent.mark();
                        self.under_guard(&eq_cond, |this| this.lower_bound(parent, pb))?;
                        if parent.rendered_since(start) {
                            parent.guard_since(start, eq_cond);
                        }
                    }
                }

                if let Some((_, fb_expr)) = fallback {
                    let fb_guard = non_fallback_conds
                        .into_iter()
                        .map(cel_not)
                        .reduce(|acc, c| cel_binary("_&&_", acc, c));
                    let start = parent.mark();
                    match &fb_guard {
                        Some(guard) => self.under_guard(guard, |this| {
                            this.lower_jsx_expression(parent, fb_expr)
                        })?,
                        None => self.lower_jsx_expression(parent, fb_expr)?,
                    }
                    if let Some(guard) = fb_guard {
                        if parent.rendered_since(start) {
                            parent.guard_since(start, guard);
                        }
                    }
                }
                Ok(true)
            }
            StaticLookupSource::Array(raw_elems) => {
                let mut projected: Vec<Option<Bound<'a>>> = Vec::with_capacity(raw_elems.len());
                let mut any_jsx = false;
                for b in raw_elems {
                    let pb = self.project_trailing_props_on_bound(b, &trailing_props);
                    if let Some(pb_val) = pb {
                        if self.bound_renders_jsx(pb_val, 8) {
                            any_jsx = true;
                        }
                    }
                    projected.push(pb);
                }
                if !any_jsx
                    && !fallback.is_some_and(|(_, fb)| self.expr_renders_jsx_in(fb, view, 8))
                {
                    return Ok(false);
                }

                if let Some(static_idx) = self.extract_static_int_in(key_expr, view) {
                    let matched = usize::try_from(static_idx)
                        .ok()
                        .and_then(|i| projected.get(i).copied().flatten());
                    if let Some((op, fb_expr)) = fallback {
                        match self.bound_active_cond_for_fallback(op, matched) {
                            None => {
                                self.lower_jsx_expression(parent, fb_expr)?;
                                return Ok(true);
                            }
                            Some(Some(active_cond)) => {
                                if let Some(pb) = matched {
                                    self.lower_bound(parent, pb)?;
                                }
                                let fb_guard = cel_not(active_cond);
                                let start = parent.mark();
                                self.under_guard(&fb_guard, |this| {
                                    this.lower_jsx_expression(parent, fb_expr)
                                })?;
                                if parent.rendered_since(start) {
                                    parent.guard_since(start, fb_guard);
                                }
                                return Ok(true);
                            }
                            Some(None) => {}
                        }
                    }
                    if let Some(pb) = matched {
                        self.lower_bound(parent, pb)?;
                    }
                    return Ok(true);
                }

                let key_cel = self.to_proto_cel_in(key_expr, view);
                let mut non_fallback_conds: Vec<ProtoExpr> = Vec::new();
                for (idx, pb_opt) in projected.into_iter().enumerate() {
                    let eq_cond = cel_binary("_==_", key_cel.clone(), cel_int(idx as i64));
                    if let Some((op, _)) = fallback {
                        match self.bound_active_cond_for_fallback(op, pb_opt) {
                            None => continue,
                            Some(None) => non_fallback_conds.push(eq_cond.clone()),
                            Some(Some(active_cond)) => {
                                non_fallback_conds.push(cel_binary(
                                    "_&&_",
                                    eq_cond.clone(),
                                    active_cond,
                                ));
                            }
                        }
                    }
                    if let Some(pb) = pb_opt {
                        let start = parent.mark();
                        self.under_guard(&eq_cond, |this| this.lower_bound(parent, pb))?;
                        if parent.rendered_since(start) {
                            parent.guard_since(start, eq_cond);
                        }
                    }
                }

                if let Some((_, fb_expr)) = fallback {
                    let fb_guard = non_fallback_conds
                        .into_iter()
                        .map(cel_not)
                        .reduce(|acc, c| cel_binary("_&&_", acc, c));
                    let start = parent.mark();
                    match &fb_guard {
                        Some(guard) => self.under_guard(guard, |this| {
                            this.lower_jsx_expression(parent, fb_expr)
                        })?,
                        None => self.lower_jsx_expression(parent, fb_expr)?,
                    }
                    if let Some(guard) = fb_guard {
                        if parent.rendered_since(start) {
                            parent.guard_since(start, guard);
                        }
                    }
                }
                Ok(true)
            }
        }
    }
}
