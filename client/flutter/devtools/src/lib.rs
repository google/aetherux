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

//! Test-only Aether style linker and protobuf fixture builder callable from
//! Flutter/Dart unit and widget tests (`client/flutter/devtools`, the Flutter
//! twin of `client/ios/devtools` and `client/android/devtools`).
//!
//! Intentionally avoids linking `aether_client_core_c_abi` so test processes do
//! not duplicate Rust `static` globals across two shared libraries; instead,
//! every helper returns serialized protobuf bytes that Dart loads into the
//! single `libaether_client_core_flutter` instance.

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use aether_styles::{native_wire_bytes, overlay, RuleIndex, ScreenBytes, TableBuilder};
use expr_rust_proto::expr::{Call, Ident, Select};
use expr_rust_proto::{Constant, Expr as ProtoExpr};
use layout_rust_proto as lp;
use protobuf::Serialize as _;
use serde_json::Value;

struct DevLinkerState {
    rules: RuleIndex,
    table: Option<lp::StyleTable>,
    next_class_id: u64,
}

impl DevLinkerState {
    fn new() -> Self {
        Self { rules: RuleIndex::new(), table: None, next_class_id: 0 }
    }

    fn register_state_class(&mut self, cls: lp::StyleClass) -> String {
        let mut cls = cls;
        self.next_class_id += 1;
        let name = format!("dev_state_cls_{}", self.next_class_id);
        cls.set_class_name(name.as_str());
        let mut sheet = lp::StyleSheet::new();
        sheet.classes_mut().push(cls);
        self.rules.add_sheet(sheet.as_view(), "devtools");
        name
    }

    fn link(&mut self, screen: &[u8]) -> Option<Vec<u8>> {
        let mut parsed = ScreenBytes::parse(screen)?;
        let mut builder = match &self.table {
            Some(app) => TableBuilder::extending(app),
            None => TableBuilder::new(),
        };
        let _ = parsed.link(&self.rules, &mut builder);
        let built = builder.finish();
        let table = match self.table.take() {
            Some(app) => overlay(&app, &built).unwrap_or(app),
            None => built,
        };
        let hash = table.styles_hash().to_str().unwrap_or_default().to_string();
        self.table = Some(table);
        Some(native_wire_bytes(&parsed.finish(&hash)))
    }

    fn table_bytes(&self) -> Vec<u8> {
        self.table.as_ref().and_then(|t| t.serialize().ok()).map(|b| b.to_vec()).unwrap_or_default()
    }
}

static LINKER: Mutex<Option<DevLinkerState>> = Mutex::new(None);

thread_local! {
    static DEV_OVERFLOW_BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

unsafe fn write_bytes_result(bytes: Vec<u8>, out_buf: *mut u8, buf_cap: usize) -> usize {
    let len = bytes.len();
    if len == 0 {
        DEV_OVERFLOW_BYTES.with(|cell| cell.borrow_mut().clear());
        return 0;
    }
    if !out_buf.is_null() && buf_cap >= len {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
        DEV_OVERFLOW_BYTES.with(|cell| cell.borrow_mut().clear());
    } else {
        DEV_OVERFLOW_BYTES.with(|cell| *cell.borrow_mut() = bytes);
    }
    len
}

unsafe fn write_optional_bytes_result(
    opt: Option<Vec<u8>>,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    match opt {
        None => {
            DEV_OVERFLOW_BYTES.with(|cell| cell.borrow_mut().clear());
            -1
        }
        Some(bytes) => {
            let n = write_bytes_result(bytes, out_buf, buf_cap);
            isize::try_from(n).unwrap_or(isize::MAX)
        }
    }
}

/// Drains thread-local overflow bytes parked by the preceding `c_aether_dev_*`
/// call when its output exceeded `buf_cap`.
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_read_result_bytes(out_buf: *mut u8, buf_cap: usize) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        DEV_OVERFLOW_BYTES.with(|cell| {
            let mut parked = cell.borrow_mut();
            let n = parked.len().min(buf_cap);
            if !out_buf.is_null() && n > 0 {
                std::ptr::copy_nonoverlapping(parked.as_ptr(), out_buf, n);
            }
            parked.clear();
            n
        })
    }))
    .unwrap_or(0)
}

/// Links serialized `UIScreen` bytes into the process-wide `InlineLinker` and
/// returns the linked `UIScreen` bytes (`-1` if invalid).
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_link_screen(
    screen_ptr: *const u8,
    screen_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = slice_from_raw(screen_ptr, screen_len);
        let linked = {
            let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
            guard.get_or_insert_with(DevLinkerState::new).link(raw)
        };
        write_optional_bytes_result(linked, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

/// Serialized `StyleTable` accumulated across all `InlineLinker` calls so far.
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_style_table_bytes(out_buf: *mut u8, buf_cap: usize) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let bytes = LINKER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(DevLinkerState::table_bytes)
            .unwrap_or_default();
        write_bytes_result(bytes, out_buf, buf_cap)
    }))
    .unwrap_or(0)
}

fn parse_node_type(val: &Value) -> lp::NodeType {
    if let Some(n) = val.as_i64() {
        return lp::NodeType::from(n as i32);
    }
    let upper = val.as_str().unwrap_or("BOX").trim().to_ascii_uppercase();
    let stripped = upper.strip_prefix("NODE_TYPE_").unwrap_or(upper.as_str());
    match stripped {
        "BOX" => lp::NodeType::Box,
        "STACK" => lp::NodeType::Stack,
        "TEXT" => lp::NodeType::Text,
        "BUTTON" => lp::NodeType::Button,
        "IMAGE" => lp::NodeType::Image,
        "INPUT" => lp::NodeType::Input,
        "SCROLL_VIEW" | "SCROLLVIEW" => lp::NodeType::ScrollView,
        "EACH" => lp::NodeType::Each,
        "SCREEN" => lp::NodeType::Screen,
        "ROUTER" => lp::NodeType::Router,
        "ROUTE" => lp::NodeType::Route,
        "DIALOG" => lp::NodeType::Dialog,
        "DRAWER" => lp::NodeType::Drawer,
        "CUSTOM" => lp::NodeType::Custom,
        "SUB_LAYOUT_REF" => lp::NodeType::SubLayoutRef,
        "LAZY_VIEW" => lp::NodeType::LazyView,
        "SUSPENSE" => lp::NodeType::Suspense,
        "ERROR_BOUNDARY" => lp::NodeType::ErrorBoundary,
        "FALLBACK" => lp::NodeType::Fallback,
        "VIDEO" => lp::NodeType::Video,
        "SVG" => lp::NodeType::Svg,
        "HTML" => lp::NodeType::Html,
        "NATIVE_VIEW" | "NATIVEVIEW" => lp::NodeType::NativeView,
        "CHECKBOX" => lp::NodeType::Checkbox,
        "RADIO_BUTTON" | "RADIOBUTTON" => lp::NodeType::RadioButton,
        "SLIDER" => lp::NodeType::Slider,
        "SWITCH" => lp::NodeType::Switch,
        "PICKER" | "SELECT" => lp::NodeType::Picker,
        "DATE_PICKER" => lp::NodeType::DatePicker,
        "PROGRESS" => lp::NodeType::Progress,
        "CAMERA_VIEW" => lp::NodeType::CameraView,
        "CANVAS" => lp::NodeType::Canvas,
        "AUDIO" => lp::NodeType::Audio,
        "ICON" => lp::NodeType::Icon,
        "SEGMENTED_CONTROL" => lp::NodeType::SegmentedControl,
        "APP_BAR" => lp::NodeType::AppBar,
        "DIALOG_ACTIONS" => lp::NodeType::DialogActions,
        _ => lp::NodeType::Box,
    }
}

fn build_expr_from_json(spec: &Value) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    if let Some(ident_name) = spec.get("ident").and_then(Value::as_str) {
        let mut id = Ident::new();
        id.set_name(ident_name);
        e.set_ident_expr(id);
        return e;
    }
    if let Some(c) = spec.get("const") {
        let mut cst = Constant::new();
        match c {
            Value::Null => cst.set_null_value(0.into()),
            Value::Bool(b) => cst.set_bool_value(*b),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    cst.set_int64_value(i);
                } else if let Some(f) = n.as_f64() {
                    cst.set_double_value(f);
                }
            }
            Value::String(s) => cst.set_string_value(s.as_str()),
            _ => {}
        }
        e.set_const_expr(cst);
        return e;
    }
    if let Some(sel_obj) = spec.get("select").and_then(Value::as_object) {
        let mut sel = Select::new();
        if let Some(op) = sel_obj.get("operand") {
            sel.set_operand(build_expr_from_json(op));
        }
        if let Some(field) = sel_obj.get("field").and_then(Value::as_str) {
            sel.set_field(field);
        }
        if let Some(test_only) = sel_obj.get("test_only").and_then(Value::as_bool) {
            sel.set_test_only(test_only);
        }
        e.set_select_expr(sel);
        return e;
    }
    if let Some(call_obj) = spec.get("call").and_then(Value::as_object) {
        let mut c = Call::new();
        if let Some(fn_name) = call_obj.get("function").and_then(Value::as_str) {
            c.set_function(fn_name);
        }
        if let Some(target) = call_obj.get("target") {
            c.set_target(build_expr_from_json(target));
        }
        if let Some(args) = call_obj.get("args").and_then(Value::as_array) {
            for a in args {
                c.args_mut().push(build_expr_from_json(a));
            }
        }
        e.set_call_expr(c);
        return e;
    }
    e
}

/// `UIScreen.agent_tools` fixture entry: `name`, `wire_name`, `title`,
/// `description`, `parameters`, `on_execute` (an action spec), `result_expr`,
/// `availability_guard`, the hints, `exposed_to`, `source_form_node_id`,
/// `auto_submit`.
fn build_agent_tool_from_json(spec: &Value) -> lp::AgentToolDeclaration {
    let mut t = lp::AgentToolDeclaration::new();
    let s = |k: &str| spec.get(k).and_then(Value::as_str);
    let b = |k: &str| spec.get(k).and_then(Value::as_bool).unwrap_or(false);
    if let Some(v) = s("name") {
        t.set_name(v);
    }
    if let Some(v) = s("wire_name") {
        t.set_wire_name(v);
    }
    if let Some(v) = s("title") {
        t.set_title(v);
    }
    if let Some(v) = s("description") {
        t.set_description(v);
    }
    if let Some(ps) = spec.get("parameters").and_then(Value::as_array) {
        for p in ps {
            t.parameters_mut().push(build_agent_tool_param_from_json(p));
        }
    }
    if let Some(a) = spec.get("on_execute") {
        t.set_on_execute(build_action_from_json(a));
    }
    if let Some(e) = spec.get("result_expr") {
        t.set_result_expr(build_expr_from_json(e));
    }
    if let Some(e) = spec.get("availability_guard") {
        t.set_availability_guard(build_expr_from_json(e));
    }
    t.set_read_only_hint(b("read_only_hint"));
    t.set_consequential_hint(b("consequential_hint"));
    t.set_untrusted_content_hint(b("untrusted_content_hint"));
    if let Some(os) = spec.get("exposed_to").and_then(Value::as_array) {
        for o in os.iter().filter_map(Value::as_str) {
            t.exposed_to_mut().push(o);
        }
    }
    if let Some(v) = s("source_form_node_id") {
        t.set_source_form_node_id(v);
    }
    t.set_auto_submit(b("auto_submit"));
    t
}

fn build_agent_tool_param_from_json(spec: &Value) -> lp::AgentToolParam {
    let mut p = lp::AgentToolParam::new();
    let s = |k: &str| spec.get(k).and_then(Value::as_str);
    if let Some(v) = s("name") {
        p.set_name(v);
    }
    if let Some(v) = s("wire_name") {
        p.set_wire_name(v);
    }
    if let Some(v) = s("description") {
        p.set_description(v);
    }
    p.set_type(match s("type").unwrap_or("string") {
        "number" => lp::AgentToolParamType::Number,
        "integer" => lp::AgentToolParamType::Integer,
        "boolean" => lp::AgentToolParamType::Boolean,
        "string_array" => lp::AgentToolParamType::StringArray,
        "object" => lp::AgentToolParamType::Object,
        _ => lp::AgentToolParamType::String,
    });
    p.set_required(spec.get("required").and_then(Value::as_bool).unwrap_or(false));
    if let Some(vs) = spec.get("enum_values").and_then(Value::as_array) {
        for v in vs.iter().filter_map(Value::as_str) {
            p.enum_values_mut().push(v);
        }
    }
    if let Some(v) = s("bound_node_id") {
        p.set_bound_node_id(v);
    }
    if let Some(v) = s("bound_state_key") {
        p.set_bound_state_key(v);
    }
    if let Some(qs) = spec.get("properties").and_then(Value::as_array) {
        for q in qs {
            p.properties_mut().push(build_agent_tool_param_from_json(q));
        }
    }
    p
}

