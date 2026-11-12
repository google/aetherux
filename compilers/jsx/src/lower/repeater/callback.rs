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

//! Render callbacks: the `(item, index) => <Row />` a repeater maps
//! with -- its key, its parameters bound per item, and the markup it
//! returns. Moved verbatim from `repeater.rs`.

use super::*;

impl<'a> Lowerer<'a> {
    /// The CEL for the `key={...}` on the element a render callback returns
    /// (`items.map(item => <Row key={item.id} />)`): the repeater's
    /// per-item identity, which names each instance by key rather than by
    /// position so a reorder or removal keeps the survivors. It is lowered
    /// in the callback's frame, as its markup is. A key the CEL lowerer
    /// cannot express is left off and the repeater falls back to positional
    /// ids; nothing is reported, since `key` never changed what renders.
    pub(in crate::lower) fn render_callback_key(
        &mut self,
        callback: &RenderCallback<'a>,
    ) -> Option<ProtoExpr> {
        for branch in &callback.branches {
            let Expression::JSXElement(elem) = branch.expr.without_parentheses() else {
                continue;
            };
            let Some(expr) = elem.opening_element.attributes.iter().find_map(|attr| {
                let JSXAttributeItem::Attribute(a) = attr else { return None };
                let JSXAttributeName::Identifier(name) = &a.name else { return None };
                if name.name != "key" {
                    return None;
                }
                let Some(JSXAttributeValue::ExpressionContainer(c)) = &a.value else { return None };
                c.expression.as_expression()
            }) else {
                continue;
            };
            let mut frame = callback.locals.clone();
            self.apply_branch_extra_locals(&branch.extra_locals, &mut frame);
            self.push_body_frame(frame);
            let key = self.try_to_proto_cel(expr).ok();
            self.pop_frame();
            if key.is_some() {
                return key;
            }
        }
        None
    }

