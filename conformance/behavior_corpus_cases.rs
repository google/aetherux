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

//! The runtime command cases of `client_behavior_corpus.json` (cross-platform parity plan,
//! Workstream 2): every `CommandType` with positive, edge and untrusted-route cases, built here
//! and serialized into the corpus by `behavior_conformance_test.rs`.
//!
//! Timing: a case that waits for a timer or a request asserts the outcome after the runners
//! settle. A case that asserts something must *not* happen later also schedules a [`sentinel`]
//! write with a later deadline and expects it, so the runner keeps pumping until every earlier
//! deadline has passed.

use super::{
    base64_encode, build_screen_with_button_commands, cmd_conditional, cmd_set_state_lit,
    cmd_toggle_state, expr_call, expr_ident, lit_bool, lit_int, lit_str, BehaviorCase,
    HostFunctionSpec, MockHttpResponse, RepeaterCheckSpec, TriggerSpec, ABSENT,
};
use aether_web_ssr::expr_rust_proto::{expr as pexpr, Constant as ExprConstant, Expr};
use aether_web_ssr::layout_rust_proto::{
    auth_params, clipboard_params, dialog_params, entity_patch, notifications_params,
    ActionResponseMode, AuthParams, BatchParams, CancelTimerParams, ClipboardParams, Command,
    CommandList, CommandType, DelayedCommandParams, DialogParams, EntityBinding, EntityField,
    EntityPatch, FetchResourceParams, FilterInfo, FocusNodeParams, ForEachParams, HapticParams,
    HapticPattern, HttpMethod, InvokeHostFunctionParams, LetBinding, LetParams, LiteralList,
    LiteralValue, MatchMode, MediaCommand, MediaControlParams, NavigateParams, NodeType,
    NotificationsParams, ParallelCommandParams, PatchEntitiesParams, RepeaterInfo,
    ServerActionParams, SetLocaleParams, SetMetadataParams, SetStateParams, SetTimerParams,
    ShareParams, ToggleClassParams, UINode, UIScreen,
};
use protobuf::Serialize;
use std::collections::BTreeMap;

/// Every mocked request goes to this origin, so URL resolution never depends on a platform's
/// configured base URL.
const API: &str = "https://api.example.test";

/// Deadline of the [`sentinel`] write: later than every other timer a case schedules.
const SENTINEL_MS: i32 = 600;

// --- Expressions -------------------------------------------------------------------------------

fn e_const(f: impl FnOnce(&mut ExprConstant)) -> Expr {
    let mut c = ExprConstant::new();
    f(&mut c);
    let mut e = Expr::new();
    e.set_const_expr(c);
    e
}

fn e_int(n: i64) -> Expr {
    e_const(|c| c.set_int64_value(n))
}

fn e_str(s: &str) -> Expr {
    e_const(|c| c.set_string_value(s))
}

fn e_list(items: Vec<Expr>) -> Expr {
    let mut l = pexpr::CreateList::new();
    for i in items {
        l.elements_mut().push(i);
    }
    let mut e = Expr::new();
    e.set_list_expr(l);
    e
}

fn e_struct(entries: Vec<(&str, Expr)>) -> Expr {
    let mut s = pexpr::CreateStruct::new();
    for (k, v) in entries {
        let mut entry = pexpr::create_struct::Entry::new();
        entry.set_field_key(k);
        entry.set_value(v);
        s.entries_mut().push(entry);
    }
    let mut e = Expr::new();
    e.set_struct_expr(s);
    e
}

fn e_add(a: Expr, b: Expr) -> Expr {
    expr_call("_+_", vec![a, b])
}

fn e_ternary(c: Expr, a: Expr, b: Expr) -> Expr {
    expr_call("_?_:_", vec![c, a, b])
}

// --- Commands ----------------------------------------------------------------------------------

fn cmd(t: CommandType) -> Command {
    let mut c = Command::new();
    c.set_type(t);
    c
}

fn set_lit(key: &str, value: &str) -> Command {
    cmd_set_state_lit(key, lit_str(value))
}

fn set_expr(key: &str, value: Expr) -> Command {
    let mut c = cmd(CommandType::SetState);
    let mut p = SetStateParams::new();
    p.set_key(key);
    p.set_value_expr(value);
    c.set_set_state_params(p);
    c
}

fn set_key_expr(key: Expr, value: &str) -> Command {
    let mut c = cmd(CommandType::SetState);
    let mut p = SetStateParams::new();
    p.set_key_expr(key);
    p.set_value(lit_str(value));
    c.set_set_state_params(p);
    c
}

fn delayed(ms: i32, inner: Command) -> Command {
    let mut c = cmd(CommandType::Delayed);
    let mut p = DelayedCommandParams::new();
    p.set_delay_ms(ms);
    p.set_command(inner);
    c.set_delayed_command_params(p);
    c
}

fn delayed_expr(ms: Expr, inner: Command) -> Command {
    let mut c = cmd(CommandType::Delayed);
    let mut p = DelayedCommandParams::new();
    p.set_delay_ms_expr(ms);
    p.set_command(inner);
    c.set_delayed_command_params(p);
    c
}

/// Writes `sentinel = "done"` after [`SENTINEL_MS`].
fn sentinel() -> Command {
    delayed(SENTINEL_MS, set_lit("sentinel", "done"))
}

fn set_timer(id: &str, ms: i32, repeat: bool, cmds: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::SetTimer);
    let mut p = SetTimerParams::new();
    p.set_timer_id(id);
    p.set_interval_ms(ms);
    p.set_repeat(repeat);
    for x in cmds {
        p.commands_mut().push(x);
    }
    c.set_set_timer_params(p);
    c
}

fn cancel_timer(id: &str) -> Command {
    let mut c = cmd(CommandType::CancelTimer);
    let mut p = CancelTimerParams::new();
    p.set_timer_id(id);
    c.set_cancel_timer_params(p);
    c
}

fn let_cmd(bindings: Vec<(&str, Expr)>, cmds: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::Let);
    let mut p = LetParams::new();
    for (name, value) in bindings {
        let mut b = LetBinding::new();
        b.set_name(name);
        b.set_value_expr(value);
        p.bindings_mut().push(b);
    }
    for x in cmds {
        p.commands_mut().push(x);
    }
    c.set_let_params(p);
    c
}

fn for_each(list: Expr, item: &str, index: &str, cmds: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::ForEach);
    let mut p = ForEachParams::new();
    p.set_list_expr(list);
    p.set_item_binding(item);
    p.set_index_binding(index);
    for x in cmds {
        p.commands_mut().push(x);
    }
    c.set_for_each_params(p);
    c
}

fn batch(cmds: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::Batch);
    let mut p = BatchParams::new();
    for x in cmds {
        p.commands_mut().push(x);
    }
    c.set_batch_params(p);
    c
}

fn parallel(cmds: Vec<Command>, on_success: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::Parallel);
    let mut p = ParallelCommandParams::new();
    for x in cmds {
        p.commands_mut().push(x);
    }
    for x in on_success {
        p.on_success_mut().push(x);
    }
    c.set_parallel_command_params(p);
    c
}

fn server_action(path: &str, f: impl FnOnce(&mut ServerActionParams)) -> Command {
    let mut c = cmd(CommandType::ServerAction);
    let mut p = ServerActionParams::new();
    p.set_url(format!("{API}{path}"));
    f(&mut p);
    c.set_server_action_params(p);
    c
}

fn fetch_resource(id: &str, path: &str, f: impl FnOnce(&mut FetchResourceParams)) -> Command {
    let mut c = cmd(CommandType::FetchResource);
    let mut p = FetchResourceParams::new();
    p.set_resource_id(id);
    p.set_url(format!("{API}{path}"));
    f(&mut p);
    c.set_fetch_resource_params(p);
    c
}

fn haptic(pattern: HapticPattern, duration_ms: i32) -> Command {
    let mut c = cmd(CommandType::Haptic);
    let mut p = HapticParams::new();
    p.set_pattern(pattern);
    p.set_duration_ms(duration_ms);
    if duration_ms > 0 {
        p.set_intensity(0.5);
    }
    c.set_haptic_params(p);
    c
}

fn clipboard_write(f: impl FnOnce(&mut ClipboardParams)) -> Command {
    let mut c = cmd(CommandType::Clipboard);
    let mut p = ClipboardParams::new();
    p.set_action(clipboard_params::Action::Write);
    f(&mut p);
    c.set_clipboard_params(p);
    c
}

fn share(text: &str, url: &str) -> Command {
    let mut c = cmd(CommandType::Share);
    let mut p = ShareParams::new();
    p.set_title("Shared");
    p.set_text(text);
    p.set_url(url);
    c.set_share_params(p);
    c
}

fn patch_entities(patches: Vec<EntityPatch>) -> Command {
    let mut c = cmd(CommandType::PatchEntities);
    let mut p = PatchEntitiesParams::new();
    for x in patches {
        p.patches_mut().push(x);
    }
    c.set_patch_entities_params(p);
    c
}

fn entity_merge(entity_type: &str, id: &str, fields: Vec<(&str, Expr)>) -> EntityPatch {
    let mut p = EntityPatch::new();
    p.set_kind(entity_patch::Kind::Merge);
    p.set_entity_type(entity_type);
    p.set_entity_id(id);
    for (name, value) in fields {
        let mut f = EntityField::new();
        f.set_name(name);
        f.set_value_expr(value);
        p.fields_mut().push(f);
    }
    p
}

fn entity_remove_fields(entity_type: &str, id: &str, fields: &[&str]) -> EntityPatch {
    let mut p = EntityPatch::new();
    p.set_kind(entity_patch::Kind::Merge);
    p.set_entity_type(entity_type);
    p.set_entity_id(id);
    for f in fields {
        p.remove_fields_mut().push(*f);
    }
    p
}

fn entity_delete(entity_type: &str, id: &str) -> EntityPatch {
    let mut p = EntityPatch::new();
    p.set_kind(entity_patch::Kind::Delete);
    p.set_entity_type(entity_type);
    p.set_entity_id(id);
    p
}

