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

//! How the output tree is built: top-down, in place (plan item 5.6).
//!
//! A node joins the tree the moment the lowering knows a piece of markup
//! renders one -- a host element, a fragment, a text run, a repeater -- as
//! `children_mut().push_default()` on its parent, and is filled where it
//! lies. Nothing is built detached and attached afterwards. Under the C++
//! kernel the crate builds with (`rust_proto_library`'s default) a message
//! pushed into a repeated field is *copied* into the new element
//! (`repeated_push` is `add` + `copy_from`), so a tree built bottom-up
//! copied every node once per ancestor; a singular sub-message is adopted
//! (`set_allocated`), which is why the sub-messages a node owns were never
//! the same problem. Two nodes are still built detached, because what
//! becomes of them is decided only once they are built: the screen root
//! ([`RootSlot`]: the one node the body renders, or a box around several;
//! handed to the screen by `set_root`, which adopts it) and a picker's
//! child ([`Parent::Picker`]: an `<option>` folds into the option list
//! instead of staying a child).
//!
//! A JSX child is not one node. A fragment is none: its children render
//! straight into the parent, as in React; `{cond && <X/>}` renders zero or one; a ternary zero
//! to two; `{items.map(..)}` one repeater with its template beneath; an
//! inlined component whatever its body renders; a text run one text node.
//! So the walk takes the [`Parent`] the markup renders *into*, and only
//! [`Lowerer::emit`] adds a node to it -- at the moment something
//! concrete is emitted, never once per AST child. What a stretch of markup
//! rendered is found again through a [`Mark`] taken before it:
//! `guard_since` for `&&` and ternaries, `for_each_since` for the `lfh` an
//! inlined component stamps on what it rendered.

use super::*;
use crate::expr::const_fold::{self, Scalar};

/// Where the nodes a piece of markup renders go.
pub(super) enum Parent<'p, 'm> {
    /// Under this node, as its next children.
    Node(&'p mut UINodeMut<'m>),
    /// Under a picker. An `<option>` folds into the picker's option list
    /// (`collapse_select_option`), tagged `group_label` when it came from an
    /// `<optgroup>`; anything else stays a child. No platform renders an
    /// `<option>` as a view, and the mobile clients read only
    /// `select_options`.
    Picker { picker: &'p mut UINodeMut<'m>, group_label: &'p str },
    /// The screen's root slot.
    Root(&'p mut RootSlot),
}

/// The screen's root while the screen component renders into it. The first
/// node rendered *is* the root; a second one -- or none, for a body that
/// returns `null` -- makes the root a box around whatever rendered, so the
/// screen always has exactly one. The box takes its id after its children,
/// as it did when it was built last (`node_N` numbering is part of the
/// output).
#[derive(Default)]
pub(super) struct RootSlot {
    node: UINode,
    /// Nodes rendered so far; from two on, `node` is the box.
    rendered: usize,
}

impl RootSlot {
    /// The one root node, once the screen component has rendered.
    pub(super) fn finish(self, cx: &mut Lowerer<'_>) -> UINode {
        let mut node = self.node;
        if self.rendered != 1 {
            cx.walk.current_tag_kind = crate::span_table::TAG_KIND_BOX_WRAPPER;
            cx.assign_next_node_id(&mut node.as_mut());
            node.set_type(NodeType::Box);
            if self.rendered == 0 {
                cx.prepass.node_count = 1;
                cx.prepass.tree_depth = 1;
            } else {
                cx.prepass.node_count = cx.prepass.node_count.saturating_add(1);
                cx.prepass.tree_depth = cx.prepass.tree_depth.saturating_add(1);
            }
        }
        node
    }
}

/// A point in what a parent has rendered so far. Two marks bound the nodes
/// a stretch of markup rendered between them.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    children: usize,
    /// Options folded into a picker, which `children` does not see.
    options: usize,
}

impl<'p, 'm> Parent<'p, 'm> {
    pub(super) fn mark(&self) -> Mark {
        match self {
            Parent::Node(node) => Mark { children: node.children().len(), options: 0 },
            Parent::Picker { picker, .. } => {
                Mark { children: picker.children().len(), options: picker.select_options().len() }
            }
            Parent::Root(slot) => Mark { children: slot.rendered, options: 0 },
        }
    }

    /// Whether anything rendered since `mark`: a child, or an option folded
    /// into a picker.
    pub(super) fn rendered_since(&self, mark: Mark) -> bool {
        let now = self.mark();
        now.children > mark.children || now.options > mark.options
    }

    /// Runs `f` over the children rendered between `from` and `to`, in
    /// order. An option folded into a picker is not a child and is not
    /// visited.
    pub(super) fn for_each_between(
        &mut self,
        from: Mark,
        to: Mark,
        f: impl FnMut(&mut UINodeMut<'_>),
    ) {
        match self {
            Parent::Node(node) => for_each_child(node, from.children..to.children, f),
            Parent::Picker { picker, .. } => for_each_child(picker, from.children..to.children, f),
            Parent::Root(slot) => {
                if slot.rendered >= 2 {
                    for_each_child(&mut slot.node.as_mut(), from.children..to.children, f);
                } else if from.children == 0 && to.children == 1 {
                    let mut f = f;
                    f(&mut slot.node.as_mut());
                }
            }
        }
    }

    pub(super) fn for_each_since(&mut self, from: Mark, f: impl FnMut(&mut UINodeMut<'_>)) {
        let to = self.mark();
        self.for_each_between(from, to, f);
    }

    /// How many nodes a component body rendered into `self` since `from`,
    /// as candidates to own the body's lifecycle actions (`lower/mount.rs`).
    /// The screen root is always one: the root exists whatever the body
    /// rendered (`RootSlot::finish` boxes several nodes, or none). An
    /// `<option>` folded into a picker is not a node and does not count.
    pub(super) fn owner_count_since(&self, from: Mark) -> usize {
        match self {
            Parent::Root(_) => 1,
            _ => self.mark().children.saturating_sub(from.children),
        }
    }

    /// Runs `f` on the one node a component body rendered into `self` since
    /// `from` -- the screen root itself, or the child at `from` -- when
    /// [`Self::owner_count_since`] is one; does nothing otherwise.
    pub(super) fn with_owner_since(&mut self, from: Mark, f: impl FnOnce(&mut UINodeMut<'_>)) {
        if self.owner_count_since(from) != 1 {
            return;
        }
        match self {
            Parent::Root(slot) => f(&mut slot.node.as_mut()),
            Parent::Node(node) => {
                if let Some(mut child) = node.children_mut().get_mut(from.children) {
                    f(&mut child);
                }
            }
            Parent::Picker { picker, .. } => {
                if let Some(mut child) = picker.children_mut().get_mut(from.children) {
                    f(&mut child);
                }
            }
        }
    }

    /// Whether the two or more nodes a component body rendered into `self`
    /// since `from` all render under exactly the same conditions (the same
    /// `conditional_render` / `visible` bindings, or none), so the first of
    /// them mounts and unmounts exactly when the component does and can own
    /// its lifecycle actions (a fragment of unconditional roots). A repeater
    /// template is never an owner: its actions are per row.
    pub(super) fn slice_shares_one_guard(&mut self, from: Mark) -> bool {
        use protobuf::Serialize as _;
        let node: &mut UINodeMut<'_> = match self {
            Parent::Node(node) => node,
            Parent::Root(_) | Parent::Picker { .. } => return false,
        };
        let children = node.children_mut();
        let mut signature: Option<Vec<(String, Vec<u8>)>> = None;
        let mut count = 0;
        for (i, child) in children.iter().enumerate().skip(from.children) {
            if i == from.children && child.r#type() == NodeType::Each {
                return false;
            }
            let mut sig: Vec<(String, Vec<u8>)> = Vec::new();
            for binding in child.state_bindings().iter() {
                let key = aether_style_kv::effective_binding_key(binding);
                if matches!(key, SPEC_CONDITIONAL_RENDER | "visible" | "visibleKey" | "hidden") {
                    let Ok(bytes) = binding.ast().to_owned().serialize() else {
                        return false;
                    };
                    sig.push((key.to_owned(), bytes));
                }
            }
            sig.sort();
            match &signature {
                None => signature = Some(sig),
                Some(first) if *first == sig => {}
                Some(_) => return false,
            }
            count += 1;
        }
        count >= 2
    }

    /// Runs `f` on the first node rendered into `self` since `from`, the
    /// owner [`Self::slice_shares_one_guard`] chose.
    pub(super) fn with_first_since(&mut self, from: Mark, f: impl FnOnce(&mut UINodeMut<'_>)) {
        let node: &mut UINodeMut<'_> = match self {
            Parent::Node(node) => node,
            Parent::Root(_) | Parent::Picker { .. } => return,
        };
        if let Some(mut child) = node.children_mut().get_mut(from.children) {
            f(&mut child);
        }
    }

    /// Wraps the children rendered into `self` since `from` (whether zero or
    /// two or more) into a single `NodeType::Box` container node at
    /// `from.children`, mirroring [`RootSlot::finish`] for inlined components
    /// that own a mount effect (`useEffect(fn, [])`). Returns whether the
    /// slice now has a single owner: the screen root always does, and a
    /// picker's children are its options, which a container must not wrap.
    pub(super) fn wrap_children_since(&mut self, from: Mark, cx: &mut Lowerer<'_>) -> bool {
        let node: &mut UINodeMut<'_> = match self {
            Parent::Root(_) => return true,
            Parent::Node(node) => node,
            Parent::Picker { .. } => return false,
        };
        let mut wrapper = UINode::new();
        cx.walk.current_tag_kind = crate::span_table::TAG_KIND_BOX_WRAPPER;
        cx.assign_next_node_id(&mut wrapper.as_mut());
        wrapper.set_type(NodeType::Box);
        let mut children = node.children_mut();
        let before: Vec<UINode> = children
            .iter()
            .take(from.children)
            .map(|view| {
                let mut copy = UINode::new();
                copy.copy_from(view);
                copy
            })
            .collect();
        for view in children.iter().skip(from.children) {
            let mut copy = UINode::new();
            copy.copy_from(view);
            wrapper.children_mut().push(copy);
        }
        children.clear();
        for c in before {
            children.push(c);
        }
        children.push(wrapper);
        true
    }

