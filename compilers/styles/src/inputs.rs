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

//! Enumerable bound style values (design doc §4.6a).
//!
//! A `StyleOverride` whose value only picks between constants (`done ? "#999" : "#111"`, nested
//! ternaries, `status == "ok" ? … : status == "warn" ? … : …`) does not need to be evaluated,
//! parsed and laid over the node's style at runtime: every value it can take is known at link
//! time. The linker turns each distinct condition into an **input**, a synthetic class
//! `__ae_v<n>` that a `class=__ae_v<n>` binding on the condition turns on, and enumerates every
//! input combination into the node's `StyleSwitch` with the overrides' values folded in. A
//! condition change is then a case swap like any other class change: an id swap with dirty
//! phases from the facet diff, no own style, no string parsing.
//!
//! Conditions are deduplicated across the node's overrides, so one `done` drives `color` and
//! `textDecoration` together, and `!c` / `c == true` are the same input as `c`. Comparisons of
//! one operand against different literals exclude each other, so a chain over `k` literals
//! costs `k + 1` cases, not `2^k`.
//!
//! Web keeps rendering these overrides inline (`StyleOverride.enumerated` only tells native
//! screens to drop them), so web SSR ignores the synthetic classes and bindings.

use std::collections::BTreeSet;

use expr_rust_proto::constant::ConstantKindOneof;
use expr_rust_proto::expr::{Call, ExprKindOneof};
use expr_rust_proto::{Expr, ExprView};
use layout_rust_proto::{StateBinding, StyleField, UINodeMut, UINodeView};

use crate::cascade::ResolvedStyle;
use crate::link::CLASS_BINDING_PREFIX;

/// The prefix of the synthetic classes that stand for a node's style inputs.
pub const STYLE_INPUT_PREFIX: &str = "__ae_v";

/// Whether `name` (with or without a leading dot) is one of the linker's synthetic input
/// classes: a style input (`__ae_v<n>`) or a media input (`__ae_m<n>`, [`crate::media`]).
/// Neither is an authored class, and web renders what both stand for without them.
pub fn is_style_input_class(name: &str) -> bool {
    name.strip_prefix('.').unwrap_or(name).starts_with(STYLE_INPUT_PREFIX)
        || crate::media::is_media_input_class(name)
}

/// Most inputs the linker enumerates for one node before demoting overrides.
const MAX_INPUTS: usize = 10;

/// What an enumerable override evaluates to, given which inputs are on.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    /// A constant: the CSS value text, or `None` for "no inline value" (`null`).
    Leaf(Option<String>),
    /// `input ? then : otherwise` (swapped when `negated`).
    Pick { input: usize, negated: bool, then: Box<Value>, otherwise: Box<Value> },
}

impl Value {
    fn eval(&self, on: &[bool]) -> Option<&str> {
        match self {
            Value::Leaf(v) => v.as_deref(),
            Value::Pick { input, negated, then, otherwise } => {
                if on[*input] != *negated {
                    then.eval(on)
                } else {
                    otherwise.eval(on)
                }
            }
        }
    }

    fn inputs(&self, out: &mut BTreeSet<usize>) {
        if let Value::Pick { input, then, otherwise, .. } = self {
            out.insert(*input);
            then.inputs(out);
            otherwise.inputs(out);
        }
    }

    fn remap(&mut self, map: &[Option<usize>]) {
        if let Value::Pick { input, then, otherwise, .. } = self {
            *input = map[*input].expect("a kept value's inputs are kept");
            then.remap(map);
            otherwise.remap(map);
        }
    }
}

/// One condition a node's enumerable overrides depend on.
#[derive(Clone, Debug)]
struct Input {
    /// The condition's canonical text (ids ignored), which deduplicates it.
    canon: String,
    /// The condition, in positive form: what the `class=` binding evaluates.
    ast: Expr,
    /// For `operand == literal`, the canonical operand: inputs on one operand exclude each
    /// other (at most one comparison against distinct literals holds).
    eq_operand: Option<String>,
}

/// One enumerable override: its index in `UINode.style_overrides`, its field and value.
#[derive(Clone, Debug)]
struct Prop {
    index: usize,
    field: StyleField,
    value: Value,
}

/// A node's enumerable overrides and the inputs they depend on.
#[derive(Clone, Debug, Default)]
pub struct StyleInputs {
    inputs: Vec<Input>,
    props: Vec<Prop>,
}