/// An `INVOKE_HOST_FUNCTION` with one argument (a single map entry, so the wire bytes never
/// depend on map iteration order).
fn invoke_host(function_id: &str, arg: &str, value: Expr) -> Command {
    let mut c = cmd(CommandType::InvokeHostFunction);
    let mut p = InvokeHostFunctionParams::new();
    p.set_function_id(function_id);
    p.args_mut().insert(arg, value.as_view());
    c.set_invoke_host_function_params(p);
    c
}

fn auth(op: auth_params::Op, on_success: Vec<Command>, on_error: Vec<Command>) -> Command {
    let mut c = cmd(CommandType::Auth);
    let mut p = AuthParams::new();
    p.set_op(op);
    for x in on_success {
        p.on_success_mut().push(x);
    }
    for x in on_error {
        p.on_error_mut().push(x);
    }
    c.set_auth_params(p);
    c
}

fn notifications(
    op: notifications_params::Op,
    on_success: Vec<Command>,
    on_error: Vec<Command>,
) -> Command {
    let mut c = cmd(CommandType::Notifications);
    let mut p = NotificationsParams::new();
    p.set_op(op);
    for x in on_success {
        p.on_success_mut().push(x);
    }
    for x in on_error {
        p.on_error_mut().push(x);
    }
    c.set_notifications_params(p);
    c
}

fn set_locale(tag: &str) -> Command {
    let mut c = cmd(CommandType::SetLocale);
    let mut p = SetLocaleParams::new();
    p.set_locale(tag);
    c.set_set_locale_params(p);
    c
}

fn set_locale_expr(tag: Expr) -> Command {
    let mut c = cmd(CommandType::SetLocale);
    let mut p = SetLocaleParams::new();
    p.set_locale_expr(tag);
    c.set_set_locale_params(p);
    c
}

fn navigate(f: impl FnOnce(&mut NavigateParams)) -> Command {
    let mut c = cmd(CommandType::Navigate);
    let mut p = NavigateParams::new();
    f(&mut p);
    c.set_navigate_params(p);
    c
}

fn media(target: &str, command: MediaCommand, f: impl FnOnce(&mut MediaControlParams)) -> Command {
    let mut c = cmd(CommandType::MediaControl);
    let mut p = MediaControlParams::new();
    p.set_target_node_id(target);
    p.set_command(command);
    f(&mut p);
    c.set_media_control_params(p);
    c
}

fn once_with_key(mut c: Command, key: &str) -> Command {
    c.set_once(true);
    c.set_once_key(e_str(key));
    c
}

/// `[SET l0, BATCH[SET l1, BATCH[SET l2, ...]]]`: `SET lk` runs at dispatch depth k.
fn nested_batch_chain(levels: usize) -> Vec<Command> {
    let mut inner: Option<Command> = None;
    for k in (1..levels).rev() {
        let mut cmds = vec![set_lit(&format!("l{k}"), "set")];
        cmds.extend(inner.take());
        inner = Some(batch(cmds));
    }
    let mut top = vec![set_lit("l0", "set")];
    top.extend(inner);
    top
}

// --- Screens and cases -------------------------------------------------------------------------

fn button_screen(button: &str, event: &str, cmds: Vec<Command>) -> UIScreen {
    build_screen_with_button_commands(
        &format!("{button}_screen"),
        "Conformance",
        button,
        event,
        cmds,
    )
}

/// The screen's wire bytes with `UIScreen.initial_state` entries appended one map entry at a
/// time, in a fixed order, so the bytes never depend on map iteration order.
fn with_typed_state(screen: &UIScreen, entries: Vec<(&str, LiteralValue)>) -> Vec<u8> {
    let mut pb = screen.serialize().unwrap();
    for (k, v) in entries {
        let mut entry_screen = UIScreen::new();
        entry_screen.initial_state_mut().insert(k, v.as_view());
        pb.extend_from_slice(&entry_screen.serialize().unwrap());
    }
    pb
}

fn lit_list(items: Vec<LiteralValue>) -> LiteralValue {
    let mut l = LiteralList::new();
    for i in items {
        l.items_mut().push(i);
    }
    let mut v = LiteralValue::new();
    v.set_list_value(l);
    v
}

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn strs(items: &[&str]) -> Option<Vec<String>> {
    Some(items.iter().map(|s| s.to_string()).collect())
}

/// A case whose trigger is `event` on the button `btn_<id>` of `pb`.
fn case_with(id: &str, description: &str, trusted: bool, event: &str, pb: Vec<u8>) -> BehaviorCase {
    let button = format!("btn_{id}");
    BehaviorCase {
        id: id.to_string(),
        description: description.to_string(),
        is_trusted: trusted,
        screen_pb_base64: base64_encode(&pb),
        trigger: Some(TriggerSpec { node_id: button.clone(), event: event.to_string() }),
        expected_web_ssr_substrings: vec![format!("id=\"{button}\"")],
        ..Default::default()
    }
}

/// A case whose `onClick` on `btn_<id>` runs `cmds`.
fn click_case(id: &str, description: &str, trusted: bool, cmds: Vec<Command>) -> BehaviorCase {
    let pb = button_screen(&format!("btn_{id}"), "onClick", cmds).serialize().unwrap();
    case_with(id, description, trusted, "onClick", pb)
}

fn ok_json(body: &str) -> Option<MockHttpResponse> {
    Some(MockHttpResponse { status: 200, body: body.to_string(), ..Default::default() })
}

pub(super) fn push_cases(cases: &mut Vec<BehaviorCase>) {
    push_set_state_cases(cases);
    push_timing_cases(cases);
    push_binding_cases(cases);
    push_dispatch_limit_cases(cases);
    push_request_cases(cases);
    push_entity_cases(cases);
    push_host_cases(cases);
    push_device_cases(cases);
    push_navigation_cases(cases);
    push_misc_command_cases(cases);
}

// --- SET_STATE / TOGGLE_STATE ------------------------------------------------------------------