    /// Renders the children between `from` and `to` only while `cond`
    /// holds: `guard_node` on each, the last taking `cond` itself rather
    /// than a copy.
    pub(super) fn guard_between(&mut self, from: Mark, to: Mark, cond: ProtoExpr) {
        let count = to.children.saturating_sub(from.children);
        let mut remaining = Some(cond);
        let mut seen = 0;
        self.for_each_between(from, to, |node| {
            seen += 1;
            let cond = if seen == count { remaining.take() } else { remaining.clone() };
            if let Some(cond) = cond {
                guard_node(node, cond);
            }
        });
    }

    pub(super) fn guard_since(&mut self, from: Mark, cond: ProtoExpr) {
        let to = self.mark();
        self.guard_between(from, to, cond);
    }
}

fn for_each_child(
    node: &mut UINodeMut<'_>,
    range: std::ops::Range<usize>,
    mut f: impl FnMut(&mut UINodeMut<'_>),
) {
    let mut children = node.children_mut();
    for i in range {
        if let Some(mut child) = children.get_mut(i) {
            f(&mut child);
        }
    }
}

/// Appends the binding `key` → `ast` to `node`, in place.
pub(super) fn push_binding(node: &mut UINodeMut<'_>, key: &str, ast: ProtoExpr) {
    let is_custom = matches!(node.r#type(), NodeType::Custom | NodeType::NativeView);
    let field_opt = aether_style_kv::binding_field_for_key(key).filter(|&f| {
        !is_custom
            || aether_style_kv::binding_field_spec(f).is_some_and(|s| s.key == key)
            || matches!(
                f,
                layout_rust_proto::BindingField::Value
                    | layout_rust_proto::BindingField::Url
                    | layout_rust_proto::BindingField::NodeTitle
                    | layout_rust_proto::BindingField::CustomType
                    | layout_rust_proto::BindingField::ClassSelectors
                    | layout_rust_proto::BindingField::Dir
                    | layout_rust_proto::BindingField::Lang
                    | layout_rust_proto::BindingField::TrackingId
                    | layout_rust_proto::BindingField::TrackingType
                    | layout_rust_proto::BindingField::TrackingDescription
                    | layout_rust_proto::BindingField::LoggingPayload
            )
    });
    let mut bindings = node.state_bindings_mut();
    let mut binding = bindings.push_default();
    if let Some(field) = field_opt {
        binding.set_field(field);
    } else {
        binding.set_key(key);
    }
    binding.set_ast(ast);
}

impl<'a> Lowerer<'a> {
    /// A text node under `parent` showing `text`.
    pub(super) fn text_node(&mut self, parent: &mut Parent<'_, '_>, text: &str) {
        self.emit(parent, |cx, node| {
            cx.walk.current_tag_kind = crate::span_table::TAG_KIND_TEXT;
            cx.assign_next_node_id(node);
            node.set_type(NodeType::Text);
            node.set_text_value(text);
        })
    }

    /// A text node under `parent` whose value is `expr`: static text when
    /// it folds to a string or a number, else evaluated at runtime.
    pub(super) fn bound_text_node(
        &mut self,
        parent: &mut Parent<'_, '_>,
        expr: &'a Expression<'a>,
    ) {
        self.emit(parent, |cx, node| {
            cx.walk.current_span = expr.span();
            cx.walk.current_tag_kind = crate::span_table::TAG_KIND_EXPR;
            cx.assign_next_node_id(node);
            node.set_type(NodeType::Text);
            let ast = cx.to_proto_cel(expr);
            match const_fold::const_text(&ast) {
                Some(text) => node.set_text_value(&text),
                None => push_binding(node, "value", ast),
            }
        })
    }

    /// `{left && right}` in render position whose left side folded to the
    /// constant `written`, rendered as React does: `right` alone when it is
    /// truthy, the text `0` for a zero, nothing for `false`, `null` or `""`.
    /// `None` when `written` is not a constant (or is `NaN`), for the caller
    /// to guard `right` by it.
    pub(super) fn lower_constant_and(
        &mut self,
        parent: &mut Parent<'_, '_>,
        written: &ProtoExpr,
        right: &'a Expression<'a>,
    ) -> Option<Result<(), CompileError>> {
        let value = const_fold::scalar(written)?;
        if const_fold::truthy(value) {
            return Some(self.lower_jsx_expression(parent, right));
        }
        match value {
            Scalar::Num(n) if n == 0.0 => self.text_node(parent, "0"),
            Scalar::Num(_) => return None,
            _ => {}
        }
        Some(Ok(()))
    }

    /// Adds one node under `parent` and fills it with `build`: the only way
    /// a node joins the tree. The node is in its place before `build` runs,
    /// so everything `build` writes -- fields, sub-messages, the children
    /// it emits in turn -- lands there directly.
    ///
    /// Under a picker the node is built detached and placed once `build`
    /// returns, because only then is it known whether it is an `<option>`.
    /// An `Err` from `build` ends the compile, so what was built by then
    /// is never read.
    pub(super) fn emit<R>(
        &mut self,
        parent: &mut Parent<'_, '_>,
        build: impl FnOnce(&mut Self, &mut UINodeMut<'_>) -> R,
    ) -> R {
        self.walk.emit_depth += 1;
        let depth = self.walk.emit_depth;
        match parent {
            Parent::Node(node) => {
                let mut children = node.children_mut();
                let mut child = children.push_default();
                let result = build(self, &mut child);
                self.walk.emit_depth -= 1;
                let view = child.as_view();
                self.observe_emitted_node(view, depth);
                result
            }
            Parent::Picker { picker, group_label } => {
                let mut child = UINode::new();
                let result = build(self, &mut child.as_mut());
                self.walk.emit_depth -= 1;
                if child.semantic_tag() == SemanticTag::Option {
                    self.collapse_select_option(picker, child.as_view(), group_label);
                } else {
                    self.observe_emitted_node(child.as_view(), depth);
                    picker.children_mut().push(child);
                }
                result
            }
            Parent::Root(slot) => {
                slot.rendered += 1;
                if slot.rendered == 1 {
                    let result = build(self, &mut slot.node.as_mut());
                    self.walk.emit_depth -= 1;
                    self.observe_emitted_node(slot.node.as_view(), depth);
                    return result;
                }
                if slot.rendered == 2 {
                    // The screen component renders more than one node (a
                    // ternary between two elements at the top): the root
                    // becomes a box and the node already built moves under
                    // it -- one copy, on a path no screen in the corpus
                    // takes.
                    let first = std::mem::take(&mut slot.node);
                    slot.node.children_mut().push(first);
                }
                let mut children = slot.node.children_mut();
                let mut child = children.push_default();
                let result = build(self, &mut child);
                self.walk.emit_depth -= 1;
                let view = child.as_view();
                self.observe_emitted_node(view, depth);
                result
            }
        }
    }
}

impl<'a> Lowerer<'a> {
    /// Lowers the JSX children of an element or fragment under `parent`, in
    /// order, each under `guard` when there is one.
    ///
    /// Adjacent static children -- JSX text and string or number literals in
    /// braces -- render as one text node, as their strings join in the DOM:
    /// `Switch to {side}{' '}\n Camera` is the text `"Switch to "`, the
    /// bound `side`, and the one text `" Camera"` (not `" "` and `"Camera"`),
    /// which is what the Kotlin compiler and the web SSR emit. A child that
    /// renders nothing (whitespace between lines, `{/* comment */}`) does not
    /// break a run; an element or a dynamic expression does.
    pub(super) fn lower_jsx_children(
        &mut self,
        parent: &mut Parent<'_, '_>,
        children: impl IntoIterator<Item = &'a JSXChild<'a>>,
        guard: Option<&ProtoExpr>,
    ) -> Result<(), CompileError> {
        let mut run: Vec<RunPart<'a>> = Vec::new();
        let mut run_span: Option<Span> = None;
        let extend = |run_span: &mut Option<Span>, span: Span| {
            *run_span = Some(match *run_span {
                Some(start) => Span::new(start.start, span.end),
                None => span,
            });
        };
        for child in children {
            match static_child_text(child) {
                Some(Some((text, span))) => {
                    run.push(RunPart::Static(text));
                    extend(&mut run_span, span);
                }
                Some(None) => {}
                None => {
                    if let Some(expr) = self.inline_text_expression(child) {
                        run.push(RunPart::Dynamic(expr));
                        extend(&mut run_span, expr.span());
                        continue;
                    }
                    self.flush_text_run(parent, &mut run, &mut run_span, guard)?;
                    match guard {
                        Some(guard) => {
                            self.under_guard(guard, |this| this.lower_jsx_child(parent, child))?
                        }
                        None => self.lower_jsx_child(parent, child)?,
                    }
                }
            }
        }
        self.flush_text_run(parent, &mut run, &mut run_span, guard)
    }

    /// Emits the run `lower_jsx_children` gathered, if any. Static text alone is one text node.
    /// Static text mixed with inline values (`Card {i}`, `Reported {time} ago`) is one text node
    /// bound to their concatenation, as the browser draws them on one line. Values with no text
    /// around them lower one by one, as before.
    fn flush_text_run(
        &mut self,
        parent: &mut Parent<'_, '_>,
        run: &mut Vec<RunPart<'a>>,
        run_span: &mut Option<Span>,
        guard: Option<&ProtoExpr>,
    ) -> Result<(), CompileError> {
        let parts = std::mem::take(run);
        let Some(span) = run_span.take() else {
            return Ok(());
        };
        let has_static = parts.iter().any(|p| matches!(p, RunPart::Static(_)));
        let has_dynamic = parts.iter().any(|p| matches!(p, RunPart::Dynamic(_)));
        if !has_dynamic {
            let mut text = TextRun::default();
            for part in parts {
                if let RunPart::Static(s) = part {
                    text.push(s);
                }
            }
            let text = text.finish().unwrap_or_default();
            self.walk.current_span = span;
            match guard {
                Some(guard) => self.under_guard(guard, |this| this.text_node(parent, &text)),
                None => self.text_node(parent, &text),
            }
            return Ok(());
        }
        if !has_static {
            for part in parts {
                if let RunPart::Dynamic(expr) = part {
                    match guard {
                        Some(guard) => {
                            self.under_guard(guard, |this| this.lower_jsx_expression(parent, expr))?
                        }
                        None => self.lower_jsx_expression(parent, expr)?,
                    }
                }
            }
            return Ok(());
        }
        let starts_with_text = matches!(parts.first(), Some(RunPart::Static(_)));
        let mut operands: Vec<ProtoExpr> = Vec::new();
        let mut pending = TextRun::default();
        let mut has_pending = false;
        let string_const = |s: &str| {
            let mut e = ProtoExpr::new();
            e.const_expr_mut().set_string_value(s);
            e
        };
        for part in parts {
            match part {
                RunPart::Static(s) => {
                    pending.push(s);
                    has_pending = true;
                }
                RunPart::Dynamic(expr) => {
                    if std::mem::take(&mut has_pending) {
                        let text = std::mem::take(&mut pending).finish().unwrap_or_default();
                        operands.push(string_const(&text));
                    }
                    operands.push(self.to_proto_cel(expr));
                }
            }
        }
        if has_pending {
            operands.push(string_const(&pending.finish().unwrap_or_default()));
        }
        // `_+_` concatenates only when an operand is a string; seed one so `{a}{b} items`
        // joins `a` and `b` as text instead of adding them (the `<Text>` path's rule).
        if !starts_with_text {
            operands.insert(0, string_const(""));
        }
        let Some(combined) = operands.into_iter().reduce(|lhs, rhs| cel_binary("_+_", lhs, rhs))
        else {
            return Ok(());
        };
        self.walk.current_span = span;
        let emit_text = |this: &mut Self, parent: &mut Parent<'_, '_>| {
            this.emit(parent, |cx, node| {
                cx.walk.current_tag_kind = crate::span_table::TAG_KIND_EXPR;
                cx.assign_next_node_id(node);
                node.set_type(NodeType::Text);
                match const_fold::const_text(&combined) {
                    Some(text) => node.set_text_value(&text),
                    None => push_binding(node, "value", combined.clone()),
                }
            })
        };
        match guard {
            Some(guard) => self.under_guard(guard, |this| emit_text(this, parent)),
            None => emit_text(self, parent),
        }
        Ok(())
    }

    /// The expression of `child` when it renders as inline text next to other text: a value
    /// that is never markup and never one of React's render-nothing values (`null`, booleans),
    /// so concatenating it draws what React draws. `None` for anything that could be markup
    /// (elements, components, `.map`, helper calls) or could render nothing (`&&`, `?:` with a
    /// `null` branch, comparisons).
    fn inline_text_expression(&self, child: &'a JSXChild<'a>) -> Option<&'a Expression<'a>> {
        let JSXChild::ExpressionContainer(c) = child else { return None };
        let expr = c.expression.as_expression()?;
        self.renders_as_inline_text(expr, 4).then_some(expr)
    }

    fn renders_as_inline_text(&self, e: &'a Expression<'a>, depth: usize) -> bool {
        use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
        if depth == 0 || self.expr_contains_jsx(e) {
            return false;
        }
        match e.without_parentheses() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_) => true,
            Expression::Identifier(id) => id.name.as_str() != "undefined",
            Expression::ChainExpression(chain) => {
                !matches!(chain.expression, ChainElement::CallExpression(_))
            }
            Expression::BinaryExpression(bin) => matches!(
                bin.operator,
                BinaryOperator::Addition
                    | BinaryOperator::Subtraction
                    | BinaryOperator::Multiplication
                    | BinaryOperator::Division
                    | BinaryOperator::Remainder
                    | BinaryOperator::Exponential
            ),
            Expression::UnaryExpression(unary) => {
                matches!(unary.operator, UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus)
            }
            Expression::ConditionalExpression(cond) => {
                self.renders_as_inline_text(&cond.consequent, depth - 1)
                    && self.renders_as_inline_text(&cond.alternate, depth - 1)
            }
            Expression::CallExpression(call) => is_scalar_call(call),
            _ => false,
        }
    }
}

/// A part of a run of inline text in a container (see `Lowerer::lower_jsx_children`).
enum RunPart<'a> {
    Static(Cow<'a, str>),
    Dynamic(&'a Expression<'a>),
}

/// A call that returns a string or a number: a formatting method (`n.toFixed(1)`,
/// `s.toUpperCase()`, `xs.join(', ')`), `String(x)` / `Number(x)`, or a `Math` function.
fn is_scalar_call(call: &CallExpression<'_>) -> bool {
    match call.callee.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            matches!(&member.object, Expression::Identifier(obj) if obj.name.as_str() == "Math")
                || matches!(
                    member.property.name.as_str(),
                    "toFixed"
                        | "toPrecision"
                        | "toString"
                        | "toLocaleString"
                        | "toUpperCase"
                        | "toLowerCase"
                        | "trim"
                        | "padStart"
                        | "padEnd"
                        | "slice"
                        | "substring"
                        | "join"
                        | "charAt"
                        | "repeat"
                        | "replace"
                )
        }
        Expression::Identifier(id) => matches!(id.name.as_str(), "String" | "Number"),
        _ => false,
    }
}

