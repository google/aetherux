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

//! The classes a node's typed `size` stands for, shared by web SSR and the native linker so the
//! two cannot drift.
//!
//! Web gives a sized control its size class (`<button class="ae-button-sm">`, and swaps it at
//! runtime when `size` is bound to state), and the stylesheet sizes it from there
//! (`.ae-button-sm { height: 32px }` beats the `button` rule's `40px`). The native linker matches
//! the same rules:
//! - a static `size` becomes the class itself ([`crate::StyleIntent::with_builtin_classes`]);
//! - a bound `size` becomes one `class=<prefix>-<size>` binding per size
//!   ([`add_size_class_bindings`]), at most one of them true at a time. The linker enumerates them
//!   as one exclusive group ([`exclusive_size_group`]), six `StyleSwitch` cases rather than
//!   thirty-two, and the clients select the case from bindings they already evaluate.

use expr_rust_proto::expr::Call;
use expr_rust_proto::{Constant, Expr};
use layout_rust_proto::{ComponentSize, NodeType, StateBinding, UINodeMut, UINodeView};
use protobuf::AsView as _;

use crate::link::CLASS_BINDING_PREFIX;

/// The sizes a size class can name, as the value a binding evaluates to (trimmed, lowercase) and
/// the class suffix.
pub const SIZES: [(&str, ComponentSize); 5] = [
    ("xs", ComponentSize::Xs),
    ("sm", ComponentSize::Sm),
    ("md", ComponentSize::Md),
    ("lg", ComponentSize::Lg),
    ("xl", ComponentSize::Xl),
];

/// The prefixes a size class can have: `<prefix>-<size>`.
const SIZE_CLASS_PREFIXES: [&str; 8] = [
    "ae-button",
    "ae-switch",
    "ae-checkbox",
    "ae-radio",
    "ae-slider",
    "ae-select",
    "ae-input",
    "ae-badge",
];

/// The size class prefix of a node, or `None` when its `size` names no class: a button that is
/// not a chip (a chip's size is its own `ae-chip-*` class), a form control, or a badge text.
pub fn size_class_prefix(node: UINodeView<'_>) -> Option<&'static str> {
    let has_class =
        |name: &str| node.class_selectors().iter().any(|c| c.to_str().ok() == Some(name));
    match node.r#type() {
        NodeType::Button if !has_class("ae-chip") => Some("ae-button"),
        NodeType::Switch => Some("ae-switch"),
        NodeType::Checkbox => Some("ae-checkbox"),
        NodeType::RadioButton => Some("ae-radio"),
        NodeType::Slider => Some("ae-slider"),
        NodeType::Picker => Some("ae-select"),
        NodeType::Input | NodeType::DatePicker => Some("ae-input"),
        NodeType::Text if has_class("ae-badge") => Some("ae-badge"),
        _ => None,
    }
}

/// The class web always gives a node of this type, whatever its `size`: `<input class="ae-input">`
/// (text fields and date pickers) and `<select class="ae-select">`. Their rules carry the
/// control's box (`.ae-input, .ae-select { height: 44px }` in `aether-components.css`), so the
/// native cascade has to see them too, or a field is as tall as its text on Android and iOS.
///
/// A textarea with `rows` is left out: web sizes it by its rows (`textarea.ae-input[rows] {
/// height: auto }` in `aether-components.web.css`), as the native fields do. Without `rows` it is
/// 44px tall like a single-line field.
pub fn base_class(node: UINodeView<'_>) -> Option<&'static str> {
    match node.r#type() {
        NodeType::Input if node.input_multiline() && node.visible_line_count() > 0 => None,
        NodeType::Input | NodeType::DatePicker => Some("ae-input"),
        NodeType::Picker => Some("ae-select"),
        _ => None,
    }
}

/// The class suffix of `size` (`"sm"`), or `None` for `UNSPECIFIED`.
pub fn size_suffix(size: ComponentSize) -> Option<&'static str> {
    SIZES.iter().find(|(_, s)| *s == size).map(|(name, _)| *name)
}

/// Whether `node` has a `size` state binding.
pub fn has_size_binding(node: UINodeView<'_>) -> bool {
    node.state_bindings().iter().any(|b| {
        aether_style_kv::effective_binding_field(b) == Some(layout_rust_proto::BindingField::Size)
    })
}

