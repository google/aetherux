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

//! Commands a server sends at runtime carry fixed values only
//! (STATE_SEMANTICS.md §8, "Server-sent commands").
//!
//! A command-table entry a state delta installs (`StatePatchOperation
//! .command_key`) was never compiled from the app's source, and the web
//! client, which runs only expressions the SSR compiled, cannot evaluate an
//! expression inside it. Every client therefore refuses such a command the
//! same way: one carrying an expression anywhere, nested commands included,
//! is dropped whole. `LET` and `FOR_EACH` exist only to bind expression
//! values, so a server-sent one is always dropped. The web runtime's twin is
//! `serverCommandCarriesExpr` in client/web/runtime/src/plugins/actions.ts;
//! conformance/server_commands_test.rs checks that both name every
//! expression field in layout.proto.

use layout_rust_proto as lp;

/// Whether `cmd`, and every command nested in it, carries fixed values only:
/// no expression field is set and it is not a `LET` or `FOR_EACH`.
pub(crate) fn is_fixed_value_command(cmd: lp::CommandView<'_>) -> bool {
    !command_carries_expr(cmd)
}

fn list_carries_expr(cmds: ::protobuf::RepeatedView<'_, lp::Command>) -> bool {
    cmds.iter().any(command_carries_expr)
}