/// What a JSX child adds to a run of static text (see
/// `Lowerer::lower_jsx_children`): `Some(Some(text))` for text or a string or
/// number literal, which renders exactly as `lower_jsx_child` would render it
/// alone; `Some(None)` for a child that renders nothing (whitespace-only text,
/// `{}` or a comment, a spread); `None` for anything else, which ends the run.
fn static_child_text<'a>(child: &'a JSXChild<'a>) -> Option<Option<(Cow<'a, str>, Span)>> {
    match child {
        JSXChild::Text(text) => {
            let raw = text.value.as_str();
            if raw.trim().is_empty() {
                return Some(None);
            }
            Some(jsx_text(raw).map(|s| (s, text.span)))
        }
        JSXChild::ExpressionContainer(c) => match &c.expression {
            JSXExpression::StringLiteral(s) => {
                Some(Some((Cow::Borrowed(s.value.as_str()), s.span)))
            }
            JSXExpression::NumericLiteral(n) => {
                Some(Some((Cow::Owned(n.value.to_string()), n.span)))
            }
            JSXExpression::EmptyExpression(_) => Some(None),
            _ => None,
        },
        JSXChild::Spread(_) => Some(None),
        JSXChild::Element(_) | JSXChild::Fragment(_) => None,
    }
}