    /// What a `renderItem` callback (`({ item, index }) => …`) renders.
    pub(in crate::lower) fn render_callback_value(
        &mut self,
        arrow: &'a ArrowFunctionExpression<'a>,
    ) -> Option<RenderCallback<'a>> {
        let callback = match arrow.body.as_expression() {
            Some(markup) => RenderCallback::single(markup, HashMap::new()),
            None => self.render_callback_return(arrow_statements(arrow))?,
        };
        Some(with_parameters(callback, &arrow.params))
    }

    /// [`Self::render_callback_value`] for a function expression.
    pub(in crate::lower) fn render_callback_function(
        &mut self,
        func: &'a Function<'a>,
    ) -> Option<RenderCallback<'a>> {
        let callback = self.render_callback_return(&func.body.as_ref()?.statements)?;
        Some(with_parameters(callback, &func.params))
    }

    /// What a `.map(item => …)` callback renders, binding destructured
    /// item parameters (`({ id, title }) => …`) against `iter_var`.
    pub(in crate::lower) fn render_callback_value_for_item(
        &mut self,
        arrow: &'a ArrowFunctionExpression<'a>,
        iter_var: &str,
        array_expr: &'a Expression<'a>,
    ) -> Option<RenderCallback<'a>> {
        let mut locals = HashMap::new();
        self.bind_repeater_parameters(&arrow.params, iter_var, array_expr, &mut locals);
        let callback = match arrow.body.as_expression() {
            Some(markup) => RenderCallback::single(markup, locals),
            None => {
                let mut cb =
                    self.render_callback_return_with_locals(arrow_statements(arrow), locals)?;
                self.bind_repeater_parameters(&arrow.params, iter_var, array_expr, &mut cb.locals);
                cb
            }
        };
        Some(callback)
    }

    /// [`Self::render_callback_value_for_item`] for a function expression.
    pub(in crate::lower) fn render_callback_function_for_item(
        &mut self,
        func: &'a Function<'a>,
        iter_var: &str,
        array_expr: &'a Expression<'a>,
    ) -> Option<RenderCallback<'a>> {
        let mut locals = HashMap::new();
        self.bind_repeater_parameters(&func.params, iter_var, array_expr, &mut locals);
        let mut callback =
            self.render_callback_return_with_locals(&func.body.as_ref()?.statements, locals)?;
        self.bind_repeater_parameters(&func.params, iter_var, array_expr, &mut callback.locals);
        Some(callback)
    }

    fn bind_repeater_parameters(
        &self,
        params: &'a FormalParameters<'a>,
        iter_var: &str,
        array_expr: &'a Expression<'a>,
        locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        if let Some(p0) = params.items.first() {
            match &p0.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    locals.entry(id.name.as_str()).or_insert(FrameBinding::own(BoundValue::Local));
                }
                pat => {
                    self.bind_repeater_pattern(pat, iter_var, locals);
                }
            }
        }
        if let Some(p1) = params.items.get(1) {
            for b in collect_pattern_bindings(&p1.pattern) {
                locals.entry(b.name).or_insert(FrameBinding::own(BoundValue::Local));
            }
        }
        if let Some(p2) = params.items.get(2) {
            match &p2.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    locals.entry(id.name.as_str()).or_insert(FrameBinding {
                        value: BoundValue::Expression(array_expr),
                        view: Some(self.scope.view),
                    });
                }
                pat => {
                    let base_val = BoundValue::Expression(array_expr);
                    for b in collect_pattern_bindings(pat) {
                        let fb = if !b.is_rest {
                            self.project_bound_value(&base_val, &b.path)
                                .map(|value| FrameBinding { value, view: Some(self.scope.view) })
                                .or_else(|| {
                                    b.default.map(|d| FrameBinding {
                                        value: self.bound_value_of(d),
                                        view: Some(self.scope.view),
                                    })
                                })
                                .unwrap_or_else(|| FrameBinding::own(BoundValue::Local))
                        } else {
                            FrameBinding::own(BoundValue::Local)
                        };
                        locals.entry(b.name).or_insert(fb);
                    }
                }
            }
        }
        for param in params.items.iter().skip(3) {
            for b in collect_pattern_bindings(&param.pattern) {
                locals.entry(b.name).or_insert(FrameBinding::own(BoundValue::Local));
            }
        }
    }

    pub(in crate::lower) fn bind_repeater_pattern(
        &self,
        pat: &'a BindingPattern<'a>,
        base_expr_src: &str,
        locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        match pat {
            BindingPattern::ObjectPattern(obj_pat) => {
                for prop in &obj_pat.properties {
                    let Some(key) = prop.key.static_name() else { continue };
                    let member_src = format!("{base_expr_src}.{key}");
                    match &prop.value {
                        BindingPattern::BindingIdentifier(id) => {
                            if let Some(expr) = self.parse_inline_ts_expr(&member_src) {
                                locals.insert(
                                    id.name.as_str(),
                                    FrameBinding::own(BoundValue::Expression(expr)),
                                );
                            }
                        }
                        BindingPattern::AssignmentPattern(assign) => {
                            if let BindingPattern::BindingIdentifier(id) = &assign.left {
                                if let Some(member_expr) = self.parse_inline_ts_expr(&member_src) {
                                    let builder = AstBuilder::new(self.allocator);
                                    let coalesced = Expression::new_logical_expression(
                                        SPAN,
                                        member_expr.clone_in(self.allocator),
                                        LogicalOperator::Coalesce,
                                        assign.right.clone_in(self.allocator),
                                        &builder,
                                    );
                                    let coalesced_ref = self.allocator.alloc(coalesced);
                                    locals.insert(
                                        id.name.as_str(),
                                        FrameBinding::own(BoundValue::Expression(coalesced_ref)),
                                    );
                                }
                            }
                        }
                        nested => self.bind_repeater_pattern(nested, &member_src, locals),
                    }
                }
            }
            BindingPattern::ArrayPattern(arr_pat) => {
                for (idx, elem_opt) in arr_pat.elements.iter().enumerate() {
                    let Some(elem) = elem_opt else { continue };
                    let elem_src = format!("{base_expr_src}[{idx}]");
                    match elem {
                        BindingPattern::BindingIdentifier(id) => {
                            if let Some(expr) = self.parse_inline_ts_expr(&elem_src) {
                                locals.insert(
                                    id.name.as_str(),
                                    FrameBinding::own(BoundValue::Expression(expr)),
                                );
                            }
                        }
                        BindingPattern::AssignmentPattern(assign) => {
                            if let BindingPattern::BindingIdentifier(id) = &assign.left {
                                if let Some(elem_expr) = self.parse_inline_ts_expr(&elem_src) {
                                    let builder = AstBuilder::new(self.allocator);
                                    let coalesced = Expression::new_logical_expression(
                                        SPAN,
                                        elem_expr.clone_in(self.allocator),
                                        LogicalOperator::Coalesce,
                                        assign.right.clone_in(self.allocator),
                                        &builder,
                                    );
                                    let coalesced_ref = self.allocator.alloc(coalesced);
                                    locals.insert(
                                        id.name.as_str(),
                                        FrameBinding::own(BoundValue::Expression(coalesced_ref)),
                                    );
                                }
                            }
                        }
                        nested => self.bind_repeater_pattern(nested, &elem_src, locals),
                    }
                }
            }
            BindingPattern::AssignmentPattern(assign) => {
                if let BindingPattern::BindingIdentifier(id) = &assign.left {
                    if let Some(base_expr) = self.parse_inline_ts_expr(base_expr_src) {
                        let builder = AstBuilder::new(self.allocator);
                        let coalesced = Expression::new_logical_expression(
                            SPAN,
                            base_expr.clone_in(self.allocator),
                            LogicalOperator::Coalesce,
                            assign.right.clone_in(self.allocator),
                            &builder,
                        );
                        let coalesced_ref = self.allocator.alloc(coalesced);
                        locals.insert(
                            id.name.as_str(),
                            FrameBinding::own(BoundValue::Expression(coalesced_ref)),
                        );
                    }
                } else {
                    self.bind_repeater_pattern(&assign.left, base_expr_src, locals);
                }
            }
            _ => {}
        }
    }

    pub(in crate::lower) fn parse_inline_ts_expr(&self, src: &str) -> Option<&'a Expression<'a>> {
        let alloc_src = self.allocator.alloc_str(src);
        let parsed =
            Parser::new(self.allocator, alloc_src, SourceType::ts()).parse_expression().ok()?;
        Some(self.allocator.alloc(parsed))
    }

    /// Lowers a render callback's markup under `parent`, in a frame of its
    /// constants when it has any.
    pub(in crate::lower) fn lower_render_callback(
        &mut self,
        parent: &mut Parent<'_, '_>,
        callback: RenderCallback<'a>,
    ) -> Result<(), CompileError> {
        self.walk.in_repeater += 1;
        let result = self.lower_unrolled_callback(parent, callback);
        self.walk.in_repeater -= 1;
        result
    }

    pub(in crate::lower) fn lower_unrolled_callback(
        &mut self,
        parent: &mut Parent<'_, '_>,
        callback: RenderCallback<'a>,
    ) -> Result<(), CompileError> {
        if callback.locals.is_empty() {
            self.lower_return_branches(parent, callback.branches)
        } else {
            self.push_body_frame(callback.locals);
            let res = self.lower_return_branches(parent, callback.branches);
            self.pop_frame();
            res
        }
    }
}

/// What a render callback renders: the return branches and the `const`s
/// declared before them, bound for the markup.
pub(in crate::lower) struct RenderCallback<'a> {
    pub(in crate::lower) branches: Vec<ReturnBranch<'a>>,
    pub(in crate::lower) locals: HashMap<&'a str, FrameBinding<'a>>,
}

impl<'a> RenderCallback<'a> {
    pub(in crate::lower) fn single(
        markup: &'a Expression<'a>,
        locals: HashMap<&'a str, FrameBinding<'a>>,
    ) -> Self {
        Self {
            branches: vec![ReturnBranch {
                guards: Vec::new(),
                extra_locals: Vec::new(),
                expr: markup,
            }],
            locals,
        }
    }
}

fn with_parameters<'a>(
    mut callback: RenderCallback<'a>,
    params: &'a FormalParameters<'a>,
) -> RenderCallback<'a> {
    for param in &params.items {
        for b in collect_pattern_bindings(&param.pattern) {
            callback.locals.entry(b.name).or_insert(FrameBinding::own(BoundValue::Local));
        }
    }
    callback
}
