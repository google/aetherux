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

use super::row_template::ROW_SLOT_PROBE;
use crate::ProtoExprView;

/// The `ae-key` of a list: its `RepeaterInfo.key` (JSX `key={row.id}`) when
/// that is one field of the item (`<item>.<field>`), the form the web runtime
/// reads a row's key from. `None` for no key or any other expression, which
/// leaves the runtime on its default of the item's `id` (or `key`).
pub(in crate::html) fn repeater_key_path(
    node: &layout_rust_proto::UINodeView<'_>,
    item_var: &str,
) -> Option<String> {
    if item_var.is_empty() || !node.has_repeater() || !node.repeater().has_key() {
        return None;
    }
    let path = crate::expr::proto_plain_member_path(&node.repeater().key())?;
    let field = path.strip_prefix(item_var)?.strip_prefix('.')?;
    (!field.is_empty() && !field.contains('.')).then_some(path)
}

pub(in crate::html) fn flatten_expr_select_path(expr: &ProtoExprView<'_>) -> Option<String> {
    if expr.has_ident_expr() {
        return Some(expr.ident_expr().name().to_str().unwrap_or("").to_string());
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        let op = flatten_expr_select_path(&sel.operand())?;
        let field = sel.field().to_str().unwrap_or("");
        if !op.is_empty() && !field.is_empty() {
            return Some(format!("{op}.{field}"));
        }
    }
    None
}

pub(in crate::html) fn collect_expr_item_props(
    expr: &ProtoExprView<'_>,
    item_var_name: &str,
    state_val: Option<&serde_json::Value>,
    props: &mut serde_json::Map<String, serde_json::Value>,
    used_as_scalar: &mut bool,
    eq_override: &mut Option<(String, serde_json::Value)>,
) {
    if let Some(path) = flatten_expr_select_path(expr) {
        let clean = path
            .trim_start_matches("state.")
            .trim_start_matches("session.")
            .trim_start_matches("storage.")
            .trim_start_matches("props.");
        if clean == item_var_name {
            *used_as_scalar = true;
            return;
        }
        if let Some(sub_prop) = clean.strip_prefix(item_var_name).and_then(|s| s.strip_prefix('.'))
        {
            if !sub_prop.is_empty() {
                props
                    .entry(sub_prop.to_string())
                    .or_insert_with(|| serde_json::Value::String(ROW_SLOT_PROBE.to_string()));
            }
            return;
        }
    }
    if expr.has_select_expr() {
        collect_expr_item_props(
            &expr.select_expr().operand(),
            item_var_name,
            state_val,
            props,
            used_as_scalar,
            eq_override,
        );
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        if matches!(func, "==" | "_==_" | "===" | "!=" | "_!=_" | "!==")
            && call.args().len() == 2
            && eq_override.is_none()
        {
            let a0 = call.args().get(0).unwrap();
            let a1 = call.args().get(1).unwrap();
            for (item_side, other_side) in [(&a0, &a1), (&a1, &a0)] {
                if let Some(path) = flatten_expr_select_path(item_side) {
                    let clean = path
                        .trim_start_matches("state.")
                        .trim_start_matches("session.")
                        .trim_start_matches("storage.")
                        .trim_start_matches("props.");
                    if let Some(sub_prop) =
                        clean.strip_prefix(item_var_name).and_then(|s| s.strip_prefix('.'))
                    {
                        if !sub_prop.is_empty() {
                            if let Some(sv) =
                                crate::expr::evaluate_proto_expr_value(other_side, state_val)
                            {
                                if !sv.is_empty() && sv != ROW_SLOT_PROBE {
                                    *eq_override =
                                        Some((sub_prop.to_string(), serde_json::Value::String(sv)));
                                }
                            }
                        }
                    }
                }
            }
        }
        if call.has_target() {
            collect_expr_item_props(
                &call.target(),
                item_var_name,
                state_val,
                props,
                used_as_scalar,
                eq_override,
            );
        }
        for arg in call.args().iter() {
            collect_expr_item_props(
                &arg,
                item_var_name,
                state_val,
                props,
                used_as_scalar,
                eq_override,
            );
        }
    }
    if expr.has_struct_expr() {
        for entry in expr.struct_expr().entries().iter() {
            if entry.has_value() {
                collect_expr_item_props(
                    &entry.value(),
                    item_var_name,
                    state_val,
                    props,
                    used_as_scalar,
                    eq_override,
                );
            }
        }
    }
    if expr.has_list_expr() {
        for elem in expr.list_expr().elements().iter() {
            collect_expr_item_props(
                &elem,
                item_var_name,
                state_val,
                props,
                used_as_scalar,
                eq_override,
            );
        }
    }
}

pub(in crate::html) fn collect_node_item_props(
    node: &layout_rust_proto::UINodeView<'_>,
    item_var_name: &str,
    state_val: Option<&serde_json::Value>,
    props: &mut serde_json::Map<String, serde_json::Value>,
    used_as_scalar: &mut bool,
    eq_override: &mut Option<(String, serde_json::Value)>,
) {
    if node.has_class_expr() {
        collect_expr_item_props(
            &node.class_expr(),
            item_var_name,
            state_val,
            props,
            used_as_scalar,
            eq_override,
        );
    }
    for b in node.state_bindings().iter() {
        if b.has_ast() {
            collect_expr_item_props(
                &b.ast(),
                item_var_name,
                state_val,
                props,
                used_as_scalar,
                eq_override,
            );
        }
    }
    for o in node.style_overrides().iter() {
        if o.has_value() {
            collect_expr_item_props(
                &o.value(),
                item_var_name,
                state_val,
                props,
                used_as_scalar,
                eq_override,
            );
        }
    }
    for child in node.children().iter() {
        if child.has_repeater() || child.r#type() == layout_rust_proto::NodeType::Each {
            continue;
        }
        collect_node_item_props(
            &child,
            item_var_name,
            state_val,
            props,
            used_as_scalar,
            eq_override,
        );
    }
}

pub(in crate::html) fn repeater_probe_items_for_node(
    node: &layout_rust_proto::UINodeView<'_>,
    state_val: Option<&serde_json::Value>,
) -> Option<Vec<serde_json::Value>> {
    if !node.has_repeater() || node.children().len() != 1 {
        return None;
    }
    let item_var_name = node.repeater().item_variable_name().to_str().unwrap_or("");
    if item_var_name.is_empty() {
        return None;
    }
    let child = node.children().get(0).expect("single child");
    let mut props = serde_json::Map::new();
    let mut used_as_scalar = false;
    let mut eq_override = None;
    collect_node_item_props(
        &child,
        item_var_name,
        state_val,
        &mut props,
        &mut used_as_scalar,
        &mut eq_override,
    );
    let mut probes = Vec::with_capacity(2);
    if used_as_scalar && props.is_empty() {
        probes.push(serde_json::Value::String(ROW_SLOT_PROBE.to_string()));
    } else {
        if props.is_empty() {
            props.insert("id".to_string(), serde_json::Value::String(ROW_SLOT_PROBE.to_string()));
            props
                .insert("label".to_string(), serde_json::Value::String(ROW_SLOT_PROBE.to_string()));
        }
        probes.push(serde_json::Value::Object(props.clone()));
        if let Some((k, v)) = eq_override {
            let mut alt = props;
            alt.insert(k, v);
            probes.push(serde_json::Value::Object(alt));
        }
    }
    Some(probes)
}
