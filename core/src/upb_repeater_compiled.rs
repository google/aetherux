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

//! Compiled repeater templates (`CompiledRepeaterTemplate`) and fast-path row expansion.

use super::*;

/// Pre-analyzed metadata and compiled expression plans for a `RepeaterBinding` template subtree.
///
/// Computed once per `RepeaterBinding` and shared across all expanded row instances and incremental
/// updates via `RepeaterBinding::compiled_template`.
pub(crate) struct CompiledRepeaterTemplate {
    pub(crate) non_fallback_children: Vec<(usize, CompiledTemplateNode)>,
    pub(crate) can_fast_mount_all: bool,
    pub(crate) can_update_all_in_place: bool,
    pub(crate) hoisted_outer_idents: Vec<(String, String)>,
    pub(crate) key_field_path: Option<Vec<String>>,
}

impl std::fmt::Debug for CompiledRepeaterTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledRepeaterTemplate")
            .field("can_fast_mount_all", &self.can_fast_mount_all)
            .field("can_update_all_in_place", &self.can_update_all_in_place)
            .finish()
    }
}

pub(crate) struct CompiledTemplateNode {
    pub(crate) raw_id: String,
    pub(crate) can_fast_mount: bool,
    pub(crate) can_update_in_place: bool,
    pub(crate) had_unlinked_styles: bool,
    pub(crate) has_styled_run_classes: bool,
    pub(crate) has_static_class_channel: bool,
    pub(crate) bindings_are_non_style: bool,
    pub(crate) action_wants_row_scope: Vec<bool>,
    pub(crate) action_had_row_scope: Vec<bool>,
    pub(crate) any_action_wants_row_scope: bool,
    pub(crate) actions_only_read_key_field: bool,
    pub(crate) outer_bindings_only_read_key_field: bool,
    pub(crate) template_style: Option<crate::NodeTemplateStyle>,
    pub(crate) state_bindings: Vec<CompiledStateBinding>,
    /// Per entry of the node's `state_bindings` (all of them, not only those with an AST):
    /// whether it reads a row variable, stamped as `StateBinding.reads_row_scope` on each row.
    pub(crate) binding_reads_row_scope: Vec<bool>,
    pub(crate) any_binding_reads_row_scope: bool,
    pub(crate) style_overrides: Vec<CompiledStyleOverride>,
    pub(crate) class_expr: Option<CompiledBindingExpr>,
    pub(crate) single_local_text_binding: bool,
    pub(crate) children: Vec<CompiledTemplateNode>,
}

pub(crate) struct CompiledStateBinding {
    pub(crate) attr_name: String,
    pub(crate) phases: u8,
    pub(crate) is_condition: bool,
    pub(crate) is_class_binding: bool,
    pub(crate) is_style_or_dir_binding: bool,
    pub(crate) expr: CompiledBindingExpr,
}

pub(crate) struct CompiledStyleOverride {
    pub(crate) attr_name: String,
    pub(crate) expr: CompiledBindingExpr,
}

pub(crate) struct CompiledBindingExpr {
    pub(crate) shared_ast: Arc<crate::ProtoExpr>,
    pub(crate) ident_arc: Option<Arc<str>>,
    pub(crate) outer_deps: Vec<String>,
    pub(crate) needs_dynamic_read_keys: bool,
    pub(crate) fast_expr: CompiledRowExpr,
}

pub(crate) enum CompiledRowExpr {
    Constant(ast_evaluator::EvaluatedValue),
    ItemField(Vec<String>),
    IndexVar,
    OuterIdent {
        hoisted_slot: usize,
    },
    ItemFieldEqOuterStateSelect {
        field_path: Vec<String>,
        hoisted_slot: usize,
        negate: bool,
        if_true: ast_evaluator::EvaluatedValue,
        if_false: ast_evaluator::EvaluatedValue,
    },
    GeneralAst,
}

pub(crate) fn is_repeater_local_root(root: &str, binding: &crate::RepeaterBinding) -> bool {
    (!binding.item_variable_name.is_empty() && root == binding.item_variable_name)
        || (!binding.index_variable_name.is_empty() && root == binding.index_variable_name)
        || binding.outer_scope.contains_key(root)
}

pub(crate) fn eval_const_expr_view(
    c: crate::ProtoConstantView<'_>,
) -> ast_evaluator::EvaluatedValue {
    use ast_evaluator::EvaluatedValue as V;
    match c.constant_kind() {
        crate::ConstantKindOneof::NullValue(_) => V::Null,
        crate::ConstantKindOneof::BoolValue(b) => V::Boolean(b),
        crate::ConstantKindOneof::Int64Value(i) => V::Number(i as f64),
        crate::ConstantKindOneof::Uint64Value(u) => V::Number(u as f64),
        crate::ConstantKindOneof::DoubleValue(d) => V::Number(d),
        crate::ConstantKindOneof::StringValue(s) => {
            V::String(s.to_str().unwrap_or_default().to_string())
        }
        crate::ConstantKindOneof::BytesValue(b) => {
            V::String(String::from_utf8_lossy(b).into_owned())
        }
        _ => V::Null,
    }
}

pub(crate) fn try_extract_item_field_path(
    ast_view: ProtoExprView<'_>,
    binding: &crate::RepeaterBinding,
) -> Option<Vec<String>> {
    let item_var = binding.item_variable_name.as_str();
    if item_var.is_empty()
        || matches!(
            item_var,
            "state"
                | "input"
                | "Aether"
                | "js"
                | "storage"
                | "session"
                | "sys"
                | "entity_sets"
                | "theme"
                | "device"
                | "route"
                | "Platform"
        )
        || binding.outer_scope.contains_key(item_var)
        || binding.index_variable_name == item_var
    {
        return None;
    }
    match ast_view.expr_kind() {
        ExprKindOneof::IdentExpr(id) => {
            let name = id.name().to_str().ok()?;
            let rest = name.strip_prefix(item_var)?.strip_prefix('.')?;
            if rest.is_empty()
                || rest.split('.').any(str::is_empty)
                || binding.outer_scope.contains_key(name)
                || binding.index_variable_name == name
            {
                return None;
            }
            Some(rest.split('.').map(str::to_string).collect())
        }
        ExprKindOneof::SelectExpr(_) => {
            let mut fields = Vec::new();
            let root = extract_select_path(ast_view, &mut fields)?;
            if root != item_var || fields.is_empty() || fields.iter().any(|f| f.is_empty()) {
                return None;
            }
            fields.reverse();
            let joined = format!("{}.{}", item_var, fields.join("."));
            if binding.outer_scope.contains_key(&joined) || binding.index_variable_name == joined {
                return None;
            }
            Some(fields)
        }
        _ => None,
    }
}

pub(crate) fn try_hoist_outer_ident(
    ast_view: ProtoExprView<'_>,
    binding: &crate::RepeaterBinding,
    hoisted_outer_idents: &mut Vec<(String, String)>,
) -> Option<usize> {
    let ExprKindOneof::IdentExpr(id) = ast_view.expr_kind() else {
        return None;
    };
    let raw_name = id.name().to_str().ok()?;
    if raw_name.is_empty() {
        return None;
    }
    let clean = raw_name
        .strip_prefix("Aether.state.")
        .or_else(|| raw_name.strip_prefix("state."))
        .unwrap_or(raw_name);
    if clean.is_empty()
        || clean.contains('.')
        || matches!(
            clean,
            "storage"
                | "session"
                | "sys"
                | "entity_sets"
                | "Platform"
                | "Aether"
                | "input"
                | "js"
                | "theme"
                | "device"
                | "route"
        )
        || is_repeater_local_root(clean, binding)
    {
        return None;
    }
    if let Some(pos) = hoisted_outer_idents.iter().position(|(r, _)| r == raw_name) {
        return Some(pos);
    }
    let slot = hoisted_outer_idents.len();
    hoisted_outer_idents.push((raw_name.to_string(), clean.to_string()));
    Some(slot)
}