fn command_carries_expr(cmd: lp::CommandView<'_>) -> bool {
    if cmd.has_for_each_params() || cmd.has_let_params() || cmd.has_once_key() {
        return true;
    }
    if cmd.has_set_state_params() {
        let p = cmd.set_state_params();
        if p.has_value_expr() || p.has_key_expr() {
            return true;
        }
    }
    if cmd.has_navigate_params() && cmd.navigate_params().has_screen_id_expr() {
        return true;
    }
    if cmd.has_delayed_command_params() {
        let p = cmd.delayed_command_params();
        if p.has_delay_ms_expr() || (p.has_command() && command_carries_expr(p.command())) {
            return true;
        }
    }
    if cmd.has_parallel_command_params() {
        let p = cmd.parallel_command_params();
        if list_carries_expr(p.commands())
            || list_carries_expr(p.on_success())
            || list_carries_expr(p.on_error())
        {
            return true;
        }
    }
    if cmd.has_server_action_params() {
        let p = cmd.server_action_params();
        if p.has_optimistic_state()
            || p.has_url_expr()
            || p.has_params_expr()
            || p.has_headers_expr()
            || p.has_body_expr()
            || list_carries_expr(p.on_success())
            || list_carries_expr(p.on_error())
        {
            return true;
        }
    }
    if cmd.has_fetch_resource_params() {
        let p = cmd.fetch_resource_params();
        if p.has_url_expr() || list_carries_expr(p.on_success()) || list_carries_expr(p.on_error())
        {
            return true;
        }
    }
    if cmd.has_invalidate_resources_params()
        && cmd.invalidate_resources_params().has_tag_pattern_expr()
    {
        return true;
    }
    if cmd.has_focus_node_params() && cmd.focus_node_params().has_target_node_id_expr() {
        return true;
    }
    if cmd.has_blur_node_params() && cmd.blur_node_params().has_target_node_id_expr() {
        return true;
    }
    if cmd.has_scroll_into_view_params() && cmd.scroll_into_view_params().has_target_node_id_expr()
    {
        return true;
    }
    if cmd.has_scroll_node_params() {
        let p = cmd.scroll_node_params();
        if p.has_item_index_expr()
            || p.has_target_node_id_expr()
            || p.has_x_expr()
            || p.has_y_expr()
        {
            return true;
        }
    }
    if cmd.has_dialog_params() {
        let p = cmd.dialog_params();
        if p.has_message_expr()
            || p.has_title_expr()
            || list_carries_expr(p.on_confirm())
            || list_carries_expr(p.on_cancel())
        {
            return true;
        }
    }
    if cmd.has_toggle_class_params() {
        let p = cmd.toggle_class_params();
        if p.has_target_node_id_expr() || p.has_class_name_expr() {
            return true;
        }
    }
    if cmd.has_set_metadata_params() && cmd.set_metadata_params().has_title_expr() {
        return true;
    }
    if cmd.has_clipboard_params() {
        let p = cmd.clipboard_params();
        if p.has_text_expr() || list_carries_expr(p.on_success()) || list_carries_expr(p.on_error())
        {
            return true;
        }
    }
    if cmd.has_share_params() {
        let p = cmd.share_params();
        if p.has_title_expr()
            || p.has_text_expr()
            || p.has_url_expr()
            || p.has_dialog_title_expr()
            || p.files().iter().any(|f| {
                f.has_filename_expr()
                    || f.has_mime_type_expr()
                    || f.has_data_expr()
                    || f.has_url_expr()
            })
        {
            return true;
        }
    }
    if cmd.has_camera_params() {
        let p = cmd.camera_params();
        if list_carries_expr(p.on_success()) || list_carries_expr(p.on_error()) {
            return true;
        }
    }
    if cmd.has_batch_params() && list_carries_expr(cmd.batch_params().commands()) {
        return true;
    }
    if cmd.has_set_locale_params() && cmd.set_locale_params().has_locale_expr() {
        return true;
    }
    if cmd.has_patch_entities_params() {
        for patch in cmd.patch_entities_params().patches() {
            if patch.has_entity_id_expr() || patch.fields().iter().any(|f| f.has_value_expr()) {
                return true;
            }
        }
    }
    if cmd.has_invoke_host_function_params() && cmd.invoke_host_function_params().args().len() > 0 {
        return true;
    }
    if cmd.has_conditional_params() {
        let p = cmd.conditional_params();
        if p.has_condition()
            || list_carries_expr(p.then_commands())
            || list_carries_expr(p.else_commands())
        {
            return true;
        }
    }
    if cmd.has_set_timer_params() {
        let p = cmd.set_timer_params();
        if p.has_timer_id_expr() || p.has_interval_ms_expr() || list_carries_expr(p.commands()) {
            return true;
        }
    }
    if cmd.has_cancel_timer_params() && cmd.cancel_timer_params().has_timer_id_expr() {
        return true;
    }
    if cmd.has_media_control_params() {
        let p = cmd.media_control_params();
        if p.has_target_node_id_expr()
            || p.has_seek_time_seconds_expr()
            || p.has_volume_expr()
            || p.has_muted_expr()
            || p.has_playback_rate_expr()
        {
            return true;
        }
    }
    if cmd.has_auth_params() {
        let p = cmd.auth_params();
        if p.has_account_id_expr()
            || list_carries_expr(p.on_success())
            || list_carries_expr(p.on_error())
        {
            return true;
        }
    }
    if cmd.has_notifications_params() {
        let p = cmd.notifications_params();
        if list_carries_expr(p.on_success()) || list_carries_expr(p.on_error()) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_state(key: &str) -> lp::Command {
        let mut cmd = lp::Command::new();
        cmd.set_type(lp::CommandType::SetState);
        let mut p = lp::SetStateParams::new();
        p.set_key(key);
        let mut v = lp::LiteralValue::new();
        v.set_string_value("1");
        p.set_value(v);
        cmd.set_set_state_params(p);
        cmd
    }

    fn ident(name: &str) -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        e.ident_expr_mut().set_name(name);
        e
    }

    #[test]
    fn fixed_values_pass_and_any_expression_fails() {
        assert!(is_fixed_value_command(set_state("k").as_view()));

        let mut host = lp::Command::new();
        host.set_type(lp::CommandType::InvokeHostFunction);
        let mut hp = lp::InvokeHostFunctionParams::new();
        hp.set_function_id("app.dispatch");
        hp.set_payload(b"opaque".to_vec());
        host.set_invoke_host_function_params(hp);
        assert!(is_fixed_value_command(host.as_view()), "a payload is a fixed value");
        let mut hp = lp::InvokeHostFunctionParams::new();
        hp.set_function_id("app.dispatch");
        hp.args_mut().insert("id", ident("row.id"));
        host.set_invoke_host_function_params(hp);
        assert!(!is_fixed_value_command(host.as_view()));

        let mut dynamic = set_state("k");
        dynamic.set_state_params_mut().set_value_expr(ident("count"));
        assert!(!is_fixed_value_command(dynamic.as_view()));

        let mut share = lp::Command::new();
        share.set_type(lp::CommandType::Share);
        let mut sp = lp::ShareParams::new();
        let mut sf = lp::ShareFile::new();
        sf.set_filename("report.pdf");
        sf.set_mime_type("application/pdf");
        sf.set_data(b"%PDF-1.4".to_vec());
        sp.files_mut().push(sf);
        share.set_share_params(sp);
        assert!(is_fixed_value_command(share.as_view()), "static share file is a fixed value");

        let mut share_dyn = lp::Command::new();
        share_dyn.set_type(lp::CommandType::Share);
        let mut sp_dyn = lp::ShareParams::new();
        let mut sf_dyn = lp::ShareFile::new();
        sf_dyn.set_filename("img.png");
        sf_dyn.set_url_expr(ident("attachmentUrl"));
        sp_dyn.files_mut().push(sf_dyn);
        share_dyn.set_share_params(sp_dyn);
        assert!(
            !is_fixed_value_command(share_dyn.as_view()),
            "share file with url_expr is not a fixed value"
        );
    }

    #[test]
    fn a_nested_expression_or_a_binding_command_fails_the_whole_command() {
        let mut inner = set_state("k");
        inner.set_state_params_mut().set_key_expr(ident("name"));
        let mut batch = lp::Command::new();
        batch.set_type(lp::CommandType::Batch);
        let mut bp = lp::BatchParams::new();
        bp.commands_mut().push(set_state("a"));
        bp.commands_mut().push(inner);
        batch.set_batch_params(bp);
        assert!(!is_fixed_value_command(batch.as_view()));

        let mut let_cmd = lp::Command::new();
        let_cmd.set_type(lp::CommandType::Let);
        let mut lp_ = lp::LetParams::new();
        lp_.commands_mut().push(set_state("a"));
        let_cmd.set_let_params(lp_);
        assert!(!is_fixed_value_command(let_cmd.as_view()), "LET binds expressions");

        let mut for_each = lp::Command::new();
        for_each.set_type(lp::CommandType::ForEach);
        for_each.set_for_each_params(lp::ForEachParams::new());
        assert!(!is_fixed_value_command(for_each.as_view()), "FOR_EACH binds expressions");
    }
}
