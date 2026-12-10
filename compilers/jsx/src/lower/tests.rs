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

//! The compiler's unit tests: the `mod tests` of `lower.rs`, in its own
//! file. It is the same child module it was inline -- `use super::*` sees
//! every private item of the compiler and the entry-point wrappers of
//! `test_support.rs` -- so nothing here needed a visibility change to move.
//! The tests that pin behaviour from outside the crate are under `tests/`.
//!
//! The `#![cfg(test)]` opener is how `tests/ratchets_test.rs` and
//! `tests/catalog_test.rs` know that none of this file is production code.
#![cfg(test)]

use super::*;
use protobuf::Parse;

/// Every function name, identifier, string and integer constant in a CEL
/// expression, in evaluation order -- enough to check *how* a binding
/// lowered without spelling out the whole tree.
fn cel_atoms(e: &expr_rust_proto::ExprView<'_>, out: &mut Vec<String>) {
    if e.has_call_expr() {
        let call = e.call_expr();
        out.push(format!("fn:{}", call.function().to_str().unwrap()));
        if call.has_target() {
            cel_atoms(&call.target(), out);
        }
        for arg in call.args().iter() {
            cel_atoms(&arg, out);
        }
    } else if e.has_ident_expr() {
        out.push(format!("id:{}", e.ident_expr().name().to_str().unwrap()));
    } else if e.has_const_expr() {
        let c = e.const_expr();
        if c.has_string_value() {
            out.push(format!("str:{}", c.string_value().to_str().unwrap()));
        } else if c.has_int64_value() {
            out.push(format!("int:{}", c.int64_value()));
        }
    } else if e.has_list_expr() {
        for el in e.list_expr().elements().iter() {
            cel_atoms(&el, out);
        }
    }
}

/// The atoms of the binding `key` on `node`. A text node's `value` that
/// folded at build time is its static text, read as the string constant it
/// was.
fn binding_atoms(node: &layout_rust_proto::UINodeView<'_>, key: &str) -> Vec<String> {
    let target = aether_style_kv::binding_field_for_key(key);
    let has_binding = node.state_bindings().iter().any(|b| {
        (target.is_some() && aether_style_kv::effective_binding_field(b) == target)
            || aether_style_kv::effective_binding_key(b) == key
            || b.key().to_str().unwrap() == key
    });
    if key == "value" && !has_binding && !node.text_value().is_empty() {
        return vec![format!("str:{}", node.text_value().to_str().unwrap())];
    }
    let mut out = Vec::new();
    cel_atoms(&binding_ast(node, key), &mut out);
    out
}

/// The CEL of the binding `key` on `node`: its `StateBinding`, or the
/// `StyleOverride` of the style field `key` names.
fn binding_ast<'v>(
    node: &layout_rust_proto::UINodeView<'v>,
    key: &str,
) -> expr_rust_proto::ExprView<'v> {
    let target = aether_style_kv::binding_field_for_key(key);
    if let Some(b) = node
        .state_bindings()
        .iter()
        .find(|b| {
            aether_style_kv::effective_binding_key(*b) == key || b.key().to_str().unwrap() == key
        })
        .or_else(|| {
            target.and_then(|t| {
                node.state_bindings()
                    .iter()
                    .find(|b| aether_style_kv::effective_binding_field(*b) == Some(t))
            })
        })
    {
        return b.ast();
    }
    aether_style_kv::style_field_for_key(key)
        .and_then(|field| node.style_overrides().iter().find(|o| o.field() == field))
        .unwrap_or_else(|| panic!("no `{key}` binding on {node:?}"))
        .value()
}

/// Does `e` evaluate to a string by construction: a string constant, or a
/// `_+_` with at least one string-producing operand (the runtime
/// concatenates as soon as either side is a string)?
fn cel_produces_string(e: &expr_rust_proto::ExprView<'_>) -> bool {
    if e.has_const_expr() {
        return e.const_expr().has_string_value();
    }
    if e.has_call_expr() {
        let call = e.call_expr();
        if call.function().to_str().unwrap() == "_+_" {
            return call.args().iter().any(|a| cel_produces_string(&a));
        }
    }
    false
}