fn build_command_from_json(spec: &Value) -> lp::Command {
    let mut cmd = lp::Command::new();
    if let Some(once) = spec.get("once").and_then(Value::as_bool) {
        cmd.set_once(once);
    }
    if let Some(once_key) = spec.get("once_key") {
        cmd.set_once_key(build_expr_from_json(once_key));
    }
    let kind_owned = if let Some(k) = spec.get("kind").and_then(Value::as_str) {
        k.trim().to_ascii_lowercase()
    } else if let Some(t) = spec.get("type").and_then(Value::as_str) {
        let up = t.trim().to_ascii_uppercase();
        up.strip_prefix("COMMAND_TYPE_").unwrap_or(up.as_str()).to_ascii_lowercase()
    } else {
        String::new()
    };
    match kind_owned.as_str() {
        "set_state" => {
            cmd.set_type(lp::CommandType::SetState);
            let sub = spec.get("set_state_params").unwrap_or(spec);
            let mut p = lp::SetStateParams::new();
            if let Some(k) = sub.get("key").and_then(Value::as_str) {
                p.set_key(k);
            }
            if let Some(v) = sub.get("value") {
                p.set_value(aether_literal_json::json_to_literal_value(v));
            }
            if let Some(ve) = sub.get("value_expr") {
                p.set_value_expr(build_expr_from_json(ve));
            }
            if let Some(ke) = sub.get("key_expr") {
                p.set_key_expr(build_expr_from_json(ke));
            }
            cmd.set_set_state_params(p);
        }
        "toggle_state" => {
            cmd.set_type(lp::CommandType::ToggleState);
            let mut p = lp::ToggleStateParams::new();
            if let Some(k) = spec.get("key").and_then(Value::as_str) {
                p.set_key(k);
            }
            cmd.set_toggle_state_params(p);
        }
        "navigate" => {
            cmd.set_type(lp::CommandType::Navigate);
            let mut p = lp::NavigateParams::new();
            if let Some(sid) = spec.get("screen_id").and_then(Value::as_str) {
                p.set_screen_id(sid);
            }
            if let Some(rep) = spec.get("replace").and_then(Value::as_bool) {
                p.set_replace(rep);
            }
            cmd.set_navigate_params(p);
        }
        "delayed" => {
            cmd.set_type(lp::CommandType::Delayed);
            let mut p = lp::DelayedCommandParams::new();
            if let Some(ms) = spec.get("delay_ms").and_then(Value::as_i64) {
                p.set_delay_ms(ms as i32);
            }
            if let Some(inner) = spec.get("command") {
                p.set_command(build_command_from_json(inner));
            }
            cmd.set_delayed_command_params(p);
        }
        "batch" => {
            cmd.set_type(lp::CommandType::Batch);
            let mut p = lp::BatchParams::new();
            if let Some(arr) = spec.get("commands").and_then(Value::as_array) {
                for item in arr {
                    p.commands_mut().push(build_command_from_json(item));
                }
            }
            cmd.set_batch_params(p);
        }
        "conditional" => {
            cmd.set_type(lp::CommandType::Conditional);
            let mut p = lp::ConditionalParams::new();
            if let Some(cond) = spec.get("condition") {
                p.set_condition(build_expr_from_json(cond));
            }
            if let Some(arr) = spec.get("then").and_then(Value::as_array) {
                for item in arr {
                    p.then_commands_mut().push(build_command_from_json(item));
                }
            }
            if let Some(arr) = spec.get("else").and_then(Value::as_array) {
                for item in arr {
                    p.else_commands_mut().push(build_command_from_json(item));
                }
            }
            cmd.set_conditional_params(p);
        }
        "dialog" => {
            cmd.set_type(lp::CommandType::Dialog);
            let mut p = lp::DialogParams::new();
            if let Some(tid) = spec.get("target_node_id").and_then(Value::as_str) {
                p.set_target_node_id(tid);
            }
            if let Some(open) = spec.get("open").and_then(Value::as_bool) {
                p.set_open(open);
            }
            if let Some(modal) = spec.get("modal").and_then(Value::as_bool) {
                p.set_modal(modal);
            }
            if let Some(title) = spec.get("title").and_then(Value::as_str) {
                p.set_title(title);
            }
            if let Some(msg) = spec.get("message").and_then(Value::as_str) {
                p.set_message(msg);
            }
            if let Some(sk) = spec.get("target_state_key").and_then(Value::as_str) {
                p.set_target_state_key(sk);
            }
            if let Some(arr) = spec.get("on_confirm").and_then(Value::as_array) {
                for item in arr {
                    p.on_confirm_mut().push(build_command_from_json(item));
                }
            }
            if let Some(arr) = spec.get("on_cancel").and_then(Value::as_array) {
                for item in arr {
                    p.on_cancel_mut().push(build_command_from_json(item));
                }
            }
            cmd.set_dialog_params(p);
        }
        "invalidate_resources" => {
            cmd.set_type(lp::CommandType::InvalidateResources);
            let mut p = lp::InvalidateResourcesParams::new();
            if let Some(pat) = spec.get("tag_pattern").and_then(Value::as_str) {
                p.set_tag_pattern(pat);
            }
            cmd.set_invalidate_resources_params(p);
        }
        "server_action" => {
            cmd.set_type(lp::CommandType::ServerAction);
            let mut p = lp::ServerActionParams::new();
            if let Some(u) = spec.get("url").and_then(Value::as_str) {
                p.set_url(u);
            }
            if let Some(tsk) = spec.get("target_state_key").and_then(Value::as_str) {
                p.set_target_state_key(tsk);
            }
            if let Some(esk) = spec.get("error_state_key").and_then(Value::as_str) {
                p.set_error_state_key(esk);
            }
            if let Some(tb) = spec.get("target_binding").and_then(Value::as_str) {
                p.set_target_binding(tb);
            }
            if let Some(rb) = spec.get("response_binding").and_then(Value::as_str) {
                p.set_response_binding(rb);
            }
            if let Some(hes) = spec.get("http_errors_succeed").and_then(Value::as_bool) {
                p.set_http_errors_succeed(hes);
            }
            if let Some(rat) = spec.get("response_as_text").and_then(Value::as_bool) {
                p.set_response_as_text(rat);
            }
            if let Some(rm) = spec.get("response_mode").and_then(Value::as_i64) {
                p.set_response_mode(lp::ActionResponseMode::from(rm as i32));
            }
            if let Some(m) = spec.get("method").and_then(Value::as_i64) {
                p.set_method(lp::HttpMethod::from(m as i32));
            }
            if let Some(params_obj) = spec.get("params").and_then(Value::as_object) {
                for (k, v) in params_obj {
                    p.params_mut()
                        .insert(k.as_str(), aether_literal_json::json_to_literal_value(v));
                }
            }
            if let Some(arr) = spec.get("on_success").and_then(Value::as_array) {
                for item in arr {
                    p.on_success_mut().push(build_command_from_json(item));
                }
            }
            if let Some(arr) = spec.get("on_error").and_then(Value::as_array) {
                for item in arr {
                    p.on_error_mut().push(build_command_from_json(item));
                }
            }
            cmd.set_server_action_params(p);
        }
        "fetch_resource" => {
            cmd.set_type(lp::CommandType::FetchResource);
            let mut p = lp::FetchResourceParams::new();
            if let Some(rid) = spec.get("resource_id").and_then(Value::as_str) {
                p.set_resource_id(rid);
            }
            if let Some(u) = spec.get("url").and_then(Value::as_str) {
                p.set_url(u);
            }
            if let Some(fr) = spec.get("force_refetch").and_then(Value::as_bool) {
                p.set_force_refetch(fr);
            }
            if let Some(tb) = spec.get("target_binding").and_then(Value::as_str) {
                p.set_target_binding(tb);
            }
            if let Some(esk) = spec.get("error_state_key").and_then(Value::as_str) {
                p.set_error_state_key(esk);
            }
            if let Some(arr) = spec.get("on_success").and_then(Value::as_array) {
                for item in arr {
                    p.on_success_mut().push(build_command_from_json(item));
                }
            }
            if let Some(arr) = spec.get("on_error").and_then(Value::as_array) {
                for item in arr {
                    p.on_error_mut().push(build_command_from_json(item));
                }
            }
            cmd.set_fetch_resource_params(p);
        }
        "focus_node" => {
            cmd.set_type(lp::CommandType::FocusNode);
            let mut p = lp::FocusNodeParams::new();
            if let Some(tid) = spec.get("target_node_id").and_then(Value::as_str) {
                p.set_target_node_id(tid);
            }
            cmd.set_focus_node_params(p);
        }
        "scroll_node" => {
            cmd.set_type(lp::CommandType::ScrollNode);
            let sub = spec.get("scroll_node_params").unwrap_or(spec);
            let mut p = lp::ScrollNodeParams::new();
            if let Some(tid) = sub.get("target_node_id").and_then(Value::as_str) {
                p.set_target_node_id(tid);
            }
            if let Some(x) = sub.get("x").and_then(Value::as_f64) {
                p.set_x(x as f32);
            }
            if let Some(y) = sub.get("y").and_then(Value::as_f64) {
                p.set_y(y as f32);
            }
            if let Some(dx) = sub.get("delta_x").and_then(Value::as_f64) {
                p.set_delta_x(dx as f32);
            }
            if let Some(dy) = sub.get("delta_y").and_then(Value::as_f64) {
                p.set_delta_y(dy as f32);
            }
            if let Some(rel) = sub.get("relative").and_then(Value::as_bool) {
                p.set_relative(rel);
            }
            if let Some(anim) = sub.get("animated").and_then(Value::as_bool) {
                p.set_animated(anim);
            }
            if let Some(idx) = sub.get("item_index").and_then(Value::as_i64) {
                p.set_item_index(idx as i32);
            }
            if let Some(ie) = sub.get("item_index_expr") {
                p.set_item_index_expr(build_expr_from_json(ie));
            }
            if let Some(al) = sub.get("align").and_then(Value::as_str) {
                p.set_align(al);
            }
            if let Some(iv) = sub.get("auto_advance_interval_ms").and_then(Value::as_u64) {
                p.set_auto_advance_interval_ms(iv as u32);
            }
            if let Some(lp_b) = sub.get("auto_advance_loop").and_then(Value::as_bool) {
                p.set_auto_advance_loop(lp_b);
            }
            if let Some(coi) =
                sub.get("auto_advance_cancel_on_interaction").and_then(Value::as_bool)
            {
                p.set_auto_advance_cancel_on_interaction(coi);
            }
            if let Some(dms) = sub.get("duration_ms").and_then(Value::as_i64) {
                p.set_duration_ms(dms as i32);
            }
            cmd.set_scroll_node_params(p);
        }
        _ => {}
    }
    cmd
}

fn build_action_from_json(spec: &Value) -> lp::Action {
    let mut act = lp::Action::new();
    if let Some(t) = spec.get("trigger").and_then(Value::as_str) {
        act.set_trigger(t);
    }
    if let Some(sp) = spec.get("script_payload").and_then(Value::as_str) {
        act.set_script_payload(sp);
    }
    if let Some(arr) = spec.get("commands").and_then(Value::as_array) {
        for item in arr {
            act.commands_mut().push(build_command_from_json(item));
        }
    }
    if let Some(once) = spec.get("once").and_then(Value::as_bool) {
        act.set_once(once);
    }
    if let Some(ok) = spec.get("once_key") {
        act.set_once_key(build_expr_from_json(ok));
    }
    if let Some(db) = spec.get("debounce_ms").and_then(Value::as_u64) {
        act.set_debounce_ms(db as u32);
    }
    if let Some(th) = spec.get("throttle_ms").and_then(Value::as_u64) {
        act.set_throttle_ms(th as u32);
    }
    if let Some(vg) = spec.get("visibility_group").and_then(Value::as_str) {
        act.set_visibility_group(vg);
    }
    if let Some(dw) = spec.get("dwell_ms").and_then(Value::as_u64) {
        act.set_dwell_ms(dw as u32);
    }
    if let Some(ir) = spec.get("intersection_ratio").and_then(Value::as_f64) {
        act.set_intersection_ratio(ir as f32);
    }
    if let Some(ier) = spec.get("intersection_exit_ratio").and_then(Value::as_f64) {
        act.set_intersection_exit_ratio(ier as f32);
    }
    if let Some(id_val) = spec.get("intersection_direction") {
        if let Some(i) = id_val.as_i64() {
            act.set_intersection_direction(lp::IntersectionDirection::from(i as i32));
        } else if let Some(s) = id_val.as_str() {
            let up = s.trim().to_ascii_uppercase();
            let stripped = up.strip_prefix("INTERSECTION_DIRECTION_").unwrap_or(up.as_str());
            let d = match stripped {
                "INCREASE" | "ENTER" => lp::IntersectionDirection::Increase,
                "DECREASE" | "EXIT" => lp::IntersectionDirection::Decrease,
                _ => lp::IntersectionDirection::Unspecified,
            };
            act.set_intersection_direction(d);
        }
    }
    act
}

fn parse_binding_field(name: &str) -> lp::BindingField {
    match name.trim().to_ascii_uppercase().as_str() {
        "VALUE" | "TEXT_VALUE" => lp::BindingField::Value,
        "CHECKED" => lp::BindingField::Checked,
        "DISABLED" => lp::BindingField::Disabled,
        "HIDDEN" => lp::BindingField::Hidden,
        "URL" => lp::BindingField::Url,
        "CUSTOM_TYPE" => lp::BindingField::CustomType,
        "CONDITIONAL_RENDER" => lp::BindingField::ConditionalRender,
        "DIALOG_VISIBLE_KEY" => lp::BindingField::DialogVisibleKey,
        _ => lp::BindingField::Unspecified,
    }
}