/// For a node whose `size` is bound to state, adds one `class=<prefix>-<size>` binding per size,
/// each true while `toLowerCase(trim(<size expr>)) == "<size>"` (web's runtime reads the value
/// the same way). Idempotent: a binding already there is not added again.
pub fn add_size_class_bindings(node: &mut UINodeMut<'_>) {
    let view = node.as_view();
    let Some(prefix) = size_class_prefix(view) else { return };
    let Some(size_ast) = view
        .state_bindings()
        .iter()
        .find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::Size)
        })
        .map(|b| b.ast().to_owned())
    else {
        return;
    };
    let existing: Vec<String> = view
        .state_bindings()
        .iter()
        .map(|b| b.key().to_str().unwrap_or_default().to_string())
        .collect();
    let normalized = call("toLowerCase", vec![call("trim", vec![size_ast])]);
    for (name, _) in SIZES {
        let key = format!("{CLASS_BINDING_PREFIX}{prefix}-{name}");
        if existing.contains(&key) {
            continue;
        }
        let mut b = StateBinding::new();
        b.set_key(key);
        b.set_ast(call("_==_", vec![normalized.clone(), string(name)]));
        node.state_bindings_mut().push(b);
    }
}

/// If `class` is a size class (`ae-button-sm`), its prefix (`ae-button`): toggled classes of one
/// prefix are exclusive, since one size holds at a time.
pub fn exclusive_size_group(class: &str) -> Option<&'static str> {
    let (prefix, suffix) = class.rsplit_once('-')?;
    let prefix = SIZE_CLASS_PREFIXES.iter().find(|p| **p == prefix)?;
    SIZES.iter().any(|(name, _)| *name == suffix).then_some(*prefix)
}

fn call(function: &str, args: Vec<Expr>) -> Expr {
    let mut c = Call::new();
    c.set_function(function.to_string());
    for a in args {
        c.args_mut().push(a);
    }
    let mut e = Expr::new();
    e.set_call_expr(c);
    e
}

fn string(value: &str) -> Expr {
    let mut c = Constant::new();
    c.set_string_value(value.to_string());
    let mut e = Expr::new();
    e.set_const_expr(c);
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UINode;
    use protobuf::AsMut as _;

    fn ident(name: &str) -> Expr {
        let mut i = expr_rust_proto::expr::Ident::new();
        i.set_name(name.to_string());
        let mut e = Expr::new();
        e.set_ident_expr(i);
        e
    }

    fn bound_button() -> UINode {
        let mut n = UINode::new();
        n.set_type(NodeType::Button);
        let mut b = StateBinding::new();
        b.set_field(layout_rust_proto::BindingField::Size);
        b.set_ast(ident("state.size"));
        n.state_bindings_mut().push(b);
        n
    }

    #[test]
    fn a_bound_size_becomes_one_class_binding_per_size_once() {
        let mut n = bound_button();
        add_size_class_bindings(&mut n.as_mut());
        add_size_class_bindings(&mut n.as_mut());
        let keys: Vec<String> =
            n.state_bindings().iter().map(|b| b.key().to_str().unwrap().to_string()).collect();
        assert_eq!(
            keys,
            [
                "",
                "class=ae-button-xs",
                "class=ae-button-sm",
                "class=ae-button-md",
                "class=ae-button-lg",
                "class=ae-button-xl"
            ]
        );
        let sm = n.state_bindings().get(2).unwrap();
        let eq = sm.ast().call_expr();
        assert_eq!(eq.function().to_str().unwrap(), "_==_");
        let lowered = eq.args().get(0).unwrap().call_expr();
        assert_eq!(lowered.function().to_str().unwrap(), "toLowerCase");
        assert_eq!(eq.args().get(1).unwrap().const_expr().string_value().to_str().unwrap(), "sm");
    }

    #[test]
    fn chips_and_unbound_nodes_get_no_bindings() {
        let mut chip = bound_button();
        chip.class_selectors_mut().push("ae-chip".to_string());
        add_size_class_bindings(&mut chip.as_mut());
        assert_eq!(chip.state_bindings().len(), 1);

        let mut plain = UINode::new();
        plain.set_type(NodeType::Button);
        add_size_class_bindings(&mut plain.as_mut());
        assert!(plain.state_bindings().is_empty());
        assert!(!has_size_binding(plain.as_view()));
    }

    #[test]
    fn size_classes_form_exclusive_groups() {
        assert_eq!(exclusive_size_group("ae-button-sm"), Some("ae-button"));
        assert_eq!(exclusive_size_group("ae-input-xl"), Some("ae-input"));
        assert_eq!(exclusive_size_group("ae-button-ghost"), None);
        assert_eq!(exclusive_size_group("tutorial-nav-pill"), None);
        assert_eq!(exclusive_size_group("ae-chip-sm"), None);
    }
}