/// Every `_+_` under `e` has a string-producing operand -- none of them is
/// the arithmetic that JS would have made a concatenation.
fn every_add_concatenates(e: &expr_rust_proto::ExprView<'_>) -> bool {
    if !e.has_call_expr() {
        return true;
    }
    let call = e.call_expr();
    let args: Vec<_> = call.args().iter().collect();
    if call.function().to_str().unwrap() == "_+_" && !args.iter().any(cel_produces_string) {
        return false;
    }
    args.iter().all(every_add_concatenates)
        && (!call.has_target() || every_add_concatenates(&call.target()))
}

/// The atoms of the value the first command of the only action on child
/// `i` of `root` writes; the command must be a `SetState`.
fn set_state_value_atoms(root: &layout_rust_proto::UINodeView<'_>, i: usize) -> Vec<String> {
    let node = root.children().get(i).unwrap();
    let actions = node.actions();
    assert_eq!(actions.len(), 1, "{node:?}");
    let cmd = actions.get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState, "{cmd:?}");
    let mut out = Vec::new();
    cel_atoms(&cmd.set_state_params().value_expr(), &mut out);
    out
}

/// Compiles a screen whose root is the given element and returns it.
fn compile_root(element: &str) -> UIScreen {
    let tsx = format!(
        "export default function App() {{\n  const [isOpen, setOpen] = useState(false);\n  return ({element});\n}}"
    );
    let pb = compile_str(&tsx).unwrap_or_else(|e| panic!("{element}: {e}"));
    UIScreen::parse(&pb).expect("Protobuf parse failed")
}

/// Every action script payload under `node`, in document order.
fn action_payloads(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    for action in node.actions().iter() {
        out.push(action.script_payload().to_str().unwrap().to_string());
    }
    for child in node.children().iter() {
        action_payloads(&child, out);
    }
}

/// Fails unless `js` parses: the emitted script has to be JavaScript,
/// not merely text that resembles it.
fn assert_valid_js(js: &str, what: &str) {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, js, SourceType::default()).parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "{what} does not parse: {:?}\n---\n{js}",
        parsed.diagnostics.iter().map(|d| d.to_string()).collect::<Vec<_>>()
    );
}

/// The render conditions on `node`, as `(function, arity)` of the CEL
/// call, or `None` for a bare identifier -- enough to tell `x` from `!x`
/// from `a && b` without depending on how state keys are spelled.
fn render_conditions(node: &layout_rust_proto::UINodeView<'_>) -> Vec<Option<(String, usize)>> {
    node.state_bindings()
        .iter()
        .filter(|b| aether_style_kv::effective_binding_key(*b) == SPEC_CONDITIONAL_RENDER)
        .map(|b| {
            let ast = b.ast();
            ast.has_call_expr().then(|| {
                let call = ast.call_expr();
                (call.function().to_str().unwrap().to_string(), call.args().len())
            })
        })
        .collect()
}

/// Does `node` carry a `conditional_render` binding?
fn is_guarded(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER)
}

// The tests, by the module they exercise (Stage 2.2).
mod agents;
mod attrs;
mod builtins;
mod camera;
mod commands;
mod conditional;
mod const_fold;
mod desugar;
mod diagnostics;
mod element;
mod endpoints;
mod expr;
mod gestures;
mod graphics;
mod handlers;
mod hooks;
mod inlining;
mod instances;
mod loops;
mod modules;
mod mount;
mod props;
mod render_conditions;
mod repeaters;
mod script;
mod scroll_items;
mod scroll_link;
mod styles;
mod symbols;
mod tabs;
mod text;
mod transitions;
mod unroll;
mod web_fidelity;