/// What a JSX text child renders, by the JSX whitespace rule (Babel's
/// `cleanJSXElementLiteralChild`, which React's runtime inherits) followed by
/// XML/HTML character reference decoding: text on one line is kept as written,
/// so `<Button> Save </Button>` passes `" Save "`; across lines, each line
/// loses the indentation before it and the spaces after it (the first keeps its
/// start, the last its end), empty lines go, and the rest join with one space.
/// Tabs count as spaces. `None` when nothing is left: such a child renders
/// nothing.
pub(super) fn jsx_text(raw: &str) -> Option<Cow<'_, str>> {
    let cleaned = if !raw.contains(['\n', '\r', '\t']) {
        if raw.is_empty() {
            return None;
        }
        Cow::Borrowed(raw)
    } else {
        let lines: Vec<&str> = raw.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
        let last = lines.len() - 1;
        let last_non_empty =
            lines.iter().rposition(|l| l.contains(|c| c != ' ' && c != '\t')).unwrap_or(0);
        let mut out = String::new();
        for (i, line) in lines.iter().enumerate() {
            let mut line: &str = line;
            if i != 0 {
                line = line.trim_start_matches([' ', '\t']);
            }
            if i != last {
                line = line.trim_end_matches([' ', '\t']);
            }
            if line.is_empty() {
                continue;
            }
            out.push_str(&line.replace('\t', " "));
            if i != last_non_empty {
                out.push(' ');
            }
        }
        if out.is_empty() {
            return None;
        }
        Cow::Owned(out)
    };
    Some(decode_jsx_entities(cleaned))
}

