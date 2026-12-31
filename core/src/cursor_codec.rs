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

//! The compact little-endian "cursor" format that carries decoded protocol
//! sub-messages from the UPB core to the platform SDKs, so neither SDK links a
//! protobuf runtime of its own.
//!
//! Every parse and serialize happens here, in UPB. Android reads the cursor
//! with `UpbBinaryCursor` (`ClientProtocol.kt`) over JNI; iOS reads the same
//! bytes with `UpbBinaryCursor` (`ClientProtocol.swift`) over UniFFI
//! (`proto_cursor.rs`). The two readers must track every writer below field
//! for field.

use crate::expr_rust_proto::{constant::ConstantKindOneof, expr::ExprKindOneof, ExprView};
use crate::layout_rust_proto as lp;
use protobuf::Serialize;

#[inline]
pub fn write_byte(buf: &mut Vec<u8>, v: u8) {
    buf.push(v);
}

#[inline]
pub fn write_bool(buf: &mut Vec<u8>, v: bool) {
    buf.push(if v { 1 } else { 0 });
}

#[inline]
pub fn write_i32(buf: &mut Vec<u8>, v: i32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_f64(buf: &mut Vec<u8>, v: f64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_bytes(buf: &mut Vec<u8>, bytes: &[u8]) {
    write_i32(buf, bytes.len() as i32);
    buf.extend_from_slice(bytes);
}

#[inline]
pub fn write_str(buf: &mut Vec<u8>, s: &[u8]) {
    write_bytes(buf, s);
}

#[inline]
pub fn write_nullable_str(buf: &mut Vec<u8>, has: bool, s: &[u8]) {
    write_bool(buf, has);
    if has {
        write_str(buf, s);
    }
}

pub fn write_expr(buf: &mut Vec<u8>, expr: ExprView<'_>) {
    let raw = expr.serialize().unwrap_or_default();
    write_bytes(buf, &raw);
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => {
            write_byte(buf, 1);
            match c.constant_kind() {
                ConstantKindOneof::NullValue(_) => write_byte(buf, 1),
                ConstantKindOneof::BoolValue(b) => {
                    write_byte(buf, 2);
                    write_bool(buf, b);
                }
                ConstantKindOneof::Int64Value(i) => {
                    write_byte(buf, 3);
                    write_i64(buf, i);
                }
                ConstantKindOneof::Uint64Value(u) => {
                    write_byte(buf, 4);
                    write_i64(buf, u as i64);
                }
                ConstantKindOneof::DoubleValue(d) => {
                    write_byte(buf, 5);
                    write_f64(buf, d);
                }
                ConstantKindOneof::StringValue(s) => {
                    write_byte(buf, 6);
                    write_str(buf, s.as_bytes());
                }
                _ => write_byte(buf, 0),
            }
        }
        ExprKindOneof::IdentExpr(id) => {
            write_byte(buf, 2);
            write_str(buf, id.name().as_bytes());
        }
        ExprKindOneof::SelectExpr(sel) => {
            write_byte(buf, 3);
            let has_op = sel.has_operand();
            write_bool(buf, has_op);
            if has_op {
                write_expr(buf, sel.operand());
            }
            write_str(buf, sel.field().as_bytes());
            write_bool(buf, sel.test_only());
        }
        ExprKindOneof::CallExpr(call) => {
            write_byte(buf, 4);
            let has_t = call.has_target();
            write_bool(buf, has_t);
            if has_t {
                write_expr(buf, call.target());
            }
            write_str(buf, call.function().as_bytes());
            let args = call.args();
            write_i32(buf, args.len() as i32);
            for arg in args.iter() {
                write_expr(buf, arg);
            }
        }
        _ => write_byte(buf, 0),
    }
}

#[inline]
pub fn write_nullable_expr(buf: &mut Vec<u8>, has: bool, expr: ExprView<'_>) {
    write_bool(buf, has);
    if has {
        write_expr(buf, expr);
    }
}

pub fn write_literal_value(buf: &mut Vec<u8>, v: lp::LiteralValueView<'_>) {
    let has_s = v.has_string_value();
    write_bool(buf, has_s);
    if has_s {
        write_str(buf, v.string_value().as_bytes());
    }
    let has_d = v.has_double_value();
    write_bool(buf, has_d);
    if has_d {
        write_f64(buf, v.double_value());
    }
    let has_b = v.has_bool_value();
    write_bool(buf, has_b);
    if has_b {
        write_bool(buf, v.bool_value());
    }
    let has_i = v.has_int_value();
    write_bool(buf, has_i);
    if has_i {
        write_i64(buf, v.int_value());
    }
    let has_l = v.has_list_value();
    write_bool(buf, has_l);
    if has_l {
        let items = v.list_value().items();
        write_i32(buf, items.len() as i32);
        for item in items.iter() {
            write_literal_value(buf, item);
        }
    }
    let has_st = v.has_struct_value();
    write_bool(buf, has_st);
    if has_st {
        let fields = v.struct_value().fields();
        write_i32(buf, fields.len() as i32);
        for (k, val) in fields.iter() {
            write_str(buf, k.as_bytes());
            write_literal_value(buf, val);
        }
    }
}

pub fn write_focus_node_params(buf: &mut Vec<u8>, p: lp::FocusNodeParamsView<'_>) {
    write_str(buf, p.target_node_id().as_bytes());
    write_bool(buf, p.select_all());
    write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
}

pub fn write_scroll_into_view_params(buf: &mut Vec<u8>, p: lp::ScrollIntoViewParamsView<'_>) {
    write_str(buf, p.target_node_id().as_bytes());
    write_bool(buf, p.animated());
    write_str(buf, p.align_block().as_bytes());
    write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
}

pub fn write_scroll_node_params(buf: &mut Vec<u8>, p: lp::ScrollNodeParamsView<'_>) {
    write_str(buf, p.target_node_id().as_bytes());
    write_f32(buf, p.x());
    write_f32(buf, p.y());
    write_f32(buf, p.delta_x());
    write_f32(buf, p.delta_y());
    write_bool(buf, p.relative());
    write_bool(buf, p.animated());
    // M3 (appended): logical-item scroll and auto-advance.
    let has_idx = p.has_item_index();
    write_bool(buf, has_idx);
    if has_idx {
        write_i32(buf, p.item_index());
    }
    write_nullable_expr(buf, p.has_item_index_expr(), p.item_index_expr());
    write_str(buf, p.align().as_bytes());
    write_i32(buf, i32::try_from(p.auto_advance_interval_ms()).unwrap_or(i32::MAX));
    write_bool(buf, p.auto_advance_loop());
    write_bool(
        buf,
        !p.has_auto_advance_cancel_on_interaction() || p.auto_advance_cancel_on_interaction(),
    );
    let has_dur = p.has_duration_ms();
    write_bool(buf, has_dur);
    if has_dur {
        write_i32(buf, p.duration_ms());
    }
    write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
    write_nullable_expr(buf, p.has_x_expr(), p.x_expr());
    write_nullable_expr(buf, p.has_y_expr(), p.y_expr());
}

pub fn write_dialog_params(buf: &mut Vec<u8>, p: lp::DialogParamsView<'_>) {
    let has_dt = p.has_dialog_type();
    write_bool(buf, has_dt);
    if has_dt {
        write_i32(buf, i32::from(p.dialog_type()));
    }
    write_str(buf, p.target_node_id().as_bytes());
    write_bool(buf, p.open());
    write_bool(buf, p.modal());
    write_str(buf, p.message().as_bytes());
    write_str(buf, p.title().as_bytes());
    write_str(buf, p.target_state_key().as_bytes());
    write_str(buf, p.target_binding().as_bytes());
    write_str(buf, p.confirm_label().as_bytes());
    write_str(buf, p.cancel_label().as_bytes());
    write_command_list(buf, p.on_confirm());
    write_command_list(buf, p.on_cancel());
    // M3 (appended).
    write_i32(buf, i32::from(p.presentation()));
    write_nullable_expr(buf, p.has_message_expr(), p.message_expr());
    write_nullable_expr(buf, p.has_title_expr(), p.title_expr());
}

pub fn write_haptic_params(buf: &mut Vec<u8>, p: lp::HapticParamsView<'_>) {
    write_i32(buf, i32::from(p.pattern()));
    write_i32(buf, p.duration_ms());
    write_f32(buf, p.intensity());
}

pub fn write_clipboard_params(buf: &mut Vec<u8>, p: lp::ClipboardParamsView<'_>) {
    write_i32(buf, i32::from(p.action()));
    write_str(buf, p.text().as_bytes());
    write_str(buf, p.target_state_key().as_bytes());
    write_str(buf, p.target_binding().as_bytes());
    write_nullable_expr(buf, p.has_text_expr(), p.text_expr());
    write_command_list(buf, p.on_success());
    write_command_list(buf, p.on_error());
    write_str(buf, p.error_state_key().as_bytes());
}

pub fn write_share_file(buf: &mut Vec<u8>, f: lp::ShareFileView<'_>) {
    write_str(buf, f.filename().as_bytes());
    write_str(buf, f.mime_type().as_bytes());
    write_bytes(buf, f.data());
    write_str(buf, f.url().as_bytes());
    write_nullable_expr(buf, f.has_filename_expr(), f.filename_expr());
    write_nullable_expr(buf, f.has_mime_type_expr(), f.mime_type_expr());
    write_nullable_expr(buf, f.has_data_expr(), f.data_expr());
    write_nullable_expr(buf, f.has_url_expr(), f.url_expr());
}

pub fn write_share_params(buf: &mut Vec<u8>, p: lp::ShareParamsView<'_>) {
    write_str(buf, p.title().as_bytes());
    write_str(buf, p.text().as_bytes());
    write_str(buf, p.url().as_bytes());
    write_str(buf, p.dialog_title().as_bytes());
    write_nullable_expr(buf, p.has_title_expr(), p.title_expr());
    write_nullable_expr(buf, p.has_text_expr(), p.text_expr());
    write_nullable_expr(buf, p.has_url_expr(), p.url_expr());
    write_nullable_expr(buf, p.has_dialog_title_expr(), p.dialog_title_expr());
    let files = p.files();
    write_i32(buf, files.len() as i32);
    for f in files.iter() {
        write_share_file(buf, f);
    }
    write_str(buf, p.blob_id().as_bytes());
}

pub fn write_camera_params(buf: &mut Vec<u8>, p: lp::CameraParamsView<'_>) {
    write_i32(buf, i32::from(p.action()));
    write_str(buf, p.target_state_key().as_bytes());
    write_i32(buf, i32::from(p.facing()));
    write_f32(buf, p.quality());
    write_bool(buf, p.allow_editing());
    write_str(buf, p.target_binding().as_bytes());
    write_command_list(buf, p.on_success());
    write_command_list(buf, p.on_error());
    write_str(buf, p.error_state_key().as_bytes());
}

pub fn write_set_locale_params(buf: &mut Vec<u8>, p: lp::SetLocaleParamsView<'_>) {
    write_str(buf, p.locale().as_bytes());
    write_nullable_expr(buf, p.has_locale_expr(), p.locale_expr());
}

pub fn write_command_list(buf: &mut Vec<u8>, cmds: ::protobuf::RepeatedView<'_, lp::Command>) {
    write_i32(buf, cmds.len() as i32);
    for c in cmds.iter() {
        write_command(buf, c);
    }
}

pub fn write_command(buf: &mut Vec<u8>, cmd: lp::CommandView<'_>) {
    write_i32(buf, i32::from(cmd.r#type()));
    if cmd.has_set_state_params() {
        write_byte(buf, 1);
        let p = cmd.set_state_params();
        write_str(buf, p.key().as_bytes());
        let has_v = p.has_value();
        write_bool(buf, has_v);
        if has_v {
            write_literal_value(buf, p.value());
        }
        write_nullable_expr(buf, p.has_value_expr(), p.value_expr());
        write_nullable_expr(buf, p.has_key_expr(), p.key_expr());
    } else if cmd.has_toggle_state_params() {
        write_byte(buf, 2);
        write_str(buf, cmd.toggle_state_params().key().as_bytes());
    } else if cmd.has_navigate_params() {
        write_byte(buf, 3);
        let p = cmd.navigate_params();
        write_str(buf, p.screen_id().as_bytes());
        write_nullable_expr(buf, p.has_screen_id_expr(), p.screen_id_expr());
        write_bool(buf, p.replace());
        write_i32(buf, p.history_delta());
        write_i32(buf, i32::from(p.prefetch_strategy()));
        write_i32(buf, i32::from(p.transition()));
    } else if cmd.has_delayed_command_params() {
        write_byte(buf, 4);
        let p = cmd.delayed_command_params();
        write_i32(buf, p.delay_ms());
        let has_c = p.has_command();
        write_bool(buf, has_c);
        if has_c {
            write_command(buf, p.command());
        }
        write_nullable_expr(buf, p.has_delay_ms_expr(), p.delay_ms_expr());
    } else if cmd.has_parallel_command_params() {
        write_byte(buf, 5);
        let p = cmd.parallel_command_params();
        write_command_list(buf, p.commands());
        write_command_list(buf, p.on_success());
        write_command_list(buf, p.on_error());
        write_str(buf, p.error_state_key().as_bytes());
    } else if cmd.has_server_action_params() {
        write_byte(buf, 6);
        let p = cmd.server_action_params();
        write_str(buf, p.url().as_bytes());
        let params = p.params();
        write_i32(buf, params.len() as i32);
        for (k, v) in params.iter() {
            write_str(buf, k.as_bytes());
            write_literal_value(buf, v);
        }
        write_str(buf, p.target_state_key().as_bytes());
        write_command_list(buf, p.on_success());
        write_command_list(buf, p.on_error());
        write_str(buf, p.error_state_key().as_bytes());
        write_nullable_expr(buf, p.has_optimistic_state(), p.optimistic_state());
        write_bool(buf, p.rollback_on_error());
        write_str(buf, p.rollback_id().as_bytes());
        write_str(buf, p.target_binding().as_bytes());
        write_i32(buf, i32::from(p.enc_type()));
        write_i32(buf, i32::from(p.mobile_transport()));
        write_str(buf, p.grpc_path().as_bytes());
        write_str(buf, p.endpoint_origin().as_bytes());
        write_i32(buf, i32::try_from(p.timeout_ms()).unwrap_or(i32::MAX));
        write_i32(buf, i32::from(p.response_mode()));
        write_i32(buf, i32::from(p.method()));
        write_nullable_expr(buf, p.has_url_expr(), p.url_expr());
        write_nullable_expr(buf, p.has_params_expr(), p.params_expr());
        write_nullable_expr(buf, p.has_headers_expr(), p.headers_expr());
        write_nullable_expr(buf, p.has_body_expr(), p.body_expr());
        write_str(buf, p.response_binding().as_bytes());
        write_bool(buf, p.http_errors_succeed());
        write_bool(buf, p.response_as_text());
        write_i32(buf, i32::from(p.auth()));
    } else if cmd.has_fetch_resource_params() {
        write_byte(buf, 7);
        let p = cmd.fetch_resource_params();
        write_str(buf, p.resource_id().as_bytes());
        write_str(buf, p.url().as_bytes());
        write_bool(buf, p.force_refetch());
        write_nullable_expr(buf, p.has_url_expr(), p.url_expr());
        write_str(buf, p.target_binding().as_bytes());
        write_command_list(buf, p.on_success());
        write_command_list(buf, p.on_error());
        write_str(buf, p.error_state_key().as_bytes());
    } else if cmd.has_invalidate_resources_params() {
        write_byte(buf, 8);
        let p = cmd.invalidate_resources_params();
        write_str(buf, p.tag_pattern().as_bytes());
        write_nullable_expr(buf, p.has_tag_pattern_expr(), p.tag_pattern_expr());
    } else if cmd.has_focus_node_params() {
        write_byte(buf, 9);
        write_focus_node_params(buf, cmd.focus_node_params());
    } else if cmd.has_blur_node_params() {
        write_byte(buf, 10);
        let p = cmd.blur_node_params();
        write_str(buf, p.target_node_id().as_bytes());
        write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
    } else if cmd.has_scroll_into_view_params() {
        write_byte(buf, 11);
        write_scroll_into_view_params(buf, cmd.scroll_into_view_params());
    } else if cmd.has_scroll_node_params() {
        write_byte(buf, 12);
        write_scroll_node_params(buf, cmd.scroll_node_params());
    } else if cmd.has_media_control_params() {
        write_byte(buf, 13);
        let p = cmd.media_control_params();
        write_str(buf, p.target_node_id().as_bytes());
        write_i32(buf, i32::from(p.command()));
        write_f32(buf, p.seek_time_seconds());
        write_bool(buf, p.muted());
        write_f32(buf, p.volume());
        write_f32(buf, if p.playback_rate() > 0.0 { p.playback_rate() } else { 1.0 });
        write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
        write_nullable_expr(buf, p.has_seek_time_seconds_expr(), p.seek_time_seconds_expr());
        write_nullable_expr(buf, p.has_muted_expr(), p.muted_expr());
        write_nullable_expr(buf, p.has_volume_expr(), p.volume_expr());
        write_nullable_expr(buf, p.has_playback_rate_expr(), p.playback_rate_expr());
    } else if cmd.has_dialog_params() {
        write_byte(buf, 14);
        write_dialog_params(buf, cmd.dialog_params());
    } else if cmd.has_toggle_class_params() {
        write_byte(buf, 15);
        let p = cmd.toggle_class_params();
        write_str(buf, p.target_node_id().as_bytes());
        write_str(buf, p.class_name().as_bytes());
        let has_t = p.has_toggle();
        write_bool(buf, has_t);
        if has_t {
            write_bool(buf, p.toggle());
        }
        write_nullable_expr(buf, p.has_target_node_id_expr(), p.target_node_id_expr());
        write_nullable_expr(buf, p.has_class_name_expr(), p.class_name_expr());
    } else if cmd.has_set_metadata_params() {
        write_byte(buf, 16);
        let p = cmd.set_metadata_params();
        write_str(buf, p.title().as_bytes());
        write_nullable_expr(buf, p.has_title_expr(), p.title_expr());
    } else if cmd.has_haptic_params() {
        write_byte(buf, 17);
        write_haptic_params(buf, cmd.haptic_params());
    } else if cmd.has_clipboard_params() {
        write_byte(buf, 18);
        write_clipboard_params(buf, cmd.clipboard_params());
    } else if cmd.has_share_params() {
        write_byte(buf, 19);
        write_share_params(buf, cmd.share_params());
    } else if cmd.has_camera_params() {
        write_byte(buf, 20);
        write_camera_params(buf, cmd.camera_params());
    } else if cmd.has_serialize_form_params() {
        write_byte(buf, 21);
        let p = cmd.serialize_form_params();
        write_str(buf, p.form_node_id().as_bytes());
        write_str(buf, p.target_binding().as_bytes());
        write_str(buf, p.target_state_key().as_bytes());
    } else if cmd.has_batch_params() {
        write_byte(buf, 22);
        write_command_list(buf, cmd.batch_params().commands());
    } else if cmd.has_set_locale_params() {
        write_byte(buf, 23);
        write_set_locale_params(buf, cmd.set_locale_params());
    } else if cmd.has_patch_entities_params() {
        write_byte(buf, 24);
        let p_owned = cmd.patch_entities_params().to_owned();
        let bytes = ::protobuf::Serialize::serialize(&p_owned).unwrap_or_default();
        write_str(buf, &bytes);
    } else if cmd.has_invoke_host_function_params() {
        write_byte(buf, 25);
        write_invoke_host_function_params(buf, cmd.invoke_host_function_params());
    } else if cmd.has_conditional_params() {
        // Nullable condition, then both lists (`ConditionalParams`).
        write_byte(buf, 26);
        let p = cmd.conditional_params();
        write_nullable_expr(buf, p.has_condition(), p.condition());
        write_command_list(buf, p.then_commands());
        write_command_list(buf, p.else_commands());
    } else if cmd.has_set_timer_params() {
        // `SetTimerParams`: id, nullable id expr, interval, nullable interval expr, repeat,
        // commands.
        write_byte(buf, 27);
        let p = cmd.set_timer_params();
        write_str(buf, p.timer_id().as_bytes());
        write_nullable_expr(buf, p.has_timer_id_expr(), p.timer_id_expr());
        write_i32(buf, p.interval_ms());
        write_nullable_expr(buf, p.has_interval_ms_expr(), p.interval_ms_expr());
        write_bool(buf, p.repeat());
        write_command_list(buf, p.commands());
    } else if cmd.has_cancel_timer_params() {
        // `CancelTimerParams`: id, nullable id expr.
        write_byte(buf, 28);
        let p = cmd.cancel_timer_params();
        write_str(buf, p.timer_id().as_bytes());
        write_nullable_expr(buf, p.has_timer_id_expr(), p.timer_id_expr());
    } else if cmd.has_for_each_params() {
        // `ForEachParams`: nullable list expr, item binding, index binding, commands.
        write_byte(buf, 29);
        let p = cmd.for_each_params();
        write_nullable_expr(buf, p.has_list_expr(), p.list_expr());
        write_str(buf, p.item_binding().as_bytes());
        write_str(buf, p.index_binding().as_bytes());
        write_command_list(buf, p.commands());
    } else if cmd.has_let_params() {
        // `LetParams`: i32 count, then per binding name and nullable value expr, then
        // commands.
        write_byte(buf, 30);
        let p = cmd.let_params();
        write_i32(buf, p.bindings().len() as i32);
        for b in p.bindings() {
            write_str(buf, b.name().as_bytes());
            write_nullable_expr(buf, b.has_value_expr(), b.value_expr());
        }
        write_command_list(buf, p.commands());
    } else if cmd.has_auth_params() {
        // `AuthParams`: i32 op, str account_id, nullable account_id_expr, str login_hint,
        // on_success commands, on_error commands.
        write_byte(buf, 31);
        let p = cmd.auth_params();
        write_i32(buf, i32::from(p.op()));
        write_str(buf, p.account_id().as_bytes());
        write_nullable_expr(buf, p.has_account_id_expr(), p.account_id_expr());
        write_str(buf, p.login_hint().as_bytes());
        write_command_list(buf, p.on_success());
        write_command_list(buf, p.on_error());
    } else if cmd.has_notifications_params() {
        // `NotificationsParams`: i32 op, on_success commands, on_error commands.
        write_byte(buf, 32);
        let p = cmd.notifications_params();
        write_i32(buf, i32::from(p.op()));
        write_command_list(buf, p.on_success());
        write_command_list(buf, p.on_error());
    } else {
        write_byte(buf, 0);
    }
    write_bool(buf, cmd.once());
    write_nullable_expr(buf, cmd.has_once_key(), cmd.once_key());
}

/// `str function_id`, `str instance_id`, `i32 count` then per arg `str key` and
/// an expression (sorted by key, so the layout is deterministic), `bytes
/// payload`, `str payload_type`.
pub fn write_invoke_host_function_params(
    buf: &mut Vec<u8>,
    p: lp::InvokeHostFunctionParamsView<'_>,
) {
    write_str(buf, p.function_id().as_bytes());
    write_str(buf, p.instance_id().as_bytes());
    let mut args: Vec<(Vec<u8>, ExprView<'_>)> =
        p.args().iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect();
    args.sort_by(|a, b| a.0.cmp(&b.0));
    write_i32(buf, args.len() as i32);
    for (k, v) in args {
        write_str(buf, &k);
        write_expr(buf, v);
    }
    write_bytes(buf, p.payload());
    write_str(buf, p.payload_type().as_bytes());
    // M3 (appended).
    write_bool(buf, p.pass_event());
}

/// `str trigger`, `str script_payload`, the command list, `i32 debounce_ms`,
/// `i32 throttle_ms`, then `commands_ref` as a nullable expression, then
/// `bytes row_scope`, then the M3 fields: `bool once`, `f32
/// intersection_ratio`, `i32 intersection_direction`, `i32 dwell_ms`, `f32
/// intersection_exit_ratio` (negative when unset), `once_key` as a nullable
/// expression, `str visibility_group`.
pub fn write_action(buf: &mut Vec<u8>, action: lp::ActionView<'_>) {
    write_str(buf, action.trigger().as_bytes());
    write_str(buf, action.script_payload().as_bytes());
    write_command_list(buf, action.commands());
    write_i32(buf, action.debounce_ms() as i32);
    write_i32(buf, action.throttle_ms() as i32);
    write_nullable_expr(buf, action.has_commands_ref(), action.commands_ref());
    // `row_scope` as the serialized `LiteralStruct` (empty when unset): the
    // clients never read it, only hand it back to the engine.
    let row_scope = if action.has_row_scope() {
        action.row_scope().to_owned().serialize().unwrap_or_default()
    } else {
        Vec::new()
    };
    write_bytes(buf, &row_scope);
    // M3 (appended): once and visibility.
    write_bool(buf, action.once());
    write_f32(buf, action.intersection_ratio());
    write_i32(buf, i32::from(action.intersection_direction()));
    write_i32(buf, i32::try_from(action.dwell_ms()).unwrap_or(i32::MAX));
    write_f32(
        buf,
        if action.has_intersection_exit_ratio() { action.intersection_exit_ratio() } else { -1.0 },
    );
    write_nullable_expr(buf, action.has_once_key(), action.once_key());
    write_str(buf, action.visibility_group().as_bytes());
}

pub fn write_svg_element(buf: &mut Vec<u8>, svg: lp::SvgElementView<'_>) {
    write_i32(buf, i32::from(svg.r#type()));
    write_str(buf, svg.view_box().as_bytes());
    write_str(buf, svg.preserve_aspect_ratio().as_bytes());
    let needs_ae2d = svg.animate()
        || svg.has_transform()
        || svg.has_opacity()
        || svg.has_fill_opacity()
        || svg.has_stroke_opacity()
        || svg.has_stroke_dasharray()
        || svg.has_stroke_dashoffset()
        || svg.has_progress()
        || svg.has_playback_speed()
        || svg.has_progress_start()
        || svg.has_progress_end()
        || svg.has_playback_state()
        || !svg.clip_path_ref().is_empty()
        || !svg.mask_ref().is_empty()
        || i32::from(svg.stroke_linecap()) != 0
        || i32::from(svg.stroke_linejoin()) != 0;
    write_bool(buf, needs_ae2d);
    write_nullable_expr(buf, svg.has_x(), svg.x());
    write_nullable_expr(buf, svg.has_y(), svg.y());
    write_nullable_expr(buf, svg.has_width(), svg.width());
    write_nullable_expr(buf, svg.has_height(), svg.height());
    write_nullable_expr(buf, svg.has_rx(), svg.rx());
    write_nullable_expr(buf, svg.has_ry(), svg.ry());
    write_nullable_expr(buf, svg.has_cx(), svg.cx());
    write_nullable_expr(buf, svg.has_cy(), svg.cy());
    write_nullable_expr(buf, svg.has_r(), svg.r());
    write_nullable_expr(buf, svg.has_x1(), svg.x1());
    write_nullable_expr(buf, svg.has_y1(), svg.y1());
    write_nullable_expr(buf, svg.has_x2(), svg.x2());
    write_nullable_expr(buf, svg.has_y2(), svg.y2());
    write_nullable_expr(buf, svg.has_d(), svg.d());
    write_nullable_expr(buf, svg.has_fill(), svg.fill());
    write_nullable_expr(buf, svg.has_stroke(), svg.stroke());
    write_nullable_expr(buf, svg.has_stroke_width(), svg.stroke_width());
    let hit_regions = svg.hit_regions();
    write_i32(buf, hit_regions.len() as i32);
    for region in hit_regions.iter() {
        write_str(buf, region.id().as_bytes());
        write_str(buf, region.kind().as_bytes());
        write_str(buf, region.label().as_bytes());
        write_f32(buf, region.x());
        write_f32(buf, region.y());
        write_f32(buf, region.width());
        write_f32(buf, region.height());
        write_str(buf, region.callback().as_bytes());
        write_str(buf, region.tooltip().as_bytes());
        // Outline: stroke slop, then the float count and floats (STATE_SEMANTICS §16.1).
        write_f32(buf, region.stroke_slop());
        let polygon = region.polygon();
        write_i32(buf, polygon.len() as i32);
        for v in polygon.iter() {
            write_f32(buf, v);
        }
        write_str(buf, region.from_id().as_bytes());
        write_str(buf, region.to_id().as_bytes());
    }
    let children = svg.children();
    write_i32(buf, children.len() as i32);
    for child in children.iter() {
        write_svg_element(buf, child);
    }
}

pub fn write_canvas_command_list(buf: &mut Vec<u8>, list: lp::CanvasCommandListView<'_>) {
    use lp::canvas_command::OpOneof;
    let cmds = list.commands();
    write_i32(buf, cmds.len() as i32);
    for cmd in cmds.iter() {
        match cmd.op() {
            OpOneof::StrokeStyle(ss) => {
                write_byte(buf, 1);
                write_str(buf, ss.color().as_bytes());
                write_f32(buf, ss.width());
            }
            OpOneof::FillStyle(fs) => {
                write_byte(buf, 2);
                write_str(buf, fs.color().as_bytes());
            }
            OpOneof::BeginPath(_) => write_byte(buf, 3),
            OpOneof::MoveTo(pt) => {
                write_byte(buf, 4);
                write_f32(buf, pt.x());
                write_f32(buf, pt.y());
            }
            OpOneof::LineTo(pt) => {
                write_byte(buf, 5);
                write_f32(buf, pt.x());
                write_f32(buf, pt.y());
            }
            OpOneof::DrawRect(r) => {
                write_byte(buf, 6);
                write_f32(buf, r.x());
                write_f32(buf, r.y());
                write_f32(buf, r.w());
                write_f32(buf, r.h());
            }
            OpOneof::CubicTo(c) => {
                write_byte(buf, 7);
                write_f32(buf, c.cp1x());
                write_f32(buf, c.cp1y());
                write_f32(buf, c.cp2x());
                write_f32(buf, c.cp2y());
                write_f32(buf, c.x());
                write_f32(buf, c.y());
            }
            OpOneof::Stroke(_) => write_byte(buf, 8),
            OpOneof::Fill(_) => write_byte(buf, 9),
            _ => write_byte(buf, 0),
        }
    }
}

pub fn write_navigation_payload(buf: &mut Vec<u8>, payload: lp::NavigationPayloadView<'_>) {
    let cmds = payload.commands();
    write_i32(buf, cmds.len() as i32);
    for cmd in cmds.iter() {
        write_str(buf, cmd.r#type().as_bytes());
        write_str(buf, cmd.path().as_bytes());
        let params = cmd.params();
        write_i32(buf, params.len() as i32);
        for (k, v) in params.iter() {
            write_str(buf, k.as_bytes());
            write_str(buf, v.as_bytes());
        }
        write_i32(buf, i32::from(cmd.transition()));
        write_bytes(buf, cmd.layout_bytes());
    }
}

pub fn write_state_delta(buf: &mut Vec<u8>, delta: lp::StateDeltaView<'_>) {
    write_str(buf, delta.base_version().as_bytes());
    write_str(buf, delta.target_version().as_bytes());
    let ops = delta.operations();
    write_i32(buf, ops.len() as i32);
    for op in ops.iter() {
        write_i32(buf, i32::from(op.op()));
        write_str(buf, op.path().as_bytes());
        write_nullable_str(buf, op.has_state_path(), op.state_path().as_bytes());
        write_nullable_str(buf, op.has_session_path(), op.session_path().as_bytes());
        write_nullable_str(buf, op.has_storage_path(), op.storage_path().as_bytes());
        write_nullable_str(buf, op.has_entity_id(), op.entity_id().as_bytes());
        write_nullable_str(buf, op.has_set_id(), op.set_id().as_bytes());
        write_str(buf, op.from_path().as_bytes());
        let has_v = op.has_value();
        write_bool(buf, has_v);
        if has_v {
            write_literal_value(buf, op.value());
        }
        write_bytes(buf, op.raw_value_json());
    }
}

pub fn write_plugin_call(buf: &mut Vec<u8>, call: lp::PluginCallView<'_>) {
    use lp::plugin_call::RequestOneof;
    write_str(buf, call.callback_id().as_bytes());
    match call.request() {
        RequestOneof::RouterPush(rp) => {
            write_byte(buf, 2);
            write_str(buf, rp.path().as_bytes());
            write_i32(buf, i32::from(rp.transition()));
        }
        RequestOneof::RouterPop(_) => write_byte(buf, 3),
        RequestOneof::RouterReload(_) => write_byte(buf, 4),
        RequestOneof::SystemRefresh(_) => write_byte(buf, 5),
        RequestOneof::OpenUrl(ou) => {
            write_byte(buf, 6);
            write_str(buf, ou.url().as_bytes());
        }
        RequestOneof::Camera(cam) => {
            write_byte(buf, 7);
            write_camera_params(buf, cam);
        }
        RequestOneof::Location(_) => write_byte(buf, 8),
        RequestOneof::BiometricAuth(bio) => {
            write_byte(buf, 9);
            write_str(buf, bio.reason().as_bytes());
        }
        RequestOneof::TimerSet(ts) => {
            write_byte(buf, 10);
            write_i64(buf, ts.delay_ms());
        }
        RequestOneof::TimerClear(tc) => {
            write_byte(buf, 11);
            write_str(buf, tc.timer_id().as_bytes());
        }
        RequestOneof::HttpFetch(hf) => {
            write_byte(buf, 12);
            write_str(buf, hf.url().as_bytes());
            write_str(buf, hf.method().as_bytes());
            let headers = hf.headers();
            write_i32(buf, headers.len() as i32);
            for (k, v) in headers.iter() {
                write_str(buf, k.as_bytes());
                write_str(buf, v.as_bytes());
            }
            write_str(buf, hf.body().as_bytes());
            write_i32(buf, hf.timeout_ms() as i32);
            write_i32(buf, hf.max_bytes() as i32);
            write_str(buf, hf.request_id().as_bytes());
            write_str(buf, hf.cache_mode().as_bytes());
            let secret_headers = hf.secret_headers();
            write_i32(buf, secret_headers.len() as i32);
            for sh in secret_headers.iter() {
                write_str(buf, sh.header_name().as_bytes());
                write_str(buf, sh.secret_key().as_bytes());
                write_str(buf, sh.prefix().as_bytes());
            }
            write_str(buf, hf.response_type().as_bytes());
            write_str(buf, hf.body_blob_id().as_bytes());
            let parts = hf.body_multipart();
            write_i32(buf, parts.len() as i32);
            for part in parts.iter() {
                write_str(buf, part.name().as_bytes());
                write_str(buf, part.value().as_bytes());
                write_str(buf, part.blob_id().as_bytes());
                write_str(buf, part.filename().as_bytes());
            }
            let subs = hf.body_blob_substitutions();
            write_i32(buf, subs.len() as i32);
            for sub in subs.iter() {
                write_str(buf, sub.placeholder().as_bytes());
                write_str(buf, sub.blob_id().as_bytes());
                write_str(buf, sub.encoding().as_bytes());
            }
        }
        RequestOneof::Clipboard(clip) => {
            write_byte(buf, 13);
            write_clipboard_params(buf, clip);
        }
        RequestOneof::Dialog(dlg) => {
            write_byte(buf, 14);
            write_dialog_params(buf, dlg);
        }
        RequestOneof::Haptic(hap) => {
            write_byte(buf, 15);
            write_haptic_params(buf, hap);
        }
        RequestOneof::Share(sh) => {
            write_byte(buf, 16);
            write_share_params(buf, sh);
        }
        RequestOneof::Focus(foc) => {
            write_byte(buf, 17);
            write_focus_node_params(buf, foc);
        }
        RequestOneof::FilePicker(fp) => {
            write_byte(buf, 18);
            let mimes = fp.mime_types();
            write_i32(buf, mimes.len() as i32);
            for m in mimes.iter() {
                write_str(buf, m.as_bytes());
            }
            write_bool(buf, fp.multiple());
            write_bool(buf, fp.return_handles());
        }
        RequestOneof::NodeMethod(nm) => {
            write_byte(buf, 19);
            write_str(buf, nm.target_node_id().as_bytes());
            write_i32(buf, i32::from(nm.method()));
            let has_siv = nm.has_scroll_into_view();
            write_bool(buf, has_siv);
            if has_siv {
                write_scroll_into_view_params(buf, nm.scroll_into_view());
            }
        }
        RequestOneof::SetLocale(sl) => {
            write_byte(buf, 20);
            write_set_locale_params(buf, sl);
        }
        RequestOneof::SseSubscribe(sub) => {
            write_byte(buf, 21);
            write_str(buf, sub.subscription_id().as_bytes());
            let channels = sub.channels();
            write_i32(buf, channels.len() as i32);
            for ch in channels.iter() {
                write_str(buf, ch.as_bytes());
            }
            write_str(buf, sub.endpoint().as_bytes());
            write_byte(buf, u8::from(sub.no_reconnect()));
        }
        RequestOneof::SseUnsubscribe(unsub) => {
            write_byte(buf, 22);
            write_str(buf, unsub.subscription_id().as_bytes());
        }
        RequestOneof::HostInvoke(hi) => {
            write_byte(buf, 23);
            write_str(buf, hi.function_id().as_bytes());
            write_str(buf, hi.args_json().as_bytes());
        }
        RequestOneof::HttpAbort(ha) => {
            write_byte(buf, 24);
            write_str(buf, ha.request_id().as_bytes());
        }
        RequestOneof::RouterReplace(rr) => {
            write_byte(buf, 25);
            write_str(buf, rr.path().as_bytes());
            write_i32(buf, i32::from(rr.transition()));
        }
        RequestOneof::RouterUpdateLocation(ul) => {
            write_byte(buf, 26);
            write_str(buf, ul.search().as_bytes());
            write_str(buf, ul.hash().as_bytes());
            write_str(buf, ul.state_json().as_bytes());
            write_bool(buf, ul.update_title());
            write_str(buf, ul.title().as_bytes());
            write_bool(buf, ul.replace());
        }
        RequestOneof::RouterLocationSubscribe(ls) => {
            write_byte(buf, 27);
            write_str(buf, ls.subscription_id().as_bytes());
        }
        RequestOneof::RouterLocationUnsubscribe(lu) => {
            write_byte(buf, 28);
            write_str(buf, lu.subscription_id().as_bytes());
        }
        RequestOneof::SecureStorageSet(ss) => {
            write_byte(buf, 29);
            write_str(buf, ss.key().as_bytes());
            write_str(buf, ss.value().as_bytes());
            let hosts = ss.allowed_hosts();
            write_i32(buf, hosts.len() as i32);
            for h in hosts.iter() {
                write_str(buf, h.as_bytes());
            }
        }
        RequestOneof::SecureStorageHas(sh) => {
            write_byte(buf, 30);
            write_str(buf, sh.key().as_bytes());
        }
        RequestOneof::SecureStorageRemove(sr) => {
            write_byte(buf, 31);
            write_str(buf, sr.key().as_bytes());
        }
        RequestOneof::BlobStat(bs) => {
            write_byte(buf, 32);
            write_str(buf, bs.blob_id().as_bytes());
        }
        RequestOneof::BlobRelease(br) => {
            write_byte(buf, 33);
            write_str(buf, br.blob_id().as_bytes());
        }
        RequestOneof::BlobUrl(bu) => {
            write_byte(buf, 34);
            write_str(buf, bu.blob_id().as_bytes());
        }
        RequestOneof::HostEventsSubscribe(_) => write_byte(buf, 35),
        _ => write_byte(buf, 0),
    }
}

pub fn write_script_execution_response(
    buf: &mut Vec<u8>,
    resp: lp::ScriptExecutionResponseView<'_>,
) {
    write_str(buf, resp.result().as_bytes());
    write_str(buf, resp.error().as_bytes());
    let calls = resp.plugin_calls();
    write_i32(buf, calls.len() as i32);
    for call in calls.iter() {
        write_plugin_call(buf, call);
    }
}

struct CursorReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> CursorReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn read_i32(&mut self) -> Option<i32> {
        let slice = self.bytes.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        let mut arr = [0u8; 4];
        arr.copy_from_slice(slice);
        Some(i32::from_le_bytes(arr))
    }

    fn read_f64(&mut self) -> Option<f64> {
        let slice = self.bytes.get(self.pos..self.pos + 8)?;
        self.pos += 8;
        let mut arr = [0u8; 8];
        arr.copy_from_slice(slice);
        Some(f64::from_le_bytes(arr))
    }

    fn read_str(&mut self) -> Option<&'a str> {
        let len = self.read_i32()?;
        if len <= 0 {
            return Some("");
        }
        let len = len as usize;
        let slice = self.bytes.get(self.pos..self.pos + len)?;
        self.pos += len;
        std::str::from_utf8(slice).ok()
    }
}

pub fn encode_plugin_result_from_cursor(cursor_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut r = CursorReader::new(cursor_bytes);
    let callback_id = r.read_str()?;
    let payload_tag = r.read_u8()?;
    let mut res = lp::PluginResult::new();
    res.set_callback_id(callback_id);
    match payload_tag {
        2 => {
            let msg = r.read_str()?;
            res.set_error(msg);
        }
        3 => {
            let status_num = r.read_i32()?;
            let _detail = r.read_str()?;
            let mut ack = lp::PluginAck::new();
            ack.set_status(
                lp::plugin_ack::Status::try_from(status_num)
                    .unwrap_or(lp::plugin_ack::Status::PluginAckStatusSuccess),
            );
            res.set_ack(ack);
        }
        4 => {
            let status = r.read_i32()?;
            let body = r.read_str()?;
            let mut http = lp::HttpFetchResponse::new();
            http.set_status(status);
            http.set_body(body);
            let mut headers_exceeded = false;
            if r.bytes.len().saturating_sub(r.pos) >= 4 {
                let count = r.read_i32()?.max(0) as usize;
                if count > crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADERS {
                    headers_exceeded = true;
                } else {
                    let mut total_bytes: usize = 0;
                    for _ in 0..count {
                        let k = r.read_str()?;
                        let v = r.read_str()?;
                        total_bytes = total_bytes.saturating_add(k.len()).saturating_add(v.len());
                        if total_bytes > crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES {
                            headers_exceeded = true;
                            break;
                        }
                        http.headers_mut().insert(k, v);
                    }
                }
            }
            if headers_exceeded {
                res.set_error(format!(
                    "Response headers exceed maximum limit ({} headers / {} bytes)",
                    crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADERS,
                    crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES,
                ));
            } else {
                res.set_http(http);
            }
        }
        5 => {
            let text = r.read_str()?;
            let mut clip = lp::ClipboardText::new();
            clip.set_text(text);
            res.set_clipboard_text(clip);
        }
        6 => {
            let uri = r.read_str()?;
            let mut media = lp::CapturedMedia::new();
            media.set_uri(uri);
            res.set_media(media);
        }
        7 => {
            let lat = r.read_f64()?;
            let lng = r.read_f64()?;
            let acc = r.read_f64()?;
            let mut pos = lp::GeoPosition::new();
            pos.set_latitude(lat);
            pos.set_longitude(lng);
            pos.set_accuracy(acc);
            res.set_position(pos);
        }
        8 => {
            let status = r.read_str()?;
            let method = r.read_str()?;
            let mut bio = lp::BiometricOutcome::new();
            bio.set_status(status);
            bio.set_method(method);
            res.set_biometric(bio);
        }
        9 => {
            let count = r.read_i32()?.max(0) as usize;
            let mut picked = lp::PickedFiles::new();
            for _ in 0..count {
                let uri = r.read_str()?;
                let name = r.read_str()?;
                let mut f = lp::PickedFile::new();
                f.set_uri(uri);
                f.set_name(name);
                picked.files_mut().push(f);
            }
            res.set_files(picked);
        }
        10 => {
            res.set_timer_fired(lp::TimerFired::new());
        }
        11 => {
            let result_json = r.read_str()?;
            let handled = r.read_u8()? != 0;
            let mut hi = lp::HostInvokeResponse::new();
            hi.set_result_json(result_json);
            hi.set_handled(handled);
            res.set_host_invoke(hi);
        }
        _ => {}
    }
    res.serialize().ok()
}