fn build_svg_element_from_json(spec: &Value) -> lp::SvgElement {
    let mut el = lp::SvgElement::new();
    let kind = spec.get("type").and_then(Value::as_str).unwrap_or("SVG");
    let ty = match kind.to_ascii_uppercase().as_str() {
        "SVG" => lp::SvgElementType::Svg,
        "G" | "GROUP" => lp::SvgElementType::G,
        "RECT" => lp::SvgElementType::Rect,
        "CIRCLE" => lp::SvgElementType::Circle,
        "ELLIPSE" => lp::SvgElementType::Ellipse,
        "LINE" => lp::SvgElementType::Line,
        "POLYLINE" => lp::SvgElementType::Polyline,
        "POLYGON" => lp::SvgElementType::Polygon,
        "PATH" => lp::SvgElementType::Path,
        "TEXT" => lp::SvgElementType::Text,
        "DEFS" => lp::SvgElementType::Defs,
        "LINEAR_GRADIENT" | "LINEARGRADIENT" => lp::SvgElementType::LinearGradient,
        "RADIAL_GRADIENT" | "RADIALGRADIENT" => lp::SvgElementType::RadialGradient,
        "STOP" => lp::SvgElementType::Stop,
        "CLIP_PATH" | "CLIPPATH" => lp::SvgElementType::ClipPath,
        "ANIMATE" => lp::SvgElementType::Animate,
        "ANIMATE_TRANSFORM" | "ANIMATETRANSFORM" => lp::SvgElementType::AnimateTransform,
        _ => lp::SvgElementType::Svg,
    };
    el.set_type(ty);
    if let Some(id) = spec.get("id").and_then(Value::as_str) {
        el.set_id(id);
    }
    if let Some(vb) = spec.get("view_box").and_then(Value::as_str) {
        el.set_view_box(vb);
    }
    if let Some(par) = spec.get("preserve_aspect_ratio").and_then(Value::as_str) {
        el.set_preserve_aspect_ratio(par);
    }
    if let Some(regions) = spec.get("hit_regions").and_then(Value::as_array) {
        for r in regions {
            let mut hr = lp::SvgHitRegion::new();
            if let Some(id) = r.get("id").and_then(Value::as_str) {
                hr.set_id(id);
            }
            if let Some(kind) = r.get("kind").and_then(Value::as_str) {
                hr.set_kind(kind);
            }
            if let Some(label) = r.get("label").and_then(Value::as_str) {
                hr.set_label(label);
            }
            if let Some(x) = r.get("x").and_then(Value::as_f64) {
                hr.set_x(x as f32);
            }
            if let Some(y) = r.get("y").and_then(Value::as_f64) {
                hr.set_y(y as f32);
            }
            if let Some(w) = r.get("width").and_then(Value::as_f64) {
                hr.set_width(w as f32);
            }
            if let Some(h) = r.get("height").and_then(Value::as_f64) {
                hr.set_height(h as f32);
            }
            if let Some(cb) = r.get("callback").and_then(Value::as_str) {
                hr.set_callback(cb);
            }
            if let Some(tip) = r.get("tooltip").and_then(Value::as_str) {
                hr.set_tooltip(tip);
            }
            if let Some(points) = r.get("polygon").and_then(Value::as_array) {
                for v in points.iter().filter_map(Value::as_f64) {
                    hr.polygon_mut().push(v as f32);
                }
            }
            if let Some(slop) = r.get("stroke_slop").and_then(Value::as_f64) {
                hr.set_stroke_slop(slop as f32);
            }
            if let Some(from) = r.get("from_id").and_then(Value::as_str) {
                hr.set_from_id(from);
            }
            if let Some(to) = r.get("to_id").and_then(Value::as_str) {
                hr.set_to_id(to);
            }
            el.hit_regions_mut().push(hr);
        }
    }
    if let Some(anim) = spec.get("animate").and_then(Value::as_bool) {
        el.set_animate(anim);
    }
    if let Some(fps) = spec.get("target_fps").and_then(Value::as_i64) {
        el.set_target_fps(fps as i32);
    }
    if let Some(an) = spec.get("attribute_name").and_then(Value::as_str) {
        el.set_attribute_name(an);
    }
    if let Some(vals) = spec.get("values").and_then(Value::as_array) {
        for v in vals {
            if let Some(s) = v.as_str() {
                el.values_mut().push(s);
            }
        }
    }
    if let Some(dur) = spec.get("dur_ms").and_then(Value::as_i64) {
        el.set_dur_ms(dur as i32);
    }
    if let Some(rc) = spec.get("repeat_count").and_then(Value::as_f64) {
        el.set_repeat_count(rc as f32);
    }
    let expr_of = |v: &Value| -> ProtoExpr {
        if v.is_object() {
            build_expr_from_json(v)
        } else {
            build_expr_from_json(&serde_json::json!({ "const": v }))
        }
    };
    if let Some(v) = spec.get("x") {
        el.set_x(expr_of(v));
    }
    if let Some(v) = spec.get("y") {
        el.set_y(expr_of(v));
    }
    if let Some(v) = spec.get("width") {
        el.set_width(expr_of(v));
    }
    if let Some(v) = spec.get("height") {
        el.set_height(expr_of(v));
    }
    if let Some(v) = spec.get("rx") {
        el.set_rx(expr_of(v));
    }
    if let Some(v) = spec.get("ry") {
        el.set_ry(expr_of(v));
    }
    if let Some(v) = spec.get("cx") {
        el.set_cx(expr_of(v));
    }
    if let Some(v) = spec.get("cy") {
        el.set_cy(expr_of(v));
    }
    if let Some(v) = spec.get("r") {
        el.set_r(expr_of(v));
    }
    if let Some(v) = spec.get("x1") {
        el.set_x1(expr_of(v));
    }
    if let Some(v) = spec.get("y1") {
        el.set_y1(expr_of(v));
    }
    if let Some(v) = spec.get("x2") {
        el.set_x2(expr_of(v));
    }
    if let Some(v) = spec.get("y2") {
        el.set_y2(expr_of(v));
    }
    if let Some(v) = spec.get("d") {
        el.set_d(expr_of(v));
    }
    if let Some(v) = spec.get("points") {
        el.set_points(expr_of(v));
    }
    if let Some(v) = spec.get("fill") {
        el.set_fill(expr_of(v));
    }
    if let Some(v) = spec.get("stroke") {
        el.set_stroke(expr_of(v));
    }
    if let Some(v) = spec.get("stroke_width") {
        el.set_stroke_width(expr_of(v));
    }
    if let Some(v) = spec.get("offset") {
        el.set_offset(expr_of(v));
    }
    if let Some(v) = spec.get("stop_color") {
        el.set_stop_color(expr_of(v));
    }
    if let Some(v) = spec.get("stop_opacity") {
        el.set_stop_opacity(expr_of(v));
    }
    if let Some(kids) = spec.get("children").and_then(Value::as_array) {
        for k in kids {
            el.children_mut().push(build_svg_element_from_json(k));
        }
    }
    el
}