impl StyleInputs {
    /// The node's overrides whose values only pick between constants, and their conditions.
    /// Overrides of a field this build does not know, or whose value is computed, are left out
    /// (they stay runtime overrides).
    pub fn collect(node: UINodeView<'_>) -> Self {
        let mut out = Self::default();
        for (index, o) in node.style_overrides().iter().enumerate() {
            if aether_style_kv::style_field_spec(o.field()).is_none() || !o.has_value() {
                continue;
            }
            let mut inputs = out.inputs.clone();
            if let Some(value) = value_tree(o.value(), &mut inputs) {
                out.inputs = inputs;
                out.props.push(Prop { index, field: o.field(), value });
            }
        }
        out
    }

    /// Whether no override is enumerable.
    pub fn is_empty(&self) -> bool {
        self.props.is_empty()
    }

    /// How many input combinations are reachable (comparisons on one operand exclude each
    /// other); `usize::MAX` past [`MAX_INPUTS`].
    pub fn combinations(&self) -> usize {
        if self.inputs.len() > MAX_INPUTS {
            return usize::MAX;
        }
        self.assignments().len()
    }

    /// Every reachable assignment of the inputs, in a stable order (all off first).
    pub fn assignments(&self) -> Vec<Vec<bool>> {
        let n = self.inputs.len();
        (0..1usize << n.min(MAX_INPUTS))
            .map(|bits| (0..n).map(|i| bits & (1 << i) != 0).collect::<Vec<bool>>())
            .filter(|on| self.reachable(on))
            .collect()
    }

    fn reachable(&self, on: &[bool]) -> bool {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (input, &is_on) in self.inputs.iter().zip(on) {
            if let (true, Some(operand)) = (is_on, input.eq_operand.as_deref()) {
                if !seen.insert(operand) {
                    return false;
                }
            }
        }
        true
    }

    /// Demotes overrides (the one with the most inputs first) until at most `max_cases` cases
    /// remain once each of `base_cases` is multiplied by the input combinations. Returns the
    /// demoted fields; they stay runtime overrides.
    pub fn fit(&mut self, base_cases: usize, max_cases: usize) -> Vec<StyleField> {
        let mut demoted = Vec::new();
        while !self.props.is_empty()
            && self.combinations().saturating_mul(base_cases.max(1)) > max_cases
        {
            let widest = (0..self.props.len())
                .max_by_key(|&i| {
                    let mut used = BTreeSet::new();
                    self.props[i].value.inputs(&mut used);
                    (used.len(), i)
                })
                .expect("props is not empty");
            demoted.push(self.props.remove(widest).field);
            self.drop_unused_inputs();
        }
        demoted
    }

    fn drop_unused_inputs(&mut self) {
        let mut used = BTreeSet::new();
        for p in &self.props {
            p.value.inputs(&mut used);
        }
        let mut map = vec![None; self.inputs.len()];
        let mut kept = Vec::new();
        for (i, input) in std::mem::take(&mut self.inputs).into_iter().enumerate() {
            if used.contains(&i) {
                map[i] = Some(kept.len());
                kept.push(input);
            }
        }
        self.inputs = kept;
        for p in &mut self.props {
            p.value.remap(&map);
        }
    }

    /// The synthetic classes that are on under `on`.
    pub fn classes(&self, on: &[bool]) -> Vec<String> {
        (0..self.inputs.len()).filter(|&i| on[i]).map(input_class).collect()
    }

    /// Lays the overrides' values under `on` over every combo of `resolved` (an override beats
    /// `:hover` as an inline style does), as the core does at runtime.
    pub fn apply(&self, on: &[bool], resolved: &mut ResolvedStyle) {
        for p in &self.props {
            let Some(value) = p.value.eval(on) else {
                continue;
            };
            aether_style_kv::apply_style_override(&mut resolved.base, p.field, value);
            for combo in &mut resolved.combos {
                aether_style_kv::apply_style_override(combo, p.field, value);
            }
        }
    }

    /// Writes the inputs' `class=__ae_v<n>` bindings onto `node` and marks the enumerated
    /// overrides, once their cases are in the node's `StyleSwitch`.
    pub fn write(&self, node: &mut UINodeMut<'_>) {
        for (i, input) in self.inputs.iter().enumerate() {
            let mut b = StateBinding::new();
            b.set_key(format!("{CLASS_BINDING_PREFIX}{}", input_class(i)));
            b.set_ast(input.ast.clone());
            node.state_bindings_mut().push(b);
        }
        for p in &self.props {
            if let Some(mut o) = node.style_overrides_mut().get_mut(p.index) {
                o.set_enumerated(true);
            }
        }
    }
}

