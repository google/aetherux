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

//! `className` resolution: the class list an element carries.
//!
//! A class list is text, and in this one position every operand is text too.
//! That is what lets this module read forms the general attribute path leaves
//! alone: `+` is concatenation and never addition, because `"p-" + 2` in class
//! position is the class `p-2` and never the number, and a template literal is
//! its parts written out. The general path cannot assume either -- `{1 + 2}`
//! on a numeric attribute is `3` -- so the readings live here rather than in
//! `extract_static_expr_value`, where they would change `src`, `href` and
//! every other attribute at the same time.
//!
//! What this module does not do is evaluate state. A class list that depends
//! on state is `Dynamic`, and becomes `class_expr` -- one CEL expression the
//! clients add to `class_selectors` rather than substitute for it. Folding
//! still comes first: a class known here costs nothing at runtime, works on a
//! client with no expression engine, and keeps feeding the `animate-*` and
//! `h1`..`h6` derivations in `attr_table`, none of which a carried expression
//! can do.

use super::*;

/// What a `className` expression says.
pub(super) enum ClassList<'a> {
    /// Every class is known here: the whitespace-separated list itself.
    Static(String),
    /// A `StyleSheet.create` / `stylex.create` entry (`styles.card`), which is
    /// a set of style properties and not the name of a class. Carries the
    /// operand as written, for the finding.
    StyleEntry(String),
    /// The list depends on state.
    Dynamic(&'a Expression<'a>),
}

impl<'a> Lowerer<'a> {
    /// What the `className` expression `expr` resolves to, read in the scope
    /// it was written in.
    pub(super) fn resolve_class_list(&self, expr: &'a Expression<'a>) -> ClassList<'a> {
        let unwrapped = expr.without_parentheses();

        // `styles.card` in class position is the commonest way to write what
        // this compiler spells `style={styles.card}`: the entry is a set of
        // properties, so there is no class name to be had from it. Caught
        // before the static read, which would otherwise call it dynamic and
        // give advice about state that has nothing to do with the mistake.
        if let Expression::StaticMemberExpression(mem) = unwrapped {
            if self.stylesheet_entries_for(unwrapped).is_some() {
                if let Expression::Identifier(block) = mem.object.get_inner_expression() {
                    return ClassList::StyleEntry(format!(
                        "{}.{}",
                        block.name.as_str(),
                        mem.property.name.as_str()
                    ));
                }
            }
        }