fn build_node_from_json(spec: &Value) -> lp::UINode {
    let mut node = lp::UINode::new();
    if let Some(id) = spec.get("id").and_then(Value::as_str) {
        node.set_id(id);
    }
    if let Some(ty) = spec.get("type") {
        node.set_type(parse_node_type(ty));
    }
    if let Some(tv) = spec
        .get("text_value")
        .or_else(|| spec.get("value"))
        .or_else(|| spec.get("text"))
        .and_then(Value::as_str)
    {
        node.set_text_value(tv);
    }
    if let Some(tid) = spec.get("test_id").and_then(Value::as_str) {
        node.set_test_id(tid);
    }
    if let Some(ct) = spec.get("custom_type").and_then(Value::as_str) {
        node.set_custom_type(ct);
    }
    if let Some(lbl) = spec.get("label").and_then(Value::as_str) {
        node.set_label(lbl);
    }
    if let Some(ph) = spec.get("input_placeholder").and_then(Value::as_str) {
        node.set_input_placeholder(ph);
    }
    if let Some(isk) = spec.get("input_state_key").and_then(Value::as_str) {
        node.set_input_state_key(isk);
    }
    if let Some(dis) = spec.get("disabled").and_then(Value::as_bool) {
        node.set_disabled(dis);
    }
    if let Some(chk) = spec.get("checked").and_then(Value::as_bool) {
        node.set_checked(chk);
    }
    if let Some(hid) = spec.get("hidden").and_then(Value::as_bool) {
        node.set_hidden(hid);
    }
    if let Some(min_v) = spec.get("min_value").and_then(Value::as_f64) {
        node.min_value_mut().set_number(min_v);
    }
    if let Some(max_v) = spec.get("max_value").and_then(Value::as_f64) {
        node.max_value_mut().set_number(max_v);
    }
    if let Some(step_v) = spec.get("value_step").and_then(Value::as_f64) {
        node.set_value_step(step_v);
    }
    if let Some(pv) = spec.get("progress_value").and_then(Value::as_f64) {
        node.set_progress_value(pv);
    }
    if let Some(ps) = spec.get("progress_style").and_then(Value::as_str) {
        if ps.eq_ignore_ascii_case("circular") {
            node.set_progress_style(lp::ProgressStyle::Circular);
        }
    }
    if let Some(var_str) = spec.get("variant").and_then(Value::as_str) {
        let v = match var_str.trim().to_ascii_lowercase().as_str() {
            "primary" => lp::ComponentVariant::Primary,
            "secondary" => lp::ComponentVariant::Secondary,
            "outline" => lp::ComponentVariant::Outline,
            "ghost" => lp::ComponentVariant::Ghost,
            "destructive" => lp::ComponentVariant::Destructive,
            _ => lp::ComponentVariant::Unspecified,
        };
        node.set_variant(v);
    }
    if let Some(sz_str) = spec.get("size").and_then(Value::as_str) {
        let sz = match sz_str.trim().to_ascii_lowercase().as_str() {
            "xs" => lp::ComponentSize::Xs,
            "sm" => lp::ComponentSize::Sm,
            "md" => lp::ComponentSize::Md,
            "lg" => lp::ComponentSize::Lg,
            "xl" => lp::ComponentSize::Xl,
            _ => lp::ComponentSize::Unspecified,
        };
        node.set_size(sz);
    }
    if let Some(if_str) = spec.get("icon_fill").and_then(Value::as_str) {
        let fill = match if_str.trim().to_ascii_lowercase().as_str() {
            "outline" => lp::IconFill::Outline,
            "filled" => lp::IconFill::Filled,
            _ => lp::IconFill::Unspecified,
        };
        node.set_icon_fill(fill);
    }
    if let Some(stag_val) = spec.get("semantic_tag") {
        if let Some(stag_int) = stag_val.as_i64() {
            if let Ok(tag) = lp::SemanticTag::try_from(stag_int as i32) {
                node.set_semantic_tag(tag);
            }
        } else if let Some(stag) = stag_val.as_str() {
            let tag = match stag.trim().to_ascii_lowercase().as_str() {
                "hr" => lp::SemanticTag::Hr,
                "ul" => lp::SemanticTag::Ul,
                "ol" => lp::SemanticTag::Ol,
                "dl" => lp::SemanticTag::Dl,
                "li" => lp::SemanticTag::Li,
                "details" => lp::SemanticTag::Details,
                "summary" => lp::SemanticTag::Summary,
                "meter" => lp::SemanticTag::Meter,
                "progress" => lp::SemanticTag::Progress,
                "output" => lp::SemanticTag::Output,
                "blockquote" => lp::SemanticTag::Blockquote,
                "q" => lp::SemanticTag::Q,
                "del" => lp::SemanticTag::Del,
                "ins" => lp::SemanticTag::Ins,
                "pre" => lp::SemanticTag::Pre,
                "code" => lp::SemanticTag::Code,
                "mark" => lp::SemanticTag::Mark,
                "time" => lp::SemanticTag::Time,
                "table" => lp::SemanticTag::Table,
                "thead" => lp::SemanticTag::Thead,
                "tbody" => lp::SemanticTag::Tbody,
                "tfoot" => lp::SemanticTag::Tfoot,
                "tr" => lp::SemanticTag::Tr,
                "th" => lp::SemanticTag::Th,
                "td" => lp::SemanticTag::Td,
                "main" => lp::SemanticTag::Main,
                "nav" => lp::SemanticTag::Nav,
                "aside" => lp::SemanticTag::Aside,
                "footer" => lp::SemanticTag::Footer,
                "section" => lp::SemanticTag::Section,
                "article" => lp::SemanticTag::Article,
                "header" => lp::SemanticTag::Header,
                "search" => lp::SemanticTag::Search,
                "form" => lp::SemanticTag::Form,
                "dialog" => lp::SemanticTag::Dialog,
                "button" => lp::SemanticTag::Button,
                "a" => lp::SemanticTag::A,
                "area" => lp::SemanticTag::Area,
                "img" => lp::SemanticTag::Img,
                "picture" => lp::SemanticTag::Picture,
                "canvas" => lp::SemanticTag::Canvas,
                "select" => lp::SemanticTag::Select,
                "option" => lp::SemanticTag::Option,
                "label" => lp::SemanticTag::Label,
                "fieldset" => lp::SemanticTag::Fieldset,
                "figure" => lp::SemanticTag::Figure,
                "menu" => lp::SemanticTag::Menu,
                "h1" => lp::SemanticTag::H1,
                "h2" => lp::SemanticTag::H2,
                "h3" => lp::SemanticTag::H3,
                "h4" => lp::SemanticTag::H4,
                "h5" => lp::SemanticTag::H5,
                "h6" => lp::SemanticTag::H6,
                "p" => lp::SemanticTag::P,
                "span" => lp::SemanticTag::Span,
                "div" => lp::SemanticTag::Div,
                _ => lp::SemanticTag::Unspecified,
            };
            node.set_semantic_tag(tag);
        }
    }
    if let Some(lt) =
        spec.get("language_tag").or_else(|| spec.get("language")).and_then(Value::as_str)
    {
        node.set_language_tag(lt);
    }
    if let Some(sfs) = spec.get("scroll_fade_start_dp").and_then(Value::as_f64) {
        node.set_scroll_fade_start_dp(sfs as f32);
    }
    if let Some(sfe) = spec.get("scroll_fade_end_dp").and_then(Value::as_f64) {
        node.set_scroll_fade_end_dp(sfe as f32);
    }
    if let Some(do_open) = spec.get("details_open").and_then(Value::as_bool) {
        node.set_details_open(do_open);
    }
    if let Some(us) = spec.get("user_selectable").and_then(Value::as_bool) {
        node.layout_style_mut().text_style_mut().set_user_selectable(us);
    }
    if let Some(cf) = spec.get("camera_facing").and_then(Value::as_str) {
        let facing = match cf.trim().to_ascii_lowercase().as_str() {
            "front" | "user" => lp::CameraFacing::Front,
            "back" | "environment" => lp::CameraFacing::Back,
            _ => lp::CameraFacing::Unspecified,
        };
        node.set_camera_facing(facing);
    }
    if let Some(opts) = spec.get("select_options").and_then(Value::as_array) {
        for opt in opts {
            let mut so = lp::SelectOption::new();
            if let Some(l) = opt.get("label").and_then(Value::as_str) {
                so.set_label(l);
            }
            if let Some(v) = opt.get("value").and_then(Value::as_str) {
                so.set_value(v);
            }
            if let Some(d) = opt.get("disabled").and_then(Value::as_bool) {
                so.set_disabled(d);
            }
            if let Some(s) = opt.get("is_selected").and_then(Value::as_bool) {
                so.set_is_selected(s);
            }
            node.select_options_mut().push(so);
        }
    }
    let normalize_key = |k: &str| -> String {
        if k.starts_with("--") {
            k.to_string()
        } else if matches!(
            k,
            "user_select"
                | "user-select"
                | "user_selectable"
                | "user-selectable"
                | "userSelectable"
        ) {
            "userSelectable".to_string()
        } else {
            k.replace('_', "-")
        }
    };
    if let Some(hs) = spec.get("hover_style").and_then(Value::as_object) {
        let mut h_node = lp::UINode::new();
        let mut attrs = HashMap::with_capacity(hs.len());
        for (k, v) in hs {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            attrs.insert(normalize_key(k), s);
        }
        aether_style_kv::fixture_attrs::apply_static_style_attributes(h_node.as_mut(), &attrs);
        node.set_hover_style(h_node);
    }
    if let Some(as_obj) = spec.get("active_style").and_then(Value::as_object) {
        let mut a_node = lp::UINode::new();
        let mut attrs = HashMap::with_capacity(as_obj.len());
        for (k, v) in as_obj {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            attrs.insert(normalize_key(k), s);
        }
        aether_style_kv::fixture_attrs::apply_static_style_attributes(a_node.as_mut(), &attrs);
        node.set_active_style(a_node);
    }
    if let Some(dvk) = spec.get("dialog_visible_key").and_then(Value::as_str) {
        node.set_dialog_visible_key(dvk);
    }
    if let Some(dm) = spec.get("dialog_modal").and_then(Value::as_bool) {
        node.set_dialog_modal(dm);
    }
    if let Some(dd) = spec.get("dialog_dismissible").and_then(Value::as_bool) {
        node.set_dialog_dismissible(dd);
    }
    if let Some(dp_val) = spec.get("dialog_presentation") {
        if let Some(i) = dp_val.as_i64() {
            node.set_dialog_presentation(lp::DialogPresentation::from(i as i32));
        } else if let Some(s) = dp_val.as_str() {
            let up = s.trim().to_ascii_uppercase();
            let stripped = up.strip_prefix("DIALOG_PRESENTATION_").unwrap_or(up.as_str());
            let dp = match stripped {
                "MODAL" => lp::DialogPresentation::Modal,
                "BOTTOM_SHEET" | "BOTTOMSHEET" | "SHEET" => lp::DialogPresentation::BottomSheet,
                _ => lp::DialogPresentation::Unspecified,
            };
            node.set_dialog_presentation(dp);
        }
    }
    if let Some(dspf) = spec.get("dialog_sheet_peek_fraction").and_then(Value::as_f64) {
        node.set_dialog_sheet_peek_fraction(dspf as f32);
    }
    if let Some(dad) = spec.get("dialog_auto_dismiss_ms").and_then(Value::as_u64) {
        node.set_dialog_auto_dismiss_ms(dad as u32);
    }
    if let Some(dso) = spec.get("dialog_scrim_opacity").and_then(Value::as_f64) {
        node.set_dialog_scrim_opacity(dso as f32);
    }
    if let Some(dbb) = spec
        .get("dialog_backdrop_blur")
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
    {
        node.set_dialog_backdrop_blur(dbb as i32);
    }
    if let Some(drvk) = spec.get("drawer_visible_key").and_then(Value::as_str) {
        node.set_drawer_visible_key(drvk);
    }
    if let Some(drd) = spec.get("drawer_direction").and_then(Value::as_str) {
        node.set_drawer_direction(drd);
    }
    if let Some(drm) = spec.get("drawer_modal").and_then(Value::as_bool) {
        node.set_drawer_modal(drm);
    }
    if let Some(pm) = spec.get("popover_mode").and_then(Value::as_str) {
        node.set_popover_mode(pm);
    }
    if let Some(ptid) = spec.get("popover_target_id").and_then(Value::as_str) {
        node.set_popover_target_id(ptid);
    }
    if let Some(pta) = spec.get("popover_target_action").and_then(Value::as_str) {
        node.set_popover_target_action(pta);
    }
    if let Some(drg) = spec.get("draggable").and_then(Value::as_bool) {
        node.set_draggable(drg);
    }
    if let Some(g_obj) = spec.get("gesture").and_then(Value::as_object) {
        let mut gc = lp::GestureConfig::new();
        if let Some(dxk) = g_obj.get("drag_x_key").and_then(Value::as_str) {
            gc.set_drag_x_key(dxk);
        }
        if let Some(dyk) = g_obj.get("drag_y_key").and_then(Value::as_str) {
            gc.set_drag_y_key(dyk);
        }
        if let Some(sk) = g_obj.get("scale_key").and_then(Value::as_str) {
            gc.set_scale_key(sk);
        }
        if let Some(rk) = g_obj.get("rotation_key").and_then(Value::as_str) {
            gc.set_rotation_key(rk);
        }
        if let Some(v) = g_obj.get("min_scale").and_then(Value::as_f64) {
            gc.set_min_scale(v as f32);
        }
        if let Some(v) = g_obj.get("max_scale").and_then(Value::as_f64) {
            gc.set_max_scale(v as f32);
        }
        if let Some(v) = g_obj.get("drag_axis").and_then(Value::as_i64) {
            if let Ok(axis) = lp::DragAxis::try_from(v as i32) {
                gc.set_drag_axis(axis);
            }
        }
        node.set_gesture(gc);
    }
    if let Some(ch) = spec.get("collapsing_header").and_then(Value::as_object) {
        let mut cfg = lp::CollapsingHeader::new();
        if let Some(v) = ch.get("variant").and_then(Value::as_i64) {
            if let Ok(variant) = lp::CollapsingHeaderVariant::try_from(v as i32) {
                cfg.set_variant(variant);
            }
        }
        if let Some(v) = ch.get("behavior").and_then(Value::as_i64) {
            if let Ok(behavior) = lp::CollapseBehavior::try_from(v as i32) {
                cfg.set_behavior(behavior);
            }
        }
        if let Some(k) = ch.get("collapsed_fraction_key").and_then(Value::as_str) {
            cfg.set_collapsed_fraction_key(k);
        }
        if let Some(snap) = ch.get("snap").and_then(Value::as_bool) {
            cfg.set_snap(snap);
        }
        node.set_collapsing_header(cfg);
    }
    if let Some(st) = spec.get("scroll_transition").and_then(Value::as_object) {
        let mut cfg = lp::ScrollTransition::new();
        for (name, is_leading) in [("leading", true), ("trailing", false)] {
            let Some(e) = st.get(name).and_then(Value::as_object) else { continue };
            let mut effect = lp::ScrollTransitionEffect::new();
            let num = |k: &str| e.get(k).and_then(Value::as_f64).map(|v| v as f32);
            if let Some(v) = num("opacity") {
                effect.set_opacity(v);
            }
            if let Some(v) = num("scale") {
                effect.set_scale(v);
            }
            if let Some(v) = num("offset_x") {
                effect.set_offset_x(v);
            }
            if let Some(v) = num("offset_y") {
                effect.set_offset_y(v);
            }
            if let Some(v) = num("rotation_deg") {
                effect.set_rotation_deg(v);
            }
            if is_leading {
                cfg.set_leading(effect);
            } else {
                cfg.set_trailing(effect);
            }
        }
        node.set_scroll_transition(cfg);
    }
    if let Some(lm) = spec.get("list_marker").and_then(Value::as_object) {
        let mut info = lp::ListMarkerInfo::new();
        if let Some(st) = lm.get("start").and_then(Value::as_i64) {
            info.set_start(st as i32);
        }
        if let Some(rev) = lm.get("reversed").and_then(Value::as_bool) {
            info.set_reversed(rev);
        }
        if let Some(sty) = lm.get("style").and_then(Value::as_str) {
            let ms = match sty.trim().to_ascii_lowercase().as_str() {
                "decimal" | "1" => lp::ListMarkerStyle::Decimal,
                "lower-alpha" | "a" => lp::ListMarkerStyle::LowerAlpha,
                "upper-alpha" => lp::ListMarkerStyle::UpperAlpha,
                "lower-roman" | "i" => lp::ListMarkerStyle::LowerRoman,
                "upper-roman" => lp::ListMarkerStyle::UpperRoman,
                "disc" => lp::ListMarkerStyle::Disc,
                "circle" => lp::ListMarkerStyle::Circle,
                "square" => lp::ListMarkerStyle::Square,
                "none" => lp::ListMarkerStyle::None,
                _ => lp::ListMarkerStyle::Unspecified,
            };
            info.set_style(ms);
        }
        node.set_list_marker(info);
    }
    if let Some(mt) = spec.get("meter_thresholds").and_then(Value::as_object) {
        let mut thresh = lp::MeterThresholds::new();
        if let Some(low) = mt.get("low").and_then(Value::as_f64) {
            thresh.set_low(low);
        }
        if let Some(high) = mt.get("high").and_then(Value::as_f64) {
            thresh.set_high(high);
        }
        if let Some(opt) = mt.get("optimum").and_then(Value::as_f64) {
            thresh.set_optimum(opt);
        }
        node.set_meter_thresholds(thresh);
    }
    if let Some(runs) = spec.get("styled_runs").and_then(Value::as_array) {
        let mut concat_text = String::from(node.text_value().to_str().unwrap_or(""));
        let mut cursor_utf16 = concat_text.encode_utf16().count() as i32;
        for r in runs {
            let sr = build_styled_run_from_json(r, &mut concat_text, &mut cursor_utf16);
            node.styled_runs_mut().push(sr);
        }
        if !concat_text.is_empty() && node.text_value().to_str().unwrap_or("").is_empty() {
            node.set_text_value(concat_text.as_str());
        }
    }
    if let Some(ti) = spec.get("truncation_indicator").and_then(Value::as_object) {
        let mut ind = lp::TruncationIndicator::new();
        let mut concat_text = String::from(ti.get("text").and_then(Value::as_str).unwrap_or(""));
        let mut cursor_utf16 = concat_text.encode_utf16().count() as i32;
        if let Some(runs) = ti.get("styled_runs").and_then(Value::as_array) {
            for r in runs {
                let sr = build_styled_run_from_json(r, &mut concat_text, &mut cursor_utf16);
                ind.styled_runs_mut().push(sr);
            }
        }
        ind.set_text(concat_text.as_str());
        node.set_truncation_indicator(ind);
    }
    if let Some(ti_idx) = spec.get("tab_index").and_then(Value::as_i64) {
        node.set_tab_index(ti_idx as i32);
    }
    if let Some(setag) = spec.get("shared_element_tag").and_then(Value::as_str) {
        node.set_shared_element_tag(setag);
    }
    if let Some(anim) = spec.get("animation").and_then(Value::as_object) {
        node.set_animation(build_animation_from_json(anim));
    }
    if let Some(c2d) = spec.get("canvas_2d").and_then(Value::as_object) {
        let mut cfg = lp::Canvas2DConfig::new();
        let expr_of = |v: &Value| -> ProtoExpr {
            if v.is_object() {
                build_expr_from_json(v)
            } else {
                build_expr_from_json(&serde_json::json!({ "const": v }))
            }
        };
        if let Some(w) = c2d.get("width") {
            cfg.set_width(expr_of(w));
        }
        if let Some(h) = c2d.get("height") {
            cfg.set_height(expr_of(h));
        }
        if let Some(df) = c2d.get("draw_fn").and_then(Value::as_str) {
            cfg.set_draw_fn(df);
        }
        if let Some(de) = c2d.get("draw_expr") {
            cfg.set_draw_expr(expr_of(de));
        }
        if let Some(anim) = c2d.get("animate").and_then(Value::as_bool) {
            cfg.set_animate(anim);
        }
        if let Some(fps) = c2d.get("target_fps").and_then(Value::as_i64) {
            cfg.set_target_fps(fps as i32);
        }
        if let Some(wks) = c2d.get("watch_keys").and_then(Value::as_array) {
            for wk in wks {
                if let Some(s) = wk.as_str() {
                    cfg.watch_keys_mut().push(s);
                }
            }
        }
        node.set_canvas_2d(cfg);
    }
    if let Some(sv) = spec.get("scroll_virtualized").and_then(Value::as_bool) {
        node.set_scroll_virtualized(sv);
    }
    if let Some(sih) = spec.get("scroll_item_height").and_then(Value::as_i64) {
        node.set_scroll_item_height(sih as i32);
    }
    if let Some(soc) = spec.get("scroll_overscan_count").and_then(Value::as_i64) {
        node.set_scroll_overscan_count(soc as i32);
    }
    if let Some(siv) = spec.get("scroll_indicator_visible").and_then(Value::as_bool) {
        node.set_scroll_indicator_visible(siv);
    }
    if let Some(sert) = spec.get("scroll_end_reached_threshold").and_then(Value::as_f64) {
        node.set_scroll_end_reached_threshold(sert as f32);
    }
    if let Some(silk) = spec.get("scroll_is_loading_key").and_then(Value::as_str) {
        node.set_scroll_is_loading_key(silk);
    }
    if let Some(saik) = spec.get("scroll_active_item_state_key").and_then(Value::as_str) {
        node.set_scroll_active_item_state_key(saik);
    }
    if let Some(k) = spec.get("scroll_offset_key").and_then(Value::as_str) {
        node.set_scroll_offset_key(k);
    }
    if let Some(r) = spec.get("scroll_refreshing").and_then(Value::as_bool) {
        node.set_scroll_refreshing(r);
    }
    if let Some(k) = spec.get("scroll_progress_key").and_then(Value::as_str) {
        node.set_scroll_progress_key(k);
    }
    if let Some(dns) = spec.get("disable_nested_scroll").and_then(Value::as_bool) {
        node.set_disable_nested_scroll(dns);
    }
    if let Some(sasi) = spec.get("safe_area_scroll_insets").and_then(Value::as_bool) {
        node.set_safe_area_scroll_insets(sasi);
    }
    if let Some(isx) = spec.get("initial_scroll_x").and_then(Value::as_f64) {
        node.set_initial_scroll_x(isx as f32);
    }
    if let Some(isy) = spec.get("initial_scroll_y").and_then(Value::as_f64) {
        node.set_initial_scroll_y(isy as f32);
    }
    if let Some(som_val) = spec.get("scroll_overscroll_mode") {
        if let Some(i) = som_val.as_i64() {
            node.set_scroll_overscroll_mode(lp::ScrollOverscrollMode::from(i as i32));
        } else if let Some(s) = som_val.as_str() {
            let up = s.trim().to_ascii_uppercase();
            let stripped = up.strip_prefix("SCROLL_OVERSCROLL_MODE_").unwrap_or(up.as_str());
            let m = match stripped {
                "NEVER" | "NONE" => lp::ScrollOverscrollMode::Never,
                "IF_CONTENT_SCROLLS" | "AUTO" => lp::ScrollOverscrollMode::IfContentScrolls,
                "ALWAYS" => lp::ScrollOverscrollMode::Always,
                _ => lp::ScrollOverscrollMode::Unspecified,
            };
            node.set_scroll_overscroll_mode(m);
        }
    }
    if let Some(ssm_val) = spec.get("scroll_snap_mode") {
        if let Some(i) = ssm_val.as_i64() {
            node.set_scroll_snap_mode(lp::ScrollSnapMode::from(i as i32));
        } else if let Some(s) = ssm_val.as_str() {
            let up = s.trim().to_ascii_uppercase();
            let stripped = up.strip_prefix("SCROLL_SNAP_MODE_").unwrap_or(up.as_str());
            let m = match stripped {
                "START" => lp::ScrollSnapMode::Start,
                "CENTER" => lp::ScrollSnapMode::Center,
                "END" => lp::ScrollSnapMode::End,
                _ => lp::ScrollSnapMode::Unspecified,
            };
            node.set_scroll_snap_mode(m);
        }
    }
    if let Some(ssd_val) = spec.get("scroll_snap_deceleration") {
        if let Some(i) = ssd_val.as_i64() {
            node.set_scroll_snap_deceleration(lp::ScrollSnapDeceleration::from(i as i32));
        } else if let Some(s) = ssd_val.as_str() {
            let up = s.trim().to_ascii_uppercase();
            let stripped = up.strip_prefix("SCROLL_SNAP_DECELERATION_").unwrap_or(up.as_str());
            let d = match stripped {
                "NORMAL" => lp::ScrollSnapDeceleration::Normal,
                _ => lp::ScrollSnapDeceleration::Unspecified,
            };
            node.set_scroll_snap_deceleration(d);
        }
    }
    if let Some(al) = spec.get("a11y_label").and_then(Value::as_str) {
        node.set_a11y_label(al);
    }
    if let Some(alb) = spec.get("a11y_labelled_by").and_then(Value::as_str) {
        node.set_a11y_labelled_by(alb);
    }
    if let Some(ah) = spec.get("a11y_hint").and_then(Value::as_str) {
        node.set_a11y_hint(ah);
    }
    if let Some(ar) = spec.get("a11y_role").and_then(Value::as_str) {
        node.set_a11y_role(ar);
    }
    if let Some(ahl) = spec.get("a11y_heading_level").and_then(Value::as_i64) {
        node.set_a11y_heading_level(ahl as i32);
    }
    if let Some(ahid) = spec.get("a11y_hidden").and_then(Value::as_bool) {
        node.set_a11y_hidden(ahid);
    }
    if let Some(inert_val) = spec.get("inert").and_then(Value::as_bool) {
        node.set_inert(inert_val);
    }
    if let Some(ac) = spec.get("a11y_checked").and_then(Value::as_bool) {
        node.set_a11y_checked(ac);
    }
    if let Some(asel) = spec.get("a11y_selected").and_then(Value::as_bool) {
        node.set_a11y_selected(asel);
    }
    if let Some(isel) = spec.get("is_selected").and_then(Value::as_bool) {
        node.set_is_selected(isel);
    }
    if let Some(ro) = spec.get("read_only").and_then(Value::as_bool) {
        node.set_read_only(ro);
    }
    if let Some(adis) = spec.get("a11y_disabled").and_then(Value::as_bool) {
        node.set_a11y_disabled(adis);
    }
    if let Some(aexp) = spec.get("a11y_expanded").and_then(Value::as_bool) {
        node.set_a11y_expanded(aexp);
    }
    if let Some(apr) = spec.get("a11y_pressed").and_then(Value::as_bool) {
        node.set_a11y_pressed(apr);
    }
    if let Some(aro) = spec.get("a11y_readonly").and_then(Value::as_bool) {
        node.set_a11y_readonly(aro);
    }
    if let Some(areq) = spec.get("a11y_required").and_then(Value::as_bool) {
        node.set_a11y_required(areq);
    }
    if let Some(ainv) = spec.get("a11y_invalid").and_then(Value::as_bool) {
        node.set_a11y_invalid(ainv);
    }
    if let Some(absy) = spec.get("a11y_busy").and_then(Value::as_bool) {
        node.set_a11y_busy(absy);
    }
    if let Some(amod) = spec.get("a11y_modal").and_then(Value::as_bool) {
        node.set_a11y_modal(amod);
    }
    if let Some(acont) = spec.get("a11y_is_container").and_then(Value::as_bool) {
        node.set_a11y_is_container(acont);
    }
    if let Some(actrl) = spec.get("a11y_controls").and_then(Value::as_str) {
        node.set_a11y_controls(actrl);
    }
    if let Some(acur) = spec.get("a11y_current").and_then(Value::as_str) {
        node.set_a11y_current(acur);
    }
    if let Some(avt) = spec.get("a11y_value_text").and_then(Value::as_str) {
        node.set_a11y_value_text(avt);
    }
    if let Some(avn) = spec.get("a11y_value_now").and_then(Value::as_f64) {
        node.set_a11y_value_now(avn);
    }
    if let Some(avmin) = spec.get("a11y_value_min").and_then(Value::as_f64) {
        node.set_a11y_value_min(avmin);
    }
    if let Some(avmax) = spec.get("a11y_value_max").and_then(Value::as_f64) {
        node.set_a11y_value_max(avmax);
    }
    if let Some(aax) = spec.get("a11y_activation_point_x").and_then(Value::as_f64) {
        node.set_a11y_activation_point_x(aax as f32);
    }
    if let Some(aay) = spec.get("a11y_activation_point_y").and_then(Value::as_f64) {
        node.set_a11y_activation_point_y(aay as f32);
    }
    if let Some(alive) = spec.get("a11y_live") {
        let code = if let Some(i) = alive.as_i64() {
            i as i32
        } else if let Some(s) = alive.as_str() {
            match s.trim().to_ascii_lowercase().as_str() {
                "polite" => 1,
                "assertive" => 2,
                _ => 0,
            }
        } else {
            0
        };
        if let Ok(mode) = lp::A11YLiveMode::try_from(code) {
            node.set_a11y_live(mode);
        }
    }
    if let Some(nt) = spec.get("node_title").and_then(Value::as_str) {
        node.set_node_title(nt);
    }
    if let Some(ia) = spec.get("image_alt").and_then(Value::as_str) {
        node.set_image_alt(ia);
    }
    if let Some(cu) = spec.get("cite_url").and_then(Value::as_str) {
        node.set_cite_url(cu);
    }
    if let Some(dt) = spec.get("date_time").and_then(Value::as_str) {
        node.set_date_time(dt);
    }
    if let Some(lni) = spec.get("labels_node_id").and_then(Value::as_str) {
        node.set_labels_node_id(lni);
    }
    if let Some(tc_obj) = spec.get("table_cell").and_then(Value::as_object) {
        let mut tc = lp::TableCellInfo::new();
        if let Some(cs) = tc_obj.get("column_span").and_then(Value::as_u64) {
            tc.set_column_span(cs as u32);
        }
        if let Some(rs) = tc_obj.get("row_span").and_then(Value::as_u64) {
            tc.set_row_span(rs as u32);
        }
        if let Some(abbr) = tc_obj.get("abbreviation").and_then(Value::as_str) {
            tc.set_abbreviation(abbr);
        }
        if let Some(sc_val) = tc_obj.get("scope") {
            let code = if let Some(i) = sc_val.as_i64() {
                i as i32
            } else if let Some(s) = sc_val.as_str() {
                match s.trim().to_ascii_lowercase().as_str() {
                    "row" => 1,
                    "col" | "column" => 2,
                    "rowgroup" | "row_group" => 3,
                    "colgroup" | "col_group" | "columngroup" => 4,
                    _ => 0,
                }
            } else {
                0
            };
            if let Ok(sc) = lp::TableHeaderScope::try_from(code) {
                tc.set_scope(sc);
            }
        }
        if let Some(hids) = tc_obj.get("header_ids").and_then(Value::as_array) {
            for hid in hids {
                if let Some(s) = hid.as_str() {
                    tc.header_ids_mut().push(s);
                }
            }
        }
        node.set_table_cell(tc);
    }
    if let Some(url) = spec.get("url").and_then(Value::as_str) {
        node.set_url(url);
    }
    // `"loading": "eager" | "lazy"` (`UINode.loading_strategy`).
    match spec.get("loading").and_then(Value::as_str) {
        Some("eager") => node.set_loading_strategy(lp::LoadingStrategy::Eager),
        Some("lazy") => node.set_loading_strategy(lp::LoadingStrategy::Lazy),
        _ => {}
    }
    if let Some(hs) = spec.get("html_source").and_then(Value::as_str) {
        node.set_html_source(hs);
    }
    if let Some(sbx) = spec.get("sandbox").and_then(Value::as_str) {
        node.set_sandbox(sbx);
    }
    if let Some(ep) = spec.get("embed_params").and_then(Value::as_str) {
        node.set_embed_params(ep);
    }
    if let Some(stf) = spec.get("scale_to_fit").and_then(Value::as_bool) {
        node.set_scale_to_fit(stf);
    }
    if let Some(ce) = spec.get("content_editable").and_then(Value::as_str) {
        node.set_content_editable(ce);
    }
    if let Some(bt_val) = spec.get("button_type") {
        let bt = if let Some(i) = bt_val.as_i64() {
            lp::ButtonType::from(i as i32)
        } else if let Some(s) = bt_val.as_str() {
            match s.trim().to_ascii_uppercase().as_str() {
                "SUBMIT" | "BUTTON_TYPE_SUBMIT" => lp::ButtonType::Submit,
                "RESET" | "BUTTON_TYPE_RESET" => lp::ButtonType::Reset,
                "BUTTON" | "BUTTON_TYPE_BUTTON" => lp::ButtonType::Button,
                _ => lp::ButtonType::Unspecified,
            }
        } else {
            lp::ButtonType::Unspecified
        };
        node.set_button_type(bt);
    }
    if let Some(fid) = spec.get("form_id").and_then(Value::as_str) {
        node.set_form_id(fid);
    }
    if let Some(ffn) = spec.get("form_field_name").and_then(Value::as_str) {
        node.set_form_field_name(ffn);
    }
    if let Some(dlid) = spec.get("datalist_id").and_then(Value::as_str) {
        node.set_datalist_id(dlid);
    }
    if let Some(vcc) = spec.get("visible_column_count").and_then(Value::as_i64) {
        node.set_visible_column_count(vcc as i32);
    }
    if let Some(vlc) = spec.get("visible_line_count").and_then(Value::as_i64) {
        node.set_visible_line_count(vlc as i32);
    }
    if let Some(mp) = spec.get("media_poster").and_then(Value::as_str) {
        node.set_media_poster(mp);
    }
    if let Some(mc) = spec
        .get("media_controls_visible")
        .or_else(|| spec.get("media_controls"))
        .and_then(Value::as_bool)
    {
        node.set_media_controls_visible(mc);
    }
    if let Some(ma) =
        spec.get("media_auto_play").or_else(|| spec.get("media_autoplay")).and_then(Value::as_bool)
    {
        node.set_media_auto_play(ma);
    }
    if let Some(mloop) = spec.get("media_loop").and_then(Value::as_bool) {
        node.set_media_loop(mloop);
    }
    if let Some(mm) = spec.get("media_muted").and_then(Value::as_bool) {
        node.set_media_muted(mm);
    }
    if let Some(iss) = spec.get("image_srcset").and_then(Value::as_str) {
        node.set_image_srcset(iss);
    }
    if let Some(isz) = spec.get("image_sizes").and_then(Value::as_str) {
        node.set_image_sizes(isz);
    }
    if let Some(igal) = spec.get("image_gallery").and_then(Value::as_str) {
        node.set_image_gallery(igal);
    }
    if let Some(ifru) = spec.get("image_full_res_url").and_then(Value::as_str) {
        node.set_image_full_res_url(ifru);
    }
    if let Some(mcp_obj) = spec.get("mcp_app_slot").and_then(Value::as_object) {
        let mut slot = lp::McpAppSlot::new();
        if let Some(eid) = mcp_obj.get("embed_id").and_then(Value::as_str) {
            slot.set_embed_id(eid);
        }
        if let Some(r_val) = mcp_obj.get("role") {
            let role = if let Some(i) = r_val.as_i64() {
                lp::McpAppSlotRole::from(i as i32)
            } else if let Some(s) = r_val.as_str() {
                match s.trim().to_ascii_uppercase().as_str() {
                    "SOLE" | "MCP_APP_SLOT_ROLE_SOLE" => lp::McpAppSlotRole::Sole,
                    "HOST" | "MCP_APP_SLOT_ROLE_HOST" => lp::McpAppSlotRole::Host,
                    "HTML_CONTENT" | "MCP_APP_SLOT_ROLE_HTML_CONTENT" => {
                        lp::McpAppSlotRole::HtmlContent
                    }
                    "AETHER_CONTENT" | "MCP_APP_SLOT_ROLE_AETHER_CONTENT" => {
                        lp::McpAppSlotRole::AetherContent
                    }
                    _ => lp::McpAppSlotRole::Unspecified,
                }
            } else {
                lp::McpAppSlotRole::Unspecified
            };
            slot.set_role(role);
        }
        node.set_mcp_app_slot(slot);
    }
    if let Some(tc_val) = spec.get("target_context") {
        let tc = if let Some(i) = tc_val.as_i64() {
            lp::TargetContext::from(i as i32)
        } else if let Some(s) = tc_val.as_str() {
            match s.trim().to_ascii_uppercase().as_str() {
                "CURRENT" | "TARGET_CONTEXT_CURRENT" | "_SELF" => lp::TargetContext::Current,
                "NEW" | "TARGET_CONTEXT_NEW" | "_BLANK" => lp::TargetContext::New,
                _ => lp::TargetContext::Unspecified,
            }
        } else {
            lp::TargetContext::Unspecified
        };
        node.set_target_context(tc);
    }
    if let Some(lr) = spec.get("link_relations").and_then(Value::as_str) {
        node.set_link_relations(lr);
    }
    if let Some(dfn) = spec.get("download_filename").and_then(Value::as_str) {
        node.set_download_filename(dfn);
    }
    if let Some(ps_val) = spec.get("prefetch_strategy") {
        let ps = if let Some(i) = ps_val.as_i64() {
            lp::PrefetchStrategy::from(i as i32)
        } else if let Some(s) = ps_val.as_str() {
            match s.trim().to_ascii_uppercase().as_str() {
                "NONE" | "PREFETCH_STRATEGY_NONE" => lp::PrefetchStrategy::None,
                "HOVER" | "PREFETCH_STRATEGY_HOVER" => lp::PrefetchStrategy::Hover,
                "VIEWPORT" | "PREFETCH_STRATEGY_VIEWPORT" => lp::PrefetchStrategy::Viewport,
                _ => lp::PrefetchStrategy::Unspecified,
            }
        } else {
            lp::PrefetchStrategy::Unspecified
        };
        node.set_prefetch_strategy(ps);
    }
    if let Some(rhe) = spec.get("replaces_history_entry").and_then(Value::as_bool) {
        node.set_replaces_history_entry(rhe);
    }
    if let Some(tid) = spec.get("tracking_id").and_then(Value::as_str) {
        node.set_tracking_id(tid);
    }
    if let Some(tty) = spec.get("tracking_type").and_then(Value::as_str) {
        node.set_tracking_type(tty);
    }
    if let Some(tdesc) = spec.get("tracking_description").and_then(Value::as_str) {
        node.set_tracking_description(tdesc);
    }
    if let Some(lp_val) = spec.get("logging_payload") {
        if let Some(s) = lp_val.as_str() {
            node.set_logging_payload(s.as_bytes());
        } else if let Some(arr) = lp_val.as_array() {
            let bytes: Vec<u8> =
                arr.iter().filter_map(Value::as_u64).map(|b| (b & 0xFF) as u8).collect();
            node.set_logging_payload(bytes);
        }
    }
    if let Some(vrules) = spec.get("validation_rules").and_then(Value::as_array) {
        for vr in vrules {
            let mut rule = lp::ValidationRule::new();
            if let Some(rt) = vr.get("rule_type").and_then(Value::as_str) {
                rule.set_rule_type(rt);
            }
            if let Some(em) = vr.get("error_message").and_then(Value::as_str) {
                rule.set_error_message(em);
            }
            if let Some(pat) = vr.get("pattern").and_then(Value::as_str) {
                rule.set_pattern(pat);
            }
            if let Some(cel) = vr.get("cel_condition") {
                rule.set_cel_condition(build_expr_from_json(cel));
            }
            node.validation_rules_mut().push(rule);
        }
    }
    if let Some(props) = spec.get("component_props").and_then(Value::as_object) {
        for (k, v) in props {
            node.component_props_mut()
                .insert(k.as_str(), aether_literal_json::json_to_literal_value(v));
        }
    }
    if let Some(attrs_obj) = spec.get("style").and_then(Value::as_object) {
        let mut attrs = HashMap::with_capacity(attrs_obj.len());
        for (k, v) in attrs_obj {
            if k == "hover" {
                if let Some(hs) = v.as_object() {
                    let mut h_node = lp::UINode::new();
                    let mut h_attrs = HashMap::with_capacity(hs.len());
                    for (hk, hv) in hs {
                        let hs_str = match hv {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        h_attrs.insert(normalize_key(hk), hs_str);
                    }
                    aether_style_kv::fixture_attrs::apply_static_style_attributes(
                        h_node.as_mut(),
                        &h_attrs,
                    );
                    node.set_hover_style(h_node);
                }
                continue;
            }
            if k == "active" {
                if let Some(as_obj) = v.as_object() {
                    let mut a_node = lp::UINode::new();
                    let mut a_attrs = HashMap::with_capacity(as_obj.len());
                    for (ak, av) in as_obj {
                        let as_str = match av {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        a_attrs.insert(normalize_key(ak), as_str);
                    }
                    aether_style_kv::fixture_attrs::apply_static_style_attributes(
                        a_node.as_mut(),
                        &a_attrs,
                    );
                    node.set_active_style(a_node);
                }
                continue;
            }
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            attrs.insert(normalize_key(k), s);
        }
        aether_style_kv::fixture_attrs::apply_static_style_attributes(node.as_mut(), &attrs);
        if let Some(ml) = ["max-lines", "maxlines", "line-clamp", "-webkit-line-clamp"]
            .iter()
            .find_map(|k| attrs.get(*k))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n > 0)
        {
            node.layout_style_mut().text_style_mut().set_max_lines(ml);
        }
        let dir = ["dir", "layoutDirection", "layout_direction", "layout-direction"]
            .iter()
            .find_map(|k| attrs.get(*k))
            .map(|v| v.trim().to_ascii_lowercase());
        match dir.as_deref() {
            Some("ltr") => node.layout_style_mut().set_layout_direction(lp::LayoutDirection::Ltr),
            Some("rtl") => node.layout_style_mut().set_layout_direction(lp::LayoutDirection::Rtl),
            Some("auto") => node.layout_style_mut().set_layout_direction(lp::LayoutDirection::Auto),
            _ => {}
        }
    }
    let focus_spec = spec
        .get("focus_style")
        .or_else(|| spec.get("style").and_then(|s| s.get("focus")))
        .and_then(Value::as_object);
    let focus_vis_spec = spec
        .get("focus_visible_style")
        .or_else(|| spec.get("style").and_then(|s| s.get("focus_visible")))
        .and_then(Value::as_object);
    if focus_spec.is_some() || focus_vis_spec.is_some() {
        let mut cls = lp::StyleClass::new();
        cls.set_layer(lp::Layer::App);
        if let Some(fs) = focus_spec {
            let mut f_node = lp::UINode::new();
            let mut f_attrs = HashMap::with_capacity(fs.len());
            for (fk, fv) in fs {
                let s = match fv {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                f_attrs.insert(normalize_key(fk), s);
            }
            aether_style_kv::fixture_attrs::apply_static_style_attributes(
                f_node.as_mut(),
                &f_attrs,
            );
            cls.set_focus_style(f_node.layout_style().to_owned());
        }
        if let Some(fvs) = focus_vis_spec {
            let mut fv_node = lp::UINode::new();
            let mut fv_attrs = HashMap::with_capacity(fvs.len());
            for (fk, fv) in fvs {
                let s = match fv {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                fv_attrs.insert(normalize_key(fk), s);
            }
            aether_style_kv::fixture_attrs::apply_static_style_attributes(
                fv_node.as_mut(),
                &fv_attrs,
            );
            cls.set_focus_visible_style(fv_node.layout_style().to_owned());
        }
        let cls_name = {
            let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
            guard.get_or_insert_with(DevLinkerState::new).register_state_class(cls)
        };
        node.class_selectors_mut().push(cls_name.as_str());
    }
    if let Some(hs_obj) = spec.get("hit_slop").and_then(Value::as_object) {
        let mut hs = lp::EdgeInsets::new();
        if let Some(v) = hs_obj.get("top").and_then(Value::as_f64) {
            hs.top_mut().set_dp(v as f32);
        }
        if let Some(v) = hs_obj.get("right").and_then(Value::as_f64) {
            hs.right_mut().set_dp(v as f32);
        }
        if let Some(v) = hs_obj.get("bottom").and_then(Value::as_f64) {
            hs.bottom_mut().set_dp(v as f32);
        }
        if let Some(v) = hs_obj.get("left").and_then(Value::as_f64) {
            hs.left_mut().set_dp(v as f32);
        }
        node.layout_style_mut().set_hit_slop(hs);
    }
    if let Some(tf_obj) = spec.get("touch_feedback").and_then(Value::as_object) {
        let mut tf = lp::TouchFeedbackInfo::new();
        if let Some(en) = tf_obj.get("enabled").and_then(Value::as_bool) {
            tf.set_enabled(en);
        }
        if let Some(argb) = tf_obj.get("color_argb").and_then(Value::as_u64) {
            tf.color_mut().set_argb(argb as u32);
        }
        if let Some(cr) = tf_obj.get("corner_radius_dp").and_then(Value::as_f64) {
            tf.corner_radius_mut().set_dp(cr as f32);
        }
        if let Some(rad) = tf_obj.get("radius_dp").and_then(Value::as_f64) {
            tf.radius_mut().set_dp(rad as f32);
        }
        if let Some(ctv) = tf_obj.get("clip_to_view").and_then(Value::as_bool) {
            tf.set_clip_to_view(ctv);
        }
        node.layout_style_mut().set_touch_feedback(tf);
    }
    if let Some(ml) = spec.get("max_lines").and_then(Value::as_u64).filter(|&n| n > 0) {
        node.layout_style_mut().text_style_mut().set_max_lines(ml as u32);
    }
    if let Some(trunc_str) = spec.get("truncation").and_then(Value::as_str) {
        let trunc = match trunc_str.trim().to_ascii_lowercase().as_str() {
            "end" => lp::TextTruncation::End,
            "start" => lp::TextTruncation::Start,
            "middle" => lp::TextTruncation::Middle,
            "end_at_word" | "end-at-word" => lp::TextTruncation::EndAtWord,
            "fade" => lp::TextTruncation::Fade,
            _ => lp::TextTruncation::Unspecified,
        };
        node.layout_style_mut().text_style_mut().set_truncation(trunc);
    }
    if let Some(fw) = spec.get("fade_width_dp").and_then(Value::as_f64) {
        node.layout_style_mut().text_style_mut().fade_width_mut().set_dp(fw as f32);
    }
    if let Some(fo) = spec.get("fade_offset_dp").and_then(Value::as_f64) {
        node.layout_style_mut().text_style_mut().fade_offset_mut().set_dp(fo as f32);
    }
    if let Some(as_spec) = spec.get("auto_size").and_then(Value::as_object) {
        let mut tas = lp::TextAutoSize::new();
        if let Some(min_dp) = as_spec.get("min_dp").and_then(Value::as_f64) {
            tas.min_font_size_mut().set_dp(min_dp as f32);
        }
        if let Some(max_dp) = as_spec.get("max_dp").and_then(Value::as_f64) {
            tas.max_font_size_mut().set_dp(max_dp as f32);
        }
        if let Some(step_dp) = as_spec.get("step_dp").and_then(Value::as_f64) {
            tas.step_mut().set_dp(step_dp as f32);
        }
        if let Some(cands) = as_spec.get("candidates_dp").and_then(Value::as_array) {
            for c in cands {
                if let Some(v) = c.as_f64() {
                    let mut dv = lp::DimensionValue::new();
                    dv.set_dp(v as f32);
                    tas.candidates_mut().push(dv);
                }
            }
        }
        node.layout_style_mut().text_style_mut().set_auto_size(tas);
    }
    if let Some(fvs) = spec.get("font_variations").and_then(Value::as_array) {
        for fv in fvs {
            if let (Some(tag), Some(val)) =
                (fv.get("tag").and_then(Value::as_str), fv.get("value").and_then(Value::as_f64))
            {
                let mut item = lp::FontVariation::new();
                item.set_tag(tag);
                item.set_value(val as f32);
                node.layout_style_mut().text_style_mut().font_variations_mut().push(item);
            }
        }
    }
    if let Some(bindings) = spec.get("bindings").and_then(Value::as_array) {
        for b in bindings {
            let mut sb = lp::StateBinding::new();
            if let Some(f) = b.get("field").and_then(Value::as_str) {
                let bf = parse_binding_field(f);
                if bf != lp::BindingField::Unspecified {
                    sb.set_field(bf);
                } else {
                    sb.set_key(f);
                }
            }
            if let Some(k) = b.get("key").and_then(Value::as_str) {
                sb.set_key(k);
            }
            if let Some(ast) = b.get("ast") {
                sb.set_ast(build_expr_from_json(ast));
            }
            node.state_bindings_mut().push(sb);
        }
    }
    if let Some(actions) = spec.get("actions").and_then(Value::as_array) {
        for a in actions {
            node.actions_mut().push(build_action_from_json(a));
        }
    }
    if let Some(svg) = spec.get("svg_element") {
        node.set_svg_element(build_svg_element_from_json(svg));
    }
    if let Some(rep) = spec.get("repeater").and_then(Value::as_object) {
        let mut r = lp::RepeaterInfo::new();
        if let Some(sk) = rep
            .get("items_state_key")
            .or_else(|| rep.get("data_source_key"))
            .and_then(Value::as_str)
        {
            r.set_items_state_key(sk);
        }
        if let Some(iv) = rep
            .get("item_variable_name")
            .or_else(|| rep.get("item_variable"))
            .and_then(Value::as_str)
        {
            r.set_item_variable_name(iv);
        }
        if let Some(ixv) = rep
            .get("index_variable_name")
            .or_else(|| rep.get("index_variable"))
            .and_then(Value::as_str)
        {
            r.set_index_variable_name(ixv);
        }
        node.set_repeater(r);
    }
    if let Some(kids) = spec.get("children").and_then(Value::as_array) {
        for k in kids {
            node.children_mut().push(build_node_from_json(k));
        }
    }
    node
}

/// Builds a linked `LayoutResponse` protobuf from a JSON screen fixture spec,
/// growing the process-wide `InlineLinker` `StyleTable` (loadable via
/// [`c_aether_dev_style_table_bytes`]). Returns `-1` on invalid JSON.
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_build_layout_response_json(
    json_ptr: *const u8,
    json_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = slice_from_raw(json_ptr, json_len);
        let Ok(spec) = serde_json::from_slice::<Value>(raw) else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };
        let screen_id = spec.get("screen_id").and_then(Value::as_str).unwrap_or("test_screen");
        let mut screen = lp::UIScreen::new();
        screen.set_screen_id(screen_id);
        if let Some(title) = spec.get("title").and_then(Value::as_str) {
            screen.set_title(title);
        }
        if let Some(sm) = spec.get("script_module").and_then(Value::as_str) {
            screen.set_script_module(sm);
        }
        for query in spec.get("media_queries").and_then(Value::as_array).into_iter().flatten() {
            let Some(query) = query.as_str() else { continue };
            let Some(compiled) = aether_style_kv::media::compile_media_query(query) else {
                continue;
            };
            let mut mq = lp::MediaQuery::new();
            mq.set_key(aether_style_kv::media::media_query_state_key(query));
            mq.set_query(query);
            mq.set_fallback(compiled.fallback_cel());
            screen.media_queries_mut().push(mq);
        }
        if let Some(init) = spec.get("initial_state").and_then(Value::as_object) {
            for (k, v) in init {
                screen
                    .initial_state_mut()
                    .insert(k.as_str(), aether_literal_json::json_to_literal_value(v));
            }
        }
        if let Some(scopes) = spec.get("lifecycle_scopes").and_then(Value::as_array) {
            let parse_actions = |arr: &Vec<Value>| -> Vec<lp::Action> {
                arr.iter()
                    .map(|item| {
                        if item.get("commands").is_some() || item.get("script_payload").is_some() {
                            build_action_from_json(item)
                        } else {
                            let mut a = lp::Action::new();
                            a.commands_mut().push(build_command_from_json(item));
                            a
                        }
                    })
                    .collect()
            };
            for sc_spec in scopes {
                let mut ls = lp::LifecycleScope::new();
                if let Some(id_val) = sc_spec.get("id") {
                    if let Some(s) = id_val.as_str() {
                        ls.set_id(s);
                    } else if let Some(n) = id_val.as_i64() {
                        let s = n.to_string();
                        ls.set_id(s.as_str());
                    }
                }
                if let Some(d) = sc_spec.get("depth").and_then(Value::as_u64) {
                    ls.set_depth(d as u32);
                }
                if let Some(g) = sc_spec.get("guard").or_else(|| sc_spec.get("condition")) {
                    ls.set_guard(build_expr_from_json(g));
                }
                if let Some(arr) = sc_spec
                    .get("on_mount")
                    .or_else(|| sc_spec.get("on_enter"))
                    .and_then(Value::as_array)
                {
                    for act in parse_actions(arr) {
                        ls.on_mount_mut().push(act);
                    }
                }
                if let Some(arr) = sc_spec
                    .get("on_unmount")
                    .or_else(|| sc_spec.get("on_leave"))
                    .and_then(Value::as_array)
                {
                    for act in parse_actions(arr) {
                        ls.on_unmount_mut().push(act);
                    }
                }
                if let Some(w_arr) = sc_spec.get("watchers").and_then(Value::as_array) {
                    for w_spec in w_arr {
                        let mut lw = lp::LifecycleWatch::new();
                        if let Some(wid) = w_spec.get("id").and_then(Value::as_str) {
                            lw.set_id(wid);
                        }
                        if let Some(deps) = w_spec.get("deps").and_then(Value::as_array) {
                            for d in deps {
                                lw.deps_mut().push(build_expr_from_json(d));
                            }
                        }
                        if let Some(cmds) = w_spec.get("commands").and_then(Value::as_array) {
                            for c in cmds {
                                lw.commands_mut().push(build_command_from_json(c));
                            }
                        }
                        if let Some(cln) = w_spec.get("on_cleanup").and_then(Value::as_array) {
                            for c in cln {
                                lw.on_cleanup_mut().push(build_command_from_json(c));
                            }
                        }
                        ls.watchers_mut().push(lw);
                    }
                }
                screen.lifecycle_scopes_mut().push(ls);
            }
        }
        if let Some(embeds) = spec.get("mcp_app_embeds").and_then(Value::as_array) {
            for e_spec in embeds {
                let mut em = lp::McpAppEmbed::new();
                if let Some(id) = e_spec.get("id").and_then(Value::as_str) {
                    em.set_id(id);
                }
                if let Some(srv) = e_spec.get("server").and_then(Value::as_str) {
                    em.set_server(srv);
                }
                if let Some(uri) = e_spec.get("resource_uri").and_then(Value::as_str) {
                    em.set_resource_uri(uri);
                }
                if let Some(uri_expr) = e_spec.get("resource_uri_expr") {
                    em.set_resource_uri_expr(build_expr_from_json(uri_expr));
                }
                if let Some(in_expr) = e_spec.get("input_expr") {
                    em.set_input_expr(build_expr_from_json(in_expr));
                }
                if let Some(res_expr) = e_spec.get("result_expr") {
                    em.set_result_expr(build_expr_from_json(res_expr));
                }
                if let Some(tcr_expr) = e_spec.get("tool_call_result_expr") {
                    em.set_tool_call_result_expr(build_expr_from_json(tcr_expr));
                }
                if let Some(dm) = e_spec.get("display_mode").and_then(Value::as_str) {
                    let mode = match dm.trim().to_ascii_lowercase().as_str() {
                        "pip" | "mcp_app_display_mode_pip" => lp::McpAppDisplayMode::Pip,
                        "fullscreen" | "mcp_app_display_mode_fullscreen" => {
                            lp::McpAppDisplayMode::Fullscreen
                        }
                        "inline" | "mcp_app_display_mode_inline" => lp::McpAppDisplayMode::Inline,
                        _ => lp::McpAppDisplayMode::Unspecified,
                    };
                    em.set_display_mode(mode);
                }
                if let Some(fmts) = e_spec.get("accepted_formats").and_then(Value::as_array) {
                    for f in fmts {
                        if let Some(s) = f.as_str() {
                            let fmt = match s.trim().to_ascii_lowercase().as_str() {
                                "aether" | "aether_pb" | "mcp_app_format_aether_pb" => {
                                    lp::McpAppFormat::AetherPb
                                }
                                "html" | "mcp_app_format_html" => lp::McpAppFormat::Html,
                                _ => lp::McpAppFormat::Unspecified,
                            };
                            if fmt != lp::McpAppFormat::Unspecified {
                                em.accepted_formats_mut().push(fmt);
                            }
                        }
                    }
                }
                if let Some(acts) = e_spec.get("actions").and_then(Value::as_array) {
                    for a in acts {
                        em.actions_mut().push(build_action_from_json(a));
                    }
                }
                screen.mcp_app_embeds_mut().push(em);
            }
        }
        if let Some(tools) = spec.get("agent_tools").and_then(Value::as_array) {
            for t_spec in tools {
                screen.agent_tools_mut().push(build_agent_tool_from_json(t_spec));
            }
        }
        let root_node = spec
            .get("root")
            .or_else(|| spec.get("root_node"))
            .map(build_node_from_json)
            .unwrap_or_else(lp::UINode::new);
        screen.set_root(root_node);

        let Ok(unlinked_bytes) = screen.serialize() else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };
        let linked_screen = {
            let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
            guard.get_or_insert_with(DevLinkerState::new).link(&unlinked_bytes)
        };
        let Some(linked_bytes) = linked_screen else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };

        let mut env = lp::LayoutResponse::new();
        let lfh = spec
            .get("lfh")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("lfh_{screen_id}"));
        env.set_lfh(lfh.as_str());
        env.set_visual_tree(linked_bytes.as_slice());
        if let Some(sh) = spec.get("styles_hash").and_then(Value::as_str) {
            env.set_styles_hash(sh);
        }
        if let Some(th) = spec.get("tokens_hash").and_then(Value::as_str) {
            env.set_tokens_hash(th);
        }
        if let Some(pth) = spec
            .get("platform_tokens_hashes")
            .or_else(|| spec.get("platform_tokens_hash"))
            .and_then(Value::as_object)
        {
            for (plat, h_val) in pth {
                if let Some(h_str) = h_val.as_str() {
                    match plat.as_str() {
                        "android" => env.platform_tokens_hashes_mut().set_android(h_str),
                        "ios" => env.platform_tokens_hashes_mut().set_ios(h_str),
                        "macos" => env.platform_tokens_hashes_mut().set_macos(h_str),
                        "web" => env.platform_tokens_hashes_mut().set_web(h_str),
                        "flutter" => env.set_tokens_hash(h_str),
                        _ => {}
                    }
                }
            }
        }
        if let Some(ds) = spec.get("dynamic_state") {
            if let Ok(ds_bytes) = serde_json::to_vec(ds) {
                env.set_dynamic_state(ds_bytes);
                let _ = aether_literal_json::attach_layout_state_delta(&mut env);
            }
        }
        let out = env.serialize().ok().map(|b| b.to_vec());
        write_optional_bytes_result(out, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

/// Builds a serialized native asset protobuf (`lp::StyleTable` when `kind` is
/// `"style_table"`, or `lp::DesignTokens` when `kind` is `"tokens"`) stamped
/// with `hash` (`styles_hash` / `token_hash`) so `c_aether_ingest_fetched_native_asset`
/// verifies and activates it.
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_build_native_asset_pb(
    kind_ptr: *const u8,
    kind_len: usize,
    hash_ptr: *const u8,
    hash_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let kind = std::str::from_utf8(slice_from_raw(kind_ptr, kind_len)).unwrap_or("");
        let hash = std::str::from_utf8(slice_from_raw(hash_ptr, hash_len)).unwrap_or("");
        let out = match kind {
            "style_table" => {
                let mut st = lp::StyleTable::new();
                st.set_styles_hash(hash);
                st.serialize().ok().map(|b| b.to_vec())
            }
            "tokens" => {
                let mut dt = lp::DesignTokens::new();
                dt.set_token_hash(hash);
                dt.serialize().ok().map(|b| b.to_vec())
            }
            _ => None,
        };
        write_optional_bytes_result(out, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

/// Encodes a JSON array of `StatePatchOperation` specs
/// (`[{"op":"replace"|"add"|"remove"|"clear","path":"...","value":...}]`, matching
/// `conformance/testdata/state_semantics_corpus.json`) into serialized
/// `StateDelta` protobuf bytes.
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_encode_state_delta_json(
    json_ptr: *const u8,
    json_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = slice_from_raw(json_ptr, json_len);
        let Ok(Value::Array(ops)) = serde_json::from_slice::<Value>(raw) else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };
        let mut delta = lp::StateDelta::new();
        for op_spec in &ops {
            let mut op = lp::StatePatchOperation::new();
            let kind =
                op_spec.get("op").and_then(Value::as_str).unwrap_or("replace").to_ascii_lowercase();
            let op_enum = match kind.as_str() {
                "replace" => lp::PatchOpType::PatchOpReplace,
                "add" => lp::PatchOpType::PatchOpAdd,
                "remove" => lp::PatchOpType::PatchOpRemove,
                "move" => lp::PatchOpType::PatchOpMove,
                _ => lp::PatchOpType::PatchOpReplace,
            };
            op.set_op(op_enum);
            if let Some(path) = op_spec.get("path").and_then(Value::as_str) {
                op.set_state_path(path);
            }
            if let Some(val) = op_spec.get("value") {
                op.set_value(aether_literal_json::json_to_literal_value(val));
            }
            delta.operations_mut().push(op);
        }
        let out = delta.serialize().ok().map(|b| b.to_vec());
        write_optional_bytes_result(out, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

/// Encodes a JSON resource response body into an `application/x-protobuf`
/// `LayoutResponse` carrying `resource_state_delta`, matching the server's
/// native protobuf resource wire format.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_aether_dev_encode_resource_pb(
    body_json_ptr: *const u8,
    body_json_len: usize,
    id_ptr: *const u8,
    id_len: usize,
    append_key_ptr: *const u8,
    append_key_len: usize,
    cursor_key_ptr: *const u8,
    cursor_key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = slice_from_raw(body_json_ptr, body_json_len);
        let Ok(body) = serde_json::from_slice::<Value>(raw) else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };
        let id = std::str::from_utf8(slice_from_raw(id_ptr, id_len)).unwrap_or("");
        let append_key =
            std::str::from_utf8(slice_from_raw(append_key_ptr, append_key_len)).unwrap_or("");
        let cursor_key =
            std::str::from_utf8(slice_from_raw(cursor_key_ptr, cursor_key_len)).unwrap_or("");
        let delta = aether_literal_json::resource_state_delta(&body, id, append_key, cursor_key);
        let out = aether_literal_json::layout_response_bytes_with_delta(delta).ok();
        write_optional_bytes_result(out, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

fn build_styled_run_from_json(
    r: &Value,
    concat_text: &mut String,
    cursor_utf16: &mut i32,
) -> lp::StyledRun {
    let mut sr = lp::StyledRun::new();
    if let Some(t) = r.get("text").and_then(Value::as_str) {
        let len_u16 = t.encode_utf16().count() as i32;
        sr.set_start_index(*cursor_utf16);
        sr.set_length(len_u16);
        concat_text.push_str(t);
        *cursor_utf16 += len_u16;
    }
    if let Some(si) = r.get("start_index").and_then(Value::as_i64) {
        sr.set_start_index(si as i32);
    }
    if let Some(len) = r.get("length").and_then(Value::as_i64) {
        sr.set_length(len as i32);
    }
    if let Some(fs) = r.get("font_size").and_then(Value::as_f64) {
        sr.set_font_size(fs);
    }
    if let Some(fc) = r
        .get("font_color")
        .or_else(|| r.get("color_argb"))
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|u| u as i64)))
    {
        sr.set_font_color(fc);
    }
    if let Some(bg) = r
        .get("background_color")
        .or_else(|| r.get("background_argb"))
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|u| u as i64)))
    {
        sr.set_background_color(bg);
    }
    if let Some(rad) = r.get("background_radius").and_then(Value::as_f64) {
        sr.set_background_radius(rad as f32);
    }
    if let Some(lu) = r.get("link_url").and_then(Value::as_str) {
        sr.set_link_url(lu);
    }
    if let Some(it) = r.get("italic").and_then(Value::as_bool) {
        sr.set_italic(it);
    }
    if let Some(w) = r.get("weight").or_else(|| r.get("font_weight")).and_then(Value::as_i64) {
        sr.set_weight(w as i32);
    }
    if let Some(ul) = r.get("underline").and_then(Value::as_str) {
        sr.set_underline(ul);
    }
    if let Some(st) = r.get("strikethrough").and_then(Value::as_bool) {
        sr.set_strikethrough(st);
    }
    if let Some(ms) = r.get("monospace").and_then(Value::as_bool) {
        sr.set_monospace(ms);
    }
    if let Some(ls) =
        r.get("letter_spacing").or_else(|| r.get("letter_spacing_dp")).and_then(Value::as_f64)
    {
        sr.set_letter_spacing(ls as f32);
    }
    if let Some(ff) = r.get("font_family").and_then(Value::as_str) {
        sr.set_font_family(ff);
    }
    if let Some(ds) = r.get("decoration_style").and_then(Value::as_str) {
        let dstyle = match ds.trim().to_ascii_lowercase().as_str() {
            "solid" => lp::TextDecorationStyle::Solid,
            "dotted" => lp::TextDecorationStyle::Dotted,
            "dashed" => lp::TextDecorationStyle::Dashed,
            "double" => lp::TextDecorationStyle::Double,
            "wavy" => lp::TextDecorationStyle::Wavy,
            _ => lp::TextDecorationStyle::Unspecified,
        };
        sr.set_decoration_style(dstyle);
    }
    if r.get("sub").and_then(Value::as_bool) == Some(true) {
        sr.set_semantic_tag(lp::SemanticTag::Sub);
    } else if r.get("sup").and_then(Value::as_bool) == Some(true) {
        sr.set_semantic_tag(lp::SemanticTag::Sup);
    } else if let Some(stag) = r.get("semantic_tag").and_then(Value::as_str) {
        let tag = match stag.trim().to_ascii_lowercase().as_str() {
            "sub" => lp::SemanticTag::Sub,
            "sup" => lp::SemanticTag::Sup,
            "code" => lp::SemanticTag::Code,
            "mark" => lp::SemanticTag::Mark,
            "small" => lp::SemanticTag::Small,
            "a" => lp::SemanticTag::A,
            _ => lp::SemanticTag::Unspecified,
        };
        sr.set_semantic_tag(tag);
    }
    if let Some(fvs) = r.get("font_variations").and_then(Value::as_array) {
        for fv in fvs {
            if let (Some(tag), Some(val)) =
                (fv.get("tag").and_then(Value::as_str), fv.get("value").and_then(Value::as_f64))
            {
                let mut item = lp::FontVariation::new();
                item.set_tag(tag);
                item.set_value(val as f32);
                sr.font_variations_mut().push(item);
            }
        }
    }
    if let Some(att_obj) = r.get("attachment").and_then(Value::as_object) {
        let mut att = lp::InlineAttachment::new();
        if let Some(url) = att_obj.get("url").and_then(Value::as_str) {
            att.set_url(url);
        }
        if let Some(alt) = att_obj.get("alt").and_then(Value::as_str) {
            att.set_alt(alt);
        }
        if let Some(w) = att_obj.get("width_dp").and_then(Value::as_f64) {
            att.width_mut().set_dp(w as f32);
        }
        if let Some(h) = att_obj.get("height_dp").and_then(Value::as_f64) {
            att.height_mut().set_dp(h as f32);
        }
        if let Some(al) = att_obj.get("align").and_then(Value::as_str) {
            let align = match al.trim().to_ascii_lowercase().as_str() {
                "bottom" => lp::InlineAttachmentAlign::Bottom,
                "baseline" => lp::InlineAttachmentAlign::Baseline,
                "center" => lp::InlineAttachmentAlign::Center,
                _ => lp::InlineAttachmentAlign::Unspecified,
            };
            att.set_align(align);
        }
        sr.set_attachment(att);
    }
    if let Some(acts) = r.get("actions").and_then(Value::as_array) {
        for a in acts {
            sr.actions_mut().push(build_action_from_json(a));
        }
    }
    sr
}