pub(crate) fn try_match_item_field_eq_outer(
    cond_view: ProtoExprView<'_>,
    binding: &crate::RepeaterBinding,
    hoisted_outer_idents: &mut Vec<(String, String)>,
) -> Option<(Vec<String>, usize, bool)> {
    let ExprKindOneof::CallExpr(call) = cond_view.expr_kind() else {
        return None;
    };
    if call.has_target() || call.args().len() != 2 {
        return None;
    }
    let func = call.function().to_str().ok()?;
    let negate = match func {
        "==" | "_==_" => false,
        "!=" | "_!=_" => true,
        _ => return None,
    };
    let a0 = call.args().get(0)?;
    let a1 = call.args().get(1)?;
    if let Some(fp) = try_extract_item_field_path(a0, binding) {
        if let Some(slot) = try_hoist_outer_ident(a1, binding, hoisted_outer_idents) {
            return Some((fp, slot, negate));
        }
    }
    if let Some(fp) = try_extract_item_field_path(a1, binding) {
        if let Some(slot) = try_hoist_outer_ident(a0, binding, hoisted_outer_idents) {
            return Some((fp, slot, negate));
        }
    }
    None
}

pub(crate) fn classify_fast_row_expr(
    ast_view: ProtoExprView<'_>,
    binding: &crate::RepeaterBinding,
    hoisted_outer_idents: &mut Vec<(String, String)>,
) -> CompiledRowExpr {
    if let ExprKindOneof::ConstExpr(c) = ast_view.expr_kind() {
        return CompiledRowExpr::Constant(eval_const_expr_view(c));
    }
    if let Some(fp) = try_extract_item_field_path(ast_view, binding) {
        return CompiledRowExpr::ItemField(fp);
    }
    if let ExprKindOneof::IdentExpr(id) = ast_view.expr_kind() {
        if let Ok(name) = id.name().to_str() {
            if !binding.index_variable_name.is_empty()
                && name == binding.index_variable_name
                && !binding.outer_scope.contains_key(name)
            {
                return CompiledRowExpr::IndexVar;
            }
        }
    }
    if let Some(slot) = try_hoist_outer_ident(ast_view, binding, hoisted_outer_idents) {
        return CompiledRowExpr::OuterIdent { hoisted_slot: slot };
    }
    if let Some((field_path, hoisted_slot, negate)) =
        try_match_item_field_eq_outer(ast_view, binding, hoisted_outer_idents)
    {
        return CompiledRowExpr::ItemFieldEqOuterStateSelect {
            field_path,
            hoisted_slot,
            negate,
            if_true: ast_evaluator::EvaluatedValue::Boolean(true),
            if_false: ast_evaluator::EvaluatedValue::Boolean(false),
        };
    }
    if let ExprKindOneof::CallExpr(call) = ast_view.expr_kind() {
        if !call.has_target()
            && call.args().len() == 3
            && matches!(call.function().to_str(), Ok("_?_:_" | "conditional"))
        {
            if let (Some(cond), Some(t_expr), Some(f_expr)) =
                (call.args().get(0), call.args().get(1), call.args().get(2))
            {
                if let (ExprKindOneof::ConstExpr(tc), ExprKindOneof::ConstExpr(fc)) =
                    (t_expr.expr_kind(), f_expr.expr_kind())
                {
                    if let Some((field_path, hoisted_slot, negate)) =
                        try_match_item_field_eq_outer(cond, binding, hoisted_outer_idents)
                    {
                        return CompiledRowExpr::ItemFieldEqOuterStateSelect {
                            field_path,
                            hoisted_slot,
                            negate,
                            if_true: eval_const_expr_view(tc),
                            if_false: eval_const_expr_view(fc),
                        };
                    }
                }
            }
        }
    }
    CompiledRowExpr::GeneralAst
}

pub(crate) fn compile_binding_expr(
    ast_view: ProtoExprView<'_>,
    binding: &crate::RepeaterBinding,
    hoisted_outer_idents: &mut Vec<(String, String)>,
) -> CompiledBindingExpr {
    let ident_opt = match ast_view.expr_kind() {
        ExprKindOneof::IdentExpr(ref id) => Some(id.name().to_str().unwrap_or_default()),
        _ => None,
    };
    let (outer_deps, ident_arc, needs_dynamic_read_keys) = if let Some(name) = ident_opt {
        let clean = if matches!(name, "Platform.OS" | "Aether.Platform.OS") {
            "sys.platform"
        } else {
            name.strip_prefix("state.").unwrap_or(name)
        };
        let root = clean.split('.').next().unwrap_or(clean);
        let is_local = is_repeater_local_root(root, binding);
        let deps = if !is_local && !clean.is_empty() && clean != "storage" && clean != "session" {
            let mut d = vec![clean.to_string()];
            if clean != root && !matches!(root, "storage" | "session" | "sys" | "entity_sets") {
                d.push(root.to_string());
            }
            d
        } else {
            Vec::new()
        };
        (deps, Some(Arc::<str>::from(name)), false)
    } else {
        let mut deps = Vec::new();
        extract_dependencies(ast_view, &mut deps);
        deps.retain(|dep| {
            let root = dep.split('.').next().unwrap_or(dep);
            !is_repeater_local_root(root, binding)
        });
        let dynamic = expr_contains_state_value(ast_view);
        (deps, None, dynamic)
    };
    let fast_expr = classify_fast_row_expr(ast_view, binding, hoisted_outer_idents);
    let shared_ast = if ident_arc.is_some() {
        crate::empty_proto_expr_arc()
    } else {
        Arc::new(ast_view.to_owned())
    };
    CompiledBindingExpr { shared_ast, ident_arc, outer_deps, needs_dynamic_read_keys, fast_expr }
}

pub(crate) fn expr_only_reads_local_path(
    node: ProtoExprView<'_>,
    item_var: &str,
    expected_local: &str,
) -> bool {
    match node.expr_kind() {
        ExprKindOneof::ConstExpr(_) => true,
        ExprKindOneof::IdentExpr(id) => {
            let name = id.name().to_str().unwrap_or_default();
            let clean = name
                .strip_prefix("Aether.state.")
                .or_else(|| name.strip_prefix("state."))
                .unwrap_or(name);
            let root = clean.split('.').next().unwrap_or(clean);
            if root == item_var || root == "item" {
                clean == expected_local
            } else {
                !clean.contains('.')
            }
        }
        ExprKindOneof::SelectExpr(_) => {
            let mut fields = Vec::new();
            let Some(root_name) = extract_select_path(node, &mut fields) else {
                return false;
            };
            fields.reverse();
            let full_path = if fields.is_empty() {
                root_name
            } else {
                format!("{}.{}", root_name, fields.join("."))
            };
            let clean = full_path.strip_prefix("state.").unwrap_or(&full_path);
            let root = clean.split('.').next().unwrap_or(clean);
            if root == item_var || root == "item" {
                clean == expected_local
            } else {
                false
            }
        }
        ExprKindOneof::CallExpr(call) => {
            let func = call.function().to_str().unwrap_or_default();
            if func == "stateValue" {
                return false;
            }
            (!call.has_target()
                || expr_only_reads_local_path(call.target(), item_var, expected_local))
                && call
                    .args()
                    .iter()
                    .all(|a| expr_only_reads_local_path(a, item_var, expected_local))
        }
        ExprKindOneof::ListExpr(list) => {
            list.elements().iter().all(|e| expr_only_reads_local_path(e, item_var, expected_local))
        }
        ExprKindOneof::StructExpr(st) => st.entries().iter().all(|e| {
            (!e.has_map_key() || expr_only_reads_local_path(e.map_key(), item_var, expected_local))
                && (!e.has_value()
                    || expr_only_reads_local_path(e.value(), item_var, expected_local))
        }),
        _ => false,
    }
}