fn decode_jsx_entities(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains('&') {
        return text;
    }
    let s = text.as_ref();
    let mut out: Option<String> = None;
    let mut chars = s.char_indices();
    let mut prev = 0;
    while let Some((i, c)) = chars.next() {
        if c == '&' {
            let mut start = i;
            let mut end = None;
            for (j, ch) in chars.by_ref() {
                if ch == ';' {
                    end = Some(j);
                    break;
                } else if ch == '&' {
                    start = j;
                }
            }
            let Some(end) = end else {
                break;
            };
            let word = &s[start + 1..end];
            let decoded = if let Some(decimal) = word.strip_prefix('#') {
                if let Some(hex) = decimal.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                } else {
                    decimal.parse::<u32>().ok().and_then(char::from_u32)
                }
            } else {
                oxc_syntax::xml_entities::XML_ENTITIES.get(word).copied()
            };
            if let Some(decoded_char) = decoded {
                let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
                buf.push_str(&s[prev..start]);
                buf.push(decoded_char);
                prev = end + 1;
            }
        }
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[prev..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

impl<'a> Lowerer<'a> {
    /// Observes a single emitted `UINode` (non-recursively) during initial proto
    /// tree construction, recording custom component dependencies, validation
    /// framework i18n keys, SSR pre-pass metadata, and script identifier words.
    pub(super) fn observe_emitted_node(&mut self, node: UINodeView<'_>, depth: u32) {
        let ct = node.custom_type().to_str().unwrap_or("");
        if !ct.is_empty() && !self.emitted_custom_types.iter().any(|existing| existing == ct) {
            self.emitted_custom_types.push(ct.to_string());
        }
        self.observe_node_validation_keys(&node);
        self.prepass.observe_node_shallow(&node);
        if depth <= 65 {
            self.prepass.node_count = self.prepass.node_count.saturating_add(1);
            if depth > self.prepass.tree_depth {
                self.prepass.tree_depth = depth;
            }
        }
        if self.opts.scripting {
            Self::observe_node_words_shallow(&node, self.outside_words.get_mut());
        }
    }

    pub(super) fn observe_screen_top_level_words(&mut self) {
        let out = self.outside_words.get_mut();
        Self::add_ident_words(self.screen.title().to_str().unwrap_or(""), out);
        Self::add_ident_words(self.screen.description().to_str().unwrap_or(""), out);
        Self::add_ident_words(self.screen.og_image().to_str().unwrap_or(""), out);
        Self::add_ident_words(self.screen.transition().to_str().unwrap_or(""), out);
        Self::add_ident_words(self.screen.css_passthrough().to_str().unwrap_or(""), out);
        for res in self.screen.resources() {
            Self::add_ident_words(res.id().to_str().unwrap_or(""), out);
            Self::add_ident_words(res.fetch_url().to_str().unwrap_or(""), out);
        }
        for (_, entity_id_expr) in self.state.entity_bindings.values() {
            Self::observe_expr_words(&entity_id_expr.as_view(), out);
        }
    }

    #[inline]
    pub(super) fn add_ident_words(text: &str, out: &mut std::collections::HashSet<String>) {
        if text.is_empty() {
            return;
        }
        let mut start: Option<usize> = None;
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '\\' {
                if let Some(s) = start.take() {
                    let w = &text[s..i];
                    if !out.contains(w) {
                        out.insert(w.to_string());
                    }
                }
                match chars.next().map(|(_, esc)| esc) {
                    Some('x') | Some('u') | Some('U') => {
                        while chars.peek().is_some_and(|&(_, ch)| ch.is_ascii_hexdigit()) {
                            chars.next();
                        }
                    }
                    Some(d) if d.is_ascii_digit() => {
                        for _ in 0..2 {
                            if chars.peek().is_some_and(|&(_, ch)| ch.is_ascii_digit()) {
                                chars.next();
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let ident = c.is_ascii_alphanumeric() || c == '_' || c == '$';
            match (start, ident) {
                (None, true) => start = Some(i),
                (Some(s), false) => {
                    let w = &text[s..i];
                    if !out.contains(w) {
                        out.insert(w.to_string());
                    }
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            let w = &text[s..];
            if !out.contains(w) {
                out.insert(w.to_string());
            }
        }
    }

    pub(super) fn observe_expr_words(
        expr: &expr_rust_proto::ExprView<'_>,
        out: &mut std::collections::HashSet<String>,
    ) {
        if expr.has_const_expr() {
            Self::add_ident_words(expr.const_expr().string_value().to_str().unwrap_or(""), out);
        }
        if expr.has_ident_expr() {
            Self::add_ident_words(expr.ident_expr().name().to_str().unwrap_or(""), out);
        }
        if expr.has_select_expr() {
            let s = expr.select_expr();
            Self::add_ident_words(s.field().to_str().unwrap_or(""), out);
            if s.has_operand() {
                Self::observe_expr_words(&s.operand(), out);
            }
        }
        if expr.has_call_expr() {
            let c = expr.call_expr();
            Self::add_ident_words(c.function().to_str().unwrap_or(""), out);
            if c.has_target() {
                Self::observe_expr_words(&c.target(), out);
            }
            for arg in c.args() {
                Self::observe_expr_words(&arg, out);
            }
        }
        if expr.has_list_expr() {
            for el in expr.list_expr().elements() {
                Self::observe_expr_words(&el, out);
            }
        }
        if expr.has_struct_expr() {
            let st = expr.struct_expr();
            Self::add_ident_words(st.message_name().to_str().unwrap_or(""), out);
            for entry in st.entries() {
                Self::add_ident_words(entry.field_key().to_str().unwrap_or(""), out);
                if entry.has_map_key() {
                    Self::observe_expr_words(&entry.map_key(), out);
                }
                if entry.has_value() {
                    Self::observe_expr_words(&entry.value(), out);
                }
            }
        }
        if expr.has_comprehension_expr() {
            let comp = expr.comprehension_expr();
            Self::add_ident_words(comp.iter_var().to_str().unwrap_or(""), out);
            Self::add_ident_words(comp.accu_var().to_str().unwrap_or(""), out);
            if comp.has_iter_range() {
                Self::observe_expr_words(&comp.iter_range(), out);
            }
            if comp.has_accu_init() {
                Self::observe_expr_words(&comp.accu_init(), out);
            }
            if comp.has_loop_condition() {
                Self::observe_expr_words(&comp.loop_condition(), out);
            }
            if comp.has_loop_step() {
                Self::observe_expr_words(&comp.loop_step(), out);
            }
            if comp.has_result() {
                Self::observe_expr_words(&comp.result(), out);
            }
        }
    }

    fn observe_command_words(
        cmd: &layout_rust_proto::CommandView<'_>,
        out: &mut std::collections::HashSet<String>,
    ) {
        if cmd.has_set_state_params() {
            let p = cmd.set_state_params();
            Self::add_ident_words(p.key().to_str().unwrap_or(""), out);
            if p.has_key_expr() {
                Self::observe_expr_words(&p.key_expr(), out);
            }
            if p.has_value() {
                Self::add_ident_words(p.value().string_value().to_str().unwrap_or(""), out);
            }
            if p.has_value_expr() {
                Self::observe_expr_words(&p.value_expr(), out);
            }
        }
        if cmd.has_navigate_params() {
            let p = cmd.navigate_params();
            Self::add_ident_words(p.screen_id().to_str().unwrap_or(""), out);
            if p.has_screen_id_expr() {
                Self::observe_expr_words(&p.screen_id_expr(), out);
            }
        }
        if cmd.has_server_action_params() {
            let p = cmd.server_action_params();
            if p.has_optimistic_state() {
                Self::observe_expr_words(&p.optimistic_state(), out);
            }
            if p.has_url_expr() {
                Self::observe_expr_words(&p.url_expr(), out);
            }
            if p.has_params_expr() {
                Self::observe_expr_words(&p.params_expr(), out);
            }
            if p.has_headers_expr() {
                Self::observe_expr_words(&p.headers_expr(), out);
            }
            if p.has_body_expr() {
                Self::observe_expr_words(&p.body_expr(), out);
            }
            for c in p.on_success().iter().chain(p.on_error().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_invalidate_resources_params() {
            let p = cmd.invalidate_resources_params();
            if p.has_tag_pattern_expr() {
                Self::observe_expr_words(&p.tag_pattern_expr(), out);
            }
        }
        if cmd.has_focus_node_params() {
            let p = cmd.focus_node_params();
            if p.has_target_node_id_expr() {
                Self::observe_expr_words(&p.target_node_id_expr(), out);
            }
        }
        if cmd.has_blur_node_params() {
            let p = cmd.blur_node_params();
            if p.has_target_node_id_expr() {
                Self::observe_expr_words(&p.target_node_id_expr(), out);
            }
        }
        if cmd.has_scroll_into_view_params() {
            let p = cmd.scroll_into_view_params();
            if p.has_target_node_id_expr() {
                Self::observe_expr_words(&p.target_node_id_expr(), out);
            }
        }
        if cmd.has_scroll_node_params() {
            let p = cmd.scroll_node_params();
            if p.has_target_node_id_expr() {
                Self::observe_expr_words(&p.target_node_id_expr(), out);
            }
            if p.has_x_expr() {
                Self::observe_expr_words(&p.x_expr(), out);
            }
            if p.has_y_expr() {
                Self::observe_expr_words(&p.y_expr(), out);
            }
        }
        if cmd.has_dialog_params() {
            let p = cmd.dialog_params();
            Self::add_ident_words(p.title().to_str().unwrap_or(""), out);
            Self::add_ident_words(p.message().to_str().unwrap_or(""), out);
            if p.has_title_expr() {
                Self::observe_expr_words(&p.title_expr(), out);
            }
            if p.has_message_expr() {
                Self::observe_expr_words(&p.message_expr(), out);
            }
            for c in p.on_confirm().iter().chain(p.on_cancel().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_toggle_class_params() {
            let p = cmd.toggle_class_params();
            if p.has_target_node_id_expr() {
                Self::observe_expr_words(&p.target_node_id_expr(), out);
            }
            if p.has_class_name_expr() {
                Self::observe_expr_words(&p.class_name_expr(), out);
            }
        }
        if cmd.has_invoke_host_function_params() {
            let p = cmd.invoke_host_function_params();
            Self::add_ident_words(p.function_id().to_str().unwrap_or(""), out);
        }
        if cmd.has_clipboard_params() {
            let p = cmd.clipboard_params();
            Self::add_ident_words(p.text().to_str().unwrap_or(""), out);
            if p.has_text_expr() {
                Self::observe_expr_words(&p.text_expr(), out);
            }
            for c in p.on_success().iter().chain(p.on_error().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_fetch_resource_params() {
            let p = cmd.fetch_resource_params();
            if p.has_url_expr() {
                Self::observe_expr_words(&p.url_expr(), out);
            }
            for c in p.on_success().iter().chain(p.on_error().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_share_params() {
            let p = cmd.share_params();
            Self::add_ident_words(p.title().to_str().unwrap_or(""), out);
            Self::add_ident_words(p.text().to_str().unwrap_or(""), out);
            Self::add_ident_words(p.url().to_str().unwrap_or(""), out);
            if p.has_title_expr() {
                Self::observe_expr_words(&p.title_expr(), out);
            }
            if p.has_text_expr() {
                Self::observe_expr_words(&p.text_expr(), out);
            }
            if p.has_url_expr() {
                Self::observe_expr_words(&p.url_expr(), out);
            }
            if p.has_dialog_title_expr() {
                Self::observe_expr_words(&p.dialog_title_expr(), out);
            }
            for sf in p.files() {
                Self::add_ident_words(sf.filename().to_str().unwrap_or(""), out);
                Self::add_ident_words(sf.mime_type().to_str().unwrap_or(""), out);
                Self::add_ident_words(sf.url().to_str().unwrap_or(""), out);
                if sf.has_filename_expr() {
                    Self::observe_expr_words(&sf.filename_expr(), out);
                }
                if sf.has_mime_type_expr() {
                    Self::observe_expr_words(&sf.mime_type_expr(), out);
                }
                if sf.has_data_expr() {
                    Self::observe_expr_words(&sf.data_expr(), out);
                }
                if sf.has_url_expr() {
                    Self::observe_expr_words(&sf.url_expr(), out);
                }
            }
        }
        if cmd.has_set_metadata_params() {
            let p = cmd.set_metadata_params();
            Self::add_ident_words(p.title().to_str().unwrap_or(""), out);
            if p.has_title_expr() {
                Self::observe_expr_words(&p.title_expr(), out);
            }
        }
        if cmd.has_delayed_command_params() {
            let p = cmd.delayed_command_params();
            if p.has_delay_ms_expr() {
                Self::observe_expr_words(&p.delay_ms_expr(), out);
            }
            if p.has_command() {
                Self::observe_command_words(&p.command(), out);
            }
        }
        if cmd.has_parallel_command_params() {
            let p = cmd.parallel_command_params();
            for c in p.commands().iter().chain(p.on_success().iter()).chain(p.on_error().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_set_timer_params() {
            let p = cmd.set_timer_params();
            Self::add_ident_words(p.timer_id().to_str().unwrap_or(""), out);
            for e in [
                p.has_timer_id_expr().then(|| p.timer_id_expr()),
                p.has_interval_ms_expr().then(|| p.interval_ms_expr()),
            ]
            .into_iter()
            .flatten()
            {
                Self::observe_expr_words(&e, out);
            }
            for c in p.commands() {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_for_each_params() {
            let p = cmd.for_each_params();
            if p.has_list_expr() {
                Self::observe_expr_words(&p.list_expr(), out);
            }
            for c in p.commands() {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_let_params() {
            let p = cmd.let_params();
            for b in p.bindings() {
                if b.has_value_expr() {
                    Self::observe_expr_words(&b.value_expr(), out);
                }
            }
            for c in p.commands() {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_cancel_timer_params() {
            let p = cmd.cancel_timer_params();
            Self::add_ident_words(p.timer_id().to_str().unwrap_or(""), out);
            if p.has_timer_id_expr() {
                Self::observe_expr_words(&p.timer_id_expr(), out);
            }
        }
        for c in cmd.batch_params().commands() {
            Self::observe_command_words(&c, out);
        }
        if cmd.has_conditional_params() {
            let p = cmd.conditional_params();
            if p.has_condition() {
                Self::observe_expr_words(&p.condition(), out);
            }
            for c in p.then_commands().iter().chain(p.else_commands().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
        if cmd.has_camera_params() {
            let p = cmd.camera_params();
            for c in p.on_success().iter().chain(p.on_error().iter()) {
                Self::observe_command_words(&c, out);
            }
        }
    }

    fn observe_node_words_shallow(
        node: &UINodeView<'_>,
        out: &mut std::collections::HashSet<String>,
    ) {
        for act in node.actions() {
            Self::add_ident_words(act.script_payload().to_str().unwrap_or(""), out);
            Self::add_ident_words(act.trusted_web_script().to_str().unwrap_or(""), out);
            for c in act.commands() {
                Self::observe_command_words(&c, out);
            }
        }
        for run in node.styled_runs() {
            for act in run.actions() {
                Self::add_ident_words(act.script_payload().to_str().unwrap_or(""), out);
                Self::add_ident_words(act.trusted_web_script().to_str().unwrap_or(""), out);
                for c in act.commands() {
                    Self::observe_command_words(&c, out);
                }
            }
        }
        for comp in node.rich_text_components() {
            if comp.has_style() {
                for act in comp.style().actions() {
                    Self::add_ident_words(act.script_payload().to_str().unwrap_or(""), out);
                    Self::add_ident_words(act.trusted_web_script().to_str().unwrap_or(""), out);
                    for c in act.commands() {
                        Self::observe_command_words(&c, out);
                    }
                }
            }
        }
        for b in node.state_bindings() {
            Self::add_ident_words(b.key().to_str().unwrap_or(""), out);
            if b.has_ast() {
                Self::observe_expr_words(&b.ast(), out);
            }
        }
        if node.has_class_expr() {
            Self::observe_expr_words(&node.class_expr(), out);
        }
        for o in node.style_overrides() {
            if o.has_value() {
                Self::observe_expr_words(&o.value(), out);
            }
        }
        if node.has_canvas_2d() {
            Self::add_ident_words(node.canvas_2d().draw_fn().to_str().unwrap_or(""), out);
        }
        Self::add_ident_words(node.text_value().to_str().unwrap_or(""), out);
        Self::add_ident_words(node.url().to_str().unwrap_or(""), out);
        Self::add_ident_words(node.custom_type().to_str().unwrap_or(""), out);
        for (_, v) in node.component_props().iter().chain(node.html_passthrough().iter()) {
            Self::add_ident_words(v.string_value().to_str().unwrap_or(""), out);
        }
    }
}

/// Fragments, which add no node of their own.
impl<'a> Lowerer<'a> {
    /// Lowers a fragment under `parent`: its children render straight into
    /// `parent`, as in React, where a fragment adds nothing to the tree -- in
    /// a stack they are the stack's own items (spacing, `gap`, `flex` apply
    /// to each). The fragment still counts as a nesting level, which bounds
    /// the walk's recursion like any other element's.
    pub(super) fn lower_jsx_fragment(
        &mut self,
        parent: &mut Parent<'_, '_>,
        frag: &'a JSXFragment<'a>,
    ) -> Result<(), CompileError> {
        self.lower_fragment_children(parent, frag.span, &frag.children)
    }

    /// The children of a fragment (`<>...</>`, `<Fragment>`,
    /// `<React.Fragment key={..}>`), lowered into `parent`.
    pub(super) fn lower_fragment_children(
        &mut self,
        parent: &mut Parent<'_, '_>,
        span: Span,
        children: &'a [JSXChild<'a>],
    ) -> Result<(), CompileError> {
        self.one_output_level_deeper(span, |cx| cx.lower_jsx_children(parent, children, None))
    }

    /// Whether `elem` is React's named fragment: `<Fragment>` (imported from
    /// `react`, or the global name) or `<React.Fragment>`, rather than a
    /// component the program declares (which the caller resolves first).
    pub(super) fn is_named_fragment(elem: &JSXElement<'_>) -> bool {
        match &elem.opening_element.name {
            JSXElementName::Identifier(id) => id.name == "Fragment",
            JSXElementName::IdentifierReference(id) => id.name == "Fragment",
            JSXElementName::MemberExpression(mem) => {
                mem.property.name == "Fragment"
                    && matches!(
                        &mem.object,
                        JSXMemberExpressionObject::IdentifierReference(obj) if obj.name == "React"
                    )
            }
            _ => false,
        }
    }

    pub(in crate::lower) fn apply_branch_extra_locals(
        &mut self,
        extra_locals: &[&'a Statement<'a>],
        branch_locals: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let mut branch_lets: HashMap<&'a str, Option<SymbolId>> =
            branch_locals.keys().map(|&k| (k, None)).collect();
        for &extra_stmt in extra_locals {
            super::body_loops::adopt_pushed_arrays(extra_stmt, branch_locals, &mut branch_lets);
            match extra_stmt {
                Statement::VariableDeclaration(var_decl) => {
                    let nested_component = self.nested_component_in(var_decl);
                    let is_let_decl = matches!(
                        var_decl.kind,
                        VariableDeclarationKind::Let | VariableDeclarationKind::Var
                    );
                    for decl in &var_decl.declarations {
                        if let Some(init) = &decl.init {
                            if let Some(hook) = hook_call_name(init) {
                                self.report_hook_in_branch(hook, init.span());
                                continue;
                            }
                        }
                        if is_let_decl {
                            self.bind_local_let_declarator(
                                decl,
                                extra_stmt,
                                nested_component.as_deref(),
                                branch_locals,
                                &mut branch_lets,
                            );
                        } else if let Some(init) = &decl.init {
                            let subst_init = self.substitute_let_locals_in_expr(
                                init,
                                branch_locals,
                                &branch_lets,
                            );
                            self.bind_local_const_declarator(
                                &decl.id,
                                subst_init,
                                extra_stmt,
                                nested_component.as_deref(),
                                branch_locals,
                            );
                        }
                    }
                }
                Statement::ExpressionStatement(expr_stmt) => {
                    let _ = self.try_apply_let_assignment_expr(
                        &expr_stmt.expression,
                        branch_locals,
                        &branch_lets,
                    );
                }
                Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                    let _ = self.try_apply_let_branch_stmt(extra_stmt, branch_locals, &branch_lets);
                }
                Statement::ForStatement(_) | Statement::ForOfStatement(_) => {
                    let _ = self.try_lift_body_loop(extra_stmt, branch_locals, &branch_lets);
                }
                _ => {}
            }
        }
    }

    pub(super) fn lower_return_branches(
        &mut self,
        parent: &mut Parent<'_, '_>,
        branches: Vec<ReturnBranch<'a>>,
    ) -> Result<(), CompileError> {
        let mut res = Ok(());
        for branch in branches {
            let mut branch_locals: HashMap<&'a str, FrameBinding<'a>> =
                if branch.extra_locals.is_empty() {
                    HashMap::new()
                } else {
                    self.scope
                        .frames
                        .last()
                        .map(|f| {
                            f.names()
                                .filter_map(|name| f.get(name).cloned().map(|b| (name, b)))
                                .collect()
                        })
                        .unwrap_or_default()
                };
            self.apply_branch_extra_locals(&branch.extra_locals, &mut branch_locals);
            let has_branch_locals = !branch_locals.is_empty();
            if has_branch_locals {
                self.push_body_frame(branch_locals);
            }

            let mut skip_branch = false;
            let mut dynamic_guards: Vec<BranchGuard<'a>> = Vec::new();
            for guard in &branch.guards {
                match self.eval_static_branch_guard(guard) {
                    Some(true) => {}
                    Some(false) => {
                        skip_branch = true;
                        break;
                    }
                    None => dynamic_guards.push(guard.clone()),
                }
            }

            if !skip_branch {
                let branch_start = parent.mark();
                let cond_cel = if dynamic_guards.is_empty() {
                    None
                } else {
                    self.lower_branch_guards_to_cel(&dynamic_guards)
                };
                let branch_res = match &cond_cel {
                    Some(cond) => self
                        .under_guard(cond, |this| this.lower_jsx_expression(parent, branch.expr)),
                    None => self.lower_jsx_expression(parent, branch.expr),
                };
                if branch_res.is_ok() {
                    if let Some(cond_cel) = cond_cel {
                        parent.guard_since(branch_start, cond_cel);
                    }
                }
                if res.is_ok() && branch_res.is_err() {
                    res = branch_res;
                }
            }

            if has_branch_locals {
                self.pop_frame();
            }
            if res.is_err() {
                break;
            }
        }
        res
    }

    pub(super) fn collect_branch_stmt(
        &mut self,
        stmt: &'a Statement<'a>,
        running_guards: &mut Vec<BranchGuard<'a>>,
        branches: &mut Vec<ReturnBranch<'a>>,
        exhausted: &mut bool,
    ) -> bool {
        match stmt {
            Statement::IfStatement(if_stmt) => {
                let mut current_guards = running_guards.clone();
                let mut cons_guards = current_guards.clone();
                cons_guards.push(BranchGuard::Expr { expr: &if_stmt.test, negated: false });
                let mut cons_exhausted = false;
                let cons_before = branches.len();
                if !self.collect_branch_target(
                    &if_stmt.consequent,
                    &mut cons_guards,
                    branches,
                    &mut cons_exhausted,
                ) {
                    return false;
                }
                if branches.len() == cons_before {
                    return false;
                }

                current_guards.push(BranchGuard::Expr { expr: &if_stmt.test, negated: true });
                if let Some(alt) = &if_stmt.alternate {
                    let mut alt_exhausted = false;
                    let alt_before = branches.len();
                    if !self.collect_branch_target(
                        alt,
                        &mut current_guards,
                        branches,
                        &mut alt_exhausted,
                    ) {
                        return false;
                    }
                    if branches.len() == alt_before {
                        return false;
                    }
                    if cons_exhausted && alt_exhausted {
                        *exhausted = true;
                    } else {
                        *running_guards = current_guards;
                    }
                } else if cons_exhausted {
                    *running_guards = current_guards;
                }
                true
            }
            Statement::SwitchStatement(sw_stmt) => {
                let disc = &sw_stmt.discriminant;
                let mut prior_cases: Vec<&'a Expression<'a>> = Vec::new();
                let mut pending_cases: Vec<&'a Expression<'a>> = Vec::new();
                let mut has_default = false;
                let mut any_branch = false;

                for case in &sw_stmt.cases {
                    if let Some(test) = &case.test {
                        pending_cases.push(test);
                    } else {
                        has_default = true;
                    }
                    if case.consequent.is_empty() {
                        continue;
                    }
                    let mut locals: Vec<&'a Statement<'a>> = Vec::new();
                    let mut ret_expr: Option<&'a Expression<'a>> = None;
                    let mut valid = true;
                    let stmts: &[Statement<'a>] = if case.consequent.len() == 1 {
                        if let Statement::BlockStatement(block) = &case.consequent[0] {
                            &block.body
                        } else {
                            &case.consequent
                        }
                    } else {
                        &case.consequent
                    };
                    for s in stmts {
                        match s {
                            Statement::VariableDeclaration(_)
                            | Statement::ExpressionStatement(_)
                            | Statement::IfStatement(_)
                            | Statement::SwitchStatement(_)
                            | Statement::ForStatement(_)
                            | Statement::ForOfStatement(_) => {
                                if ret_expr.is_none() {
                                    locals.push(s);
                                }
                            }
                            Statement::ReturnStatement(ret) => {
                                if ret_expr.is_none() {
                                    ret_expr = ret.argument.as_ref();
                                }
                            }
                            Statement::BreakStatement(_) => {
                                if ret_expr.is_none() {
                                    valid = false;
                                }
                            }
                            Statement::EmptyStatement(_)
                            | Statement::TSTypeAliasDeclaration(_)
                            | Statement::TSInterfaceDeclaration(_) => {}
                            _ => {
                                valid = false;
                            }
                        }
                    }
                    let Some(expr) = ret_expr.filter(|_| valid) else {
                        return false;
                    };
                    let mut case_guards = running_guards.clone();
                    if case.test.is_none() {
                        for prior in &prior_cases {
                            case_guards.push(BranchGuard::SwitchNotMatch { disc, test: prior });
                        }
                    } else {
                        case_guards
                            .push(BranchGuard::SwitchMatch { disc, tests: pending_cases.clone() });
                    }
                    prior_cases.extend(pending_cases.drain(..));
                    branches.push(ReturnBranch { guards: case_guards, extra_locals: locals, expr });
                    any_branch = true;
                }
                if !any_branch || !pending_cases.is_empty() {
                    return false;
                }
                if has_default {
                    *exhausted = true;
                } else {
                    for prior in prior_cases {
                        running_guards.push(BranchGuard::SwitchNotMatch { disc, test: prior });
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn collect_branch_target(
        &mut self,
        stmt: &'a Statement<'a>,
        running_guards: &mut Vec<BranchGuard<'a>>,
        branches: &mut Vec<ReturnBranch<'a>>,
        exhausted: &mut bool,
    ) -> bool {
        match stmt {
            Statement::ReturnStatement(ret) => {
                if let Some(arg) = ret.argument.as_ref() {
                    branches.push(ReturnBranch {
                        guards: running_guards.clone(),
                        extra_locals: Vec::new(),
                        expr: arg,
                    });
                    *exhausted = true;
                    true
                } else {
                    false
                }
            }
            Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                self.collect_branch_stmt(stmt, running_guards, branches, exhausted)
            }
            Statement::BlockStatement(block) => {
                let mut locals: Vec<&'a Statement<'a>> = Vec::new();
                for s in &block.body {
                    if *exhausted {
                        break;
                    }
                    match s {
                        Statement::VariableDeclaration(_)
                        | Statement::ExpressionStatement(_)
                        | Statement::ForStatement(_)
                        | Statement::ForOfStatement(_) => {
                            locals.push(s);
                        }
                        Statement::ReturnStatement(ret) => {
                            if let Some(arg) = ret.argument.as_ref() {
                                branches.push(ReturnBranch {
                                    guards: running_guards.clone(),
                                    extra_locals: locals,
                                    expr: arg,
                                });
                                *exhausted = true;
                                return true;
                            }
                            return false;
                        }
                        Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                            let before = branches.len();
                            if self.collect_branch_stmt(s, running_guards, branches, exhausted) {
                                if !locals.is_empty() {
                                    for b in &mut branches[before..] {
                                        let mut combined = locals.clone();
                                        combined.append(&mut b.extra_locals);
                                        b.extra_locals = combined;
                                    }
                                }
                            } else {
                                locals.push(s);
                            }
                        }
                        Statement::EmptyStatement(_)
                        | Statement::TSTypeAliasDeclaration(_)
                        | Statement::TSInterfaceDeclaration(_) => {}
                        _ => return false,
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn eval_static_branch_guard(&self, guard: &BranchGuard<'a>) -> Option<bool> {
        match guard {
            BranchGuard::Expr { expr, negated } => {
                let val = self.static_truthiness(expr)?;
                Some(if *negated { !val } else { val })
            }
            BranchGuard::SwitchMatch { disc, tests } => {
                let mut any_unknown = false;
                for test in tests {
                    match self.eval_static_strict_eq(disc, test) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => any_unknown = true,
                    }
                }
                if any_unknown {
                    None
                } else {
                    Some(false)
                }
            }
            BranchGuard::SwitchNotMatch { disc, test } => {
                self.eval_static_strict_eq(disc, test).map(|eq| !eq)
            }
        }
    }

    fn eval_static_strict_eq(
        &self,
        lhs: &'a Expression<'a>,
        rhs: &'a Expression<'a>,
    ) -> Option<bool> {
        let l = self.resolve_static_expr_bound(lhs, self.scope.view, 8)?;
        let r = self.resolve_static_expr_bound(rhs, self.scope.view, 8)?;
        match (&l, &r) {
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
        }
    }

    /// The literal `expr` stands for, read at `view`, following at most
    /// `depth` names. A prop is followed into the caller's view it was
    /// written in, so `<Switchy mode={mode}/>` resolves the caller's `mode`
    /// rather than re-reading the callee's prop of the same name forever.
    fn resolve_static_expr_bound(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<BoundValue<'a>> {
        if depth == 0 {
            return None;
        }
        match expr.without_parentheses() {
            Expression::StringLiteral(s) => Some(BoundValue::String(s.value.as_str())),
            Expression::NumericLiteral(n) => Some(BoundValue::Number(n.value)),
            Expression::BooleanLiteral(b) => Some(BoundValue::Bool(b.value)),
            Expression::NullLiteral(_) => Some(BoundValue::Null),
            Expression::Identifier(id) => {
                let b = self.bound_in(id.name.as_str(), view)?;
                match b.value {
                    BoundValue::String(_)
                    | BoundValue::Number(_)
                    | BoundValue::Bool(_)
                    | BoundValue::Null => Some(b.value),
                    BoundValue::Expression(inner) => {
                        self.resolve_static_expr_bound(inner, b.view, depth - 1)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn lower_branch_guards_to_cel(&mut self, guards: &[BranchGuard<'a>]) -> Option<ProtoExpr> {
        let mut combined: Option<ProtoExpr> = None;
        for guard in guards {
            let guard_cel = match guard {
                BranchGuard::Expr { expr, negated } => {
                    let cel = self.to_proto_cel(expr);
                    if *negated {
                        cel_not(cel)
                    } else {
                        cel
                    }
                }
                BranchGuard::SwitchMatch { disc, tests } => {
                    let disc_cel = self.to_proto_cel(disc);
                    let mut eq_or: Option<ProtoExpr> = None;
                    for test in tests {
                        let test_cel = self.to_proto_cel(test);
                        let eq = cel_binary("_==_", disc_cel.clone(), test_cel);
                        eq_or = Some(match eq_or {
                            None => eq,
                            Some(prev) => cel_binary("_||_", prev, eq),
                        });
                    }
                    eq_or?
                }
                BranchGuard::SwitchNotMatch { disc, test } => {
                    let disc_cel = self.to_proto_cel(disc);
                    let test_cel = self.to_proto_cel(test);
                    cel_binary("_!=_", disc_cel, test_cel)
                }
            };
            combined = Some(match combined {
                None => guard_cel,
                Some(prev) => cel_and(prev, guard_cel),
            });
        }
        combined
    }

    pub(super) fn render_callback_return(
        &mut self,
        statements: &'a [Statement<'a>],
    ) -> Option<RenderCallback<'a>> {
        self.render_callback_return_with_locals(statements, HashMap::new())
    }

    /// The `return` branches of a render callback's block body, with the
    /// `const`s and early-return `if` / `else` / `switch` guards before them.
    pub(super) fn render_callback_return_with_locals(
        &mut self,
        statements: &'a [Statement<'a>],
        mut locals: HashMap<&'a str, FrameBinding<'a>>,
    ) -> Option<RenderCallback<'a>> {
        let mut branches: Vec<ReturnBranch<'a>> = Vec::new();
        let mut running_guards: Vec<BranchGuard<'a>> = Vec::new();
        let mut pending_locals: Vec<&'a Statement<'a>> = Vec::new();
        let mut let_symbols: HashMap<&'a str, Option<SymbolId>> = HashMap::new();
        let mut exhausted = false;
        for stmt in statements {
            if exhausted {
                break;
            }
            super::body_loops::adopt_pushed_arrays(stmt, &locals, &mut let_symbols);
            match stmt {
                Statement::ReturnStatement(ret) => {
                    if let Some(arg) = ret.argument.as_ref() {
                        branches.push(ReturnBranch {
                            guards: running_guards.clone(),
                            extra_locals: pending_locals.clone(),
                            expr: arg,
                        });
                    }
                    exhausted = true;
                }
                Statement::VariableDeclaration(var_decl)
                    if var_decl.kind == VariableDeclarationKind::Const
                        && var_decl.declarations.iter().all(|d| d.init.is_some()) =>
                {
                    if running_guards.is_empty() && branches.is_empty() {
                        for decl in &var_decl.declarations {
                            let Some(init) = &decl.init else { continue };
                            let subst_init =
                                self.substitute_let_locals_in_expr(init, &locals, &let_symbols);
                            match &decl.id {
                                BindingPattern::BindingIdentifier(id) => {
                                    self.classify(id.symbol_id.get(), Binding::BodyConst);
                                    locals.insert(
                                        id.name.as_str(),
                                        FrameBinding::own(BoundValue::Expression(subst_init)),
                                    );
                                }
                                pat => {
                                    self.bind_destructured_locals(pat, subst_init, &mut locals);
                                }
                            }
                        }
                    } else {
                        pending_locals.push(stmt);
                    }
                }
                Statement::VariableDeclaration(var_decl)
                    if matches!(
                        var_decl.kind,
                        VariableDeclarationKind::Let | VariableDeclarationKind::Var
                    ) =>
                {
                    if running_guards.is_empty() && branches.is_empty() {
                        for decl in &var_decl.declarations {
                            self.bind_local_let_declarator(
                                decl,
                                stmt,
                                None,
                                &mut locals,
                                &mut let_symbols,
                            );
                        }
                    } else {
                        pending_locals.push(stmt);
                    }
                }
                Statement::ExpressionStatement(expr_stmt)
                    if running_guards.is_empty()
                        && branches.is_empty()
                        && self.try_apply_let_assignment_expr(
                            &expr_stmt.expression,
                            &mut locals,
                            &let_symbols,
                        ) => {}
                Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                    let before = branches.len();
                    if !self.collect_branch_stmt(
                        stmt,
                        &mut running_guards,
                        &mut branches,
                        &mut exhausted,
                    ) {
                        if !(running_guards.is_empty()
                            && branches.is_empty()
                            && self.try_apply_let_branch_stmt(stmt, &mut locals, &let_symbols))
                        {
                            let span = stmt.span();
                            self.error_at(
                                DiagnosticCode::UnsupportedCallbackStatement,
                                "This statement in a render callback is ignored; only `const` declarations, returning `if`/`else`/`switch` guards, and the `return` statement are supported.".to_owned(),
                                Span::new(span.start, span.start.saturating_add(span.size().min(40))),
                                UNSUPPORTED_CALLBACK_STATEMENT_EXPLANATION,
                                "Ensure every `if`/`else`/`switch` branch in a render callback returns JSX or `null`, or bind intermediate values with `const`.",
                            );
                        }
                    } else if !pending_locals.is_empty() {
                        for b in &mut branches[before..] {
                            let mut combined = pending_locals.clone();
                            combined.append(&mut b.extra_locals);
                            b.extra_locals = combined;
                        }
                    }
                }
                Statement::ForStatement(_) | Statement::ForOfStatement(_)
                    if running_guards.is_empty()
                        && branches.is_empty()
                        && matches!(
                            self.try_lift_body_loop(stmt, &mut locals, &let_symbols),
                            super::body_loops::LoopLift::Lifted
                        ) => {}
                Statement::EmptyStatement(_)
                | Statement::TSTypeAliasDeclaration(_)
                | Statement::TSInterfaceDeclaration(_) => {}
                _ => {
                    let span = stmt.span();
                    self.error_at(
                        DiagnosticCode::UnsupportedCallbackStatement,
                        "This statement in a render callback is ignored; only `const` declarations, returning `if`/`else`/`switch` guards, and the `return` statement are supported.".to_owned(),
                        Span::new(span.start, span.start.saturating_add(span.size().min(40))),
                        UNSUPPORTED_CALLBACK_STATEMENT_EXPLANATION,
                        "Bind intermediate values with `const` (`const label = fmt(item);`) or inline the expression in the returned JSX.",
                    );
                }
            }
        }
        (!branches.is_empty()).then_some(RenderCallback { branches, locals })
    }
}

/// The explanation every `AE1076` carries.
const UNSUPPORTED_CALLBACK_STATEMENT_EXPLANATION: &str = "Render callbacks (`items.map(item => ...)` and `renderItem`) compile once into a static repeater template. Only `const` bindings, returning `if`/`else`/`switch` guards, and the returned JSX are processed; imperative statements are ignored.";