fn build_animation_from_json(anim: &serde_json::Map<String, Value>) -> lp::AnimationConfig {
    let mut cfg = lp::AnimationConfig::new();
    if let Some(n) = anim.get("name").and_then(Value::as_str) {
        cfg.set_name(n);
    }
    if let Some(d) = anim.get("duration_ms").and_then(Value::as_i64) {
        cfg.set_duration_ms(d as i32);
    }
    if let Some(dl) = anim.get("delay_ms").and_then(Value::as_i64) {
        cfg.set_delay_ms(dl as i32);
    }
    if let Some(c) = anim.get("curve").and_then(Value::as_str) {
        cfg.set_curve(c);
    }
    if let Some(rc) = anim.get("repeat_count").and_then(Value::as_i64) {
        cfg.set_repeat_count(rc as i32);
    }
    if let Some(rm) = anim.get("repeat_mode").and_then(Value::as_str) {
        let mode = match rm.trim().to_ascii_lowercase().as_str() {
            "once" => lp::AnimationRepeatMode::Once,
            "loop" | "infinite" => lp::AnimationRepeatMode::Infinite,
            "count" => lp::AnimationRepeatMode::Count,
            _ => lp::AnimationRepeatMode::Unspecified,
        };
        cfg.set_repeat_mode(mode);
    }
    if let Some(dir) = anim.get("direction").and_then(Value::as_str) {
        let d = match dir.trim().to_ascii_lowercase().as_str() {
            "reverse" => lp::AnimationDirection::Reverse,
            "alternate" => lp::AnimationDirection::Alternate,
            "alternate-reverse" | "alternate_reverse" => lp::AnimationDirection::AlternateReverse,
            _ => lp::AnimationDirection::Normal,
        };
        cfg.set_direction(d);
    }
    if let Some(tsk) = anim.get("trigger_state_key").and_then(Value::as_str) {
        cfg.set_trigger_state_key(tsk);
    }
    if let Some(aom) = anim.get("animate_on_mount").and_then(Value::as_bool) {
        cfg.set_animate_on_mount(aom);
    }
    if let Some(aou) = anim.get("animate_on_unmount").and_then(Value::as_bool) {
        cfg.set_animate_on_unmount(aou);
    }
    if let Some(sp) = anim.get("spring") {
        apply_spring_json(sp, cfg.spring_mut());
    }
    if let Some(tracks) = anim.get("tracks").and_then(Value::as_array) {
        for t in tracks {
            let mut tr = lp::AnimationTrack::new();
            if let Some(p_str) = t.get("property").and_then(Value::as_str) {
                let p = match p_str.trim().to_ascii_lowercase().as_str() {
                    "opacity" => lp::AnimatedPropertyType::AnimatedPropertyOpacity,
                    "background_color" | "background-color" => {
                        lp::AnimatedPropertyType::AnimatedPropertyBackgroundColor
                    }
                    "translation_x" | "translate_x" => {
                        lp::AnimatedPropertyType::AnimatedPropertyTranslationX
                    }
                    "translation_y" | "translate_y" => {
                        lp::AnimatedPropertyType::AnimatedPropertyTranslationY
                    }
                    "scale" => lp::AnimatedPropertyType::AnimatedPropertyScale,
                    "scale_x" => lp::AnimatedPropertyType::AnimatedPropertyScaleX,
                    "scale_y" => lp::AnimatedPropertyType::AnimatedPropertyScaleY,
                    "rotation_deg" | "rotate" => {
                        lp::AnimatedPropertyType::AnimatedPropertyRotationDeg
                    }
                    "bounds_x" => lp::AnimatedPropertyType::AnimatedPropertyBoundsX,
                    "bounds_y" => lp::AnimatedPropertyType::AnimatedPropertyBoundsY,
                    "bounds_width" => lp::AnimatedPropertyType::AnimatedPropertyBoundsWidth,
                    "bounds_height" => lp::AnimatedPropertyType::AnimatedPropertyBoundsHeight,
                    "text_color" => lp::AnimatedPropertyType::AnimatedPropertyTextColor,
                    _ => lp::AnimatedPropertyType::AnimatedPropertyUnspecified,
                };
                tr.set_property(p);
            }
            if let Some(pn) = t.get("property_name").and_then(Value::as_str) {
                tr.set_property_name(pn);
            }
            if let Some(d) = t.get("duration_ms").and_then(Value::as_i64) {
                tr.set_duration_ms(d as i32);
            }
            if let Some(dl) = t.get("delay_ms").and_then(Value::as_i64) {
                tr.set_delay_ms(dl as i32);
            }
            if let Some(c) = t.get("curve").and_then(Value::as_str) {
                tr.set_curve(c);
            }
            if let Some(toc) = t.get("transition_on_change").and_then(Value::as_bool) {
                tr.set_transition_on_change(toc);
            }
            if let Some(aom) = t.get("animate_on_mount").and_then(Value::as_bool) {
                tr.set_animate_on_mount(aom);
            }
            if let Some(ef) = t.get("enter_from").and_then(Value::as_f64) {
                tr.set_enter_from(ef as f32);
            }
            if let Some(aou) = t.get("animate_on_unmount").and_then(Value::as_bool) {
                tr.set_animate_on_unmount(aou);
            }
            if let Some(et) = t.get("exit_to").and_then(Value::as_f64) {
                tr.set_exit_to(et as f32);
            }
            if let Some(f) = t.get("enter_from_fraction").and_then(Value::as_bool) {
                tr.set_enter_from_fraction(f);
            }
            if let Some(f) = t.get("exit_to_fraction").and_then(Value::as_bool) {
                tr.set_exit_to_fraction(f);
            }
            if let Some(sp) = t.get("spring") {
                apply_spring_json(sp, tr.spring_mut());
            }
            if let Some(bo) = t.get("bounds_origin").and_then(Value::as_str) {
                if bo.eq_ignore_ascii_case("root") {
                    tr.set_bounds_origin(lp::BoundsOrigin::Root);
                }
            }
            if let Some(stops) = t.get("stops").and_then(Value::as_array) {
                for s in stops {
                    let mut ks = lp::KeyframeStop::new();
                    if let Some(off) = s.get("offset").and_then(Value::as_f64) {
                        ks.set_offset(off as f32);
                    }
                    if let Some(fv) = s.get("float_value").and_then(Value::as_f64) {
                        ks.set_float_value(fv as f32);
                    }
                    if let Some(ca) = s.get("color_argb").and_then(Value::as_u64) {
                        ks.color_value_mut().set_argb(ca as u32);
                    }
                    if let Some(rv) = s.get("raw_value").and_then(Value::as_str) {
                        ks.set_raw_value(rv);
                    }
                    tr.stops_mut().push(ks);
                }
            }
            cfg.tracks_mut().push(tr);
        }
    }
    cfg
}

