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

//! Typed command lowering: dialogs, server actions, gestures, inputs.

use super::*;

/// A CONFIRM writes its answer first, then runs the chosen button's
/// list, and only when the dialog was shown (`null` is the untrusted
/// notice, after which nothing runs).
#[test]
fn test_confirm_dialog_writes_the_answer_before_its_button_lists() {
    use layout_rust_proto::dialog_params::DialogType;
    let mut cmd = dialog_test_command(DialogType::Confirm);
    cmd.dialog_params_mut().set_confirm_label("Save");
    cmd.dialog_params_mut().set_cancel_label("Discard");
    cmd.dialog_params_mut().set_target_state_key("answer");
    cmd.dialog_params_mut().on_confirm_mut().push(set_state_test_command("note", "saved"));
    cmd.dialog_params_mut().on_cancel_mut().push(set_state_test_command("note", "discarded"));
    let js = extract_single_command_js(&cmd.as_view()).unwrap();
    assert!(js.contains(r#""type":"confirm""#), "{js}");
    assert!(
        js.contains(r#""confirmLabel":"Save""#) && js.contains(r#""cancelLabel":"Discard""#),
        "{js}"
    );
    let null_guard = js.find("if (__ok === null) return").expect(&js);
    let write = js.find(r#"Aether.state["answer"] = __ok"#).expect(&js);
    let saved = js.find(r#""saved""#).expect(&js);
    let discarded = js.find(r#""discarded""#).expect(&js);
    assert!(null_guard < write && write < saved && saved < discarded, "{js}");
    assert!(js.contains("if (__ok) {"), "{js}");
}

/// The lists lower all-or-nothing: one nested command without a web
/// lowering leaves the whole dialog unlowerable rather than a dialog that
/// silently drops part of a button's work.
#[test]
fn test_dialog_lists_lower_all_or_nothing() {
    use layout_rust_proto::dialog_params::DialogType;
    // A node-targeted dialog carrying lists has no web lowering (see
    // `test_custom_dialog_with_button_lists_is_unlowerable`).
    let mut unlowerable = dialog_test_command(DialogType::Custom);
    unlowerable.dialog_params_mut().set_target_node_id("sheet");
    unlowerable.dialog_params_mut().on_cancel_mut().push(set_state_test_command("note", "x"));
    assert!(extract_single_command_js(&unlowerable.as_view()).is_none());
    let mut cmd = dialog_test_command(DialogType::Alert);
    cmd.dialog_params_mut().on_confirm_mut().push(set_state_test_command("note", "ok"));
    cmd.dialog_params_mut().on_confirm_mut().push(unlowerable);
    assert!(extract_single_command_js(&cmd.as_view()).is_none());
}

/// A CUSTOM dialog shown by node has no buttons of its own to attach a
/// list to, so one carrying lists is unlowerable; one without lists
/// still opens its node.
#[test]
fn test_custom_dialog_with_button_lists_is_unlowerable() {
    use layout_rust_proto::dialog_params::DialogType;
    let mut cmd = dialog_test_command(DialogType::Custom);
    cmd.dialog_params_mut().set_target_node_id("sheet");
    assert!(extract_single_command_js(&cmd.as_view()).is_some());
    cmd.dialog_params_mut().on_confirm_mut().push(set_state_test_command("note", "ok"));
    assert!(extract_single_command_js(&cmd.as_view()).is_none());
}

/// A gRPC call inside a dialog button still needs the gRPC-web client.
#[test]
fn test_command_uses_web_grpc_sees_dialog_button_lists() {
    use layout_rust_proto::dialog_params::DialogType;
    let mut grpc = layout_rust_proto::Command::new();
    grpc.set_type(layout_rust_proto::CommandType::ServerAction);
    grpc.server_action_params_mut().set_web_transport(layout_rust_proto::ActionTransport::Grpc);
    let mut cmd = dialog_test_command(DialogType::Confirm);
    assert!(!command_uses_web_grpc(&cmd.as_view()));
    cmd.dialog_params_mut().on_cancel_mut().push(grpc);
    assert!(command_uses_web_grpc(&cmd.as_view()));
}

#[test]
fn test_slice2_slice3_action_commands_parity() {
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    // 1. Static tap Navigate with replace = true emits ae-replace="true"
    let mut replace_btn = layout_rust_proto::UINode::new();
    replace_btn.set_id("replace_btn");
    replace_btn.set_type(layout_rust_proto::NodeType::Button);
    let mut replace_act = layout_rust_proto::Action::new();
    replace_act.set_trigger("onTap");
    let mut replace_nav = layout_rust_proto::Command::new();
    replace_nav.set_type(layout_rust_proto::CommandType::Navigate);
    replace_nav.navigate_params_mut().set_screen_id("/login");
    replace_nav.navigate_params_mut().set_replace(true);
    replace_act.commands_mut().push(replace_nav);
    replace_btn.actions_mut().push(replace_act);
    root.children_mut().push(replace_btn);

    // 2. Compound [SetState, Navigate] must NOT drop sibling commands as static ae-to
    let mut combo_btn = layout_rust_proto::UINode::new();
    combo_btn.set_id("combo_btn");
    combo_btn.set_type(layout_rust_proto::NodeType::Button);
    let mut combo_act = layout_rust_proto::Action::new();
    combo_act.set_trigger("onTap");
    let mut ss_cmd = layout_rust_proto::Command::new();
    ss_cmd.set_type(layout_rust_proto::CommandType::SetState);
    ss_cmd.set_state_params_mut().set_key("visited");
    ss_cmd.set_state_params_mut().value_mut().set_bool_value(true);
    let mut nav_cmd2 = layout_rust_proto::Command::new();
    nav_cmd2.set_type(layout_rust_proto::CommandType::Navigate);
    nav_cmd2.navigate_params_mut().set_screen_id("/next");
    combo_act.commands_mut().push(ss_cmd);
    combo_act.commands_mut().push(nav_cmd2);
    combo_btn.actions_mut().push(combo_act);
    root.children_mut().push(combo_btn);

    // 3. Swipe trigger emits ae-swipe="<hash>"
    let mut swipe_box = layout_rust_proto::UINode::new();
    swipe_box.set_id("swipe_box");
    swipe_box.set_type(layout_rust_proto::NodeType::Box);
    let mut swipe_act = layout_rust_proto::Action::new();
    swipe_act.set_trigger("swipe");
    let mut swipe_cmd = layout_rust_proto::Command::new();
    swipe_cmd.set_type(layout_rust_proto::CommandType::ToggleState);
    swipe_cmd.toggle_state_params_mut().set_key("swiped");
    swipe_act.commands_mut().push(swipe_cmd);
    swipe_box.actions_mut().push(swipe_act);
    root.children_mut().push(swipe_box);

    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/slice_parity",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    assert!(
        html.contains("ae-to=\"/login\"") && html.contains("ae-replace=\"true\""),
        "Expected ae-to and ae-replace on replace_btn: {}",
        html
    );
    assert!(
        html.contains("id=\"combo_btn\"") && !html.contains("ae-to=\"/next\""),
        "Expected combo_btn not to emit static ae-to: {}",
        html
    );
    assert!(html.contains("ae-swipe=\""), "Expected ae-swipe attribute on swipe_box: {}", html);

    // 4. extract_single_command_js unit tests
    let mut nav_delta_cmd = layout_rust_proto::Command::new();
    nav_delta_cmd.set_type(layout_rust_proto::CommandType::Navigate);
    nav_delta_cmd.navigate_params_mut().set_history_delta(2);
    let nav_delta_js = extract_single_command_js(&nav_delta_cmd.as_view()).unwrap();
    assert!(nav_delta_js.contains("history.go(2)"), "nav_delta_js: {}", nav_delta_js);

    let mut nav_tr_cmd = layout_rust_proto::Command::new();
    nav_tr_cmd.set_type(layout_rust_proto::CommandType::Navigate);
    nav_tr_cmd.navigate_params_mut().set_screen_id("/detail");
    nav_tr_cmd.navigate_params_mut().set_replace(true);
    nav_tr_cmd.navigate_params_mut().set_transition(layout_rust_proto::ScreenTransition::Fade);
    let nav_tr_js = extract_single_command_js(&nav_tr_cmd.as_view()).unwrap();
    assert!(
        nav_tr_js.contains("replace: true") && nav_tr_js.contains("transition: \"fade\""),
        "nav_tr_js: {}",
        nav_tr_js
    );

    let mut batch_cmd = layout_rust_proto::Command::new();
    batch_cmd.set_type(layout_rust_proto::CommandType::Batch);
    let mut b_sub = layout_rust_proto::Command::new();
    b_sub.set_type(layout_rust_proto::CommandType::ToggleState);
    b_sub.toggle_state_params_mut().set_key("k");
    batch_cmd.batch_params_mut().commands_mut().push(b_sub);
    let batch_js = extract_single_command_js(&batch_cmd.as_view()).unwrap();
    assert!(
        batch_js.contains("beginBatch") && batch_js.contains("commitBatch"),
        "batch_js: {}",
        batch_js
    );

    let mut sa_cmd = layout_rust_proto::Command::new();
    sa_cmd.set_type(layout_rust_proto::CommandType::ServerAction);
    sa_cmd.server_action_params_mut().set_url("/api/save");
    sa_cmd.server_action_params_mut().set_rollback_id("rb-123");
    let sa_js = extract_single_command_js(&sa_cmd.as_view()).unwrap();
    assert!(
        sa_js.contains("'X-Aether-Rollback-Id': __rollbackId")
            && sa_js.contains("commitMutation?.(__rollbackId)")
            && sa_js.contains("rollbackMutation?.(__rollbackId)"),
        "sa_js: {}",
        sa_js
    );

    let mut sf_empty_cmd = layout_rust_proto::Command::new();
    sf_empty_cmd.set_type(layout_rust_proto::CommandType::SerializeForm);
    let sf_empty_js = extract_single_command_js(&sf_empty_cmd.as_view()).unwrap();
    assert!(
        sf_empty_js.contains("document.querySelector('form')")
            && sf_empty_js.contains("\"$form\"")
            && sf_empty_js.contains("querySelectorAll('input,select,textarea')"),
        "sf_empty_js: {}",
        sf_empty_js
    );

    let mut dlg_cmd = layout_rust_proto::Command::new();
    dlg_cmd.set_type(layout_rust_proto::CommandType::Dialog);
    dlg_cmd
        .dialog_params_mut()
        .set_dialog_type(layout_rust_proto::dialog_params::DialogType::Alert);
    dlg_cmd.dialog_params_mut().set_title("Notice");
    dlg_cmd.dialog_params_mut().set_message("Saved!");
    dlg_cmd.dialog_params_mut().set_target_state_key("alertAck");
    let dlg_js = extract_single_command_js(&dlg_cmd.as_view()).unwrap();
    // An ALERT goes through the runtime's labelled dialog and writes no
    // answer: there is nothing to choose (STATE_SEMANTICS §7).
    assert!(
        dlg_js.contains("Aether?.dialog?.present")
            && dlg_js.contains(r#""title":"Notice""#)
            && dlg_js.contains(r#""message":"Saved!""#)
            && !dlg_js.contains("alertAck"),
        "dlg_js: {}",
        dlg_js
    );

    let mut hap_cmd = layout_rust_proto::Command::new();
    hap_cmd.set_type(layout_rust_proto::CommandType::Haptic);
    hap_cmd.haptic_params_mut().set_pattern(layout_rust_proto::HapticPattern::NotificationSuccess);
    let hap_js = extract_single_command_js(&hap_cmd.as_view()).unwrap();
    assert!(hap_js.contains("[10, 30, 20]"), "hap_js: {}", hap_js);
}

/// A button whose only tap command navigates to an absolute `http(s)://` URL
/// renders as a link the browser opens: `ae-to` is for the app's own routes,
/// and the runtime leaves external targets to the browser, which does nothing
/// for a `<button>`. A target or `rel` the author set wins over the defaults.
/// An internal target, a disabled button (static or bound) and an uppercase
/// scheme (which the runtime routes itself) stay a `<button>`.
#[test]
fn test_button_with_static_external_navigate_renders_as_link() {
    fn nav_button(id: &str, target: &str) -> layout_rust_proto::UINode {
        let mut btn = layout_rust_proto::UINode::new();
        btn.set_id(id);
        btn.set_type(layout_rust_proto::NodeType::Button);
        btn.set_text_value("Docs");
        let mut act = layout_rust_proto::Action::new();
        act.set_trigger("onTap");
        let mut nav = layout_rust_proto::Command::new();
        nav.set_type(layout_rust_proto::CommandType::Navigate);
        nav.navigate_params_mut().set_screen_id(target);
        act.commands_mut().push(nav);
        btn.actions_mut().push(act);
        btn
    }
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(nav_button("ext", "https://example.com/docs"));
    root.children_mut().push(nav_button("ext_plain", "http://example.com/plain"));
    let mut own = nav_button("ext_own", "https://example.com/own");
    own.set_target_context(layout_rust_proto::TargetContext::Current);
    own.set_link_relations("noopener");
    root.children_mut().push(own);
    let mut off = nav_button("ext_off", "https://example.com/off");
    off.set_disabled(true);
    root.children_mut().push(off);
    let mut bound_off = nav_button("ext_bound_off", "https://example.com/bound");
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_field(layout_rust_proto::BindingField::Disabled);
    let mut busy = expr_rust_proto::Expr::new();
    let mut busy_ident = expr_rust_proto::expr::Ident::new();
    busy_ident.set_name("busy");
    busy.set_ident_expr(busy_ident);
    binding.set_ast(busy);
    bound_off.state_bindings_mut().push(binding);
    root.children_mut().push(bound_off);
    root.children_mut().push(nav_button("ext_upper", "HTTPS://example.com/up"));
    root.children_mut().push(nav_button("int", "/settings"));
    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/external_links",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let element = |id: &str| -> String {
        let at = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("{id}: {html}"));
        let start = html[..at].rfind('<').unwrap();
        let end = at + html[at..].find('>').unwrap();
        html[start..=end].to_string()
    };

    let ext = element("ext");
    assert!(ext.starts_with("<a "), "{ext}");
    assert!(ext.contains("ae-link-button"), "{ext}");
    assert!(ext.contains(" href=\"https://example.com/docs\""), "{ext}");
    assert!(ext.contains(" target=\"_blank\""), "{ext}");
    assert!(ext.contains(" rel=\"noopener noreferrer\""), "{ext}");
    assert!(!ext.contains("ae-to") && !ext.contains(" type=") && !ext.contains(" role="), "{ext}");
    assert!(html.contains(">Docs</a>"), "{html}");

    let plain = element("ext_plain");
    assert!(
        plain.starts_with("<a ") && plain.contains(" href=\"http://example.com/plain\""),
        "{plain}"
    );

    let own = element("ext_own");
    assert!(own.starts_with("<a "), "{own}");
    assert_eq!(own.matches(" target=").count(), 1, "{own}");
    assert!(own.contains(" target=\"_self\""), "{own}");
    assert_eq!(own.matches(" rel=").count(), 1, "{own}");
    assert!(own.contains(" rel=\"noopener\""), "{own}");

    for id in ["ext_off", "ext_bound_off", "ext_upper", "int"] {
        let el = element(id);
        assert!(el.starts_with("<button "), "{id}: {el}");
        assert!(el.contains(" ae-to=\""), "{id}: {el}");
    }
    assert!(element("ext_off").contains(" disabled"), "{html}");
}

/// A web-gRPC server action runs through the lazy `grpc` plugin (never a raw JSON
/// `fetch`) and records the gRPC status code next to the error message.
#[test]
fn test_web_grpc_server_action_js_uses_grpc_plugin() {
    let js = extract_single_command_js(&grpc_server_action_cmd().as_view()).unwrap();
    for needle in [
        "window.Aether?.executeGrpcAction",
        "import('aether/plugins/grpc')",
        "grpcPath: \"/notes.v1.NotesService/Save\"",
        "endpointOrigin: \"https://api.example.com\"",
        "timeoutMs: 5000",
        "\"saveError\" + '_code'",
    ] {
        assert!(js.contains(needle), "missing {needle:?} in {js}");
    }
    assert!(!js.contains("'Content-Type': 'application/json'"), "{js}");

    let mut http = grpc_server_action_cmd();
    http.server_action_params_mut().set_web_transport(layout_rust_proto::ActionTransport::HttpJson);
    let http_js = extract_single_command_js(&http.as_view()).unwrap();
    assert!(!http_js.contains("executeGrpcAction"), "{http_js}");
    assert!(!command_uses_web_grpc(&http.as_view()));
}

/// The HTTP arm rejects a non-2xx response with the runtime's canonical `HttpError` and
/// writes `<key>` / `<key>_status` from `Aether.actionFailure` (STATE_SEMANTICS §5); the
/// gRPC arm writes `_status = 0` next to `_code`.
#[test]
fn test_server_action_js_writes_canonical_error_keys() {
    let mut http = grpc_server_action_cmd();
    http.server_action_params_mut().set_web_transport(layout_rust_proto::ActionTransport::HttpJson);
    let http_js = extract_single_command_js(&http.as_view()).unwrap();
    for needle in [
        "if (!r.ok) throw window.Aether.httpError(r.status);",
        "const __f = Aether.actionFailure(err);",
        "Aether.state[\"saveError\"] = __f.message;",
        "Aether.state[\"saveError\" + '_status'] = __f.status;",
    ] {
        assert!(http_js.contains(needle), "missing {needle:?} in {http_js}");
    }
    assert!(!http_js.contains("String(r.status)"), "{http_js}");

    let grpc_js = extract_single_command_js(&grpc_server_action_cmd().as_view()).unwrap();
    assert!(grpc_js.contains("Aether.state[\"saveError\" + '_status'] = 0;"), "{grpc_js}");
}

/// `client/web/runtime/src/http_errors.ts` is the web copy of
/// `aether_common::http_errors`; every runtime must produce byte-identical messages.
#[test]
fn test_web_http_error_table_matches_common() {
    let ts = include_str!(env!("AETHER_HTTP_ERRORS_TS_PATH"));
    let entry = regex::Regex::new(r"\[(\d{3}), '([^']*)'\],").unwrap();
    let web: Vec<(u16, String)> =
        entry.captures_iter(ts).map(|c| (c[1].parse().unwrap(), c[2].to_string())).collect();
    let common: Vec<(u16, String)> = aether_common::http_errors::REASON_PHRASES
        .iter()
        .map(|&(code, phrase)| (code, phrase.to_string()))
        .collect();
    assert_eq!(web, common, "http_errors.ts REASON_PHRASES drifted from aether_common");
    for needle in [
        "`HTTP ${status} ${phrase}` : `HTTP ${status}`",
        "`Network error: ${kind}`",
        "ERROR_STATUS_SUFFIX = '_status'",
        "INVALID_URL_MESSAGE = 'Invalid URL'",
        "UNDECODABLE_BODY_MESSAGE = 'Undecodable response body'",
    ] {
        assert!(ts.contains(needle), "http_errors.ts lost {needle:?}");
    }
    // The kind union, compared without whitespace so formatting cannot break it.
    let compact: String = ts.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact.contains("NetworkErrorKind=|'offline'|'timeout'|'dns'|'tls'|'aborted'|'unknown';")
            || compact
                .contains("NetworkErrorKind='offline'|'timeout'|'dns'|'tls'|'aborted'|'unknown';"),
        "http_errors.ts NetworkErrorKind drifted from aether_common::http_errors::NetworkErrorKind"
    );
    assert_eq!(aether_common::http_errors::ERROR_STATUS_SUFFIX, "_status");
    assert_eq!(aether_common::http_errors::INVALID_URL_MESSAGE, "Invalid URL");
    assert_eq!(aether_common::http_errors::UNDECODABLE_BODY_MESSAGE, "Undecodable response body");
    assert_eq!(aether_common::http_errors::http_error_message(404), "HTTP 404 Not Found");
    let kinds: Vec<&str> =
        aether_common::http_errors::NetworkErrorKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(kinds, ["offline", "timeout", "dns", "tls", "aborted", "unknown"]);
}

#[test]
fn test_command_uses_web_grpc_sees_nested_commands() {
    assert!(command_uses_web_grpc(&grpc_server_action_cmd().as_view()));
    let mut batch = layout_rust_proto::Command::new();
    batch.set_type(layout_rust_proto::CommandType::Batch);
    let mut delayed = layout_rust_proto::Command::new();
    delayed.set_type(layout_rust_proto::CommandType::Delayed);
    delayed.delayed_command_params_mut().set_command(grpc_server_action_cmd());
    batch.batch_params_mut().commands_mut().push(delayed);
    assert!(command_uses_web_grpc(&batch.as_view()));

    let mut outer = layout_rust_proto::Command::new();
    outer.set_type(layout_rust_proto::CommandType::ServerAction);
    outer.server_action_params_mut().set_url("/api/save");
    assert!(!command_uses_web_grpc(&outer.as_view()));
    outer.server_action_params_mut().on_success_mut().push(grpc_server_action_cmd());
    assert!(command_uses_web_grpc(&outer.as_view()));
}

/// Pages with a web-gRPC server action harvest the `grpc` plugin so its lazy chunk
/// is mapped and preloaded; pages without one do not.
#[test]
fn test_web_grpc_server_action_requires_grpc_plugin() {
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let render = |cmd: layout_rust_proto::Command| {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("notes");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Box);
        let mut button = layout_rust_proto::UINode::new();
        button.set_id("save");
        button.set_type(layout_rust_proto::NodeType::Button);
        let mut action = layout_rust_proto::Action::new();
        action.set_trigger("tap");
        action.commands_mut().push(cmd);
        button.actions_mut().push(action);
        root.children_mut().push(button);
        screen.set_root(root);
        transcode_upb_screen_direct(
            &screen,
            "/notes",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .unwrap()
    };
    let art = render(grpc_server_action_cmd());
    assert!(art.required_plugins.contains("grpc"), "{:?}", art.required_plugins);

    let mut http = grpc_server_action_cmd();
    http.server_action_params_mut().set_web_transport(layout_rust_proto::ActionTransport::HttpJson);
    let art = render(http);
    assert!(!art.required_plugins.contains("grpc"), "{:?}", art.required_plugins);
}

/// Double-tap, long-press and scroll-end handlers are read only from typed
/// `Action`s (`onDoubleTap` / `onLongPress` / `onEndReached`). The
/// deprecated string fields (`GestureConfig.on_double_tap`,
/// `GestureConfig.on_long_press`, `UINode.scroll_on_end_reached`) are never
/// consulted, so a node that carries ONLY those renders no handler at all.
#[test]
fn test_typed_gesture_and_end_reached_handlers_render_without_string_fields() {
    fn handler_hash(act: &layout_rust_proto::Action) -> String {
        manifest_action(&act.as_view(), false).expect("action lowers to JS").id
    }

    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    // 1. Commands-only `onEndReached` on a ScrollView whose `scroll_on_end_reached` string
    //    field is EMPTY.
    let mut list = layout_rust_proto::UINode::new();
    list.set_id("list");
    list.set_type(layout_rust_proto::NodeType::ScrollView);
    list.set_scroll_end_reached_threshold(0.8);
    list.set_scroll_is_loading_key("isLoading");
    let mut end_act = layout_rust_proto::Action::new();
    end_act.set_trigger(TRIGGER_END_REACHED);
    let mut page_cmd = layout_rust_proto::Command::new();
    page_cmd.set_type(layout_rust_proto::CommandType::SetState);
    page_cmd.set_state_params_mut().set_key("page");
    page_cmd.set_state_params_mut().value_mut().set_int_value(2);
    end_act.commands_mut().push(page_cmd);
    let end_hash = handler_hash(&end_act);
    list.actions_mut().push(end_act);
    assert!(list.scroll_on_end_reached().is_empty());
    root.children_mut().push(list);

    // 2. Typed double-tap (commands) and long-press (script fallback) with EMPTY gesture string
    //    fields.
    let mut card = layout_rust_proto::UINode::new();
    card.set_id("card");
    card.set_type(layout_rust_proto::NodeType::Box);
    let mut dt_act = layout_rust_proto::Action::new();
    dt_act.set_trigger(TRIGGER_DOUBLE_TAP);
    let mut like_cmd = layout_rust_proto::Command::new();
    like_cmd.set_type(layout_rust_proto::CommandType::ToggleState);
    like_cmd.toggle_state_params_mut().set_key("liked");
    dt_act.commands_mut().push(like_cmd);
    let dt_hash = handler_hash(&dt_act);
    let mut lp_act = layout_rust_proto::Action::new();
    lp_act.set_trigger(TRIGGER_LONG_PRESS);
    lp_act.set_script_payload("Aether.haptics('heavy')");
    let lp_hash = handler_hash(&lp_act);
    card.actions_mut().push(dt_act);
    card.actions_mut().push(lp_act);
    root.children_mut().push(card);

    // 3. Legacy-only node: string fields set, no typed actions. Documents the retirement of the
    //    string fields on the web renderer.
    let mut legacy = layout_rust_proto::UINode::new();
    legacy.set_id("legacy");
    legacy.set_type(layout_rust_proto::NodeType::ScrollView);
    legacy.set_scroll_on_end_reached("loadMore()");
    legacy.gesture_mut().set_on_double_tap("likeCard()");
    legacy.gesture_mut().set_on_long_press("openMenu()");
    root.children_mut().push(legacy);

    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/gestures",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let manifest = &art.route_scripts.page_js;

    let opening_tag = |id: &str| -> String {
        let needle = format!("id=\"{}\"", id);
        let id_at =
            html.find(&needle).unwrap_or_else(|| panic!("missing element {}: {}", id, html));
        let start = html[..id_at].rfind('<').unwrap();
        let end = id_at + html[id_at..].find('>').unwrap();
        html[start..=end].to_string()
    };

    let list_tag = opening_tag("list");
    assert!(
        list_tag.contains(&format!(" {}=\"{}\"", ATTR_END_REACHED, end_hash)),
        "typed onEndReached must stamp {} on the ScrollView: {}",
        ATTR_END_REACHED,
        list_tag
    );
    assert!(
        list_tag.contains(&format!(" {}=\"0.8\"", ATTR_THRESHOLD))
            && list_tag.contains(&format!(" {}=\"isLoading\"", ATTR_LOADING_KEY)),
        "scroll tuning attributes must sit on the same element: {}",
        list_tag
    );
    assert!(
        manifest.contains(&format!("\"{}\": function", end_hash)),
        "manifest must carry the onEndReached handler under {}: {}",
        end_hash,
        manifest
    );

    let card_tag = opening_tag("card");
    assert!(
        card_tag.contains(&format!(" {}=\"{}\"", ATTR_DOUBLE_TAP, dt_hash)),
        "typed onDoubleTap must stamp {}: {}",
        ATTR_DOUBLE_TAP,
        card_tag
    );
    assert!(
        card_tag.contains(&format!(" {}=\"{}\"", ATTR_PRESS, lp_hash)),
        "typed onLongPress must stamp {}: {}",
        ATTR_PRESS,
        card_tag
    );
    assert!(
        // Untrusted render: the Commands handler is a closure, the script
        // handler a marker for the sandbox.
        manifest.contains(&format!("\"{}\": function", dt_hash))
            && manifest.contains(&format!("\"{}\": {{sandbox: \"{}\"}}", lp_hash, lp_hash)),
        "manifest must carry both gesture handlers: {}",
        manifest
    );

    let legacy_tag = opening_tag("legacy");
    for attr in [ATTR_END_REACHED, ATTR_DOUBLE_TAP, ATTR_PRESS] {
        assert!(
            !legacy_tag.contains(&format!(" {}=", attr)),
            "deprecated string field must not render {}: {}",
            attr,
            legacy_tag
        );
    }
    for legacy_script in ["loadMore()", "likeCard()", "openMenu()"] {
        assert!(
            !manifest.contains(legacy_script),
            "deprecated string field must not reach the manifest ({}): {}",
            legacy_script,
            manifest
        );
    }
}

/// An `Input` without an explicit state key binds to the key its change
/// handler writes, discovered from the typed `SetState` / `ToggleState`
/// commands. Prefixed keys pass through verbatim. A script-only handler is
/// opaque, so nothing is discovered from it.
#[test]
fn test_input_bind_key_discovered_from_typed_change_commands() {
    fn input_with_change(
        id: &str,
        trigger: &str,
        cmd: layout_rust_proto::Command,
    ) -> layout_rust_proto::UINode {
        let mut input = layout_rust_proto::UINode::new();
        input.set_id(id);
        input.set_type(layout_rust_proto::NodeType::Input);
        let mut act = layout_rust_proto::Action::new();
        act.set_trigger(trigger);
        act.commands_mut().push(cmd);
        input.actions_mut().push(act);
        input
    }
    fn set_state(key: &str) -> layout_rust_proto::Command {
        let mut cmd = layout_rust_proto::Command::new();
        cmd.set_type(layout_rust_proto::CommandType::SetState);
        cmd.set_state_params_mut().set_key(key);
        cmd.set_state_params_mut().value_mut().set_string_value("$value");
        cmd
    }

    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);

    root.children_mut().push(input_with_change("email", TRIGGER_CHANGE, set_state("form.email")));
    root.children_mut().push(input_with_change(
        "theme",
        "onChangeText",
        set_state("storage.theme"),
    ));
    let mut toggle = layout_rust_proto::Command::new();
    toggle.set_type(layout_rust_proto::CommandType::ToggleState);
    toggle.toggle_state_params_mut().set_key("session.agreed");
    root.children_mut().push(input_with_change("agreed", "onValueChange", toggle));

    // A non-change trigger must not be mistaken for the bound key.
    let mut nav = layout_rust_proto::Command::new();
    nav.set_type(layout_rust_proto::CommandType::Navigate);
    nav.navigate_params_mut().set_screen_id("/next");
    let mut unbound = input_with_change("unbound", TRIGGER_CHANGE, nav);
    let mut tap = layout_rust_proto::Action::new();
    tap.set_trigger(TRIGGER_TAP);
    tap.commands_mut().push(set_state("tapped"));
    unbound.actions_mut().push(tap);
    root.children_mut().push(unbound);

    // A script-only change handler is opaque to discovery.
    let mut scripted = layout_rust_proto::UINode::new();
    scripted.set_id("scripted");
    scripted.set_type(layout_rust_proto::NodeType::Input);
    let mut script_act = layout_rust_proto::Action::new();
    script_act.set_trigger(TRIGGER_CHANGE);
    script_act.set_script_payload("Aether.state.query = $value");
    scripted.actions_mut().push(script_act);
    root.children_mut().push(scripted);

    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/inputs",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    let opening_tag = |id: &str| -> String {
        let needle = format!("id=\"{}\"", id);
        let id_at =
            html.find(&needle).unwrap_or_else(|| panic!("missing element {}: {}", id, html));
        let start = html[..id_at].rfind('<').unwrap();
        let end = id_at + html[id_at..].find('>').unwrap();
        html[start..=end].to_string()
    };

    for (id, key) in
        [("email", "form.email"), ("theme", "storage.theme"), ("agreed", "session.agreed")]
    {
        let tag = opening_tag(id);
        assert!(
            tag.contains(&format!(" {}=\"{}\"", ATTR_BIND, key)),
            "{} must bind to {} via its typed change command: {}",
            id,
            key,
            tag
        );
    }
    for id in ["unbound", "scripted"] {
        let tag = opening_tag(id);
        assert!(
            !tag.contains(&format!(" {}=", ATTR_BIND)),
            "{} must not receive a bind key: {}",
            id,
            tag
        );
    }
}

/// A manifest body that parses as JSON is emitted as data. The retired
/// JSON action-payload shape is no longer recognised or compiled: handlers
/// reach the manifest only as JS lowered from typed commands (or as an
/// opaque script fallback).
#[test]
fn test_manifest_json_bodies_are_data_not_handlers() {
    let payload = r#"[{"command": "setState", "key": "done", "value": true}]"#;
    let hash = crate::expr::compute_expression_hash(payload);
    let mut entries = std::collections::HashMap::new();
    entries.insert(hash, payload.to_string());
    entries.insert("e_obj".to_string(), r#"{"a": 1}"#.to_string());

    let manifest = generate_manifest_js_from_entries(&entries, true);
    assert!(
        manifest.contains(&format!("return {}", payload)),
        "JSON array body must be returned verbatim: {}",
        manifest
    );
    assert!(
        manifest.contains(r#"return ({"a": 1})"#),
        "JSON object body must be returned verbatim: {}",
        manifest
    );
    assert!(
        !manifest.contains("Aether.state["),
        "JSON payloads must not be compiled into state writes: {}",
        manifest
    );
}

/// `onInput` reaches the page as `ae-input` (run on every DOM `input` event)
/// and `onChange` as `ae-change` (run on the commit `change`), so the web
/// gives them the timing Android and iOS do.
#[test]
fn test_input_and_change_handlers_get_their_own_attributes() {
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    let mut input = layout_rust_proto::UINode::new();
    input.set_id("name");
    input.set_type(layout_rust_proto::NodeType::Input);
    input.set_input_state_key("name");
    for (trigger, key) in [(TRIGGER_INPUT, "typed"), (TRIGGER_CHANGE, "committed")] {
        let mut act = layout_rust_proto::Action::new();
        act.set_trigger(trigger);
        act.commands_mut().push(set_state_test_command(key, "yes"));
        input.actions_mut().push(act);
    }
    root.children_mut().push(input);
    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/inputs",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let id_at = html.find("id=\"name\"").unwrap_or_else(|| panic!("missing input: {html}"));
    let start = html[..id_at].rfind('<').unwrap();
    let end = id_at + html[id_at..].find('>').unwrap();
    let tag = &html[start..=end];
    assert_eq!(tag.matches(&format!(" {ATTR_INPUT}=\"")).count(), 1, "{tag}");
    assert_eq!(tag.matches(&format!(" {ATTR_CHANGE}=\"")).count(), 1, "{tag}");
}

#[test]
fn test_html_image_long_press_emits_attr_and_requires_iframe_plugin() {
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    let mut html_node = layout_rust_proto::UINode::new();
    html_node.set_id("mail_html");
    html_node.set_type(layout_rust_proto::NodeType::Html);
    html_node.set_html_source("<img src=\"/api/img.png\" alt=\"Photo\" />");
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger(TRIGGER_IMAGE_LONG_PRESS);
    act.commands_mut().push(set_state_test_command("picked", "yes"));
    html_node.actions_mut().push(act);
    root.children_mut().push(html_node);
    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/mail",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let id_at = html.find("id=\"mail_html\"").unwrap_or_else(|| panic!("missing iframe: {html}"));
    let start = html[..id_at].rfind('<').unwrap();
    let end = id_at + html[id_at..].find('>').unwrap();
    let tag = &html[start..=end];
    assert!(
        tag.contains(&format!(" {ATTR_IMAGE_LONG_PRESS}=\"")),
        "expected {ATTR_IMAGE_LONG_PRESS} on iframe tag: {tag}"
    );
    assert!(art.required_plugins.contains("iframe"), "expected iframe plugin required");
    assert!(art.has_feature("iframe"), "expected iframe feature bit set");
}

#[test]
fn scroll_view_on_refresh_and_refreshing_emit_ssr_attrs_and_gestures_feature() {
    let reg = AtomicStyleRegistry::new(CompilationMode::Development);
    let frozen = reg.freeze();
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut sv = layout_rust_proto::UINode::new();
    sv.set_id("ptr_list");
    sv.set_type(layout_rust_proto::NodeType::ScrollView);
    sv.set_scroll_refreshing(true);
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger(TRIGGER_REFRESH);
    act.commands_mut().push(set_state_test_command("refreshed", "yes"));
    sv.actions_mut().push(act);
    let mut bind = layout_rust_proto::StateBinding::new();
    bind.set_key("refreshing");
    bind.ast_mut().ident_expr_mut().set_name("isSyncing");
    sv.state_bindings_mut().push(bind);
    screen.set_root(sv);

    let art = transcode_upb_screen_direct(
        &screen,
        "/ptr",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(art.has_feature("gestures"), "onRefresh must enable gestures plugin");
    let html = &art.shell_root_html;
    assert!(html.contains(&format!(" {ATTR_ON_REFRESH}=\"")), "missing {ATTR_ON_REFRESH}: {html}");
    assert!(
        html.contains(&format!(" {ATTR_REFRESHING}=\"true\"")),
        "missing {ATTR_REFRESHING}: {html}"
    );
    assert!(
        html.contains(&format!("{ATTR_ATTR_PREFIX}ptr_list:isSyncing:{ATTR_REFRESHING}:")),
        "missing reactive refreshing binding comment: {html}"
    );
}