pub(crate) fn commands_only_read_local_path(
    cmds: ::protobuf::RepeatedView<'_, layout_proto::Command>,
    item_var: &str,
    expected_local: &str,
) -> bool {
    cmds.iter().all(|cmd| command_only_reads_local_path(cmd, item_var, expected_local))
}

pub(crate) fn command_only_reads_local_path(
    cmd: layout_proto::CommandView<'_>,
    item_var: &str,
    expected_local: &str,
) -> bool {
    // A timer outlives the dispatch that starts it; keep it on the general path.
    if cmd.has_set_timer_params() || cmd.has_cancel_timer_params() {
        return false;
    }
    // `FOR_EACH` / `LET` bind names their nested commands read; keep them on the
    // general path too.
    if cmd.has_for_each_params() || cmd.has_let_params() {
        return false;
    }
    if cmd.has_invoke_host_function_params() {
        for (_k, arg_expr) in cmd.invoke_host_function_params().args() {
            if !expr_only_reads_local_path(arg_expr, item_var, expected_local) {
                return false;
            }
        }
    }
    if cmd.has_set_state_params() {
        let p = cmd.set_state_params();
        if p.has_value_expr()
            && !expr_only_reads_local_path(p.value_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_key_expr() && !expr_only_reads_local_path(p.key_expr(), item_var, expected_local) {
            return false;
        }
    }
    if cmd.has_conditional_params() && cmd.conditional_params().has_condition() {
        if !expr_only_reads_local_path(
            cmd.conditional_params().condition(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_navigate_params() && cmd.navigate_params().has_screen_id_expr() {
        if !expr_only_reads_local_path(
            cmd.navigate_params().screen_id_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_delayed_command_params() && cmd.delayed_command_params().has_delay_ms_expr() {
        if !expr_only_reads_local_path(
            cmd.delayed_command_params().delay_ms_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_fetch_resource_params() && cmd.fetch_resource_params().has_url_expr() {
        if !expr_only_reads_local_path(
            cmd.fetch_resource_params().url_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_invalidate_resources_params()
        && cmd.invalidate_resources_params().has_tag_pattern_expr()
    {
        if !expr_only_reads_local_path(
            cmd.invalidate_resources_params().tag_pattern_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_focus_node_params() && cmd.focus_node_params().has_target_node_id_expr() {
        if !expr_only_reads_local_path(
            cmd.focus_node_params().target_node_id_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_blur_node_params() && cmd.blur_node_params().has_target_node_id_expr() {
        if !expr_only_reads_local_path(
            cmd.blur_node_params().target_node_id_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_scroll_into_view_params() && cmd.scroll_into_view_params().has_target_node_id_expr()
    {
        if !expr_only_reads_local_path(
            cmd.scroll_into_view_params().target_node_id_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_scroll_node_params() {
        let p = cmd.scroll_node_params();
        if p.has_item_index_expr()
            && !expr_only_reads_local_path(p.item_index_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_target_node_id_expr()
            && !expr_only_reads_local_path(p.target_node_id_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_x_expr() && !expr_only_reads_local_path(p.x_expr(), item_var, expected_local) {
            return false;
        }
        if p.has_y_expr() && !expr_only_reads_local_path(p.y_expr(), item_var, expected_local) {
            return false;
        }
    }
    if cmd.has_dialog_params() {
        let p = cmd.dialog_params();
        if p.has_message_expr()
            && !expr_only_reads_local_path(p.message_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_title_expr()
            && !expr_only_reads_local_path(p.title_expr(), item_var, expected_local)
        {
            return false;
        }
    }
    if cmd.has_toggle_class_params() {
        let p = cmd.toggle_class_params();
        if p.has_target_node_id_expr()
            && !expr_only_reads_local_path(p.target_node_id_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_class_name_expr()
            && !expr_only_reads_local_path(p.class_name_expr(), item_var, expected_local)
        {
            return false;
        }
    }
    if cmd.has_set_metadata_params() && cmd.set_metadata_params().has_title_expr() {
        if !expr_only_reads_local_path(
            cmd.set_metadata_params().title_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_clipboard_params() && cmd.clipboard_params().has_text_expr() {
        if !expr_only_reads_local_path(cmd.clipboard_params().text_expr(), item_var, expected_local)
        {
            return false;
        }
    }
    if cmd.has_share_params() {
        let p = cmd.share_params();
        if p.has_title_expr()
            && !expr_only_reads_local_path(p.title_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_text_expr() && !expr_only_reads_local_path(p.text_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_url_expr() && !expr_only_reads_local_path(p.url_expr(), item_var, expected_local) {
            return false;
        }
        if p.has_dialog_title_expr()
            && !expr_only_reads_local_path(p.dialog_title_expr(), item_var, expected_local)
        {
            return false;
        }
        for f in p.files().iter() {
            if (f.has_filename_expr()
                && !expr_only_reads_local_path(f.filename_expr(), item_var, expected_local))
                || (f.has_mime_type_expr()
                    && !expr_only_reads_local_path(f.mime_type_expr(), item_var, expected_local))
                || (f.has_data_expr()
                    && !expr_only_reads_local_path(f.data_expr(), item_var, expected_local))
                || (f.has_url_expr()
                    && !expr_only_reads_local_path(f.url_expr(), item_var, expected_local))
            {
                return false;
            }
        }
    }
    if cmd.has_set_locale_params() && cmd.set_locale_params().has_locale_expr() {
        if !expr_only_reads_local_path(
            cmd.set_locale_params().locale_expr(),
            item_var,
            expected_local,
        ) {
            return false;
        }
    }
    if cmd.has_server_action_params() {
        let p = cmd.server_action_params();
        if p.has_optimistic_state()
            && !expr_only_reads_local_path(p.optimistic_state(), item_var, expected_local)
        {
            return false;
        }
        if p.has_url_expr() && !expr_only_reads_local_path(p.url_expr(), item_var, expected_local) {
            return false;
        }
        if p.has_params_expr()
            && !expr_only_reads_local_path(p.params_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_headers_expr()
            && !expr_only_reads_local_path(p.headers_expr(), item_var, expected_local)
        {
            return false;
        }
        if p.has_body_expr() && !expr_only_reads_local_path(p.body_expr(), item_var, expected_local)
        {
            return false;
        }
    }
    if cmd.has_patch_entities_params() {
        for patch in cmd.patch_entities_params().patches() {
            if patch.has_entity_id_expr()
                && !expr_only_reads_local_path(patch.entity_id_expr(), item_var, expected_local)
            {
                return false;
            }
            for field in patch.fields() {
                if field.has_value_expr()
                    && !expr_only_reads_local_path(field.value_expr(), item_var, expected_local)
                {
                    return false;
                }
            }
        }
    }
    if cmd.has_once_key() && !expr_only_reads_local_path(cmd.once_key(), item_var, expected_local) {
        return false;
    }
    if cmd.has_auth_params()
        && cmd.auth_params().has_account_id_expr()
        && !expr_only_reads_local_path(
            cmd.auth_params().account_id_expr(),
            item_var,
            expected_local,
        )
    {
        return false;
    }
    commands_only_read_local_path(cmd.batch_params().commands(), item_var, expected_local)
        && commands_only_read_local_path(
            cmd.parallel_command_params().commands(),
            item_var,
            expected_local,
        )
        && (!cmd.has_delayed_command_params()
            || command_only_reads_local_path(
                cmd.delayed_command_params().command(),
                item_var,
                expected_local,
            ))
        && commands_only_read_local_path(cmd.dialog_params().on_confirm(), item_var, expected_local)
        && commands_only_read_local_path(cmd.dialog_params().on_cancel(), item_var, expected_local)
        && commands_only_read_local_path(
            cmd.server_action_params().on_success(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.server_action_params().on_error(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.conditional_params().then_commands(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.conditional_params().else_commands(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(cmd.camera_params().on_success(), item_var, expected_local)
        && commands_only_read_local_path(cmd.camera_params().on_error(), item_var, expected_local)
        && commands_only_read_local_path(
            cmd.parallel_command_params().on_success(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.parallel_command_params().on_error(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.fetch_resource_params().on_success(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.fetch_resource_params().on_error(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.clipboard_params().on_success(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.clipboard_params().on_error(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(cmd.auth_params().on_success(), item_var, expected_local)
        && commands_only_read_local_path(cmd.auth_params().on_error(), item_var, expected_local)
        && commands_only_read_local_path(
            cmd.notifications_params().on_success(),
            item_var,
            expected_local,
        )
        && commands_only_read_local_path(
            cmd.notifications_params().on_error(),
            item_var,
            expected_local,
        )
}

pub(crate) fn compile_template_node(
    node: UINodeView<'_>,
    binding: &crate::RepeaterBinding,
    key_field_path: Option<&[String]>,
    hoisted_outer_idents: &mut Vec<(String, String)>,
    style_table: Option<&crate::token_resolver::CoreStyleTable>,
) -> CompiledTemplateNode {
    let raw_id = node.id().to_str().unwrap_or_default().to_string();
    let is_sub_layout_ref = node.r#type() == layout_proto::NodeType::SubLayoutRef;
    let is_nested_repeater = node.r#type() == layout_proto::NodeType::Each && node.has_repeater();
    let has_canvas_2d = node.has_canvas_2d();
    let has_svg_element = node.has_svg_element();
    let is_auto_dir = (node.style() != 0
        && style_table
            .and_then(|t| t.materialize(node.style(), 0))
            .is_some_and(|ls| ls.layout_direction() == layout_proto::LayoutDirection::Auto))
        || (node.has_layout_style()
            && node.layout_style().layout_direction() == layout_proto::LayoutDirection::Auto)
        || node
            .component_props()
            .get("dir")
            .and_then(|v| v.string_value().to_str().ok())
            .is_some_and(|s| s.eq_ignore_ascii_case("auto"));

    let had_unlinked_styles = node.has_layout_style()
        || node.has_hover_style()
        || node.has_active_style()
        || !node.applied_style_overrides().is_empty();
    let has_styled_run_classes = node.styled_runs().iter().any(|r| !r.class_selectors().is_empty());

    let has_locals = !binding.item_variable_name.is_empty()
        || !binding.index_variable_name.is_empty()
        || !binding.outer_scope.is_empty();
    let action_wants_row_scope: Vec<bool> = node
        .actions()
        .iter()
        .map(|a| {
            has_locals
                && (a.has_commands_ref()
                    || a.has_once_key()
                    || !a.script_payload().is_empty()
                    || commands_invoke_host_function(a.commands()))
        })
        .collect();
    let action_had_row_scope: Vec<bool> =
        node.actions().iter().map(|a| a.has_row_scope()).collect();
    let any_action_wants_row_scope = action_wants_row_scope.iter().any(|&w| w);

    let single_key_local = (binding.index_variable_name.is_empty()
        && binding.outer_scope.is_empty()
        && !binding.item_variable_name.is_empty())
    .then(|| {
        key_field_path.and_then(|kfp| {
            (kfp.len() == 1).then(|| format!("{}.{}", binding.item_variable_name, kfp[0]))
        })
    })
    .flatten();

    let actions_only_read_key_field = if !any_action_wants_row_scope {
        true
    } else if let Some(ref expected_local) = single_key_local {
        node.actions().iter().all(|a| {
            !a.has_commands_ref()
                && a.script_payload().is_empty()
                && (!a.has_once_key()
                    || expr_only_reads_local_path(
                        a.once_key(),
                        &binding.item_variable_name,
                        expected_local,
                    ))
                && commands_only_read_local_path(
                    a.commands(),
                    &binding.item_variable_name,
                    expected_local,
                )
        })
    } else {
        false
    };

    let binding_reads_row_scope: Vec<bool> = node
        .state_bindings()
        .iter()
        .map(|b| {
            b.has_ast() && {
                let mut deps = Vec::new();
                extract_dependencies(b.ast(), &mut deps);
                deps.iter().any(|dep| {
                    is_repeater_local_root(dep.split('.').next().unwrap_or(dep.as_str()), binding)
                })
            }
        })
        .collect();
    // Also stamp when the template carries a flag (from a payload) that must be cleared.
    let any_binding_reads_row_scope = binding_reads_row_scope.iter().any(|r| *r)
        || node.state_bindings().iter().any(|b| b.reads_row_scope());
    let state_bindings: Vec<CompiledStateBinding> = node
        .state_bindings()
        .iter()
        .filter(|b| b.has_ast())
        .map(|b| {
            let field = aether_style_kv::effective_binding_field(b);
            let attr_name = aether_style_kv::effective_binding_key(b).to_string();
            let phases = binding_phases(b);
            let is_condition = field == Some(layout_proto::BindingField::ConditionalRender)
                || attr_name == crate::ATTR_CONDITIONAL_RENDER;
            let is_class_binding = field == Some(layout_proto::BindingField::ClassSelectors)
                || matches!(attr_name.as_str(), "class" | "className" | "classSelectors");
            let is_style_or_dir_binding = is_class_binding
                || field == Some(layout_proto::BindingField::Dir)
                || matches!(attr_name.as_str(), "dir" | "layoutDirection" | "layout_direction")
                || attr_name.starts_with(crate::CLASS_BINDING_PREFIX);
            let expr = compile_binding_expr(b.ast(), binding, hoisted_outer_idents);
            CompiledStateBinding {
                attr_name,
                phases,
                is_condition,
                is_class_binding,
                is_style_or_dir_binding,
                expr,
            }
        })
        .collect();

    let style_overrides: Vec<CompiledStyleOverride> = node
        .style_overrides()
        .iter()
        .filter(|o| o.has_value())
        .map(|o| CompiledStyleOverride {
            attr_name: crate::style_override_attr(o.field()),
            expr: compile_binding_expr(o.value(), binding, hoisted_outer_idents),
        })
        .collect();

    let class_expr = node
        .has_class_expr()
        .then(|| compile_binding_expr(node.class_expr(), binding, hoisted_outer_idents));

    let outer_bindings_only_read_key_field = if let Some(ref expected_local) = single_key_local {
        let sb_ok =
            node.state_bindings().iter().filter(|b| b.has_ast()).zip(state_bindings.iter()).all(
                |(b_view, compiled_b)| {
                    (compiled_b.expr.outer_deps.is_empty()
                        && !compiled_b.expr.needs_dynamic_read_keys)
                        || expr_only_reads_local_path(
                            b_view.ast(),
                            &binding.item_variable_name,
                            expected_local,
                        )
                },
            );
        let so_ok = node
            .style_overrides()
            .iter()
            .filter(|o| o.has_value())
            .zip(style_overrides.iter())
            .all(|(o_view, compiled_o)| {
                (compiled_o.expr.outer_deps.is_empty() && !compiled_o.expr.needs_dynamic_read_keys)
                    || expr_only_reads_local_path(
                        o_view.value(),
                        &binding.item_variable_name,
                        expected_local,
                    )
            });
        let ce_ok = match class_expr.as_ref() {
            None => true,
            Some(ce) if ce.outer_deps.is_empty() && !ce.needs_dynamic_read_keys => true,
            Some(_) => expr_only_reads_local_path(
                node.class_expr(),
                &binding.item_variable_name,
                expected_local,
            ),
        };
        sb_ok && so_ok && ce_ok
    } else {
        false
    };

    let has_static_class_channel = !node.class_selectors().is_empty()
        || node.has_style_switch()
        || class_expr.is_some()
        || state_bindings.iter().any(|b| b.is_class_binding);
    let bindings_are_non_style = !has_static_class_channel
        && !has_styled_run_classes
        && !is_auto_dir
        && state_bindings.iter().all(|b| !b.is_style_or_dir_binding);
    let template_style = (has_static_class_channel
        || has_styled_run_classes
        || is_auto_dir
        || !bindings_are_non_style
        || !template_archetypes_enabled())
    .then(|| crate::NodeTemplateStyle::from_node(node));

    let is_custom_node = node.r#type() == layout_proto::NodeType::NativeView
        || node.r#type() == layout_proto::NodeType::Custom
        || crate::upb_node_tree::is_builtin_component(i32::from(node.r#type()));
    let single_local_text_binding = !is_custom_node
        && state_bindings.len() == 1
        && style_overrides.is_empty()
        && class_expr.is_none()
        && matches!(state_bindings[0].attr_name.as_str(), "text" | "value" | "textValue")
        && !node.component_props().contains_key(state_bindings[0].attr_name.as_str())
        && state_bindings[0].expr.outer_deps.is_empty()
        && !state_bindings[0].expr.needs_dynamic_read_keys;

    let children: Vec<CompiledTemplateNode> = node
        .children()
        .iter()
        .map(|c| {
            compile_template_node(c, binding, key_field_path, hoisted_outer_idents, style_table)
        })
        .collect();

    let can_fast_mount = has_locals
        && !is_sub_layout_ref
        && !is_nested_repeater
        && !has_canvas_2d
        && !has_svg_element
        && !is_auto_dir
        && children.iter().all(|c| c.can_fast_mount);

    let has_disallowed_update_bindings = state_bindings.iter().any(|b| {
        matches!(
            b.attr_name.as_str(),
            crate::ATTR_CONDITIONAL_RENDER
                | "hidden"
                | "dir"
                | "layoutDirection"
                | "layout_direction"
        )
    });
    let can_update_in_place = can_fast_mount
        && node.lfh().is_empty()
        && !has_disallowed_update_bindings
        && (single_local_text_binding
            || (state_bindings.is_empty() && style_overrides.is_empty() && class_expr.is_none())
            || !raw_id.is_empty())
        && children.iter().all(|c| c.can_update_in_place);

    CompiledTemplateNode {
        raw_id,
        can_fast_mount,
        can_update_in_place,
        had_unlinked_styles,
        has_styled_run_classes,
        has_static_class_channel,
        bindings_are_non_style,
        action_wants_row_scope,
        action_had_row_scope,
        any_action_wants_row_scope,
        actions_only_read_key_field,
        outer_bindings_only_read_key_field,
        template_style,
        state_bindings,
        binding_reads_row_scope,
        any_binding_reads_row_scope,
        style_overrides,
        class_expr,
        single_local_text_binding,
        children,
    }
}

impl CompiledRepeaterTemplate {
    pub(crate) fn compile(binding: &crate::RepeaterBinding) -> Self {
        let template = binding.template.as_view();
        let key_field_path = (template.has_repeater() && template.repeater().has_key())
            .then(|| item_field_key_path(binding, template.repeater().key()))
            .flatten();
        let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
        let mut hoisted_outer_idents = Vec::new();
        let mut non_fallback_children = Vec::new();
        for (idx, child) in template.children().iter().enumerate() {
            if child.r#type() != layout_proto::NodeType::Fallback {
                let compiled = compile_template_node(
                    child,
                    binding,
                    key_field_path.as_deref(),
                    &mut hoisted_outer_idents,
                    style_table.as_deref(),
                );
                non_fallback_children.push((idx, compiled));
            }
        }
        drop(style_table);
        let can_fast_mount_all = non_fallback_children.iter().all(|(_, c)| c.can_fast_mount);
        let can_update_all_in_place =
            non_fallback_children.iter().all(|(_, c)| c.can_update_in_place);
        CompiledRepeaterTemplate {
            non_fallback_children,
            can_fast_mount_all,
            can_update_all_in_place,
            hoisted_outer_idents,
            key_field_path,
        }
    }

    pub(crate) fn evaluate_hoisted_outer_values(
        &self,
        state_store: &StateStore,
        evaluator: &mut ast_evaluator::AstEvaluator,
    ) -> Vec<ast_evaluator::EvaluatedValue> {
        if self.hoisted_outer_idents.is_empty() {
            return Vec::new();
        }
        evaluator.set_shared_local_variables(None);
        let mut values = Vec::with_capacity(self.hoisted_outer_idents.len());
        for (raw_name, clean_name) in &self.hoisted_outer_idents {
            if let Some(v) = state_store.get_evaluated_state(clean_name) {
                values.push((*v).clone());
            } else {
                values.push(
                    evaluator
                        .resolve_identifier_name(raw_name)
                        .unwrap_or(ast_evaluator::EvaluatedValue::Null),
                );
            }
        }
        values
    }
}

pub(crate) struct LazyRowScope<'a> {
    pub(crate) binding: &'a crate::RepeaterBinding,
    pub(crate) item: &'a ast_evaluator::EvaluatedValue,
    pub(crate) index: usize,
    pub(crate) arc: Option<Arc<HashMap<String, ast_evaluator::EvaluatedValue>>>,
    pub(crate) proto: Option<layout_proto::LiteralStruct>,
}

impl<'a> LazyRowScope<'a> {
    pub(crate) fn new(
        binding: &'a crate::RepeaterBinding,
        item: &'a ast_evaluator::EvaluatedValue,
        index: usize,
    ) -> Self {
        Self { binding, item, index, arc: None, proto: None }
    }

    pub(crate) fn get_arc(&mut self) -> &Arc<HashMap<String, ast_evaluator::EvaluatedValue>> {
        self.arc.get_or_insert_with(|| {
            let cap = self.binding.outer_scope.len()
                + usize::from(!self.binding.item_variable_name.is_empty())
                + usize::from(!self.binding.index_variable_name.is_empty());
            let mut scope = HashMap::with_capacity(cap);
            for (k, v) in self.binding.outer_scope.iter() {
                scope.insert(k.clone(), v.clone());
            }
            if !self.binding.item_variable_name.is_empty() {
                scope.insert(self.binding.item_variable_name.clone(), self.item.clone());
            }
            if !self.binding.index_variable_name.is_empty() {
                scope.insert(
                    self.binding.index_variable_name.clone(),
                    ast_evaluator::EvaluatedValue::Number(self.index as f64),
                );
            }
            Arc::new(scope)
        })
    }

    pub(crate) fn get_proto(&mut self) -> &layout_proto::LiteralStruct {
        self.proto.get_or_insert_with(|| {
            let mut s = layout_proto::LiteralStruct::new();
            for (name, value) in self.binding.outer_scope.iter() {
                s.fields_mut()
                    .insert(name.as_str(), crate::entity_arena::evaluated_to_literal_value(value));
            }
            if !self.binding.item_variable_name.is_empty() {
                s.fields_mut().insert(
                    self.binding.item_variable_name.as_str(),
                    crate::entity_arena::evaluated_to_literal_value(self.item),
                );
            }
            if !self.binding.index_variable_name.is_empty() {
                let idx_val = ast_evaluator::EvaluatedValue::Number(self.index as f64);
                s.fields_mut().insert(
                    self.binding.index_variable_name.as_str(),
                    crate::entity_arena::evaluated_to_literal_value(&idx_val),
                );
            }
            s
        })
    }
}

pub(crate) fn stamp_action_row_scopes_compiled(
    owned_node: &mut layout_proto::UINodeMut<'_>,
    compiled: &CompiledTemplateNode,
    row_scope: &mut LazyRowScope<'_>,
) {
    if !compiled.any_action_wants_row_scope && !compiled.action_had_row_scope.iter().any(|&h| h) {
        return;
    }
    let len = owned_node.actions().len();
    for i in 0..len {
        let wants = compiled.action_wants_row_scope.get(i).copied().unwrap_or(false);
        let had = compiled.action_had_row_scope.get(i).copied().unwrap_or(false);
        if !wants && !had {
            continue;
        }
        if wants {
            let scope_proto = row_scope.get_proto().clone();
            let mut actions = owned_node.actions_mut();
            if let Some(mut target) = actions.get_mut(i) {
                target.set_row_scope(scope_proto);
            }
        } else {
            let mut actions = owned_node.actions_mut();
            if let Some(mut target) = actions.get_mut(i) {
                target.clear_row_scope();
            }
        }
    }
}

pub(crate) fn eval_compiled_binding_expr(
    expr: &CompiledBindingExpr,
    row_scope: &mut LazyRowScope<'_>,
    hoisted_outer_values: &[ast_evaluator::EvaluatedValue],
    evaluator: &mut ast_evaluator::AstEvaluator,
    evaluator_has_row_scope: &mut bool,
    extra_outer_deps: Option<&mut Vec<String>>,
) -> Result<ast_evaluator::EvaluatedValue, String> {
    match &expr.fast_expr {
        CompiledRowExpr::Constant(val) => Ok(val.clone()),
        CompiledRowExpr::ItemField(path) => {
            if let Some(v) = item_field(row_scope.item, path) {
                return Ok(v.clone());
            }
            if !*evaluator_has_row_scope {
                evaluator.set_shared_local_variables(Some(Arc::clone(row_scope.get_arc())));
                *evaluator_has_row_scope = true;
            }
            if let Some(ref ident) = expr.ident_arc {
                evaluator.resolve_identifier_name(ident)
            } else {
                evaluator.evaluate_view(expr.shared_ast.as_view())
            }
        }
        CompiledRowExpr::IndexVar => {
            Ok(ast_evaluator::EvaluatedValue::Number(row_scope.index as f64))
        }
        CompiledRowExpr::OuterIdent { hoisted_slot } => {
            Ok(hoisted_outer_values[*hoisted_slot].clone())
        }
        CompiledRowExpr::ItemFieldEqOuterStateSelect {
            field_path,
            hoisted_slot,
            negate,
            if_true,
            if_false,
        } => {
            if let Some(field_val) = item_field(row_scope.item, field_path) {
                let eq = field_val == &hoisted_outer_values[*hoisted_slot];
                let cond = if *negate { !eq } else { eq };
                return Ok(if cond { if_true.clone() } else { if_false.clone() });
            }
            if !*evaluator_has_row_scope {
                evaluator.set_shared_local_variables(Some(Arc::clone(row_scope.get_arc())));
                *evaluator_has_row_scope = true;
            }
            evaluator.evaluate_view(expr.shared_ast.as_view())
        }
        CompiledRowExpr::GeneralAst => {
            if !*evaluator_has_row_scope {
                evaluator.set_shared_local_variables(Some(Arc::clone(row_scope.get_arc())));
                *evaluator_has_row_scope = true;
            }
            let res = if let Some(ref ident) = expr.ident_arc {
                evaluator.resolve_identifier_name(ident)
            } else {
                evaluator.evaluate_view(expr.shared_ast.as_view())
            };
            if expr.needs_dynamic_read_keys {
                if let Some(extra) = extra_outer_deps {
                    let binding = row_scope.binding;
                    for read_key in evaluator.last_read_keys() {
                        let root = read_key.split('.').next().unwrap_or(read_key);
                        if !is_repeater_local_root(root, binding)
                            && !expr.outer_deps.contains(read_key)
                            && !extra.contains(read_key)
                        {
                            extra.push(read_key.clone());
                        }
                    }
                }
            }
            res
        }
    }
}

pub(crate) struct CompiledRepeaterMountCtx<'a> {
    pub(crate) binding: &'a crate::RepeaterBinding,
    pub(crate) compiled_tpl: &'a CompiledRepeaterTemplate,
    pub(crate) hoisted_outer_values: &'a [ast_evaluator::EvaluatedValue],
    pub(crate) style_table: Option<&'a crate::token_resolver::CoreStyleTable>,
}

pub(crate) struct CompiledRowMountState<'a> {
    pub(crate) prefix: &'a str,
    pub(crate) row_scope: LazyRowScope<'a>,
    pub(crate) evaluator_has_row_scope: bool,
}

pub(crate) fn mount_node_compiled_in_place(
    mut owned_node: layout_proto::UINodeMut<'_>,
    compiled: &CompiledTemplateNode,
    row: &mut CompiledRowMountState<'_>,
    ctx: &CompiledRepeaterMountCtx<'_>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Result<(), String> {
    let _depth = RecursionDepthGuard::enter()?;
    let prefix = row.prefix;
    let hoisted_outer_values = ctx.hoisted_outer_values;
    let viewport_state = env.viewport_state;
    let state_store = env.state_store;
    let style_table = ctx.style_table;

    let resolved_id = if prefix.is_empty() || compiled.raw_id.is_empty() {
        compiled.raw_id.clone()
    } else {
        format!("{prefix}:{}", compiled.raw_id)
    };
    if resolved_id != compiled.raw_id {
        owned_node.set_id(resolved_id.as_str());
    }

    stamp_action_row_scopes_compiled(&mut owned_node, compiled, &mut row.row_scope);
    if compiled.any_binding_reads_row_scope {
        let mut bindings = owned_node.state_bindings_mut();
        for (i, reads_row) in compiled.binding_reads_row_scope.iter().enumerate() {
            if let Some(mut b) = bindings.get_mut(i) {
                if b.reads_row_scope() != *reads_row {
                    b.set_reads_row_scope(*reads_row);
                }
            }
        }
    }

    if compiled.had_unlinked_styles {
        if owned_node.has_layout_style() {
            owned_node.clear_layout_style();
        }
        if owned_node.has_hover_style() {
            owned_node.clear_hover_style();
        }
        if owned_node.has_active_style() {
            owned_node.clear_active_style();
        }
        if !owned_node.applied_style_overrides().is_empty() {
            owned_node.applied_style_overrides_mut().clear();
        }
    }

    let archetypes_on = template_archetypes_enabled();
    let has_class_override_in_store =
        !resolved_id.is_empty() && state_store.has_class_overrides_for(&resolved_id);

    // Ultra-fast path for single local text binding (e.g. `row.id`, `row.label` leaf `TEXT` nodes).
    if compiled.single_local_text_binding
        && compiled.bindings_are_non_style
        && archetypes_on
        && !has_class_override_in_store
        && !owned_node.hidden()
    {
        let sb = &compiled.state_bindings[0];
        if let Ok(val) = eval_compiled_binding_expr(
            &sb.expr,
            &mut row.row_scope,
            hoisted_outer_values,
            env.evaluator,
            &mut row.evaluator_has_row_scope,
            None,
        ) {
            if val != ast_evaluator::EvaluatedValue::Null {
                let val_str = match val {
                    ast_evaluator::EvaluatedValue::Array(_)
                    | ast_evaluator::EvaluatedValue::Object(_) => val.to_state_string(),
                    other => other.coerce_to_string(),
                };
                match sb.attr_name.as_str() {
                    "text" | "value" | "textValue" => {
                        owned_node.set_text_value(val_str.as_str());
                    }
                    _ => {}
                }
                if !resolved_id.is_empty() {
                    let mut attrs = HashMap::with_capacity(1);
                    attrs.insert(sb.attr_name.clone(), val_str);
                    env.batch.last_evaluated_values.push((resolved_id.clone(), attrs));
                }
            }
        }
        if compiled.raw_id.is_empty() {
            owned_node.state_bindings_mut().clear();
        }
        if owned_node.style() != 0 {
            if let Some(table) = style_table {
                let id = owned_node.style();
                if table.set_has_animation(id)
                    || table.materialize(id, 0).is_some_and(|b| {
                        b.list_style_type() != layout_proto::ListStyleType::Unspecified
                    })
                {
                    let _ = table.apply_style_to_node_with_base(owned_node.as_mut());
                }
            }
        }
        for (index, child_compiled) in compiled.children.iter().enumerate() {
            let mut children = owned_node.children_mut();
            let child_dst = children
                .get_mut(index)
                .ok_or_else(|| format!("Node '{resolved_id}' lost child {index} while mounting"))?;
            mount_node_compiled_in_place(child_dst, child_compiled, row, ctx, env)?;
        }
        return Ok(());
    }

    let mut initial_attrs = HashMap::new();
    let mut has_outer_deps = false;
    let has_state_bindings = !compiled.state_bindings.is_empty();
    let has_style_overrides = !compiled.style_overrides.is_empty();

    if has_state_bindings || has_style_overrides {
        let mut extra_deps = Vec::new();
        for sb in &compiled.state_bindings {
            extra_deps.clear();
            let eval_res = eval_compiled_binding_expr(
                &sb.expr,
                &mut row.row_scope,
                hoisted_outer_values,
                env.evaluator,
                &mut row.evaluator_has_row_scope,
                Some(&mut extra_deps),
            );
            if !sb.expr.outer_deps.is_empty() || !extra_deps.is_empty() {
                has_outer_deps = true;
                let locals = Some(Arc::clone(row.row_scope.get_arc()));
                for dep_key in sb.expr.outer_deps.iter().chain(extra_deps.iter()) {
                    env.batch.reactive_ast_bindings.entry(dep_key.clone()).or_default().push(
                        ReactiveBinding {
                            node_id: resolved_id.clone(),
                            attribute_name: sb.attr_name.clone(),
                            expression_ast: Arc::clone(&sb.expr.shared_ast),
                            ident_name: sb.expr.ident_arc.clone(),
                            phases: sb.phases,
                            local_variables: locals.clone(),
                        },
                    );
                }
            }
            if let Ok(val) = eval_res {
                // A null `open` (`open={item.open}` with the field unset) closes.
                let is_open_attr = sb.attr_name.as_str() == "open";
                let should_apply =
                    sb.is_condition || is_open_attr || val != ast_evaluator::EvaluatedValue::Null;
                if should_apply {
                    let val_str = match val {
                        ast_evaluator::EvaluatedValue::Null if sb.is_condition => String::new(),
                        ast_evaluator::EvaluatedValue::Null => "false".to_string(),
                        ast_evaluator::EvaluatedValue::Array(_)
                        | ast_evaluator::EvaluatedValue::Object(_) => val.to_state_string(),
                        other => other.coerce_to_string(),
                    };
                    initial_attrs.insert(sb.attr_name.clone(), val_str);
                }
            }
        }
        for so in &compiled.style_overrides {
            extra_deps.clear();
            let eval_res = eval_compiled_binding_expr(
                &so.expr,
                &mut row.row_scope,
                hoisted_outer_values,
                env.evaluator,
                &mut row.evaluator_has_row_scope,
                Some(&mut extra_deps),
            );
            if !so.expr.outer_deps.is_empty() || !extra_deps.is_empty() {
                has_outer_deps = true;
                let locals = Some(Arc::clone(row.row_scope.get_arc()));
                for dep_key in so.expr.outer_deps.iter().chain(extra_deps.iter()) {
                    env.batch.reactive_ast_bindings.entry(dep_key.clone()).or_default().push(
                        ReactiveBinding {
                            node_id: resolved_id.clone(),
                            attribute_name: so.attr_name.clone(),
                            expression_ast: Arc::clone(&so.expr.shared_ast),
                            ident_name: so.expr.ident_arc.clone(),
                            phases: 0,
                            local_variables: locals.clone(),
                        },
                    );
                }
            }
            if let Ok(val) = eval_res {
                if val != ast_evaluator::EvaluatedValue::Null {
                    initial_attrs.insert(so.attr_name.clone(), val.coerce_to_string());
                }
            }
        }
    }

    if compiled.raw_id.is_empty() && !has_outer_deps && has_state_bindings {
        owned_node.state_bindings_mut().clear();
    }

    if owned_node.hidden() && initial_attrs.contains_key(crate::ATTR_CONDITIONAL_RENDER) {
        initial_attrs.entry("hidden".to_string()).or_insert_with(|| "true".to_string());
    }

    if let Some(ref ce) = compiled.class_expr {
        let mut extra_deps = Vec::new();
        let eval_res = eval_compiled_binding_expr(
            ce,
            &mut row.row_scope,
            hoisted_outer_values,
            env.evaluator,
            &mut row.evaluator_has_row_scope,
            Some(&mut extra_deps),
        );
        if !ce.outer_deps.is_empty() || !extra_deps.is_empty() {
            let locals = Some(Arc::clone(row.row_scope.get_arc()));
            for dep_key in ce.outer_deps.iter().chain(extra_deps.iter()) {
                env.batch.reactive_ast_bindings.entry(dep_key.clone()).or_default().push(
                    ReactiveBinding {
                        node_id: resolved_id.clone(),
                        attribute_name: ATTR_CLASS_EXPR.to_string(),
                        expression_ast: Arc::clone(&ce.shared_ast),
                        ident_name: None,
                        phases: 0,
                        local_variables: locals.clone(),
                    },
                );
            }
        }
        if let Ok(val) = eval_res {
            let val_str = match val {
                ast_evaluator::EvaluatedValue::Null => String::new(),
                other => other.coerce_to_string(),
            };
            initial_attrs.insert(ATTR_CLASS_EXPR.to_string(), val_str);
        }
    }

    let has_class_channel = compiled.has_static_class_channel || has_class_override_in_store;
    let needs_class_or_attr_merge =
        has_class_channel || owned_node.style() != 0 || !initial_attrs.is_empty();
    let only_non_style_bindings =
        archetypes_on && compiled.bindings_are_non_style && !has_class_override_in_store;

    if only_non_style_bindings {
        let mut applied_base = None;
        if owned_node.style() != 0 {
            let id = owned_node.style();
            if let Some(table) = style_table {
                let base = table.materialize(id, 0);
                if base.as_ref().is_some_and(|b| {
                    b.list_style_type() != layout_proto::ListStyleType::Unspecified
                }) || table.set_has_animation(id)
                {
                    let (_, b) = table.apply_style_to_node_with_base(owned_node.as_mut());
                    applied_base = b;
                } else {
                    applied_base = base;
                }
            }
        }
        if !initial_attrs.is_empty() {
            if has_state_bindings {
                crate::apply_attributes_to_proto_node(
                    owned_node.as_mut(),
                    &initial_attrs,
                    &HashMap::new(),
                    &HashMap::new(),
                    false,
                );
            }
            if has_style_overrides {
                AetherHostState::apply_style_overrides_with_base(
                    owned_node.as_mut(),
                    &initial_attrs,
                    applied_base.as_deref().map(protobuf::AsView::as_view),
                    style_table,
                );
            }
        }
    } else if needs_class_or_attr_merge
        || compiled.has_styled_run_classes
        || has_state_bindings
        || has_style_overrides
    {
        let tpl = if has_class_channel || compiled.has_styled_run_classes || !archetypes_on {
            compiled
                .template_style
                .clone()
                .or_else(|| Some(crate::NodeTemplateStyle::from_node(owned_node.as_view())))
        } else {
            None
        };
        if needs_class_or_attr_merge {
            viewport_state.remerge_node_classes_with_template(
                owned_node.as_mut(),
                state_store,
                tpl.as_ref(),
                None,
                if initial_attrs.is_empty() { None } else { Some(&initial_attrs) },
                true,
            );
        }
        if let Some(tpl) = tpl {
            if !resolved_id.is_empty() || !archetypes_on {
                env.batch.node_template_styles.push((resolved_id.clone(), tpl));
            }
        }
    }

    if !initial_attrs.is_empty() && (!resolved_id.is_empty() || !archetypes_on) {
        env.batch.last_evaluated_values.push((resolved_id.clone(), initial_attrs));
    }

    for (index, child_compiled) in compiled.children.iter().enumerate() {
        let mut children = owned_node.children_mut();
        let child_dst = children
            .get_mut(index)
            .ok_or_else(|| format!("Node '{resolved_id}' lost child {index} while mounting"))?;
        mount_node_compiled_in_place(child_dst, child_compiled, row, ctx, env)?;
    }

    crate::token_resolver::resolve_node_tokens_in_place(owned_node.as_mut());
    if owned_node.has_layout_style()
        && owned_node.layout_style().layout_direction() == layout_proto::LayoutDirection::Auto
    {
        crate::resolve_auto_layout_direction_on_node(owned_node.as_mut());
    }
    Ok(())
}

/// Mounts a repeater's children from the current store: the template
/// children once per item that passes the filter, or the `Fallback` children
/// when no item does.
///
/// Instance `i` of template child `c` is mounted as `<each-id>:<i>:<c>`, where
/// `<each-id>` is the `Each` node's resolved id, under a scope that binds the
/// item and index variables over the enclosing repeater's variables. A child
/// that fails to mount is logged and skipped rather than failing the whole
/// list.
pub(crate) fn expand_repeater(
    binding: &crate::RepeaterBinding,
    viewport_state: &AetherHostState,
    state_store: &Arc<StateStore>,
    cache: Option<&crate::LayoutCache>,
) -> Vec<crate::ProtoUiNode> {
    let mut batch = MountBatch::default();
    let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
    let mut env = NodeMountEnv {
        viewport_state,
        state_store,
        cache,
        batch: &mut batch,
        evaluator: &mut evaluator,
    };
    let instances = expand_repeater_into(binding, &mut env);
    batch.flush(viewport_state);
    instances
}

pub(crate) fn expand_repeater_into(
    binding: &crate::RepeaterBinding,
    env: &mut NodeMountEnv<'_, '_>,
) -> Vec<crate::ProtoUiNode> {
    let state_store = env.state_store;
    let mut items = repeater_items(binding, state_store);
    let item_hashes: Vec<u64> = items.hashes();
    let item_keys = repeater_item_keys(binding, &items, env.evaluator);

    if items.is_empty() {
        let template = binding.template.as_view();
        let instances: Vec<crate::ProtoUiNode> = template
            .children()
            .iter()
            .filter(|child| child.r#type() == layout_proto::NodeType::Fallback)
            .filter_map(|child| {
                mount_repeater_child(
                    binding,
                    child,
                    &binding.instance_id_prefix,
                    &binding.outer_scope,
                    env,
                )
            })
            .collect();
        env.batch.repeater_snapshots.push((
            binding.node_id.clone(),
            RepeaterSnapshot {
                item_hashes,
                item_keys,
                instances_per_item: Vec::new(),
                fallback_instances: instances.len() as u32,
                total_items: 0,
            },
        ));
        return instances;
    }

    items.warm_all_entities();
    let compiled_tpl = binding.compiled_template();
    let hoisted_outer_values =
        compiled_tpl.evaluate_hoisted_outer_values(state_store, env.evaluator);
    let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
    let ctx = CompiledRepeaterMountCtx {
        binding,
        compiled_tpl: &compiled_tpl,
        hoisted_outer_values: &hoisted_outer_values,
        style_table: style_table.as_deref(),
    };

    let mut instances =
        Vec::with_capacity(items.len() * compiled_tpl.non_fallback_children.len().max(1));
    let mut instances_per_item = Vec::with_capacity(items.len());
    for index in 0..items.len() {
        let key = item_keys.as_ref().map(|keys| keys[index].as_str());
        let item = items.take_or_clone(index);
        let mounted = mount_repeater_item_with_compiled(&ctx, item, index, key, env);
        instances_per_item.push(mounted.len() as u32);
        instances.extend(mounted);
    }
    drop(style_table);
    env.batch.repeater_snapshots.push((
        binding.node_id.clone(),
        RepeaterSnapshot {
            item_hashes,
            item_keys,
            instances_per_item,
            fallback_instances: 0,
            total_items: items.total(),
        },
    ));
    instances
}

/// Mounts one template child of `binding` under `prefix`, logging and
/// skipping it on failure rather than failing the whole list.
pub(crate) fn mount_repeater_child(
    binding: &crate::RepeaterBinding,
    child: UINodeView<'_>,
    prefix: &str,
    scope: &Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Option<crate::ProtoUiNode> {
    match apply_rust_node_recursive(child, &binding.node_id, prefix, false, scope, env) {
        Ok(node) => Some(node),
        Err(e) => {
            aether_warn!(
                "[Repeater] '{}' failed to mount an instance under '{}': {}",
                binding.node_id,
                prefix,
                e
            );
            None
        }
    }
}

/// Instance-id prefix of item `index`: `<each-id>:k<key>` when the repeater
/// declares a key, so the id follows the item through reorders; otherwise
/// the index-based `<each-id>:<index>`.
pub(crate) fn repeater_instance_prefix(
    binding: &crate::RepeaterBinding,
    index: usize,
    key: Option<&str>,
) -> String {
    match key {
        Some(key) => format!("{}:k{key}", binding.node_id),
        None => format!("{}:{index}", binding.node_id),
    }
}

pub(crate) fn mount_repeater_item_with_compiled(
    ctx: &CompiledRepeaterMountCtx<'_>,
    item: ast_evaluator::EvaluatedValue,
    index: usize,
    key: Option<&str>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Vec<crate::ProtoUiNode> {
    let binding = ctx.binding;
    let compiled_tpl = ctx.compiled_tpl;
    if compiled_tpl.can_fast_mount_all {
        let prefix = repeater_instance_prefix(binding, index, key);
        let template = binding.template.as_view();
        let mut row = CompiledRowMountState {
            prefix: &prefix,
            row_scope: LazyRowScope::new(binding, &item, index),
            evaluator_has_row_scope: false,
        };
        let mut mounted = Vec::with_capacity(compiled_tpl.non_fallback_children.len());
        for (child_idx, compiled_child) in &compiled_tpl.non_fallback_children {
            let Some(child_view) = template.children().get(*child_idx) else {
                continue;
            };
            let mut owned = child_view.to_owned();
            match mount_node_compiled_in_place(owned.as_mut(), compiled_child, &mut row, ctx, env) {
                Ok(()) => mounted.push(owned),
                Err(e) => {
                    aether_warn!(
                        "[Repeater] '{}' failed to mount an instance under '{}': {}",
                        binding.node_id,
                        prefix,
                        e
                    );
                }
            }
        }
        return mounted;
    }

    let mut scope = (*binding.outer_scope).clone();
    if !binding.item_variable_name.is_empty() {
        scope.insert(binding.item_variable_name.clone(), item);
    }
    if !binding.index_variable_name.is_empty() {
        scope.insert(
            binding.index_variable_name.clone(),
            ast_evaluator::EvaluatedValue::Number(index as f64),
        );
    }
    let scope = Arc::new(scope);
    let prefix = repeater_instance_prefix(binding, index, key);
    let template = binding.template.as_view();
    template
        .children()
        .iter()
        .filter(|child| child.r#type() != layout_proto::NodeType::Fallback)
        .filter_map(|child| mount_repeater_child(binding, child, &prefix, &scope, env))
        .collect()
}