fn push_set_state_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_set_state_value_expr_int_arithmetic";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![
                set_expr("count", e_add(expr_ident("state.count"), e_int(1))),
                // Reads the write before it (STATE_SEMANTICS.md §8, sequential write visibility).
                set_expr("doubled", expr_call("_*_", vec![expr_ident("state.count"), e_int(2)])),
            ],
        );
        let pb = with_typed_state(&screen, vec![("count", lit_int(4))]);
        let mut c = case_with(
            id,
            "SET_STATE value_expr 'state.count + 1' over a hydrated int, then 'state.count * 2' reads the write before it in the same action.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("count", "5"), ("doubled", "10")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["count"] = (((__ae_state?.count ?? null)) + (1))"#,
            r#"Aether.state["doubled"] = (((__ae_state?.count ?? 0)) * (2))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_state_value_expr_string_concat";
        let mut c = click_case(
            id,
            "SET_STATE value_expr concatenates string literals with a state string.",
            true,
            vec![set_expr(
                "greeting",
                e_add(e_add(e_str("Hello, "), expr_ident("state.first")), e_str("!")),
            )],
        );
        c.initial_state = map(&[("first", "Ada")]);
        c.expected_state = map(&[("greeting", "Hello, Ada!")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["greeting"] = ((("Hello, ") + ((__ae_state?.first ?? null))) + ("!"))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_state_value_expr_ternary";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![
                set_expr(
                    "theme",
                    e_ternary(expr_ident("state.dark"), e_str("dark"), e_str("light")),
                ),
                set_expr(
                    "density",
                    e_ternary(expr_ident("state.compact"), e_str("compact"), e_str("comfortable")),
                ),
            ],
        );
        let pb =
            with_typed_state(&screen, vec![("dark", lit_bool(true)), ("compact", lit_bool(false))]);
        let mut c = case_with(
            id,
            "SET_STATE value_expr ternaries select their then branch for a true bool and their else branch for a false one.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("theme", "dark"), ("density", "comfortable")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["theme"] = (((__ae_state?.dark ?? null)) ? ("dark") : ("light"))"#,
            r#"Aether.state["density"] = (((__ae_state?.compact ?? null)) ? ("compact") : ("comfortable"))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_state_value_expr_missing_key_fallbacks";
        let mut c = click_case(
            id,
            "SET_STATE value_expr reading a missing key: '??' falls back on null, '||' falls back on an empty string, and 'missing ?? 0' takes part in arithmetic.",
            true,
            vec![
                set_expr("nickname", expr_call("??", vec![expr_ident("state.nickname_raw"), e_str("guest")])),
                set_expr("display", expr_call("_||_", vec![expr_ident("state.empty_name"), e_str("anon")])),
                set_expr(
                    "visits",
                    e_add(expr_call("??", vec![expr_ident("state.missing_visits"), e_int(0)]), e_int(1)),
                ),
            ],
        );
        c.initial_state = map(&[("empty_name", "")]);
        c.expected_state = map(&[
            ("nickname_raw", ABSENT),
            ("nickname", "guest"),
            ("display", "anon"),
            ("visits", "1"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["nickname"] = (((__ae_state?.nickname_raw ?? null)) ?? ("guest"))"#,
            r#"Aether.state["display"] = (((__ae_state?.empty_name ?? null)) || ("anon"))"#,
            r#"Aether.state["visits"] = ((((__ae_state?.missing_visits ?? null)) ?? (0)) + (1))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_state_value_expr_list_and_object_as_json";
        let mut c = click_case(
            id,
            "SET_STATE value_expr producing a list or an object stores its JSON text, not JavaScript's toString ('a,b' / '[object Object]').",
            true,
            vec![
                set_expr("tags", e_list(vec![e_str("a"), e_str("b")])),
                set_expr("point", e_struct(vec![("x", e_int(1))])),
            ],
        );
        c.expected_state = map(&[("tags", r#"["a","b"]"#), ("point", r#"{"x":1}"#)]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["tags"] = (["a", "b"])"#,
            r#"Aether.state["point"] = ({x: 1})"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_state_key_expr_storage_only";
        let mut c = click_case(
            id,
            "SET_STATE key_expr (STATE_SEMANTICS.md §21) writes a dynamic 'storage.*' key and drops a dynamic key outside storage./session.",
            true,
            vec![
                set_key_expr(e_add(e_str("storage."), expr_ident("state.slot")), "dark"),
                set_key_expr(e_str("plain_dynamic_key"), "dropped"),
                set_lit("after", "ran"),
            ],
        );
        c.initial_state = map(&[("slot", "theme")]);
        c.expected_state =
            map(&[("storage.theme", "dark"), ("plain_dynamic_key", ABSENT), ("after", "ran")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __k = String((("storage.") + ((__ae_state?.slot ?? null))) ?? '');"#,
            r#"if (__k.startsWith('storage.') && window.Aether?.storage) { Aether.storage[__k.slice(8)] = "dark"; }"#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_set_state_key_expr_storage_sandboxed";
        let mut c = click_case(
            id,
            "On an untrusted route a dynamic 'storage.*' key_expr write is redirected to 'sandbox.storage.*' and the host's storage key is untouched.",
            false,
            vec![set_key_expr(e_add(e_str("storage."), expr_ident("state.slot")), "evil")],
        );
        c.initial_state = map(&[("slot", "theme"), ("storage.theme", "host")]);
        c.expected_state = map(&[("storage.theme", "host"), ("sandbox.storage.theme", "evil")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"if (__k.startsWith('storage.') && window.Aether?.storage) { Aether.storage[__k.slice(8)] = "evil"; }"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_set_state_reserved_keys_dropped";
        let mut c = click_case(
            id,
            "On an untrusted route SET_STATE and TOGGLE_STATE on renderer bookkeeping ('sys.*', '_aether*') are dropped while an ordinary key is written.",
            false,
            vec![
                set_lit("sys.screen_title", "Spoofed"),
                set_lit("_aether_known_routes.admin", "true"),
                cmd_toggle_state("sys.debug"),
                set_lit("ui_key", "written"),
            ],
        );
        c.initial_state = map(&[("sys.screen_title", "Host Title"), ("sys.debug", "false")]);
        c.expected_state = map(&[
            ("sys.screen_title", "Host Title"),
            ("_aether_known_routes.admin", ABSENT),
            ("sys.debug", "false"),
            ("ui_key", "written"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["sys.screen_title"] = "Spoofed""#,
            r#"Aether.state["ui_key"] = "written""#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_toggle_state_storage_reads_sandbox_copy";
        let mut c = click_case(
            id,
            "On an untrusted route TOGGLE_STATE on 'storage.flag' reads and writes the sandbox copy (absent, so false -> true), never the host's 'true'.",
            false,
            vec![cmd_toggle_state("storage.flag")],
        );
        c.initial_state = map(&[("storage.flag", "true")]);
        c.expected_state = map(&[("storage.flag", "true"), ("sandbox.storage.flag", "true")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"Aether.storage["flag"] = !Aether.storage["flag"]"#]);
        cases.push(c);
    }
}

// --- DELAYED / SET_TIMER / CANCEL_TIMER --------------------------------------------------------

fn push_timing_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_delayed_runs_after_dispatch";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_DELAYED schedules its child: right after dispatch only the synchronous command has run; once settled the delayed child has too.",
            true,
            vec![delayed(120, set_lit("fired", "yes")), set_lit("immediate", "yes")],
        );
        c.expected_state_immediate = map(&[("immediate", "yes"), ("fired", ABSENT)]);
        c.expected_state = map(&[("immediate", "yes"), ("fired", "yes")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"setTimeout(() => { if(window.Aether?.state) { Aether.state["fired"] = "yes"; }; }, 120)"#,
            r#"Aether.state["immediate"] = "yes""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_delayed_delay_ms_expr_and_negative_clamp";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![
                delayed_expr(expr_ident("state.wait_ms"), set_lit("expr_fired", "yes")),
                // A negative delay clamps to 0: still deferred, never run inline.
                delayed_expr(e_int(-500), set_lit("negative_fired", "yes")),
            ],
        );
        let pb = with_typed_state(&screen, vec![("wait_ms", lit_int(80))]);
        let mut c = case_with(
            id,
            "DELAYED delay_ms_expr reads its delay from state, and a negative delay clamps to 0 but is still deferred past the dispatch.",
            true,
            "onClick",
            pb,
        );
        c.expected_state_immediate = map(&[("expr_fired", ABSENT), ("negative_fired", ABSENT)]);
        c.expected_state = map(&[("expr_fired", "yes"), ("negative_fired", "yes")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Math.max(0, Number(((__ae_state?.wait_ms ?? null))) || 0)"#,
            r#"Math.max(0, Number((-500)) || 0)"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_delayed_children_run_in_deadline_order";
        let mut c = click_case(
            id,
            "Two DELAYED commands run in deadline order, not authoring order: the 200 ms child appends after the 60 ms child.",
            true,
            vec![
                delayed(200, set_expr("log", e_add(expr_ident("state.log"), e_str("B")))),
                delayed(60, set_expr("log", e_add(expr_ident("state.log"), e_str("A")))),
            ],
        );
        c.initial_state = map(&[("log", "_")]);
        c.expected_state = map(&[("log", "_AB")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["log"] = (((__ae_state?.log ?? null)) + ("B")); }; }, 200)"#,
            r#"Aether.state["log"] = (((__ae_state?.log ?? null)) + ("A")); }; }, 60)"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_delayed_depth_cap";
        let mut c = click_case(
            id,
            "On an untrusted route a DELAYED of 0 ms still runs (clamped up to 50 ms), a child nested two DELAYEDs deep (depth 2) runs, and one nested three deep (depth 3) is refused by the untrusted depth cap.",
            false,
            vec![
                delayed(0, set_lit("shallow", "yes")),
                delayed(0, delayed(0, set_lit("mid", "yes"))),
                delayed(0, delayed(0, delayed(0, set_lit("deep", "yes")))),
                sentinel(),
            ],
        );
        c.expected_state_immediate = map(&[("shallow", ABSENT)]);
        c.expected_state =
            map(&[("shallow", "yes"), ("mid", "yes"), ("deep", ABSENT), ("sentinel", "done")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"setTimeout(() => { setTimeout(() => { setTimeout(() => { if(window.Aether?.state) { Aether.state["deep"] = "yes"; }; }, 0); }, 0); }, 0)"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_timer_one_shot_runs_once";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![
                set_timer(
                    "conf_once",
                    60,
                    false,
                    vec![set_expr("ticks", e_add(expr_ident("state.ticks"), e_int(1)))],
                ),
                sentinel(),
            ],
        );
        let pb = with_typed_state(&screen, vec![("ticks", lit_int(0))]);
        let mut c = case_with(
            id,
            "COMMAND_TYPE_SET_TIMER without repeat runs its commands exactly once (STATE_SEMANTICS.md §11.2).",
            true,
            "onClick",
            pb,
        );
        c.expected_state_immediate = map(&[("ticks", "0")]);
        c.expected_state = map(&[("ticks", "1"), ("sentinel", "done")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"window.Aether?.setTimer?.("conf_once", 60, false, () => {"#]);
        cases.push(c);
    }
    {
        let id = "command_cancel_timer_before_it_fires";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_CANCEL_TIMER cancels a pending timer by id before it fires; cancelling an id that is not active is a no-op.",
            true,
            vec![
                set_timer("conf_cancel", 100, false, vec![set_lit("fired", "yes")]),
                cancel_timer("conf_cancel"),
                cancel_timer("conf_never_started"),
                sentinel(),
            ],
        );
        c.expected_state = map(&[("fired", ABSENT), ("sentinel", "done")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.setTimer?.("conf_cancel", 100, false,"#,
            r#"window.Aether?.cancelTimer?.("conf_cancel")"#,
            r#"window.Aether?.cancelTimer?.("conf_never_started")"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_timer_restart_same_id_replaces";
        let mut c = click_case(
            id,
            "Starting a SET_TIMER with the id of an active timer cancels the first: only the restarted timer runs.",
            true,
            vec![
                set_timer("conf_restart", 100, false, vec![set_lit("first", "yes")]),
                set_timer("conf_restart", 150, false, vec![set_lit("second", "yes")]),
                sentinel(),
            ],
        );
        c.expected_state = map(&[("first", ABSENT), ("second", "yes"), ("sentinel", "done")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.setTimer?.("conf_restart", 100, false,"#,
            r#"window.Aether?.setTimer?.("conf_restart", 150, false,"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_timer_repeat_until_cancelled";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![
                set_timer(
                    "conf_repeat",
                    40,
                    true,
                    vec![
                        set_expr("ticks", e_add(expr_ident("state.ticks"), e_int(1))),
                        cmd_conditional(
                            Some(expr_call("_>=_", vec![expr_ident("state.ticks"), e_int(3)])),
                            vec![cancel_timer("conf_repeat")],
                            vec![],
                        ),
                    ],
                ),
                sentinel(),
            ],
        );
        let pb = with_typed_state(&screen, vec![("ticks", lit_int(0))]);
        let mut c = case_with(
            id,
            "A repeating SET_TIMER runs every interval until a CANCEL_TIMER inside its own commands stops it at the third tick.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("ticks", "3"), ("sentinel", "done")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.setTimer?.("conf_repeat", 40, true, () => {"#,
            r#"__c = (((__ae_state?.ticks ?? null)) >= (3));"#,
            r#"window.Aether?.cancelTimer?.("conf_repeat")"#,
        ]);
        cases.push(c);
    }
}

// --- LET / FOR_EACH ----------------------------------------------------------------------------

fn push_binding_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_let_bindings_chain_and_shadow_state";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_LET (STATE_SEMANTICS.md §18.1): a binding sees the ones before it and shadows a state key of the same name for the nested commands only.",
            true,
            vec![
                let_cmd(
                    vec![
                        ("name", e_str("Bound")),
                        ("greeting", e_add(e_str("Hi "), expr_ident("name"))),
                    ],
                    vec![set_expr("out_greeting", expr_ident("greeting")), set_expr("out_name", expr_ident("name"))],
                ),
                set_expr("out_after", expr_ident("name")),
            ],
        );
        c.initial_state = map(&[("name", "State")]);
        c.expected_state = map(&[
            ("out_greeting", "Hi Bound"),
            ("out_name", "Bound"),
            ("out_after", "State"),
            ("name", "State"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"let name = null; try { name = ("Bound") ?? null; } catch (_) {}"#,
            r#"greeting = (("Hi ") + (name)) ?? null;"#,
            r#"Aether.state["out_after"] = ((__ae_state?.name ?? __ae_props?.name ?? null))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_for_each_list_literal_with_index";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_FOR_EACH runs its commands once per element in order with the item and index bound; each iteration sees the previous one's write.",
            true,
            vec![for_each(
                e_list(vec![e_str("a"), e_str("b"), e_str("c")]),
                "it",
                "i",
                vec![set_expr(
                    "log",
                    e_add(
                        e_add(expr_ident("state.log"), expr_ident("it")),
                        expr_call("String", vec![expr_ident("i")]),
                    ),
                )],
            )],
        );
        c.initial_state = map(&[("log", ">")]);
        c.expected_state = map(&[("log", ">a0b1c2")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"__l.slice(0, 256).forEach((it, i) => {"#,
            r#"Aether.state["log"] = ((((__ae_state?.log ?? null)) + (it)) + (String(i)))"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_for_each_over_hydrated_state_list";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![for_each(
                expr_ident("state.amounts"),
                "amount",
                "",
                vec![set_expr("total", e_add(expr_ident("state.total"), expr_ident("amount")))],
            )],
        );
        let pb = with_typed_state(
            &screen,
            vec![
                ("amounts", lit_list(vec![lit_int(2), lit_int(3), lit_int(5)])),
                ("total", lit_int(0)),
            ],
        );
        let mut c = case_with(
            id,
            "FOR_EACH over a hydrated state list sums its elements.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("total", "10")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"__l = ((__ae_state?.amounts ?? null));"#,
            r#"__l.slice(0, 256).forEach((amount) => {"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_for_each_non_list_runs_nothing";
        let mut c = click_case(
            id,
            "FOR_EACH whose list_expr is not a list (a string) runs nothing, and the next command still runs.",
            true,
            vec![
                for_each(expr_ident("state.not_a_list"), "x", "", vec![set_lit("loop_ran", "yes")]),
                set_lit("after", "ran"),
            ],
        );
        c.initial_state = map(&[("not_a_list", "abc")]);
        c.expected_state = map(&[("loop_ran", ABSENT), ("after", "ran")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"if (!Array.isArray(__l)) return;"#, r#"Aether.state["after"] = "ran""#]);
        cases.push(c);
    }
}

// --- Dispatch limits: depth, batch caps, PARALLEL, once, commands_ref --------------------------

fn push_dispatch_limit_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "untrusted_nested_batch_depth_cap";
        let mut c = click_case(
            id,
            "Dispatch depth (STATE_SEMANTICS.md §18): an action's commands run at depth 0 and each nested list one deeper; an untrusted route refuses depth 3, so SET l3 (four levels down) never runs.",
            false,
            nested_batch_chain(5),
        );
        c.expected_state =
            map(&[("l0", "set"), ("l1", "set"), ("l2", "set"), ("l3", ABSENT), ("l4", ABSENT)]);
        c.expected_web_action_js_substrings =
            strs(&[r#"Aether.state["l2"] = "set""#, r#"window.Aether?.beginBatch?.(); try {"#]);
        cases.push(c);
    }
    {
        let id = "command_nested_batch_trusted_depth_cap";
        let mut c = click_case(
            id,
            "A trusted route refuses dispatch past depth 16: in a chain of 18 nested lists SET l16 runs and SET l17 does not.",
            true,
            nested_batch_chain(18),
        );
        let mut expected: BTreeMap<String, String> =
            (0..=16).map(|k| (format!("l{k}"), "set".to_string())).collect();
        expected.insert("l17".to_string(), ABSENT.to_string());
        c.expected_state = expected;
        c.expected_web_action_js_substrings =
            strs(&[r#"Aether.state["l16"] = "set""#, r#"Aether.state["l17"] = "set""#]);
        cases.push(c);
    }
    {
        let id = "untrusted_batch_truncated_to_eight_commands";
        let mut c = click_case(
            id,
            "On an untrusted route a COMMAND_TYPE_BATCH runs at most SECURITY_MAX_ACTION_BATCH_UNTRUSTED (8) of its commands.",
            false,
            vec![batch((0..10).map(|i| set_lit(&format!("b{i}"), "set")).collect())],
        );
        let mut expected: BTreeMap<String, String> =
            (0..8).map(|i| (format!("b{i}"), "set".to_string())).collect();
        expected.insert("b8".to_string(), ABSENT.to_string());
        expected.insert("b9".to_string(), ABSENT.to_string());
        c.expected_state = expected;
        c.expected_web_action_js_substrings = strs(&[r#"Aether.state["b7"] = "set""#]);
        cases.push(c);
    }
    {
        let id = "command_parallel_on_success_after_all_children";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_PARALLEL runs on_success once, after every child (STATE_SEMANTICS.md §6), so on_success reads both children's writes.",
            true,
            vec![parallel(
                vec![set_lit("left", "L"), set_lit("right", "R")],
                vec![set_expr("joined", e_add(expr_ident("state.left"), expr_ident("state.right")))],
            )],
        );
        c.expected_state = map(&[("left", "L"), ("right", "R"), ("joined", "LR")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Promise.all([Promise.resolve().then(() => { if(window.Aether?.state) { Aether.state["left"] = "L"; }; })"#,
            r#".then(() => { if(window.Aether?.state) { Aether.state["joined"] = (((__ae_state?.left ?? null)) + ((__ae_state?.right ?? null))); }; })"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_once_key_fires_once_per_key";
        let mut c = click_case(
            id,
            "Command.once with once_key (STATE_SEMANTICS.md §12): the second command claiming the same key is skipped; a different key still runs.",
            true,
            vec![
                once_with_key(set_lit("winner", "first"), "conformance.once.shared"),
                once_with_key(set_lit("winner", "second"), "conformance.once.shared"),
                once_with_key(set_lit("other", "ran"), "conformance.once.other"),
            ],
        );
        c.expected_state = map(&[("winner", "first"), ("other", "ran")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.claimOnce?.(String(("conformance.once.shared"))) !== false"#,
            r#"window.Aether?.claimOnce?.(String(("conformance.once.other"))) !== false"#,
        ]);
        cases.push(c);
    }
    for (id, key, description, expected) in [
        (
            "command_commands_ref_runs_table_entry_after_commands",
            "greet",
            "Action.commands_ref (STATE_SEMANTICS.md §8) evaluates to a command-table key and runs that entry after the action's own commands, which it can read.",
            vec![("first", "inline"), ("ordered", "inline+table")],
        ),
        (
            "command_commands_ref_unknown_key_runs_nothing",
            "missing_entry",
            "Action.commands_ref naming a key the command table does not have runs nothing; the action's own commands still run.",
            vec![("first", "inline"), ("ordered", ABSENT)],
        ),
    ] {
        let button = format!("btn_{id}");
        let mut screen = button_screen(&button, "onClick", vec![set_lit("first", "inline")]);
        let mut root = screen.root().to_owned();
        let mut btn = root.children().get(0).unwrap().to_owned();
        let mut act = btn.actions().get(0).unwrap().to_owned();
        act.set_commands_ref(expr_ident("state.cmd_key"));
        btn.actions_mut().clear();
        btn.actions_mut().push(act);
        root.children_mut().clear();
        root.children_mut().push(btn);
        screen.set_root(root);
        let mut list = CommandList::new();
        list.commands_mut().push(set_expr("ordered", e_add(expr_ident("state.first"), e_str("+table"))));
        screen.command_table_mut().insert("greet", list.as_view());
        let mut c = case_with(id, description, true, "onClick", screen.serialize().unwrap());
        c.initial_state = map(&[("cmd_key", key)]);
        c.expected_state = map(&expected);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["first"] = "inline"; }; window.Aether?.runCommandsRef?.(((__ae_state?.cmd_key ?? null)), event)"#,
        ]);
        cases.push(c);
    }
}

// --- SERVER_ACTION / FETCH_RESOURCE ------------------------------------------------------------

fn push_request_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "untrusted_server_action_unallowlisted_blocked";
        let mut c = click_case(
            id,
            "On an untrusted route a SERVER_ACTION whose URL is not on the RPC allowlist is refused before anything is written or sent: no optimistic write, no error key, neither continuation; the next command runs.",
            false,
            vec![
                server_action("/save", |p| {
                    p.set_optimistic_state(e_struct(vec![("pending", e_str("yes"))]));
                    p.set_target_state_key("saved");
                    p.set_error_state_key("save_error");
                    p.on_success_mut().push(set_lit("branch", "success"));
                    p.on_error_mut().push(set_lit("branch", "error"));
                }),
                set_lit("after", "ran"),
                sentinel(),
            ],
        );
        c.mock_http_response = ok_json(r#"{"state_delta":{"leaked":"yes"},"result":"ok"}"#);
        c.expected_state = map(&[
            ("pending", ABSENT),
            ("saved", ABSENT),
            ("leaked", ABSENT),
            ("save_error", ABSENT),
            ("branch", ABSENT),
            ("after", "ran"),
            ("sentinel", "done"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"if (!__trusted && !window.Aether?.isRpcAllowed?.(__url)) { console.warn('[Aether] server action blocked: untrusted routes may only call allowlisted endpoints'); return Promise.resolve(); }"#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_server_action_success_applies_delta_then_target";
        let mut c = click_case(
            id,
            "A 2xx SERVER_ACTION with a JSON envelope (STATE_SEMANTICS.md §20) applies the state_delta, binds 'result' to target_state_key, then runs on_success.",
            true,
            vec![server_action("/save", |p| {
                p.set_target_state_key("save_result");
                p.set_error_state_key("save_error");
                p.on_success_mut().push(set_lit("branch", "success"));
                p.on_error_mut().push(set_lit("branch", "error"));
            })],
        );
        c.mock_http_response = ok_json(r#"{"state_delta":{"server_count":7},"result":"saved"}"#);
        c.expected_state = map(&[
            ("server_count", "7"),
            ("save_result", "saved"),
            ("save_error", ABSENT),
            ("branch", "success"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __v = window.Aether.applyServerActionBody(data, !!"save_result");"#,
            r#"Aether.state["branch"] = "success""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_server_action_http_error_rolls_back_optimistic";
        let screen = button_screen(
            &format!("btn_{id}"),
            "onClick",
            vec![server_action("/like", |p| {
                p.set_optimistic_state(e_struct(vec![(
                    "likes",
                    e_add(expr_ident("state.likes"), e_int(1)),
                )]));
                p.set_rollback_on_error(true);
                p.set_error_state_key("like_error");
                p.on_success_mut().push(set_lit("branch", "success"));
                p.on_error_mut()
                    .push(set_expr("branch", e_add(e_str("error:"), expr_ident("state.likes"))));
            })],
        );
        let pb = with_typed_state(&screen, vec![("likes", lit_int(10))]);
        let mut c = case_with(
            id,
            "A SERVER_ACTION's optimistic_state is visible right after dispatch; an HTTP 500 rolls it back, writes the canonical error and status (STATE_SEMANTICS.md §6) in the same batch, then runs on_error, which sees the restored value.",
            true,
            "onClick",
            pb,
        );
        c.mock_http_response = Some(MockHttpResponse {
            status: 500,
            body: r#"{"error":"boom"}"#.to_string(),
            latency_ms: 150,
            ..Default::default()
        });
        c.expected_state_immediate = map(&[("likes", "11"), ("like_error", ABSENT)]);
        c.expected_state = map(&[
            ("likes", "10"),
            ("like_error", "HTTP 500 Internal Server Error"),
            ("like_error_status", "500"),
            ("branch", "error:10"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __o = ({likes: ((__ae_state?.likes ?? null)) + (1)});"#,
            r#"for (const __k of Object.keys(__o)) { if (!(__k in __snap)) __snap[__k] = Aether.state[__k]; Aether.state[__k] = __o[__k]; }"#,
            r#"if (true && window.Aether?.state) { for (const __k of Object.keys(__snap)) Aether.state[__k] = __snap[__k]; }"#,
            r#"Aether.state["like_error" + '_status'] = __f.status;"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_server_action_optimistic_kept_on_success";
        let mut c = click_case(
            id,
            "On a 2xx response the optimistic write is kept (nothing to roll back) and on_success runs.",
            true,
            vec![server_action("/follow", |p| {
                p.set_optimistic_state(e_struct(vec![("following", e_str("true"))]));
                p.set_rollback_on_error(true);
                p.on_success_mut().push(set_lit("branch", "success"));
            })],
        );
        c.initial_state = map(&[("following", "false")]);
        c.mock_http_response = Some(MockHttpResponse {
            status: 200,
            body: "{}".to_string(),
            latency_ms: 100,
            ..Default::default()
        });
        c.expected_state_immediate = map(&[("following", "true"), ("branch", ABSENT)]);
        c.expected_state = map(&[("following", "true"), ("branch", "success")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __o = ({following: "true"});"#,
            r#"Aether.state["branch"] = "success""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_server_action_response_binding_http_errors_succeed";
        let mut c = click_case(
            id,
            "With http_errors_succeed a 404 still runs on_success, after response_binding holds {ok: false, status: 404}.",
            true,
            vec![server_action("/lookup", |p| {
                p.set_response_binding("resp");
                p.set_http_errors_succeed(true);
                p.on_success_mut().push(set_expr("seen_status", expr_ident("state.resp.status")));
                p.on_error_mut().push(set_lit("branch", "error"));
            })],
        );
        c.mock_http_response =
            Some(MockHttpResponse { status: 404, body: "{}".to_string(), ..Default::default() });
        c.expected_state = map(&[
            ("resp", r#"{"ok":false,"status":404}"#),
            ("seen_status", "404"),
            ("branch", ABSENT),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["resp"] = { ok: r.ok, status: r.status }; __rbw = true;"#,
            r#"Aether.state["seen_status"] = ("#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_server_action_raw_get_response_as_text";
        let mut c = click_case(
            id,
            "ACTION_RESPONSE_MODE_RAW with response_as_text binds the body exactly as received (JS 'await res.text()') and applies no state delta.",
            true,
            vec![server_action("/raw", |p| {
                p.set_response_mode(ActionResponseMode::Raw);
                p.set_method(HttpMethod::Get);
                p.set_response_as_text(true);
                p.set_target_state_key("raw_body");
            })],
        );
        c.mock_http_response = ok_json(r#"{"state_delta":{"injected":"yes"}}"#);
        c.expected_state =
            map(&[("raw_body", r#"{"state_delta":{"injected":"yes"}}"#), ("injected", ABSENT)]);
        c.expected_web_action_js_substrings =
            strs(&[r#"method: "GET""#, r#"return r.text();"#, r#"const __v = data;"#]);
        cases.push(c);
    }
    {
        let id = "command_server_action_dns_failure_network_error";
        let mut c = click_case(
            id,
            "A SERVER_ACTION whose request fails before any response writes 'Network error: dns' and status 0 (STATE_SEMANTICS.md §6), then runs on_error.",
            true,
            vec![server_action("/save", |p| {
                p.set_error_state_key("net_error");
                p.on_error_mut().push(set_lit("branch", "error"));
            })],
        );
        c.mock_http_response = Some(MockHttpResponse { dns_failure: true, ..Default::default() });
        c.expected_state = map(&[
            ("net_error", "Network error: dns"),
            ("net_error_status", "0"),
            ("branch", "error"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __f = Aether.actionFailure(err); Aether.state["net_error"] = __f.message; Aether.state["net_error" + '_status'] = __f.status;"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_server_action_allowlisted_response_gated";
        let mut c = click_case(
            id,
            "On an untrusted route an allowlisted SERVER_ACTION is sent, and its response passes the server-response gate (STATE_SEMANTICS.md §5): only 'sandbox.*' keys of the state_delta are written (no plain, 'storage.*' or 'sys.*' key), while target_state_key (the server-action gate) receives 'result'.",
            false,
            vec![server_action("/public/save", |p| {
                p.set_target_state_key("save_result");
                p.on_success_mut().push(set_lit("branch", "success"));
            })],
        );
        c.allowed_rpc = vec![format!("{API}/public/save")];
        c.initial_state = map(&[("storage.token", "host_secret")]);
        c.mock_http_response = ok_json(
            r#"{"state_delta":{"sandbox.note":"ok","plain":"blocked","storage.token":"evil","sys.locale":"xx"},"result":"saved"}"#,
        );
        c.expected_state = map(&[
            ("sandbox.note", "ok"),
            ("plain", ABSENT),
            ("storage.token", "host_secret"),
            ("sandbox.storage.token", ABSENT),
            ("sys.locale", ABSENT),
            ("save_result", "saved"),
            ("branch", "success"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"const __url = "https://api.example.test/public/save";"#,
            r#"credentials: 'omit'"#,
            r#"window.Aether.applyServerActionBody(data, !!"save_result")"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_fetch_resource_success_binds_target";
        let mut c = click_case(
            id,
            "A FETCH_RESOURCE 2xx JSON body is written under the resource id (STATE_SEMANTICS.md §3), copied to target_binding, then on_success runs.",
            true,
            vec![fetch_resource("conf_feed", "/feed", |p| {
                p.set_target_binding("feed_copy");
                p.set_error_state_key("feed_error");
                p.on_success_mut().push(set_lit("branch", "success"));
                p.on_error_mut().push(set_lit("branch", "error"));
            })],
        );
        c.mock_http_response = ok_json(r#"{"items":["a","b"]}"#);
        c.expected_state = map(&[
            ("conf_feed", r#"{"items":["a","b"]}"#),
            ("feed_copy", r#"{"items":["a","b"]}"#),
            ("feed_error", ABSENT),
            ("branch", "success"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.fetchResource("conf_feed", "https://api.example.test/feed", false)"#,
            r#"Aether.state["feed_copy"] = __v;"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_fetch_resource_http_error_writes_canonical_message";
        let mut c = click_case(
            id,
            "A FETCH_RESOURCE 404 writes 'HTTP 404 Not Found' to resource.<id>.error and error_state_key, then runs on_error.",
            true,
            vec![fetch_resource("conf_missing", "/missing", |p| {
                p.set_error_state_key("missing_error");
                p.on_success_mut().push(set_lit("branch", "success"));
                p.on_error_mut().push(set_lit("branch", "error"));
            })],
        );
        c.mock_http_response =
            Some(MockHttpResponse { status: 404, body: "{}".to_string(), ..Default::default() });
        c.expected_state = map(&[
            ("resource.conf_missing.error", "HTTP 404 Not Found"),
            ("missing_error", "HTTP 404 Not Found"),
            ("branch", "error"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["missing_error"] = String(err?.message || err);"#,
            r#"Aether.state["branch"] = "error""#,
        ]);
        cases.push(c);
    }
}

// --- PATCH_ENTITIES ----------------------------------------------------------------------------

/// A button screen whose `UIScreen.entity_bindings` project `product:<id>` into
/// `entities.<id>` for each id.
fn entity_screen(button: &str, ids: &[&str], cmds: Vec<Command>) -> Vec<u8> {
    let mut screen = button_screen(button, "onClick", cmds);
    for id in ids {
        let mut b = EntityBinding::new();
        b.set_state_key(format!("entities.{id}"));
        b.set_entity_type("product");
        b.set_entity_id_expr(e_str(id));
        screen.entity_bindings_mut().push(b);
    }
    screen.serialize().unwrap()
}

fn push_entity_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_patch_entities_merge_updates_entity_binding";
        let button = format!("btn_{id}");
        let pb = entity_screen(
            &button,
            &["merge_p1"],
            vec![
                patch_entities(vec![entity_merge(
                    "product",
                    "merge_p1",
                    vec![("name", e_str("Lamp")), ("price", e_int(12))],
                )]),
                set_expr("projected_name", expr_ident("state.entities.merge_p1.name")),
            ],
        );
        let mut c = case_with(
            id,
            "COMMAND_TYPE_PATCH_ENTITIES KIND_MERGE creates 'product:p1' and the screen's EntityBinding projects it (STATE_SEMANTICS.md §4), readable by the next command.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("projected_name", "Lamp")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.entities?.applyPatches?.([{ kind: "merge", entityType: "product", id: "merge_p1", fields: { "name": __ep_f_0_0, "price": __ep_f_0_1 } }])"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_patch_entities_remove_fields_and_delete";
        let button = format!("btn_{id}");
        let pb = entity_screen(
            &button,
            &["rm_p1", "rm_p2"],
            vec![
                patch_entities(vec![
                    entity_merge(
                        "product",
                        "rm_p1",
                        vec![("name", e_str("Lamp")), ("price", e_int(12))],
                    ),
                    entity_merge("product", "rm_p2", vec![("name", e_str("Desk"))]),
                ]),
                patch_entities(vec![
                    entity_remove_fields("product", "rm_p1", &["price"]),
                    entity_delete("product", "rm_p2"),
                ]),
                set_expr(
                    "p1_price",
                    expr_call("??", vec![expr_ident("state.entities.rm_p1.price"), e_str("none")]),
                ),
                set_expr("p1_name", expr_ident("state.entities.rm_p1.name")),
                set_expr(
                    "p2_name",
                    expr_call(
                        "??",
                        vec![expr_ident("state.entities.rm_p2.name"), e_str("deleted")],
                    ),
                ),
            ],
        );
        let mut c = case_with(
            id,
            "PATCH_ENTITIES remove_fields tombstones a field and KIND_DELETE removes a record; the projections update before the next command.",
            true,
            "onClick",
            pb,
        );
        c.expected_state =
            map(&[("p1_price", "none"), ("p1_name", "Lamp"), ("p2_name", "deleted")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"{ kind: "merge", entityType: "product", id: "rm_p1", removeFields: ["price"] }"#,
            r#"{ kind: "delete", entityType: "product", id: "rm_p2" }"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_patch_entities_invalid_id_aborts_whole_command";
        let button = format!("btn_{id}");
        let pb = entity_screen(
            &button,
            &["abort_p1"],
            vec![
                patch_entities(vec![
                    entity_merge("product", "abort_p1", vec![("name", e_str("Lamp"))]),
                    entity_merge("product", "bad:id", vec![("name", e_str("Nope"))]),
                ]),
                set_expr(
                    "p1_name",
                    expr_call(
                        "??",
                        vec![expr_ident("state.entities.abort_p1.name"), e_str("aborted")],
                    ),
                ),
            ],
        );
        let mut c = case_with(
            id,
            "A PATCH_ENTITIES whose second patch has an id containing ':' aborts as a whole: the valid first patch is not applied either.",
            true,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("p1_name", "aborted")]);
        c.expected_web_action_js_substrings = strs(&[r#"id: "bad:id""#]);
        cases.push(c);
    }
    {
        let id = "untrusted_patch_entities_dropped";
        let button = format!("btn_{id}");
        let pb = entity_screen(
            &button,
            &["untrusted_p1"],
            vec![
                patch_entities(vec![entity_merge(
                    "product",
                    "untrusted_p1",
                    vec![("name", e_str("Lamp"))],
                )]),
                set_expr(
                    "p1_name",
                    expr_call(
                        "??",
                        vec![expr_ident("state.entities.untrusted_p1.name"), e_str("dropped")],
                    ),
                ),
            ],
        );
        let mut c = case_with(
            id,
            "On an untrusted route PATCH_ENTITIES is dropped (gated as a layout command); the next command still runs.",
            false,
            "onClick",
            pb,
        );
        c.expected_state = map(&[("p1_name", "dropped")]);
        c.expected_web_action_js_substrings = strs(&[r#"id: "untrusted_p1""#]);
        cases.push(c);
    }
}

// --- INVOKE_HOST_FUNCTION / AUTH ---------------------------------------------------------------

fn push_host_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_invoke_host_function_unregistered_skipped";
        let mut c = click_case(
            id,
            "INVOKE_HOST_FUNCTION with an id no handler is registered under is logged and skipped, never an error: the next command runs.",
            true,
            vec![invoke_host("conformance.missing", "a", e_str("x")), set_lit("after", "ran")],
        );
        c.expected_state = map(&[("host.a", ABSENT), ("after", "ran")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.host?.invoke?.({ functionId: "conformance.missing""#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_invoke_host_function_applies_returned_delta";
        let mut c = click_case(
            id,
            "INVOKE_HOST_FUNCTION evaluates its args at dispatch and applies the StateDelta the handler returns.",
            true,
            vec![invoke_host(
                "conformance.echo",
                "greeting",
                e_add(e_str("Hi "), expr_ident("state.name")),
            )],
        );
        c.initial_state = map(&[("name", "Ada")]);
        c.host_functions = vec![HostFunctionSpec {
            function_id: "conformance.echo".to_string(),
            allow_untrusted: false,
        }];
        c.expected_state = map(&[("host.greeting", "Hi Ada")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"functionId: "conformance.echo", instanceId: "", args: { "greeting": (("Hi ") + ((__ae_state?.name ?? null))) }"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_invoke_host_function_requires_allow_untrusted";
        let mut c = click_case(
            id,
            "On an untrusted route only a host function registered with allowUntrusted runs.",
            false,
            vec![
                invoke_host("conformance.private", "private_arg", e_str("x")),
                invoke_host("conformance.public", "public_arg", e_str("y")),
            ],
        );
        c.host_functions = vec![
            HostFunctionSpec {
                function_id: "conformance.private".to_string(),
                allow_untrusted: false,
            },
            HostFunctionSpec {
                function_id: "conformance.public".to_string(),
                allow_untrusted: true,
            },
        ];
        c.expected_state = map(&[("host.private_arg", ABSENT), ("host.public_arg", "y")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"functionId: "conformance.private""#, r#"functionId: "conformance.public""#]);
        cases.push(c);
    }
    let auth_error = |key: &str| set_expr(key, expr_ident("$event.error"));
    {
        let id = "command_auth_without_provider_runs_on_error_unavailable";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_AUTH (SIGN_OUT) with no CredentialProvider registered runs only on_error, with $event.error = 'unavailable' (STATE_SEMANTICS.md §22).",
            true,
            vec![auth(
                auth_params::Op::AuthOpSignOut,
                vec![set_lit("auth_branch", "success")],
                vec![auth_error("auth_error")],
            )],
        );
        c.expected_state = map(&[("auth_error", "unavailable"), ("auth_branch", ABSENT)]);
        c.expected_web_action_js_substrings =
            strs(&[r#"window.Aether?.auth?._dispatch?.({ op: "sign_out""#, r#"error: __err"#]);
        cases.push(c);
    }
    {
        let id = "command_auth_sign_in_consumes_user_gesture";
        let mut c = click_case(
            id,
            "AUTH SIGN_IN uses up the click's user gesture (then fails 'unavailable' without a provider), so a following SWITCH_ACCOUNT fails 'user_activation_required'.",
            true,
            vec![
                auth(auth_params::Op::AuthOpSignIn, vec![], vec![auth_error("first_error")]),
                auth(auth_params::Op::AuthOpSwitchAccount, vec![], vec![auth_error("second_error")]),
            ],
        );
        c.expected_state =
            map(&[("first_error", "unavailable"), ("second_error", "user_activation_required")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"op: "sign_in""#, r#"op: "switch_account""#]);
        cases.push(c);
    }
    {
        let id = "command_auth_sign_in_without_gesture_refused";
        let pb = button_screen(
            &format!("btn_{id}"),
            "onVisible",
            vec![auth(auth_params::Op::AuthOpSignIn, vec![], vec![auth_error("auth_error")])],
        )
        .serialize()
        .unwrap();
        let mut c = case_with(
            id,
            "AUTH SIGN_IN from a trigger that is not a user gesture (onVisible) fails with $event.error = 'user_activation_required'.",
            true,
            "onVisible",
            pb,
        );
        c.expected_state = map(&[("auth_error", "user_activation_required")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"op: "sign_in""#, r#"Aether.state["auth_error"] ="#]);
        cases.push(c);
    }
    {
        let id = "untrusted_auth_refused_runs_neither_list";
        let mut c = click_case(
            id,
            "On an untrusted route COMMAND_TYPE_AUTH is refused: neither on_success nor on_error runs; the next command does.",
            false,
            vec![
                auth(
                    auth_params::Op::AuthOpSignOut,
                    vec![set_lit("auth_branch", "success")],
                    vec![set_lit("auth_branch", "error")],
                ),
                set_lit("after", "ran"),
            ],
        );
        c.expected_state = map(&[("auth_branch", ABSENT), ("after", "ran")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"op: "sign_out""#, r#"Aether.state["after"] = "ran""#]);
        cases.push(c);
    }
    let notif_error = |key: &str| set_expr(key, expr_ident("$event.error"));
    {
        let id = "command_notifications_without_adapter_runs_on_error_unavailable";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_NOTIFICATIONS (REGISTER) with no notifications adapter registered runs only on_error, with $event.error = 'unavailable' (STATE_SEMANTICS.md §25).",
            true,
            vec![notifications(
                notifications_params::Op::NotificationsOpRegister,
                vec![set_lit("notif_branch", "success")],
                vec![notif_error("notif_error")],
            )],
        );
        c.expected_state = map(&[("notif_error", "unavailable"), ("notif_branch", ABSENT)]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.notifications?._dispatch?.({ op: "register""#,
            r#"error: __err"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_notifications_request_permission_consumes_user_gesture";
        let mut c = click_case(
            id,
            "NOTIFICATIONS REQUEST_PERMISSION uses up the click's user gesture (then fails 'unavailable' without an adapter), so a second REQUEST_PERMISSION fails 'user_activation_required'.",
            true,
            vec![
                notifications(
                    notifications_params::Op::NotificationsOpRequestPermission,
                    vec![],
                    vec![notif_error("first_error")],
                ),
                notifications(
                    notifications_params::Op::NotificationsOpRequestPermission,
                    vec![],
                    vec![notif_error("second_error")],
                ),
            ],
        );
        c.expected_state =
            map(&[("first_error", "unavailable"), ("second_error", "user_activation_required")]);
        c.expected_web_action_js_substrings = strs(&[r#"op: "request_permission""#]);
        cases.push(c);
    }
    {
        let id = "command_notifications_request_permission_without_gesture_refused";
        let pb = button_screen(
            &format!("btn_{id}"),
            "onVisible",
            vec![notifications(
                notifications_params::Op::NotificationsOpRequestPermission,
                vec![],
                vec![notif_error("notif_error")],
            )],
        )
        .serialize()
        .unwrap();
        let mut c = case_with(
            id,
            "NOTIFICATIONS REQUEST_PERMISSION from a trigger that is not a user gesture (onVisible) fails with $event.error = 'user_activation_required'.",
            true,
            "onVisible",
            pb,
        );
        c.expected_state = map(&[("notif_error", "user_activation_required")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"op: "request_permission""#, r#"Aether.state["notif_error"] ="#]);
        cases.push(c);
    }
    {
        let id = "untrusted_notifications_refused_runs_neither_list";
        let mut c = click_case(
            id,
            "On an untrusted route COMMAND_TYPE_NOTIFICATIONS is refused: neither on_success nor on_error runs; the next command does.",
            false,
            vec![
                notifications(
                    notifications_params::Op::NotificationsOpUnregister,
                    vec![set_lit("notif_branch", "success")],
                    vec![set_lit("notif_branch", "error")],
                ),
                set_lit("after", "ran"),
            ],
        );
        c.expected_state = map(&[("notif_branch", ABSENT), ("after", "ran")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"op: "unregister""#, r#"Aether.state["after"] = "ran""#]);
        cases.push(c);
    }
}

// --- HAPTIC / CLIPBOARD / SHARE / SET_LOCALE ---------------------------------------------------

fn push_device_cases(cases: &mut Vec<BehaviorCase>) {
    let last_haptic = |key: &str| set_expr(key, expr_ident("state.sys.haptic.last_type"));
    {
        let id = "command_haptic_records_last_type";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_HAPTIC records the pattern it played in 'sys.haptic.last_type' (selection, light, medium, heavy) on every platform, hardware or not.",
            true,
            vec![
                haptic(HapticPattern::Selection, 0),
                last_haptic("h_selection"),
                haptic(HapticPattern::ImpactLight, 0),
                last_haptic("h_light"),
                haptic(HapticPattern::ImpactMedium, 0),
                last_haptic("h_medium"),
                haptic(HapticPattern::ImpactHeavy, 0),
            ],
        );
        c.expected_state = map(&[
            ("h_selection", "selection"),
            ("h_light", "light"),
            ("h_medium", "medium"),
            ("sys.haptic.last_type", "heavy"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["sys.haptic.last_type"] = "selection""#,
            r#"Aether.state["sys.haptic.last_type"] = "light""#,
            r#"Aether.state["sys.haptic.last_type"] = "medium""#,
            r#"Aether.state["sys.haptic.last_type"] = "heavy""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_haptic_notification_and_custom_last_type";
        let mut c = click_case(
            id,
            "HAPTIC notification patterns record success / warning / error, and a CUSTOM pattern with a duration records custom.",
            true,
            vec![
                haptic(HapticPattern::NotificationSuccess, 0),
                last_haptic("h_success"),
                haptic(HapticPattern::NotificationWarning, 0),
                last_haptic("h_warning"),
                haptic(HapticPattern::NotificationError, 0),
                last_haptic("h_error"),
                haptic(HapticPattern::Custom, 120),
            ],
        );
        c.expected_state = map(&[
            ("h_success", "success"),
            ("h_warning", "warning"),
            ("h_error", "error"),
            ("sys.haptic.last_type", "custom"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["sys.haptic.last_type"] = "success""#,
            r#"Aether.state["sys.haptic.last_type"] = "warning""#,
            r#"Aether.state["sys.haptic.last_type"] = "error""#,
            r#"Aether.state["sys.haptic.last_type"] = "custom""#,
            r#"Aether.haptics("custom", { durationMs: 120,"#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_clipboard_write_literal_runs_on_success";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_CLIPBOARD WRITE puts the literal text on the system clipboard, then runs on_success.",
            true,
            vec![clipboard_write(|p| {
                p.set_text("Copied text");
                p.set_error_state_key("clip_error");
                p.on_success_mut().push(set_lit("clip_branch", "success"));
                p.on_error_mut().push(set_lit("clip_branch", "error"));
            })],
        );
        c.expected_state = map(&[("clip_branch", "success"), ("clip_error", ABSENT)]);
        c.expected_clipboard_text = Some("Copied text".to_string());
        c.expected_web_action_js_substrings = strs(&[
            r#"navigator.clipboard?.writeText?.("Copied text")"#,
            r#"Aether.state["clip_branch"] = "success""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_clipboard_write_text_expr";
        let mut c = click_case(
            id,
            "CLIPBOARD WRITE text_expr is evaluated against state at dispatch.",
            true,
            vec![clipboard_write(|p| {
                p.set_text_expr(e_add(e_str("Order #"), expr_ident("state.order_id")));
                p.on_success_mut().push(set_lit("clip_branch", "success"));
            })],
        );
        c.initial_state = map(&[("order_id", "42")]);
        c.expected_state = map(&[("clip_branch", "success")]);
        c.expected_clipboard_text = Some("Order #42".to_string());
        c.expected_web_action_js_substrings = strs(&[
            r#"const __t = String((("Order #") + ((__ae_state?.order_id ?? null))) ?? '');"#,
            r#"navigator.clipboard?.writeText?.(__t)"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_clipboard_write_with_gesture_allowed";
        let mut c = click_case(
            id,
            "On an untrusted route a CLIPBOARD WRITE right after a user gesture (a click) is allowed.",
            false,
            vec![clipboard_write(|p| {
                p.set_text("guest copy");
                p.set_error_state_key("clip_error");
                p.on_success_mut().push(set_lit("clip_branch", "success"));
                p.on_error_mut().push(set_lit("clip_branch", "error"));
            })],
        );
        c.expected_state = map(&[("clip_branch", "success"), ("clip_error", ABSENT)]);
        c.expected_clipboard_text = Some("guest copy".to_string());
        c.expected_web_action_js_substrings = strs(&[
            r#"navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true"#,
            r#"navigator.clipboard?.writeText?.("guest copy")"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_clipboard_write_without_gesture_blocked";
        let pb = button_screen(
            &format!("btn_{id}"),
            "onVisible",
            vec![clipboard_write(|p| {
                p.set_text("sneaky");
                p.set_error_state_key("clip_error");
                p.on_success_mut().push(set_lit("clip_branch", "success"));
                p.on_error_mut().push(set_lit("clip_branch", "error"));
            })],
        )
        .serialize()
        .unwrap();
        let mut c = case_with(
            id,
            "On an untrusted route a CLIPBOARD WRITE without a user gesture (onVisible) is refused: error_state_key gets the canonical message, on_error runs, the clipboard is untouched.",
            false,
            "onVisible",
            pb,
        );
        c.expected_state = map(&[
            ("clip_error", "clipboard.writeText on an untrusted route needs a user gesture"),
            ("clip_branch", "error"),
        ]);
        c.expected_clipboard_text = Some(String::new());
        c.expected_web_action_js_substrings = strs(&[
            r#"'clipboard.writeText on an untrusted route needs a user gesture'"#,
            r#"(navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && 6 <= 10000"#,
            r#"Aether.state["clip_error"] = String(err?.message || err);"#,
        ]);
        cases.push(c);
    }
    // SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED (STATE_SEMANTICS.md §6): an untrusted write of
    // exactly the cap succeeds, one character more is refused whole (never truncated), and a
    // trusted route has no cap. The text is a literal: the core's own string-size guard caps
    // `repeat()` results, so an expression could not build the over-cap text.
    for (id, trusted, n, description) in [
        (
            "untrusted_clipboard_write_at_cap_allowed",
            false,
            10_000,
            "On an untrusted route a CLIPBOARD WRITE of exactly SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED (10000) characters after a gesture is allowed.",
        ),
        (
            "untrusted_clipboard_write_over_cap_refused",
            false,
            10_001,
            "On an untrusted route a CLIPBOARD WRITE one character over the cap (10001) is refused whole, not truncated: error_state_key gets the canonical message, on_error runs, the clipboard is untouched.",
        ),
        (
            "command_clipboard_write_trusted_over_cap_allowed",
            true,
            10_001,
            "A trusted route has no clipboard cap: a 10001-character CLIPBOARD WRITE succeeds.",
        ),
    ] {
        let mut c = click_case(
            id,
            description,
            trusted,
            vec![clipboard_write(|p| {
                p.set_text("a".repeat(n));
                p.set_error_state_key("clip_error");
                p.on_success_mut().push(set_lit("clip_branch", "success"));
                p.on_error_mut().push(set_lit("clip_branch", "error"));
            })],
        );
        let allowed = trusted || n <= 10_000;
        if allowed {
            c.expected_state = map(&[("clip_branch", "success"), ("clip_error", ABSENT)]);
            c.expected_clipboard_text = Some("a".repeat(n as usize));
        } else {
            c.expected_state = map(&[
                ("clip_error", "clipboard.writeText on an untrusted route is limited to 10000 characters"),
                ("clip_branch", "error"),
            ]);
            c.expected_clipboard_text = Some(String::new());
        }
        let gate_js = format!(r#"&& {n} <= 10000)) && navigator.clipboard?.writeText?.("aaaa"#);
        c.expected_web_action_js_substrings = strs(&[
            &gate_js,
            r#"'clipboard.writeText on an untrusted route is limited to 10000 characters'"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_share_consumes_user_gesture";
        let mut c = click_case(
            id,
            "On an untrusted route COMMAND_TYPE_SHARE uses up the click's user gesture (navigator.share semantics), so a following CLIPBOARD WRITE is refused.",
            false,
            vec![
                share("Look at this", "https://example.com/item"),
                clipboard_write(|p| {
                    p.set_text("after share");
                    p.set_error_state_key("clip_error");
                    p.on_error_mut().push(set_lit("clip_branch", "error"));
                }),
            ],
        );
        c.expected_state = map(&[
            ("clip_error", "clipboard.writeText on an untrusted route needs a user gesture"),
            ("clip_branch", "error"),
        ]);
        c.expected_clipboard_text = Some(String::new());
        c.expected_web_action_js_substrings = strs(&[
            r#"navigator.share?.({ title: "Shared", text: "Look at this", url: "https://example.com/item", dialogTitle: "" })"#,
            r#"navigator.clipboard?.writeText?.("after share")"#,
        ]);
        cases.push(c);
    }
    {
        let id = "untrusted_refused_device_commands_skip_within_batch";
        let pb = button_screen(
            &format!("btn_{id}"),
            "onVisible",
            vec![batch(vec![
                set_lit("before", "ran"),
                share("No gesture", ""),
                clipboard_write(|p| p.set_text("no gesture")),
                set_lit("after", "ran"),
            ])],
        )
        .serialize()
        .unwrap();
        let mut c = case_with(
            id,
            "On an untrusted route without a user gesture, a refused SHARE and a refused CLIPBOARD WRITE (no continuations) inside a BATCH are skipped like at top level: the batch's later commands still run.",
            false,
            "onVisible",
            pb,
        );
        c.expected_state = map(&[("before", "ran"), ("after", "ran")]);
        c.expected_clipboard_text = Some(String::new());
        c.expected_web_action_js_substrings = strs(&[
            r#"Aether.state["before"] = "ran""#,
            r#"navigator.share?.("#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
    {
        let id = "command_set_locale_writes_sys_locale_and_dir";
        let mut c = click_case(
            id,
            "COMMAND_TYPE_SET_LOCALE with a valid BCP 47 tag publishes it to 'sys.locale' and its direction to 'sys.dir' right away, before the route reloads.",
            true,
            vec![set_locale("ar-EG")],
        );
        c.initial_state = map(&[("sys.locale", "en"), ("sys.dir", "ltr")]);
        c.expected_state = map(&[("sys.locale", "ar-EG"), ("sys.dir", "rtl")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"window.Aether?.i18n?.changeLanguage?.("ar-EG")"#]);
        cases.push(c);
    }
    {
        let id = "command_set_locale_invalid_tag_and_null_expr_ignored";
        let mut c = click_case(
            id,
            "SET_LOCALE ignores a tag that is not BCP 47 and a locale_expr that evaluates to nothing (never a reset); 'sys.locale' keeps its value and the next command runs.",
            true,
            vec![
                set_locale("not a tag!!"),
                set_locale_expr(expr_ident("state.missing_locale")),
                set_lit("after", "ran"),
            ],
        );
        c.initial_state = map(&[("sys.locale", "en")]);
        c.expected_state = map(&[("sys.locale", "en"), ("after", "ran")]);
        c.expected_web_action_js_substrings = strs(&[
            r#"window.Aether?.i18n?.changeLanguage?.("not a tag!!")"#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
}

// --- NAVIGATE ----------------------------------------------------------------------------------

fn push_navigation_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_navigate_trusted_javascript_scheme_blocked";
        let mut c = click_case(
            id,
            "The navigation scheme allowlist applies on trusted routes too: NAVIGATE to 'javascript:' does nothing (the sandbox a real navigation purges survives) and the next command runs.",
            true,
            vec![navigate(|p| p.set_screen_id("javascript:alert(1)")), set_lit("after", "ran")],
        );
        c.initial_state = map(&[("sandbox.storage.draft", "kept")]);
        c.expected_state = map(&[("sandbox.storage.draft", "kept"), ("after", "ran")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"navigateTo("about:invalid#zAetherz")"#, r#"Aether.state["after"] = "ran""#]);
        cases.push(c);
    }
    {
        let id = "untrusted_navigate_screen_route_purges_sandbox";
        let mut c = click_case(
            id,
            "On an untrusted route a 'storage.*' write lands in the sandbox, and a NAVIGATE to another screen route purges the sandbox ('sandbox.*' keys reset to empty) before leaving; the host's storage key is untouched.",
            false,
            vec![set_lit("storage.draft", "unsaved"), navigate(|p| p.set_screen_id("/next_screen"))],
        );
        c.initial_state = map(&[("storage.draft", "host")]);
        c.expected_state = map(&[("sandbox.storage.draft", ""), ("storage.draft", "host")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"Aether.storage["draft"] = "unsaved""#, r#"navigateTo("/next_screen")"#]);
        cases.push(c);
    }
    {
        let id = "command_navigate_screen_id_expr_in_page_route";
        let mut c = click_case(
            id,
            "NAVIGATE screen_id_expr is evaluated at dispatch; a declared in-page route only moves 'sys.active_route'.",
            true,
            vec![navigate(|p| p.set_screen_id_expr(e_add(e_str("/tabs/"), expr_ident("state.tab"))))],
        );
        c.initial_state = map(&[
            ("tab", "billing"),
            ("_aether_known_routes.tabs/billing", "true"),
            ("sys.active_route", "/tabs/home"),
        ]);
        c.expected_state = map(&[("sys.active_route", "/tabs/billing")]);
        c.expected_web_action_js_substrings =
            strs(&[r#"navigateTo(("/tabs/") + ((__ae_state?.tab ?? null)))"#]);
        cases.push(c);
    }
}

// --- Node commands with *_expr, media, dialogs, repeaters --------------------------------------

fn push_misc_command_cases(cases: &mut Vec<BehaviorCase>) {
    {
        let id = "command_node_target_exprs_strip_hash";
        let mut focus = cmd(CommandType::FocusNode);
        let mut fp = FocusNodeParams::new();
        fp.set_target_node_id_expr(e_add(e_str("#"), expr_ident("state.field")));
        focus.set_focus_node_params(fp);
        let mut toggle = cmd(CommandType::ToggleClass);
        let mut tp = ToggleClassParams::new();
        tp.set_target_node_id_expr(e_add(e_str("#card_"), expr_ident("state.card")));
        tp.set_class_name("active");
        toggle.set_toggle_class_params(tp);
        let mut meta = cmd(CommandType::SetMetadata);
        let mut mp = SetMetadataParams::new();
        mp.set_title_expr(e_add(e_str("Inbox ("), e_add(expr_ident("state.unread"), e_str(")"))));
        meta.set_set_metadata_params(mp);
        let mut c = click_case(
            id,
            "Target node id expressions (STATE_SEMANTICS.md §21) are evaluated at dispatch with a leading '#' stripped (FOCUS_NODE, TOGGLE_CLASS), and SET_METADATA title_expr is evaluated too.",
            true,
            vec![focus, toggle, meta],
        );
        c.initial_state = map(&[("field", "email_input"), ("card", "7"), ("unread", "3")]);
        c.expected_state = map(&[
            ("sys.focus_target_id", "email_input"),
            ("class.card_7.active", "true"),
            ("sys.screen_title", "Inbox (3)"),
        ]);
        c.expected_web_action_js_substrings =
            strs(&[r#".replace(/^#/, ''))?.focus()"#, r#"document.title = String((("Inbox (")"#]);
        cases.push(c);
    }
    {
        let id = "command_media_control_toggle_and_rate";
        let mut c = click_case(
            id,
            "MEDIA_CONTROL TOGGLE_PLAY flips media.<id>.playing, TOGGLE_MUTE flips muted, and SET_PLAYBACK_RATE records the rate.",
            true,
            vec![
                media("clip", MediaCommand::TogglePlay, |_| {}),
                media("clip", MediaCommand::ToggleMute, |_| {}),
                media("clip", MediaCommand::SetPlaybackRate, |p| p.set_playback_rate(1.5)),
            ],
        );
        c.initial_state = map(&[("media.clip.playing", "false"), ("media.clip.muted", "false")]);
        c.expected_state = map(&[
            ("media.clip.playing", "true"),
            ("media.clip.muted", "true"),
            ("media.clip.playbackRate", "1.5"),
        ]);
        c.expected_web_action_js_substrings =
            strs(&[r#"c.togglePlay()"#, r#"el.muted = !el.muted"#, r#"el.playbackRate = 1.5"#]);
        cases.push(c);
    }
    {
        let id = "untrusted_confirm_dialog_writes_nothing";
        let mut dlg = cmd(CommandType::Dialog);
        let mut dp = DialogParams::new();
        dp.set_dialog_type(dialog_params::DialogType::Confirm);
        dp.set_message("Delete everything?");
        dp.set_target_state_key("confirmed");
        dp.on_confirm_mut().push(set_lit("dialog_branch", "confirm"));
        dp.on_cancel_mut().push(set_lit("dialog_branch", "cancel"));
        dlg.set_dialog_params(dp);
        let mut c = click_case(
            id,
            "On an untrusted route a CONFIRM dialog shows only the in-viewport notice (STATE_SEMANTICS.md §7): no target write and neither list runs; the next command does.",
            false,
            vec![dlg, set_lit("after", "ran"), sentinel()],
        );
        c.expected_state = map(&[
            ("confirmed", ABSENT),
            ("dialog_branch", ABSENT),
            ("after", "ran"),
            ("sentinel", "done"),
        ]);
        c.expected_web_action_js_substrings = strs(&[
            r#""type":"confirm""#,
            r#"if (__ok === null) return __ok;"#,
            r#"Aether.state["after"] = "ran""#,
        ]);
        cases.push(c);
    }
    {
        let id = "repeater_filter_query_set_by_trigger";
        let button = format!("btn_{id}");
        let mut screen = button_screen(&button, "onClick", vec![set_lit("fruit_q", "ap")]);
        let mut root = screen.root().to_owned();
        let mut each_node = UINode::new();
        each_node.set_id("fruit_list");
        each_node.set_type(NodeType::Each);
        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("fruits");
        rep.set_item_variable_name("item");
        let mut filter = FilterInfo::new();
        filter.set_query_state_key("fruit_q");
        filter.match_fields_mut().push("name");
        filter.set_match_mode(MatchMode::Prefix);
        rep.set_filter(filter);
        each_node.set_repeater(rep);
        let mut row = UINode::new();
        row.set_id("fruit_row");
        row.set_type(NodeType::Text);
        row.set_text_value("fruit");
        each_node.children_mut().push(row);
        root.children_mut().push(each_node);
        screen.set_root(root);
        let mut c = case_with(
            id,
            "A trigger that writes a repeater's filter query re-filters its rows: 'ap' keeps 2 of ['apple', 'banana', 'apricot'].",
            true,
            "onClick",
            screen.serialize().unwrap(),
        );
        c.initial_state = map(&[
            ("fruits", r#"[{"name":"apple"},{"name":"banana"},{"name":"apricot"}]"#),
            ("fruits.length", "3"),
            ("fruits.0.name", "apple"),
            ("fruits.1.name", "banana"),
            ("fruits.2.name", "apricot"),
            ("fruit_q", ""),
        ]);
        c.repeater_check = Some(RepeaterCheckSpec {
            repeater_node_id: "fruit_list".to_string(),
            expected_visible_count: 2,
        });
        c.expected_state = map(&[("fruit_q", "ap")]);
        c.expected_web_action_js_substrings = strs(&[r#"Aether.state["fruit_q"] = "ap""#]);
        cases.push(c);
    }
}