        match self.static_class_text(expr, self.scope.view, 0) {
            Some(text) => ClassList::Static(text),
            None => ClassList::Dynamic(expr),
        }
    }

    /// The text `expr` contributes to a class list when all of it is known at
    /// build time, read at `view` -- a value followed out of a prop or a
    /// constant is read where it was written.
    ///
    /// `hops` counts the name-to-name steps taken so far. Descending into a
    /// template literal or a `+` is structural and always terminates, but
    /// following one constant to another need not: `const A = B, B = A` is a
    /// cycle, and a compiler must not hang on input however ill-formed.
    fn static_class_text(&self, expr: &'a Expression<'a>, view: View, hops: u32) -> Option<String> {
        if hops > MAX_CLASS_NAME_HOPS {
            return None;
        }
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            // React puts no class on the element for any of these, and the
            // guard shapes (`cond && "on"` where `cond` is a known false,
            // `flag ? "on" : null`) resolve through them. Without this,
            // `className={false}` names a class `false`.
            Expression::NullLiteral(_) => Some(String::new()),
            Expression::BooleanLiteral(b) if !b.value => Some(String::new()),
            Expression::Identifier(id) if id.name.as_str() == "undefined" => Some(String::new()),

            Expression::TemplateLiteral(tpl) => {
                let mut out = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    out.push_str(
                        quasi
                            .value
                            .cooked
                            .as_ref()
                            .map_or(quasi.value.raw.as_str(), |c| c.as_str()),
                    );
                    if i < tpl.expressions.len() {
                        out.push_str(&self.static_class_text(
                            &tpl.expressions[i],
                            view,
                            hops + 1,
                        )?);
                    }
                }
                Some(out)
            }

            // Text, so `+` joins. `extract_static_expr_value` cannot take this
            // reading: it serves numeric attributes too, where `1 + 2` is 3.
            Expression::BinaryExpression(bin)
                if bin.operator == oxc_syntax::operator::BinaryOperator::Addition =>
            {
                let left = self.static_class_text(&bin.left, view, hops + 1)?;
                let right = self.static_class_text(&bin.right, view, hops + 1)?;
                Some(format!("{left}{right}"))
            }

            Expression::Identifier(ident) => {
                if let Some(text) = self.extract_static_expr_value_in(expr, view) {
                    return Some(text.into_owned());
                }
                // A module-level `const` is in no frame, so the frame walk
                // above does not see it. The expression lowerer reaches it
                // through the symbol table, and a class list is read the same
                // way -- otherwise `const BASE = "card"` at the top of the
                // file would be the one place a constant class name did not
                // resolve.
                match self.binding_named_within(ident.name.as_str(), view.body) {
                    Some((body, Binding::ModuleValue { init: Some(init) })) => self
                        .static_class_text(init, View { frame: None, body: Some(body) }, hops + 1),
                    _ => None,
                }
            }

            Expression::StaticMemberExpression(mem) => {
                if let Some(text) = self.extract_static_expr_value_in(expr, view) {
                    return Some(text.into_owned());
                }
                let (body, init) = self.resolve_namespace_value_init(mem, view.body)?;
                self.static_class_text(init, View { frame: None, body: Some(body) }, hops + 1)
            }

            Expression::CallExpression(call) => {
                if let Expression::Identifier(id) = call.callee.get_inner_expression() {
                    if self.is_clsx_ident(id.name.as_str(), view) {
                        return self.static_clsx_call(call, view, hops + 1);
                    }
                }
                self.extract_static_expr_value_in(expr, view).map(|v| v.into_owned())
            }

            _ => self.extract_static_expr_value_in(expr, view).map(|v| v.into_owned()),
        }
    }

    /// Whether `name` at `view` resolves to the built-in `clsx` / `classnames`
    /// utility (either as a framework-supplied global or imported from
    /// `"clsx"`, `"clsx/lite"`, or `"classnames"`).
    pub(super) fn is_clsx_ident(&self, name: &str, view: View) -> bool {
        if self.bound_in(name, view).is_some() || self.is_callback_local(name, view) {
            return false;
        }
        match self.binding_named_within(name, view.body) {
            None => matches!(name, "clsx" | "classnames"),
            Some((_, Binding::Import { source })) => {
                matches!(source.as_str(), "clsx" | "clsx/lite" | "classnames")
            }
            _ => false,
        }
    }

    fn static_clsx_call(
        &self,
        call: &'a CallExpression<'a>,
        view: View,
        hops: u32,
    ) -> Option<String> {
        if hops > MAX_CLASS_NAME_HOPS {
            return None;
        }
        let mut parts = Vec::new();
        for arg in &call.arguments {
            let expr = arg.as_expression()?;
            self.collect_static_clsx_arg(expr, view, hops + 1, &mut parts)?;
        }
        Some(parts.join(" "))
    }

    fn collect_static_clsx_arg(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        hops: u32,
        out: &mut Vec<String>,
    ) -> Option<()> {
        if hops > MAX_CLASS_NAME_HOPS {
            return None;
        }
        match expr.without_parentheses() {
            Expression::NullLiteral(_) | Expression::BooleanLiteral(_) => Some(()),
            Expression::Identifier(id) if id.name.as_str() == "undefined" => Some(()),
            Expression::NumericLiteral(n) => {
                if n.value != 0.0 && !n.value.is_nan() {
                    let s = n.raw.as_ref().map_or_else(|| n.value.to_string(), |r| r.to_string());
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
                Some(())
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(_) => return None,
                        ArrayExpressionElement::Elision(_) => {}
                        _ => {
                            let el_expr = elem.as_expression()?;
                            self.collect_static_clsx_arg(el_expr, view, hops + 1, out)?;
                        }
                    }
                }
                Some(())
            }
            Expression::ObjectExpression(obj) => {
                for prop in &obj.properties {
                    let ObjectPropertyKind::ObjectProperty(p) = prop else {
                        return None;
                    };
                    if p.computed {
                        return None;
                    }
                    let key_name = match &p.key {
                        PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                        PropertyKey::StringLiteral(s) => s.value.as_str(),
                        PropertyKey::NumericLiteral(n) => n.raw.as_ref()?.as_str(),
                        _ => return None,
                    };
                    let truthy = self.static_clsx_truthy(&p.value, view, hops + 1)?;
                    let trimmed = key_name.trim();
                    if truthy && !trimmed.is_empty() {
                        out.push(trimmed.to_owned());
                    }
                }
                Some(())
            }
            Expression::LogicalExpression(log) => match log.operator {
                oxc_syntax::operator::LogicalOperator::And => {
                    if self.static_clsx_truthy(&log.left, view, hops + 1)? {
                        self.collect_static_clsx_arg(&log.right, view, hops + 1, out)?;
                    }
                    Some(())
                }
                oxc_syntax::operator::LogicalOperator::Or => {
                    if self.static_clsx_truthy(&log.left, view, hops + 1)? {
                        self.collect_static_clsx_arg(&log.left, view, hops + 1, out)?;
                    } else {
                        self.collect_static_clsx_arg(&log.right, view, hops + 1, out)?;
                    }
                    Some(())
                }
                oxc_syntax::operator::LogicalOperator::Coalesce => None,
            },
            Expression::ConditionalExpression(cond) => {
                if self.static_clsx_truthy(&cond.test, view, hops + 1)? {
                    self.collect_static_clsx_arg(&cond.consequent, view, hops + 1, out)
                } else {
                    self.collect_static_clsx_arg(&cond.alternate, view, hops + 1, out)
                }
            }
            _ => {
                let text = self.static_class_text(expr, view, hops + 1)?;
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
                Some(())
            }
        }
    }

    fn static_clsx_truthy(&self, expr: &'a Expression<'a>, view: View, hops: u32) -> Option<bool> {
        if hops > MAX_CLASS_NAME_HOPS {
            return None;
        }
        match expr.without_parentheses() {
            Expression::BooleanLiteral(b) => Some(b.value),
            Expression::NullLiteral(_) => Some(false),
            Expression::Identifier(id) if id.name.as_str() == "undefined" => Some(false),
            Expression::NumericLiteral(n) => Some(n.value != 0.0 && !n.value.is_nan()),
            Expression::StringLiteral(s) => Some(!s.value.is_empty()),
            Expression::UnaryExpression(u)
                if u.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.static_clsx_truthy(&u.argument, view, hops + 1).map(|b| !b)
            }
            _ => None,
        }
    }

    /// Carries a class list that depends on state as `class_expr`: one CEL
    /// expression evaluating to a whitespace-separated list the clients *add*
    /// to `class_selectors`.
    ///
    /// The addition is the whole point. Assigning the result to `class` would
    /// erase the classes the renderers put on the element themselves -- the
    /// layout classes, the animation classes, the frozen background
    /// registry's, the shimmer -- none of which this expression can know
    /// about. `class_selectors` stays the base and this is only ever a delta
    /// over it.
    ///
    /// Nothing is reported. Every client reads the field: the web runtime
    /// evaluates it against the state it already tracks, and the shared Rust
    /// core registers it as a reactive binding and folds its result into
    /// `class_selectors` before Android and iOS ever see the node, so a
    /// carried expression is not a gap in reach the way AE1049 and AE1067
    /// are.
    ///
    /// An expression the CEL lowerer cannot express is already AE1058's to
    /// report; `to_proto_cel` records it and yields the placeholder, so the
    /// class is refused with a reason rather than silently.
    pub(super) fn apply_class_expr(&mut self, node: &mut UINodeMut<'_>, expr: &'a Expression<'a>) {
        let ast = self.to_proto_cel(expr);
        // A list picked by the theme (`theme === 'dark' ? 'a' : 'b'`) is
        // carried all the same, but a design token would do it in the paint
        // pass, with high contrast too (AE1084).
        if cel_has_theme_ternary(&ast.as_view()) {
            let node_id = node.id().to_string();
            self.report_theme_ternary("`className`", expr.span(), &node_id);
        }
        // A list picked by a `useMedia` result is an `@media` rule's job (AE1086).
        if cel_reads_media(&ast.as_view()) {
            let node_id = node.id().to_string();
            self.report_media_in_style("`className`", expr.span(), &node_id);
        }
        node.set_class_expr(ast);
    }

    /// `className={styles.card}`: `warning[AE1077]`, and no class is set.
    ///
    /// The only class list left with nowhere to go. A `StyleSheet.create`
    /// entry is a set of style properties, so unlike a state-dependent list
    /// there is no expression to carry -- there is no class name in it at
    /// all. The finding names `style={styles.card}` rather than talking about
    /// state, which has nothing to do with the mistake.
    pub(super) fn refuse_style_entry_class(
        &mut self,
        node: &mut UINodeMut<'_>,
        operand: &str,
        span_start: u32,
    ) {
        let span = self.resolve_source_span(span_start as usize, 0);
        let node_id = node.id().to_string();
        let mut diag = AetherDiagnostic::warning_code(
            DiagnosticCode::UnresolvedClassName,
            format!(
                "`className={{{operand}}}` passes a `StyleSheet.create` entry to `className`; no class was set."
            ),
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_explanation(UNRESOLVED_CLASS_NAME_EXPLANATION)
        .with_suggested_fix(format!("Use `style={{{operand}}}` instead."))
        .with_span(span);
        if !node_id.is_empty() {
            diag = diag.with_node_id(node_id);
        }
        self.push_diagnostic_once(diag);
    }
}

/// How many name-to-name steps a class list is followed through before it is
/// called unknown. A cycle (`const A = B, B = A`) is the reason there is a cap
/// at all; the depth real code reaches is one or two.
const MAX_CLASS_NAME_HOPS: u32 = 16;

/// The explanation every `AE1077` carries.
pub(super) const UNRESOLVED_CLASS_NAME_EXPLANATION: &str = "`StyleSheet.create` and `stylex.create` entries define style properties rather than CSS class names, so they must be passed to `style={...}` rather than `className={...}`.";
