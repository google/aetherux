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

//! `LET` and `FOR_EACH` (STATE_SEMANTICS.md §18.1) as inline JavaScript: each
//! binding is a JavaScript local of an arrow function wrapping the nested
//! commands, whose expressions read it by name (`expr::enter_command_locals`).
//! The nested commands lower all-or-nothing, like a handler.

use super::commands::extract_single_command_js;

/// Mirrors `MAX_LOOP_ITERATIONS` in core/src/router_and_aot.rs.
const MAX_LOOP_ITERATIONS: usize = 256;

/// The nested commands' JavaScript with `names` bound, or `None` when one has
/// no web lowering.
fn nested_js(
    names: &[&str],
    cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>,
) -> Option<String> {
    let _locals = crate::expr::enter_command_locals(names);
    let parts: Vec<String> =
        cmds.iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("; "))
}

/// `LET`: `(() => { let x = null; try { x = (value) ?? null; } catch (_) {} ...; })()`.
/// Each binding sees the ones before it; a value that throws binds null.
pub(in crate::html) fn let_js(p: &layout_rust_proto::LetParamsView<'_>) -> Option<String> {
    let mut decls = String::new();
    let mut names: Vec<&str> = Vec::new();
    for b in p.bindings() {
        let name = b.name().to_str().ok()?;
        if !crate::js::is_identifier_name(name) {
            return None;
        }
        let value_js = if b.has_value_expr() {
            let _locals = crate::expr::enter_command_locals(&names);
            crate::expr::proto_ast_to_js_body(&b.value_expr())
        } else {
            "null".to_string()
        };
        decls.push_str(&format!(
            "let {name} = null; try {{ {name} = ({value_js}) ?? null; }} catch (_) {{}} "
        ));
        names.push(name);
    }
    let body = nested_js(&names, p.commands())?;
    Some(format!("(() => {{ {decls}{body}; }})()"))
}

/// `FOR_EACH`: the commands once per element of the list (at most
/// [`MAX_LOOP_ITERATIONS`]) in one state batch; a value that is not an array
/// runs nothing.
pub(in crate::html) fn for_each_js(p: &layout_rust_proto::ForEachParamsView<'_>) -> Option<String> {
    if !p.has_list_expr() {
        return None;
    }
    let item = p.item_binding().to_str().ok()?;
    let index = p.index_binding().to_str().ok()?;
    if !crate::js::is_identifier_name(item)
        || !(index.is_empty() || crate::js::is_identifier_name(index))
    {
        return None;
    }
    let list_js = crate::expr::proto_ast_to_js_body(&p.list_expr());
    let mut names = vec![item];
    if !index.is_empty() {
        names.push(index);
    }
    let body = nested_js(&names, p.commands())?;
    let params = names.join(", ");
    Some(format!(
        "(() => {{ let __l; try {{ __l = ({list_js}); }} catch (_) {{ return; }} if (!Array.isArray(__l)) return; window.Aether?.beginBatch?.(); try {{ __l.slice(0, {MAX_LOOP_ITERATIONS}).forEach(({params}) => {{ {body}; }}); }} finally {{ window.Aether?.commitBatch?.(); }} }})()"
    ))
}