/// Undoes [`StyleInputs::write`] and [`crate::media::MediaInputs::write`] on a node linked
/// before, so linking again starts from the compiler's output.
pub fn reset(node: &mut UINodeMut<'_>) {
    let synthetic = |b: &layout_rust_proto::StateBindingView<'_>| {
        b.key()
            .to_str()
            .unwrap_or_default()
            .strip_prefix(CLASS_BINDING_PREFIX)
            .is_some_and(is_style_input_class)
    };
    if node.state_bindings().iter().any(|b| synthetic(&b)) {
        let kept: Vec<StateBinding> =
            node.state_bindings().iter().filter(|b| !synthetic(b)).map(|b| b.to_owned()).collect();
        node.state_bindings_mut().clear();
        for b in kept {
            node.state_bindings_mut().push(b);
        }
    }
    for i in 0..node.style_overrides().len() {
        if let Some(mut o) = node.style_overrides_mut().get_mut(i) {
            if o.enumerated() {
                o.set_enumerated(false);
            }
        }
    }
}

fn input_class(i: usize) -> String {
    format!("{STYLE_INPUT_PREFIX}{i}")
}

/// `expr` as a [`Value`] when it is a constant or a tree of `?:` over constants, adding its
/// conditions to `inputs`.
fn value_tree(expr: ExprView<'_>, inputs: &mut Vec<Input>) -> Option<Value> {
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => Some(Value::Leaf(constant_text(c.constant_kind())?)),
        ExprKindOneof::CallExpr(call) => {
            let args: Vec<ExprView<'_>> = call.args().iter().collect();
            match (call.function().to_str().ok()?, args.as_slice()) {
                ("_?_:_", [cond, then, otherwise]) => {
                    let (input, negated) = input_for(*cond, inputs);
                    Some(Value::Pick {
                        input,
                        negated,
                        then: Box::new(value_tree(*then, inputs)?),
                        otherwise: Box::new(value_tree(*otherwise, inputs)?),
                    })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The text a constant evaluates to as a style value, as the core stringifies it: `Some(None)`
/// for `null` (no inline value), `None` for a constant that is not a style value.
fn constant_text(c: ConstantKindOneof<'_>) -> Option<Option<String>> {
    Some(match c {
        ConstantKindOneof::BoolValue(b) => Some(b.to_string()),
        ConstantKindOneof::StringValue(s) => Some(s.to_str().ok()?.to_string()),
        ConstantKindOneof::Int64Value(n) => Some(n.to_string()),
        ConstantKindOneof::Uint64Value(n) => Some(n.to_string()),
        ConstantKindOneof::DoubleValue(d) if d.is_finite() => Some(js_number(d)),
        ConstantKindOneof::NullValue(_) => None,
        _ => return None,
    })
}

/// A double as JavaScript prints it, for the values compilers emit (`12`, `0.5`).
fn js_number(d: f64) -> String {
    if d.fract() == 0.0 && d.abs() < 1e15 {
        format!("{}", d as i64)
    } else {
        format!("{d}")
    }
}

/// The input `cond` selects on, and whether the branch is taken when it is off. `!c`,
/// `c == true`, `c == false` and `a != b` share the input of `c` / `a == b`.
fn input_for(cond: ExprView<'_>, inputs: &mut Vec<Input>) -> (usize, bool) {
    let mut negated = false;
    let mut cond: Expr = cond.to_owned();
    loop {
        let next = match call_parts(cond.as_view()) {
            Some((f, args)) => match (f.as_str(), args.as_slice()) {
                ("!_", [a]) => {
                    negated = !negated;
                    Some(a.to_owned())
                }
                ("_==_", [a, b]) | ("_==_", [b, a]) if bool_const(*b).is_some() => {
                    negated ^= bool_const(*b) == Some(false);
                    Some(a.to_owned())
                }
                ("_!=_", [a, b]) => {
                    negated = !negated;
                    Some(call_expr("_==_", vec![a.to_owned(), b.to_owned()]))
                }
                _ => None,
            },
            None => None,
        };
        match next {
            Some(n) => cond = n,
            None => break,
        }
    }
    let view = cond.as_view();
    let eq_operand = match call_parts(view) {
        Some((f, args)) if f == "_==_" && args.len() == 2 => {
            match (is_literal(args[0]), is_literal(args[1])) {
                (false, true) => canon(args[0]),
                (true, false) => canon(args[1]),
                _ => None,
            }
        }
        _ => None,
    };
    // A condition with no canonical text is its own input.
    let key = canon(view).unwrap_or_else(|| format!("\u{0}{}", inputs.len()));
    if let Some(i) = inputs.iter().position(|x| x.canon == key) {
        return (i, negated);
    }
    inputs.push(Input { canon: key, ast: cond, eq_operand });
    (inputs.len() - 1, negated)
}

fn call_parts(expr: ExprView<'_>) -> Option<(String, Vec<ExprView<'_>>)> {
    match expr.expr_kind() {
        ExprKindOneof::CallExpr(call) if !call.has_target() => {
            Some((call.function().to_str().ok()?.to_string(), call.args().iter().collect()))
        }
        _ => None,
    }
}

fn call_expr(function: &str, args: Vec<Expr>) -> Expr {
    let mut c = Call::new();
    c.set_function(function.to_string());
    for a in args {
        c.args_mut().push(a);
    }
    let mut e = Expr::new();
    e.set_call_expr(c);
    e
}

fn bool_const(expr: ExprView<'_>) -> Option<bool> {
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => match c.constant_kind() {
            ConstantKindOneof::BoolValue(b) => Some(b),
            _ => None,
        },
        _ => None,
    }
}

fn is_literal(expr: ExprView<'_>) -> bool {
    matches!(expr.expr_kind(), ExprKindOneof::ConstExpr(_))
}

/// The canonical text of `expr`, ignoring expression ids; `None` for kinds it does not cover.
fn canon(expr: ExprView<'_>) -> Option<String> {
    Some(match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => match c.constant_kind() {
            ConstantKindOneof::StringValue(s) => format!("{:?}", s.to_str().ok()?),
            ConstantKindOneof::Int64Value(n) => format!("{n}"),
            ConstantKindOneof::Uint64Value(n) => format!("{n}u"),
            ConstantKindOneof::DoubleValue(d) => format!("{d:?}"),
            ConstantKindOneof::BoolValue(b) => format!("{b}"),
            ConstantKindOneof::NullValue(_) => "null".to_string(),
            _ => return None,
        },
        ExprKindOneof::IdentExpr(i) => i.name().to_str().ok()?.to_string(),
        ExprKindOneof::SelectExpr(s) => format!(
            "{}.{}{}",
            canon(s.operand())?,
            s.field().to_str().ok()?,
            if s.test_only() { "?" } else { "" }
        ),
        ExprKindOneof::CallExpr(c) => {
            let target =
                if c.has_target() { format!("{}.", canon(c.target())?) } else { String::new() };
            let args: Option<Vec<String>> = c.args().iter().map(canon).collect();
            format!("{target}{}({})", c.function().to_str().ok()?, args?.join(","))
        }
        ExprKindOneof::ListExpr(l) => {
            let items: Option<Vec<String>> = l.elements().iter().map(canon).collect();
            format!("[{}]", items?.join(","))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::Constant;
    use layout_rust_proto::{LayoutStyle, StyleOverride, UINode};

    fn s(v: &str) -> Expr {
        let mut c = Constant::new();
        c.set_string_value(v.to_string());
        let mut e = Expr::new();
        e.set_const_expr(c);
        e
    }

    fn null() -> Expr {
        let mut c = Constant::new();
        c.set_null_value(Default::default());
        let mut e = Expr::new();
        e.set_const_expr(c);
        e
    }

    fn ident(name: &str) -> Expr {
        let mut i = Ident::new();
        i.set_name(name.to_string());
        let mut e = Expr::new();
        e.set_ident_expr(i);
        e
    }

    fn ternary(c: Expr, a: Expr, b: Expr) -> Expr {
        call_expr("_?_:_", vec![c, a, b])
    }

    fn node(overrides: Vec<(StyleField, Expr)>) -> UINode {
        let mut n = UINode::new();
        n.set_id("n");
        for (field, value) in overrides {
            let mut o = StyleOverride::new();
            o.set_field(field);
            o.set_value(value);
            n.style_overrides_mut().push(o);
        }
        n
    }

    #[test]
    fn shares_one_input_across_properties_and_negations() {
        let mut with_id = ident("done");
        with_id.set_id(7);
        let n = node(vec![
            (StyleField::Color, ternary(ident("done"), s("#999"), s("#111"))),
            (
                StyleField::TextDecoration,
                ternary(call_expr("!_", vec![with_id]), s("none"), s("line-through")),
            ),
        ]);
        let inputs = StyleInputs::collect(n.as_view());
        assert_eq!(inputs.inputs.len(), 1);
        assert_eq!(inputs.combinations(), 2);
        let on = [true];
        assert_eq!(inputs.props[0].value.eval(&on), Some("#999"));
        assert_eq!(inputs.props[1].value.eval(&on), Some("line-through"));
        assert_eq!(inputs.props[1].value.eval(&[false]), Some("none"));
    }

    #[test]
    fn comparisons_on_one_operand_exclude_each_other() {
        // status == "ok" ? green : status == "warn" ? amber : status == "bad" ? red : grey
        let eq = |lit: &str| call_expr("_==_", vec![ident("status"), s(lit)]);
        let v = ternary(
            eq("ok"),
            s("green"),
            ternary(eq("warn"), s("orange"), ternary(eq("bad"), s("red"), s("grey"))),
        );
        let inputs = StyleInputs::collect(node(vec![(StyleField::Background, v)]).as_view());
        assert_eq!(inputs.inputs.len(), 3);
        assert_eq!(inputs.combinations(), 4, "k literals cost k + 1 cases");
    }

    #[test]
    fn computed_values_stay_runtime_overrides() {
        let n = node(vec![
            (StyleField::Opacity, ident("fade")),
            (StyleField::Color, ternary(ident("a"), ident("userColor"), s("#000"))),
            (StyleField::Background, ternary(ident("a"), s("red"), null())),
        ]);
        let inputs = StyleInputs::collect(n.as_view());
        assert_eq!(inputs.props.len(), 1);
        assert_eq!(inputs.props[0].index, 2);
        assert_eq!(inputs.props[0].value.eval(&[false]), None, "null shows the set's value");
    }

    #[test]
    fn fit_demotes_the_widest_override() {
        let wide = (0..4).fold(s("x"), |acc, i| ternary(ident(&format!("c{i}")), s("red"), acc));
        let n = node(vec![
            (StyleField::Color, ternary(ident("done"), s("#999"), s("#111"))),
            (StyleField::Background, wide),
        ]);
        let mut inputs = StyleInputs::collect(n.as_view());
        assert_eq!(inputs.combinations(), 32);
        assert_eq!(inputs.fit(2, 32), vec![StyleField::Background]);
        assert_eq!(inputs.inputs.len(), 1);
        assert_eq!(inputs.combinations(), 2);
        assert_eq!(inputs.props[0].value.eval(&[true]), Some("#999"));
    }

    #[test]
    fn writes_bindings_and_resets_them() {
        let mut n = node(vec![(StyleField::Color, ternary(ident("done"), s("#999"), s("#111")))]);
        let inputs = StyleInputs::collect(n.as_view());
        inputs.write(&mut n.as_mut());
        let keys: Vec<String> = n.state_bindings().iter().map(|b| b.key().to_string()).collect();
        assert_eq!(keys, vec!["class=__ae_v0"]);
        assert!(n.style_overrides().get(0).unwrap().enumerated());
        reset(&mut n.as_mut());
        assert!(n.state_bindings().is_empty());
        assert!(!n.style_overrides().get(0).unwrap().enumerated());
    }

    #[test]
    fn applies_values_over_every_combo() {
        let n = node(vec![(StyleField::Opacity, ternary(ident("dim"), s("0.5"), null()))]);
        let inputs = StyleInputs::collect(n.as_view());
        let mut hover = LayoutStyle::new();
        hover.set_opacity(0.9);
        let mut resolved = ResolvedStyle {
            base: LayoutStyle::new(),
            states: vec![crate::InteractionState::Hover],
            combos: vec![LayoutStyle::new(), hover],
            animation: None,
            matched: Vec::new(),
            unmatched_classes: Vec::new(),
            notes: Vec::new(),
        };
        let before = resolved.clone();
        inputs.apply(&[false], &mut resolved);
        assert_eq!(resolved.combos[1].opacity(), before.combos[1].opacity());
        inputs.apply(&[true], &mut resolved);
        assert_eq!(resolved.base.opacity(), 0.5);
        assert_eq!(resolved.combos[1].opacity(), 0.5, "inline beats :hover");
        assert!(is_style_input_class(".__ae_v3") && !is_style_input_class("card"));
    }
}