/// Encodes a JSON `Command`, `Action`, `Expr`, `UINode`, or `DesignTokens`
/// into serialized protobuf bytes (`kind`: 0=Command, 1=Action, 2=Expr,
/// 3=LiteralValue, 6=UINode/SvgScene, 7=DesignTokens).
#[no_mangle]
pub unsafe extern "C" fn c_aether_dev_encode_proto_json(
    kind: i32,
    json_ptr: *const u8,
    json_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = slice_from_raw(json_ptr, json_len);
        let Ok(spec) = serde_json::from_slice::<Value>(raw) else {
            return write_optional_bytes_result(None, out_buf, buf_cap);
        };
        let out = match kind {
            0 => build_command_from_json(&spec).serialize().ok().map(|b| b.to_vec()),
            1 => build_action_from_json(&spec).serialize().ok().map(|b| b.to_vec()),
            2 => build_expr_from_json(&spec).serialize().ok().map(|b| b.to_vec()),
            3 => aether_literal_json::json_to_literal_value(&spec)
                .serialize()
                .ok()
                .map(|b| b.to_vec()),
            6 => build_node_from_json(&spec).serialize().ok().map(|b| b.to_vec()),
            7 => {
                let mut dt = lp::DesignTokens::new();
                if let Some(th) = spec.get("token_hash").and_then(Value::as_str) {
                    dt.set_token_hash(th);
                }
                if let Some(faces) = spec.get("font_faces").and_then(Value::as_array) {
                    for f in faces {
                        let mut ff = lp::FontFace::new();
                        if let Some(fam) = f.get("family").and_then(Value::as_str) {
                            ff.set_family(fam);
                        }
                        if let Some(src) = f.get("src").and_then(Value::as_str) {
                            ff.set_src(src);
                        }
                        if let Some(w) = f.get("weight").and_then(Value::as_i64) {
                            ff.set_weight(w as i32);
                        }
                        if let Some(mw) = f.get("max_weight").and_then(Value::as_i64) {
                            ff.set_max_weight(mw as i32);
                        }
                        if let Some(it) = f.get("italic").and_then(Value::as_bool) {
                            ff.set_italic(it);
                        }
                        dt.font_faces_mut().push(ff);
                    }
                }
                dt.serialize().ok().map(|b| b.to_vec())
            }
            8 => {
                let mut p = lp::PatchEntitiesParams::new();
                if let Some(patches) = spec.get("patches").and_then(Value::as_array) {
                    for item in patches {
                        let mut ep = lp::EntityPatch::new();
                        let k = item.get("kind").and_then(Value::as_i64).unwrap_or(1) as i32;
                        ep.set_kind(lp::entity_patch::Kind::from(k));
                        if let Some(et) = item
                            .get("type")
                            .or_else(|| item.get("entity_type"))
                            .and_then(Value::as_str)
                        {
                            ep.set_entity_type(et);
                        }
                        if let Some(eid) =
                            item.get("id").or_else(|| item.get("entity_id")).and_then(Value::as_str)
                        {
                            ep.set_entity_id(eid);
                        }
                        if let Some(rb) = item.get("rollback_id").and_then(Value::as_str) {
                            ep.set_rollback_id(rb);
                        }
                        if let Some(fields) = item.get("fields").and_then(Value::as_object) {
                            for (fk, fv) in fields {
                                let mut ef = lp::EntityField::new();
                                ef.set_name(fk.as_str());
                                ef.set_value_expr(build_expr_from_json(fv));
                                ep.fields_mut().push(ef);
                            }
                        }
                        p.patches_mut().push(ep);
                    }
                }
                p.serialize().ok().map(|b| b.to_vec())
            }
            _ => None,
        };
        write_optional_bytes_result(out, out_buf, buf_cap)
    }))
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protobuf::Parse as _;

    #[test]
    fn builds_and_links_screen_fixture_json() {
        let spec = serde_json::json!({
            "screen_id": "counter_screen",
            "title": "Counter",
            "initial_state": { "count": 42 },
            "root": {
                "id": "root_stack",
                "type": "STACK",
                "style": { "flexDirection": "row", "gap": "12px", "padding": "8px" },
                "children": [
                    { "id": "lbl", "type": "TEXT", "text_value": "Hello" }
                ]
            }
        });
        let raw = serde_json::to_vec(&spec).unwrap();
        let mut out = vec![0u8; 4096];
        let n = unsafe {
            c_aether_dev_build_layout_response_json(
                raw.as_ptr(),
                raw.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert!(n > 0);
        let resp = lp::LayoutResponse::parse(&out[..n as usize]).unwrap();
        let screen = lp::UIScreen::parse(resp.visual_tree()).unwrap();
        assert_eq!(screen.screen_id().to_str().unwrap(), "counter_screen");
        assert_ne!(screen.root().style(), 0);
        let mut table_buf = vec![0u8; 4096];
        let tn = unsafe { c_aether_dev_style_table_bytes(table_buf.as_mut_ptr(), table_buf.len()) };
        assert!(tn > 0);
    }
}

/// A fixture `spring` object (STATE_SEMANTICS.md §30): `preset` (wire number), and optional
/// `stiffness`, `damping_ratio`, `mass`, `rest_threshold`.
fn apply_spring_json(sp: &Value, mut out: lp::SpringSpecMut<'_>) {
    if let Some(p) = sp.get("preset").and_then(Value::as_i64) {
        out.set_preset(lp::SpringPreset::from(p as i32));
    }
    if let Some(v) = sp.get("stiffness").and_then(Value::as_f64) {
        out.set_stiffness(v as f32);
    }
    if let Some(v) = sp.get("damping_ratio").and_then(Value::as_f64) {
        out.set_damping_ratio(v as f32);
    }
    if let Some(v) = sp.get("mass").and_then(Value::as_f64) {
        out.set_mass(v as f32);
    }
    if let Some(v) = sp.get("rest_threshold").and_then(Value::as_f64) {
        out.set_rest_threshold(v as f32);
    }
}
