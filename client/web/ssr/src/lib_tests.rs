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

use super::*;

/// URLs the renderer writes unchanged. The same vectors are asserted
/// against `SECURITY_SAFE_URL` by the web runtime's `url_policy_spec`,
/// so the two halves of the policy cannot drift apart unnoticed.
const SAFE_URLS: &[&str] = &[
    "",
    "/",
    "/dashboard",
    "/a/b?c=d#e",
    "dashboard",
    "./x",
    "../x",
    "?q=1",
    "#top",
    "//cdn.example/x",
    "http://example.com/",
    "https://example.com/a?b=c:d",
    "HTTPS://EXAMPLE.COM/",
    "mailto:someone@example.com",
    "tel:+15555550100",
    "/path:with:colons",
    "/x?redirect=javascript:alert(1)",
];

/// URLs the renderer refuses. Includes the classic tokenizer tricks: the
/// policy never has to normalise them, because any colon before the first
/// `/`, `?` or `#` is a refusal unless the exact allowed prefix is present.
const UNSAFE_URLS: &[&str] = &[
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "javascript&colon;alert(1)",
    "java\tscript:alert(1)",
    "java\nscript:alert(1)",
    " javascript:alert(1)",
    "vbscript:msgbox(1)",
    "data:text/html,<script>alert(1)</script>",
    "data:image/svg+xml,<svg onload=alert(1)>",
    "blob:https://example.com/uuid",
    "file:///etc/passwd",
    "ftp://example.com/",
    "x:y",
    "&#106;avascript:alert(1)",
];

#[test]
fn safe_url_accepts_relative_and_allow_listed_schemes() {
    for u in SAFE_URLS {
        assert!(is_safe_url(u), "expected {u:?} to be accepted");
        assert_eq!(safe_url(u).as_ref(), *u);
    }
}

#[test]
fn safe_url_refuses_every_other_scheme_and_smuggled_colon() {
    for u in UNSAFE_URLS {
        assert!(!is_safe_url(u), "expected {u:?} to be refused");
        assert_eq!(safe_url(u).as_ref(), URL_INVALID);
    }
}

#[test]
fn safe_image_url_additionally_accepts_inline_images_only() {
    assert_eq!(
        safe_image_url("data:image/png;base64,iVBORw0KGgo=").as_ref(),
        "data:image/png;base64,iVBORw0KGgo="
    );
    assert_eq!(safe_image_url("data:image/svg+xml,<svg/>").as_ref(), "data:image/svg+xml,<svg/>");
    assert_eq!(safe_image_url("DATA:IMAGE/png;base64,AA==").as_ref(), "DATA:IMAGE/png;base64,AA==");
    assert_eq!(safe_image_url("data:text/html,<script>alert(1)</script>").as_ref(), URL_INVALID);
    assert_eq!(safe_image_url("javascript:alert(1)").as_ref(), URL_INVALID);
    assert_eq!(
        safe_image_url("https://example.com/pic.jpg").as_ref(),
        "https://example.com/pic.jpg"
    );
    assert_eq!(safe_image_url("/pic.jpg").as_ref(), "/pic.jpg");
    assert_eq!(
        safe_image_url("client_resource://SMILE").as_ref(),
        "/_aether/assets/client_resource/SMILE.svg"
    );
    // Only `client_resource://` is rewritten; another custom scheme is not a safe URL on the web.
    assert_eq!(safe_image_url("app_icon://SMILE").as_ref(), URL_INVALID);
    assert_eq!(
        safe_image_url("client_resource://bundle/ic_badge").as_ref(),
        "/_aether/assets/client_resource/bundle/ic_badge.svg"
    );
    assert_eq!(safe_image_url("client_resource://../secret").as_ref(), URL_INVALID);
}

#[test]
fn url_invalid_is_itself_safe_and_inert() {
    // The substitute must pass the policy (so re-sanitising is a no-op)
    // and must never be mistaken for a relative route.
    assert!(!is_safe_url(URL_INVALID) || URL_INVALID.starts_with("about:"));
    assert_eq!(safe_url(URL_INVALID).as_ref(), URL_INVALID);
    assert!(URL_INVALID.starts_with("about:invalid"));
}

#[test]
fn escape_html_into_escapes_the_five_and_copies_the_rest() {
    let mut out = String::from("x=");
    escape_html_into(&mut out, r#"a<b>&"c'd"#);
    assert_eq!(out, "x=a&lt;b&gt;&amp;&quot;c&#39;d");
    let mut out = String::new();
    escape_html_into(&mut out, "plain ünïcödé text");
    assert_eq!(out, "plain ünïcödé text");
    assert_eq!(escape_html("\" onmouseover=\"alert(1)"), "&quot; onmouseover=&quot;alert(1)");
}

#[test]
fn comment_safe_leaves_identifiers_alone_and_breaks_every_terminator() {
    for s in [
        "ae-s:node_1:state.user.name",
        "ae-attr:tab-1:isActive:style.backgroundColor:e_1a2b3c4d",
        "a-b-c",
        "-x-",
        "",
    ] {
        assert!(matches!(comment_safe(s), Cow::Borrowed(_)), "{s:?} must be borrowed");
        assert_eq!(comment_safe(s).as_ref(), s);
    }
    for (input, expected) in [
        ("a-->b", "a-_>b"),
        ("a--!>b", "a-_!>b"),
        ("<!-->", "<!-_>"),
        ("<!--->", "<!-_->"),
        ("----", "-_-_"),
        ("x---y", "x-_-y"),
    ] {
        let out = comment_safe(input);
        assert_eq!(out.as_ref(), expected);
        for terminator in ["-->", "--!>", "<!-->", "<!--->", "--"] {
            assert!(
                !out.contains(terminator),
                "{input:?} -> {out:?} still contains {terminator:?}"
            );
        }
    }
}

#[test]
fn attr_name_policy_admits_data_aria_ae_and_svg_names_and_refuses_handlers() {
    for ok in [
        "data-x",
        "data-foo-bar",
        "aria-label",
        "ae-click",
        "xlink:href",
        "stroke-width",
        "fill",
        "viewBox",
        "_x",
        "a.b",
    ] {
        assert!(is_safe_attr_name(ok), "{ok:?} should be accepted");
    }
    for bad in [
        "",
        "onclick",
        "ONLOAD",
        "onmouseover",
        "on",
        "x\" onclick=\"y",
        "x y",
        "1x",
        "-x",
        "x=",
        "x>",
        "data-\"",
        "data-x onload",
    ] {
        assert!(!is_safe_attr_name(bad), "{bad:?} should be refused");
    }
}

#[test]
fn css_property_name_policy() {
    for ok in [
        "color",
        "background-color",
        "-webkit-line-clamp",
        "--aether-shimmer-duration",
        "fontSize",
        "z_index",
    ] {
        assert!(is_safe_css_property_name(ok), "{ok:?} should be accepted");
    }
    for bad in [
        "",
        "-",
        "--",
        "color: red; background",
        "color;",
        "}",
        "x}",
        "1x",
        "a b",
        "url(x)",
        "<style",
    ] {
        assert!(!is_safe_css_property_name(bad), "{bad:?} should be refused");
    }
}

#[test]
fn test_pure_protobuf_direct_single_pass_ssr() {
    let mut screen = UIScreen::new();
    screen.set_screen_id("test_pure_pb");
    screen.set_title("Pure Protobuf Test");
    screen.set_script_module("console.log('init');");

    let mut root = UINode::new();
    root.set_id("root_box");
    root.set_type(NodeType::Box);

    let mut text_child = UINode::new();
    text_child.set_id("h1_node");
    text_child.set_type(NodeType::Text);
    text_child.set_text_value("Direct Pure UPB Heading");
    text_child.set_a11y_heading_level(1);
    root.children_mut().push(text_child);

    let mut p_child = UINode::new();
    p_child.set_id("p_node");
    p_child.set_type(NodeType::Text);
    p_child.set_text_value("This is rendered from pure UPB wire format.");
    p_child.class_selectors_mut().push("lead");
    root.children_mut().push(p_child);

    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    assert!(!pb_bytes.is_empty());

    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding pure protobuf bytes failed");

    assert_eq!(artifacts.page_title, "Pure Protobuf Test");
    assert!(
        artifacts.shell_root_html.contains("<h1"),
        "HTML must contain <h1 tag, got: {}",
        artifacts.shell_root_html
    );
    assert!(
        artifacts.shell_root_html.contains("Direct Pure UPB Heading"),
        "HTML must contain heading text"
    );
    assert!(artifacts.shell_root_html.contains("lead"), "HTML must contain lead class");
}

#[test]
fn test_camera_view_ssr_and_asset_injection() {
    let mut screen = UIScreen::new();
    screen.set_screen_id("test_camera");
    screen.set_title("Camera Test");

    let mut root = UINode::new();
    root.set_id("camera_node");
    root.set_type(NodeType::CameraView);
    root.set_camera_facing(layout_rust_proto::CameraFacing::Front);
    root.class_selectors_mut().push("camera-view");

    let mut child_btn = UINode::new();
    child_btn.set_id("shutter_btn");
    child_btn.set_type(NodeType::Button);
    child_btn.set_text_value("Snap");
    root.children_mut().push(child_btn);

    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/camera",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding camera screen failed");

    // Verify stylesheet injection
    assert!(
        artifacts.route_style_urls.iter().any(|u| u.contains("aether-camera.css")),
        "route_style_urls must include aether-camera.css, got: {:?}",
        artifacts.route_style_urls
    );

    // Verify viewfinder DOM container
    assert!(
        artifacts.shell_root_html.contains(CLASS_CAMERA_VIEWFINDER),
        "HTML must contain {}, got: {}",
        CLASS_CAMERA_VIEWFINDER,
        artifacts.shell_root_html
    );
    assert!(
        artifacts.shell_root_html.contains(&format!("{}=\"\"", ATTR_CAMERA)),
        "HTML must contain {} attribute",
        ATTR_CAMERA
    );
    assert!(
        artifacts.shell_root_html.contains("data-facing=\"front\""),
        "HTML must preserve data-facing attribute"
    );

    // Verify inner video element
    assert!(
        artifacts.shell_root_html.contains(&format!(
            "<video class=\"{}\" playsinline autoplay muted></video>",
            CLASS_CAMERA_VIDEO
        )),
        "HTML must contain embedded mechanical video element"
    );

    // Verify overlay child content
    assert!(
        artifacts.shell_root_html.contains(&format!("<div class=\"{}\">", CLASS_CAMERA_CONTENT)),
        "HTML must contain {} overlay container",
        CLASS_CAMERA_CONTENT
    );
    assert!(artifacts.shell_root_html.contains("Snap"), "HTML must contain child button content");
}

#[test]
fn test_html_transcoder_set_state_command_lowers_to_js() {
    use crate::layout_rust_proto::{Action, Command, CommandType, SetStateParams};

    let mut set_cmd = Command::new();
    set_cmd.set_type(CommandType::SetState);
    let mut set_p = SetStateParams::new();
    set_p.set_key("status");
    let mut set_v = layout_rust_proto::LiteralValue::new();
    set_v.set_string_value("valid");
    set_p.set_value(set_v);
    set_cmd.set_set_state_params(set_p);

    let mut action = Action::new();
    action.commands_mut().push(set_cmd);

    let js_str =
        html::actions::extract_action_string(&action.as_view()).expect("Should extract JS");
    assert!(js_str.contains("status"));
    assert!(js_str.contains("valid"));
}

/// Pins the precedence inside [`html::actions::extract_action_string`]: **typed commands win.**
///
/// The compiler emits `commands` and `script_payload` as two *complete* encodings of the same
/// handler (it lowers all-or-nothing, then re-encodes the whole expression as script), so a
/// client must consume exactly one of them.
///
/// Web used to pick the script, which was the opposite of what Android and iOS
/// `handleProtoAction` do. Both were internally exclusive, so neither double-executed, but the
/// same `Action` ran the typed path on native and arbitrary JS on the web, and nothing
/// compared the two encodings. All three renderers now agree on commands: a bounded, typed
/// vocabulary is both safer than arbitrary JavaScript and the thing the renderer can actually
/// reason about.
///
/// An `Action` carrying both is a compiler defect, so `extract_action_string` also warns --
/// see `test_classify_action_encoding_detects_dual_encoding`.
#[test]
fn test_extract_action_string_prefers_commands_over_script_payload() {
    use crate::layout_rust_proto::{Action, Command, CommandType, SetStateParams};

    let mut set_cmd = Command::new();
    set_cmd.set_type(CommandType::SetState);
    let mut set_p = SetStateParams::new();
    set_p.set_key("from_command");
    let mut set_v = layout_rust_proto::LiteralValue::new();
    set_v.set_string_value("1");
    set_p.set_value(set_v);
    set_cmd.set_set_state_params(set_p);

    let mut action = Action::new();
    action.commands_mut().push(set_cmd);
    action.set_script_payload("Aether.state[\"from_script\"] = 1;");

    let js =
        html::actions::extract_action_string(&action.as_view()).expect("should extract something");

    assert!(
        js.contains("from_command"),
        "typed commands must win when both encodings are present, got: {js}"
    );
    assert!(
        !js.contains("from_script"),
        "the script encoding must NOT also be emitted -- that would double-execute the \
             handler, got: {js}"
    );
}

/// Lowering the command list to JS is all-or-nothing: an `Action` whose commands only
/// *partially* lower must never run the subset that happened to lower.
///
/// Before this pin, `extract_action_string` `filter_map`ped the commands and joined whatever
/// survived, so a two-command handler with one unlowerable command silently ran as a
/// one-command handler -- neither of the compiler's two complete encodings. The rule now is:
/// every command lowers or none does; if none, the complete `script_payload` runs when there
/// is one (transitional, while the compiler still emits both), and the handler is dropped when
/// there is not.
///
/// A `Dialog` command explicitly typed `Custom` with neither a `target_node_id` nor a message
/// is the unlowerable command here: it is the one arm of `extract_single_command_js` that
/// returns `None` for a degenerate instance of a command type that otherwise *is* covered
/// on web.
#[test]
fn test_extract_action_string_never_runs_a_partial_command_list() {
    use crate::layout_rust_proto::{
        dialog_params::DialogType, Action, Command, CommandType, DialogParams, SetStateParams,
    };

    let lowerable = || {
        let mut set_cmd = Command::new();
        set_cmd.set_type(CommandType::SetState);
        let mut set_p = SetStateParams::new();
        set_p.set_key("from_command");
        let mut set_v = layout_rust_proto::LiteralValue::new();
        set_v.set_string_value("1");
        set_p.set_value(set_v);
        set_cmd.set_set_state_params(set_p);
        set_cmd
    };
    let unlowerable = || {
        let mut dialog_cmd = Command::new();
        dialog_cmd.set_type(CommandType::Dialog);
        // Custom dialog with nothing to open and nothing to say: there is no JS for it.
        let mut dialog_p = DialogParams::new();
        dialog_p.set_dialog_type(DialogType::Custom);
        dialog_cmd.set_dialog_params(dialog_p);
        dialog_cmd
    };

    // Sanity: the fixture really is partially lowerable, otherwise the test proves nothing.
    assert!(html::commands::extract_single_command_js(&lowerable().as_view()).is_some());
    assert!(html::commands::extract_single_command_js(&unlowerable().as_view()).is_none());

    // Both encodings present: the complete script runs, not the lowerable half of the list.
    let mut both = Action::new();
    both.commands_mut().push(lowerable());
    both.commands_mut().push(unlowerable());
    both.set_script_payload("Aether.state[\"from_script\"] = 1;");
    let js = html::actions::extract_action_string(&both.as_view())
        .expect("a partially lowerable list with a script must still render");
    assert!(
        js.contains("from_script") && !js.contains("from_command"),
        "must run the complete script, never a partial command list, got: {js}"
    );

    // Commands only: nothing complete is available, so the handler is dropped, not truncated.
    let mut commands_only = Action::new();
    commands_only.commands_mut().push(lowerable());
    commands_only.commands_mut().push(unlowerable());
    assert_eq!(
        html::actions::extract_action_string(&commands_only.as_view()),
        None,
        "a partially lowerable list with no script must be dropped, not run in part"
    );

    // And a fully lowerable list still runs in full (order preserved).
    let mut complete = Action::new();
    complete.commands_mut().push(lowerable());
    complete.commands_mut().push(lowerable());
    let js = html::actions::extract_action_string(&complete.as_view()).expect("fully lowerable");
    assert_eq!(js.matches("from_command").count(), 2, "got: {js}");
}

/// `COMMAND_TYPE_CONDITIONAL` (STATE_SEMANTICS.md §18) lowers to an IIFE that evaluates the
/// condition once inside `try` (a throw selects `else`) and takes `then` only for `true` /
/// `"true"`. Both lists lower all-or-nothing, and a conditional with two empty lists has no
/// JS.
#[test]
fn test_conditional_lowers_to_fail_closed_iife() {
    use crate::layout_rust_proto::{
        dialog_params::DialogType, Command, CommandType, ConditionalParams, DialogParams,
        SetStateParams,
    };

    let set = |key: &str| {
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SetState);
        let mut p = SetStateParams::new();
        p.set_key(key);
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("1");
        p.set_value(v);
        cmd.set_set_state_params(p);
        cmd
    };
    let conditional = |cond: bool, then: Vec<Command>, otherwise: Vec<Command>| {
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Conditional);
        let mut p = ConditionalParams::new();
        if cond {
            let mut ident = expr_rust_proto::expr::Ident::new();
            ident.set_name("state.flag");
            let mut e = expr_rust_proto::Expr::new();
            e.set_ident_expr(ident);
            p.set_condition(e);
        }
        for c in then {
            p.then_commands_mut().push(c);
        }
        for c in otherwise {
            p.else_commands_mut().push(c);
        }
        cmd.set_conditional_params(p);
        cmd
    };

    let js = html::commands::extract_single_command_js(
        &conditional(true, vec![set("a")], vec![set("b")]).as_view(),
    )
    .expect("a fully lowerable conditional lowers");
    assert!(js.starts_with("(() => { let __c; try { __c = ("), "got: {js}");
    assert!(js.contains("catch (_) { __c = false; }"), "got: {js}");
    let (then_part, else_part) = js
        .split_once("if (__c === true || __c === 'true') {")
        .and_then(|(_, rest)| rest.split_once("} else {"))
        .expect("then and else blocks");
    assert!(
        then_part.contains("Aether.state[\"a\"] = \"1\"") && !then_part.contains("\"b\""),
        "got: {js}"
    );
    assert!(
        else_part.contains("Aether.state[\"b\"] = \"1\"") && !else_part.contains("\"a\""),
        "got: {js}"
    );

    // One-armed: the empty else is an empty block.
    let js = html::commands::extract_single_command_js(
        &conditional(true, vec![set("a")], vec![]).as_view(),
    )
    .expect("a one-armed conditional lowers");
    assert!(js.contains("else {} })()"), "got: {js}");

    // No condition: fails closed.
    let js = html::commands::extract_single_command_js(
        &conditional(false, vec![set("a")], vec![set("b")]).as_view(),
    )
    .expect("a conditional without a condition still lowers");
    assert!(js.contains("__c = (false);"), "got: {js}");

    // All-or-nothing: an unlowerable command in either list refuses the whole conditional.
    let mut dialog_cmd = Command::new();
    dialog_cmd.set_type(CommandType::Dialog);
    let mut dialog_p = DialogParams::new();
    dialog_p.set_dialog_type(DialogType::Custom);
    dialog_cmd.set_dialog_params(dialog_p);
    assert_eq!(
        html::commands::extract_single_command_js(
            &conditional(true, vec![set("a")], vec![dialog_cmd]).as_view()
        ),
        None
    );
    assert_eq!(
        html::commands::extract_single_command_js(&conditional(true, vec![], vec![]).as_view()),
        None
    );
}

/// A dual-encoded `Action` must be *classifiable* as such, not merely resolved by precedence.
///
/// The warning in `extract_action_string` goes to stderr, which is impractical to assert
/// against here, so the detection predicate it depends on is tested directly. Without this,
/// the precedence test above would still pass if the warning were deleted outright.
#[test]
fn test_classify_action_encoding_detects_dual_encoding() {
    use crate::html::actions::{classify_action_encoding, ActionEncoding};
    use crate::layout_rust_proto::{Action, Command, CommandType, SetStateParams};

    let make_cmd = || {
        let mut set_cmd = Command::new();
        set_cmd.set_type(CommandType::SetState);
        let mut set_p = SetStateParams::new();
        set_p.set_key("k");
        let mut set_v = layout_rust_proto::LiteralValue::new();
        set_v.set_string_value("1");
        set_p.set_value(set_v);
        set_cmd.set_set_state_params(set_p);
        set_cmd
    };

    let mut both = Action::new();
    both.commands_mut().push(make_cmd());
    both.set_script_payload("doThing();");
    assert_eq!(classify_action_encoding(&both.as_view()), ActionEncoding::Both);

    let mut commands_only = Action::new();
    commands_only.commands_mut().push(make_cmd());
    assert_eq!(classify_action_encoding(&commands_only.as_view()), ActionEncoding::CommandsOnly);

    let mut script_only = Action::new();
    script_only.set_script_payload("doThing();");
    assert_eq!(classify_action_encoding(&script_only.as_view()), ActionEncoding::ScriptOnly);

    // Whitespace-only is "absent", matching the `trim()` guard in extract_action_string --
    // otherwise a formatting artifact would read as a compiler defect.
    let mut blank_script = Action::new();
    blank_script.commands_mut().push(make_cmd());
    blank_script.set_script_payload("   \n\t ");
    assert_eq!(classify_action_encoding(&blank_script.as_view()), ActionEncoding::CommandsOnly);

    assert_eq!(classify_action_encoding(&Action::new().as_view()), ActionEncoding::Neither);
}

/// A script-only `Action` must still render: preferring commands must not mean *requiring*
/// them. This is the encoding the compiler emits when a handler cannot be lowered at all.
#[test]
fn test_extract_action_string_uses_script_when_no_commands() {
    use crate::layout_rust_proto::Action;

    let mut action = Action::new();
    action.set_script_payload("Aether.state[\"from_script\"] = 1;");

    let js =
        html::actions::extract_action_string(&action.as_view()).expect("script-only must render");
    assert!(js.contains("from_script"), "got: {js}");
}

/// The other side of the branch: an empty or whitespace-only `script_payload` must fall
/// through to the command encoding rather than yielding an empty handler.
///
/// The whitespace case matters because the guard is `sp.trim().is_empty()`, not
/// `sp.is_empty()` -- a payload of `"   "` is treated as absent.
#[test]
fn test_extract_action_string_falls_back_to_commands_when_script_is_blank() {
    use crate::layout_rust_proto::{Action, Command, CommandType, SetStateParams};

    for blank in ["", "   \n\t "] {
        let mut set_cmd = Command::new();
        set_cmd.set_type(CommandType::SetState);
        let mut set_p = SetStateParams::new();
        set_p.set_key("from_command");
        let mut set_v = layout_rust_proto::LiteralValue::new();
        set_v.set_string_value("1");
        set_p.set_value(set_v);
        set_cmd.set_set_state_params(set_p);

        let mut action = Action::new();
        action.commands_mut().push(set_cmd);
        action.set_script_payload(blank);

        let js = html::actions::extract_action_string(&action.as_view())
            .unwrap_or_else(|| panic!("blank script {blank:?} must fall back to commands"));

        assert!(
            js.contains("from_command"),
            "blank script {blank:?} must fall back to the command encoding, got: {js}"
        );
    }
}

#[test]
fn test_let_and_for_each_bind_javascript_locals() {
    use crate::layout_rust_proto::{
        Command, CommandType, ForEachParams, LetBinding, LetParams, SetStateParams,
    };
    // `SET_STATE k = <ident>`, reading `name`.
    let write = |name: &str| {
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SetState);
        let mut p = SetStateParams::new();
        p.set_key("k");
        p.value_expr_mut().ident_expr_mut().set_name(name);
        cmd.set_set_state_params(p);
        cmd
    };
    let mut lp = LetParams::new();
    let mut b = LetBinding::new();
    b.set_name("_ae_local_x");
    b.value_expr_mut().ident_expr_mut().set_name("count");
    lp.bindings_mut().push(b);
    lp.commands_mut().push(write("_ae_local_x"));
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Let);
    cmd.set_let_params(lp);
    let js = html::commands::extract_single_command_js(&cmd.as_view()).expect("LET lowers");
    assert!(js.starts_with("(() => { let _ae_local_x = null; try { _ae_local_x = ("), "got: {js}");
    // The nested read is the JavaScript local, not a state lookup of the name.
    assert!(!js.contains("\"_ae_local_x\""), "got: {js}");

    let mut fp = ForEachParams::new();
    fp.list_expr_mut().ident_expr_mut().set_name("items");
    fp.set_item_binding("_ae_local_it");
    fp.set_index_binding("_ae_local_i");
    fp.commands_mut().push(write("_ae_local_it"));
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ForEach);
    cmd.set_for_each_params(fp);
    let js = html::commands::extract_single_command_js(&cmd.as_view()).expect("FOR_EACH lowers");
    assert!(js.contains("if (!Array.isArray(__l)) return;"), "got: {js}");
    assert!(js.contains(".slice(0, 256).forEach((_ae_local_it, _ae_local_i) => {"), "got: {js}");
    assert!(js.contains("window.Aether?.beginBatch?.()"), "got: {js}");
    assert!(!js.contains("\"_ae_local_it\""), "got: {js}");

    // A binding name that is not a JavaScript identifier has no lowering.
    let mut lp = LetParams::new();
    let mut b = LetBinding::new();
    b.set_name("not-an-ident");
    lp.bindings_mut().push(b);
    lp.commands_mut().push(write("count"));
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Let);
    cmd.set_let_params(lp);
    assert_eq!(html::commands::extract_single_command_js(&cmd.as_view()), None);
}

/// Every `CommandType` in `layout.proto` has a web lowering.
///
/// Because `extract_action_string` is all-or-nothing (see
/// `test_extract_action_string_never_runs_a_partial_command_list`), one command type with no
/// arm in `extract_single_command_js` does not degrade one command: it drops -- or, while the
/// compiler still dual-emits, sends to the script fallback -- every handler that contains it.
/// So "is this type covered on web?" is worth pinning per type, and worth pinning against the
/// *proto* rather than a list kept by hand. The enum is enumerated through
/// `protobuf::Enum::is_known`, so adding a `COMMAND_TYPE_*` value to `layout.proto` without
/// teaching this transcoder about it fails here, not in production.
///
/// Each fixture is the smallest *well-formed* instance of its type -- what a compiler would
/// actually emit -- because several arms correctly return `None` for degenerate instances (a
/// `Navigate` with nowhere to go, a `Dialog` with nothing to show). Those negative cases are
/// covered elsewhere; this test is about the positive one.
#[test]
fn test_every_command_type_has_a_web_lowering() {
    use crate::layout_rust_proto::{
        camera_params, clipboard_params, dialog_params::DialogType, BatchParams, BlurNodeParams,
        CameraParams, ClipboardParams, Command, CommandType, DelayedCommandParams, DialogParams,
        FetchResourceParams, FocusNodeParams, HapticParams, HapticPattern,
        InvalidateResourcesParams, MediaCommand, MediaControlParams, NavigateParams,
        ParallelCommandParams, ScrollIntoViewParams, ScrollNodeParams, SerializeFormParams,
        ServerActionParams, SetLocaleParams, SetMetadataParams, SetStateParams, ShareParams,
        ToggleClassParams, ToggleStateParams,
    };
    use protobuf::Enum;

    // Discover the enum from the generated code, not from a list that would need updating.
    // Proto enum numbers are small and dense; the bound only has to exceed the largest one.
    let declared: Vec<CommandType> =
        (0..1024).filter(|n| CommandType::is_known(*n)).map(CommandType::from).collect();
    assert!(
        declared.contains(&CommandType::SetState) && declared.contains(&CommandType::Batch),
        "enum discovery is broken, got: {declared:?}"
    );

    // The one command every composite fixture nests: trivially lowerable on its own.
    let set_state = || {
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SetState);
        let mut p = SetStateParams::new();
        p.set_key("k");
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("1");
        p.set_value(v);
        cmd.set_set_state_params(p);
        cmd
    };

    for ty in declared {
        let mut cmd = Command::new();
        cmd.set_type(ty);
        match ty {
            CommandType::SetState => cmd = set_state(),
            CommandType::ToggleState => {
                let mut p = ToggleStateParams::new();
                p.set_key("open");
                cmd.set_toggle_state_params(p);
            }
            CommandType::Navigate => {
                let mut p = NavigateParams::new();
                p.set_screen_id("home");
                cmd.set_navigate_params(p);
            }
            CommandType::Delayed => {
                let mut p = DelayedCommandParams::new();
                p.set_delay_ms(10);
                p.set_command(set_state());
                cmd.set_delayed_command_params(p);
            }
            CommandType::Parallel => {
                let mut p = ParallelCommandParams::new();
                p.commands_mut().push(set_state());
                cmd.set_parallel_command_params(p);
            }
            CommandType::ServerAction => {
                let mut p = ServerActionParams::new();
                p.set_url("/api/submit");
                cmd.set_server_action_params(p);
            }
            CommandType::FetchResource => {
                let mut p = FetchResourceParams::new();
                p.set_resource_id("items");
                p.set_url("/api/items");
                cmd.set_fetch_resource_params(p);
            }
            CommandType::InvalidateResources => {
                let mut p = InvalidateResourcesParams::new();
                p.set_tag_pattern("items*");
                cmd.set_invalidate_resources_params(p);
            }
            CommandType::FocusNode => {
                let mut p = FocusNodeParams::new();
                p.set_target_node_id("name");
                cmd.set_focus_node_params(p);
            }
            CommandType::BlurNode => {
                let mut p = BlurNodeParams::new();
                p.set_target_node_id("name");
                cmd.set_blur_node_params(p);
            }
            CommandType::ScrollIntoView => {
                let mut p = ScrollIntoViewParams::new();
                p.set_target_node_id("section");
                cmd.set_scroll_into_view_params(p);
            }
            CommandType::ScrollNode => {
                let mut p = ScrollNodeParams::new();
                p.set_target_node_id("list");
                p.set_y(100.0);
                cmd.set_scroll_node_params(p);
            }
            CommandType::MediaControl => {
                let mut p = MediaControlParams::new();
                p.set_target_node_id("video");
                p.set_command(MediaCommand::Play);
                cmd.set_media_control_params(p);
            }
            CommandType::Dialog => {
                let mut p = DialogParams::new();
                p.set_dialog_type(DialogType::Alert);
                p.set_message("Saved");
                cmd.set_dialog_params(p);
            }
            CommandType::ToggleClass => {
                let mut p = ToggleClassParams::new();
                p.set_target_node_id("card");
                p.set_class_name("active");
                cmd.set_toggle_class_params(p);
            }
            CommandType::SetMetadata => {
                let mut p = SetMetadataParams::new();
                p.set_title("Title");
                cmd.set_set_metadata_params(p);
            }
            CommandType::Haptic => {
                let mut p = HapticParams::new();
                p.set_pattern(HapticPattern::Selection);
                cmd.set_haptic_params(p);
            }
            CommandType::Clipboard => {
                let mut p = ClipboardParams::new();
                p.set_action(clipboard_params::Action::Write);
                p.set_text("copied");
                cmd.set_clipboard_params(p);
            }
            CommandType::Share => {
                let mut p = ShareParams::new();
                p.set_url("https://example.com");
                cmd.set_share_params(p);
            }
            CommandType::Camera => {
                let mut p = CameraParams::new();
                p.set_action(camera_params::Action::CapturePhoto);
                p.set_target_state_key("photo");
                cmd.set_camera_params(p);
            }
            CommandType::SerializeForm => {
                let mut p = SerializeFormParams::new();
                p.set_form_node_id("form");
                cmd.set_serialize_form_params(p);
            }
            CommandType::Batch => {
                let mut p = BatchParams::new();
                p.commands_mut().push(set_state());
                cmd.set_batch_params(p);
            }
            CommandType::SetLocale => {
                let mut p = SetLocaleParams::new();
                p.set_locale("ar");
                cmd.set_set_locale_params(p);
            }
            CommandType::PatchEntities => {
                let mut p = crate::layout_rust_proto::PatchEntitiesParams::new();
                let mut patch = crate::layout_rust_proto::EntityPatch::new();
                patch.set_kind(crate::layout_rust_proto::entity_patch::Kind::Merge);
                patch.set_entity_type("Product");
                patch.set_entity_id("sku_1");
                p.patches_mut().push(patch);
                cmd.set_patch_entities_params(p);
            }
            CommandType::InvokeHostFunction => {
                let mut p = crate::layout_rust_proto::InvokeHostFunctionParams::new();
                p.set_function_id("app.feed.open");
                cmd.set_invoke_host_function_params(p);
            }
            CommandType::Conditional => {
                let mut p = crate::layout_rust_proto::ConditionalParams::new();
                p.condition_mut().ident_expr_mut().set_name("state.flag");
                p.then_commands_mut().push(set_state());
                cmd.set_conditional_params(p);
            }
            CommandType::SetTimer => {
                let mut p = crate::layout_rust_proto::SetTimerParams::new();
                p.set_timer_id("screen:id#1");
                p.set_interval_ms(1000);
                p.set_repeat(true);
                p.commands_mut().push(set_state());
                cmd.set_set_timer_params(p);
            }
            CommandType::CancelTimer => {
                let mut p = crate::layout_rust_proto::CancelTimerParams::new();
                p.set_timer_id("screen:id#1");
                cmd.set_cancel_timer_params(p);
            }
            CommandType::ForEach => {
                let mut p = crate::layout_rust_proto::ForEachParams::new();
                p.list_expr_mut().ident_expr_mut().set_name("state.items");
                p.set_item_binding("_ae_local_item");
                p.commands_mut().push(set_state());
                cmd.set_for_each_params(p);
            }
            CommandType::Let => {
                let mut p = crate::layout_rust_proto::LetParams::new();
                let mut b = crate::layout_rust_proto::LetBinding::new();
                b.set_name("_ae_local_x");
                b.value_expr_mut().ident_expr_mut().set_name("state.flag");
                p.bindings_mut().push(b);
                p.commands_mut().push(set_state());
                cmd.set_let_params(p);
            }
            CommandType::Auth => {
                let mut p = crate::layout_rust_proto::AuthParams::new();
                p.set_op(crate::layout_rust_proto::auth_params::Op::AuthOpSignIn);
                p.set_login_hint("ada@example.com");
                p.on_success_mut().push(set_state());
                cmd.set_auth_params(p);
            }
            CommandType::Notifications => {
                let mut p = crate::layout_rust_proto::NotificationsParams::new();
                p.set_op(
                    crate::layout_rust_proto::notifications_params::Op::NotificationsOpRequestPermission,
                );
                p.on_success_mut().push(set_state());
                cmd.set_notifications_params(p);
            }
            // Not a wildcard by accident: a new `COMMAND_TYPE_*` lands here so the failure
            // names the type and says what to do about it.
            other => panic!(
                "{other:?} is declared in layout.proto but has no fixture here. Add one, and \
                     make sure extract_single_command_js lowers it -- until it does, every web \
                     handler containing it is dropped."
            ),
        }

        let js = html::commands::extract_single_command_js(&cmd.as_view());
        assert!(
            js.is_some(),
            "{ty:?} has no web lowering: extract_single_command_js returned None for a \
                 well-formed command, so any handler containing it is dropped on the web"
        );
    }
}

/// INVOKE_HOST_FUNCTION lowers to the page's host registry, with each arg
/// evaluated at dispatch and the payload carried as base64.
#[test]
fn test_invoke_host_function_web_lowering() {
    use crate::layout_rust_proto::{Command, CommandType, InvokeHostFunctionParams};
    use expr_rust_proto::Expr;

    let mut cmd = Command::new();
    cmd.set_type(CommandType::InvokeHostFunction);
    let mut p = InvokeHostFunctionParams::new();
    p.set_function_id("app.feed.open");
    p.set_instance_id("ctl_1");
    let mut arg = Expr::new();
    arg.ident_expr_mut().set_name("videoId");
    p.args_mut().insert("video_id", arg);
    p.set_payload(b"\x08\x01ab".to_vec());
    p.set_payload_type("app.Endpoint");
    cmd.set_invoke_host_function_params(p);

    let js = html::commands::extract_single_command_js(&cmd.as_view()).expect("must lower");
    assert!(js.starts_with("window.Aether?.host?.invoke?.({"), "got: {js}");
    assert!(js.contains("functionId: \"app.feed.open\""), "got: {js}");
    assert!(js.contains("instanceId: \"ctl_1\""), "got: {js}");
    assert!(js.contains("\"video_id\": (") && js.contains("videoId"), "got: {js}");
    assert!(js.contains("payload: \"CAFhYg==\""), "got: {js}");
    assert!(js.contains("payloadType: \"app.Endpoint\""), "got: {js}");
    assert!(js.ends_with(", event)"), "got: {js}");

    // No function id: nothing to call.
    let mut empty = Command::new();
    empty.set_type(CommandType::InvokeHostFunction);
    empty.set_invoke_host_function_params(InvokeHostFunctionParams::new());
    assert_eq!(html::commands::extract_single_command_js(&empty.as_view()), None);
}

/// `commands_ref` runs after the static commands, and on its own is a
/// typed handler that wins over a script (the native precedence).
#[test]
fn test_commands_ref_web_lowering() {
    use crate::expr::ActionSource;
    use crate::layout_rust_proto::{Action, Command, CommandType, ToggleStateParams};
    use expr_rust_proto::Expr;

    let mut r = Expr::new();
    r.ident_expr_mut().set_name("onTapKey");

    let mut only_ref = Action::new();
    only_ref.set_commands_ref(r.clone());
    only_ref.set_script_payload("doThing();");
    let (js, source) = html::actions::extract_action(&only_ref.as_view()).expect("ref must lower");
    assert_eq!(source, ActionSource::Commands);
    assert!(js.starts_with("window.Aether?.runCommandsRef?.(("), "got: {js}");
    assert!(js.contains("onTapKey") && js.ends_with(", event)"), "got: {js}");
    assert!(!js.contains("doThing"), "got: {js}");

    let mut toggle = Command::new();
    toggle.set_type(CommandType::ToggleState);
    let mut tp = ToggleStateParams::new();
    tp.set_key("open");
    toggle.set_toggle_state_params(tp);
    let mut both = Action::new();
    both.commands_mut().push(toggle);
    both.set_commands_ref(r);
    let (js, _) = html::actions::extract_action(&both.as_view()).expect("must lower");
    let toggle_at = js.find("open").expect("static command present");
    let ref_at = js.find("runCommandsRef").expect("ref present");
    assert!(toggle_at < ref_at, "static commands run first, got: {js}");
}

#[test]
fn test_base64_standard_matches_rfc4648_vectors() {
    for (input, want) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(html::actions::base64_standard(input.as_bytes()), want);
    }
}

#[test]
fn test_share_files_command_web_lowering() {
    use crate::layout_rust_proto::{Command, CommandType, ShareFile, ShareParams};

    let mut cmd = Command::new();
    cmd.set_type(CommandType::Share);
    let mut p = ShareParams::new();
    p.set_title("Chart");
    let mut f0 = ShareFile::new();
    f0.set_filename("chart.png");
    f0.set_mime_type("image/png");
    f0.set_data(vec![0x89, 0x50, 0x4e, 0x47]);
    p.files_mut().push(f0);
    let mut f1 = ShareFile::new();
    f1.filename_expr_mut().ident_expr_mut().set_name("fileName");
    f1.set_mime_type("application/pdf");
    f1.url_expr_mut().ident_expr_mut().set_name("attachmentUrl");
    p.files_mut().push(f1);
    cmd.set_share_params(p);

    let js = html::commands::extract_single_command_js(&cmd.as_view()).expect("share files lower");
    assert!(js.contains("window.Aether?.share"), "got: {js}");
    assert!(js.contains("files: ["), "got: {js}");
    assert!(js.contains("\"iVBORw==\""), "static bytes encoded as base64: {js}");
    assert!(js.contains("attachmentUrl"), "dynamic url_expr lowered: {js}");
    assert!(js.contains("fileName"), "dynamic filename_expr lowered: {js}");
}

#[test]
fn test_share_blob_id_command_web_lowering() {
    use crate::layout_rust_proto::{Command, CommandType, ShareFile, ShareParams};

    let mut cmd = Command::new();
    cmd.set_type(CommandType::Share);
    let mut p = ShareParams::new();
    p.set_title("Model");
    p.set_blob_id("blob_12345678-1234-4123-8123-123456789abc");
    cmd.set_share_params(p);

    let js = html::commands::extract_single_command_js(&cmd.as_view()).expect("share blob lower");
    assert!(js.contains("window.Aether?.isCurrentRouteTrusted?.()"), "got: {js}");
    assert!(js.contains("!window.Aether?.mcpApp?.isActive"), "got: {js}");
    assert!(js.contains("window.Aether?.share?.("), "got: {js}");
    assert!(js.contains("blobId: \"blob_12345678-1234-4123-8123-123456789abc\""), "got: {js}");
    assert!(!js.contains("navigator.share"), "must not fall back to navigator.share: {js}");
    assert!(!js.contains("navigator.userActivation"), "must require trusted route: {js}");
    assert!(!js.contains("files: ["), "got: {js}");

    let mut cmd2 = Command::new();
    cmd2.set_type(CommandType::Share);
    let mut p2 = ShareParams::new();
    p2.set_title("Bundle");
    p2.set_blob_id("blob_00000000-0000-4000-8000-000000000001");
    let mut f = ShareFile::new();
    f.set_filename("note.txt");
    f.set_mime_type("text/plain");
    p2.files_mut().push(f);
    cmd2.set_share_params(p2);

    let js2 =
        html::commands::extract_single_command_js(&cmd2.as_view()).expect("share blob+files lower");
    assert!(js2.contains("files: ["), "got: {js2}");
    assert!(js2.contains("blobId: \"blob_00000000-0000-4000-8000-000000000001\""), "got: {js2}");
    assert!(!js2.contains("navigator.share"), "got: {js2}");
}

#[test]
fn test_patch_entities_command_web_lowering() {
    use crate::layout_rust_proto::{
        entity_patch, Command, CommandType, EntityField, EntityPatch, PatchEntitiesParams,
    };
    use expr_rust_proto::Expr;

    let mut cmd = Command::new();
    cmd.set_type(CommandType::PatchEntities);
    let mut p = PatchEntitiesParams::new();
    let mut patch = EntityPatch::new();
    patch.set_kind(entity_patch::Kind::Merge);
    patch.set_entity_type("Product");
    patch.set_entity_id("sku_1");
    patch.set_rollback_id("mut_price_1");
    let mut field = EntityField::new();
    field.set_name("price");
    let mut val_expr = Expr::new();
    val_expr.const_expr_mut().set_int64_value(179);
    field.set_value_expr(val_expr);
    patch.fields_mut().push(field);
    p.patches_mut().push(patch);
    cmd.set_patch_entities_params(p);

    assert_eq!(
        html::commands::extract_single_command_js(&cmd.as_view()).as_deref(),
        Some(
            "(() => { const __ep_f_0_0 = (179); return window.Aether?.entities?.applyPatches?.([{ kind: \"merge\", entityType: \"Product\", id: \"sku_1\", fields: { \"price\": __ep_f_0_0 }, rollbackId: \"mut_price_1\" }]); })()"
        )
    );
}

#[test]
fn test_set_locale_command_web_lowering() {
    use crate::layout_rust_proto::{Command, CommandType, SetLocaleParams};
    use expr_rust_proto::Expr;

    let mut static_cmd = Command::new();
    static_cmd.set_type(CommandType::SetLocale);
    let mut p = SetLocaleParams::new();
    p.set_locale("fr");
    static_cmd.set_set_locale_params(p);
    assert_eq!(
        html::commands::extract_single_command_js(&static_cmd.as_view()).as_deref(),
        Some("window.Aether?.i18n?.changeLanguage?.(\"fr\")")
    );

    let mut clear_cmd = Command::new();
    clear_cmd.set_type(CommandType::SetLocale);
    let mut p_clear = SetLocaleParams::new();
    p_clear.set_locale("");
    clear_cmd.set_set_locale_params(p_clear);
    assert_eq!(
        html::commands::extract_single_command_js(&clear_cmd.as_view()).as_deref(),
        Some("window.Aether?.i18n?.changeLanguage?.(\"\")")
    );

    let mut dyn_cmd = Command::new();
    dyn_cmd.set_type(CommandType::SetLocale);
    let mut p_dyn = SetLocaleParams::new();
    let mut expr = Expr::new();
    expr.ident_expr_mut().set_name("selectedLang");
    p_dyn.set_locale_expr(expr);
    dyn_cmd.set_set_locale_params(p_dyn);
    assert_eq!(
        html::commands::extract_single_command_js(&dyn_cmd.as_view()).as_deref(),
        Some(
            "window.Aether?.i18n?.changeLanguage?.((__ae_state?.selectedLang ?? __ae_props?.selectedLang ?? null))"
        )
    );
}

/// `build_ui_node_from_json` turns script-only `scrollOnEndReached` /
/// `gestureOnDoubleTap` / `gestureOnLongPress` attributes into
/// `Action{trigger, script_payload}` and leaves the deprecated string
/// fields empty. The node still renders its handlers on the web through
/// [`html::actions::extract_action_string`]'s script fallback.
#[test]
fn test_build_ui_node_from_json_emits_typed_script_handlers() {
    let json_input = r##"{
            "screenId": "gestures",
            "root": {
                "id": "list",
                "type": "ScrollView",
                "attributes": {
                    "scrollOnEndReached": "loadMore()",
                    "scrollIsLoadingKey": "isLoading"
                },
                "children": [
                    {
                        "id": "card",
                        "type": "Box",
                        "attributes": {
                            "gestureOnDoubleTap": "likeCard()",
                            "gestureOnLongPress": "openMenu()"
                        }
                    }
                ]
            }
        }"##;
    let val: serde_json::Value = serde_json::from_str(json_input).unwrap();
    let root = build_ui_node_from_json(val.get("root").unwrap());

    fn script_for(node: layout_rust_proto::UINodeView<'_>, trigger: &str) -> Option<String> {
        node.actions().iter().find(|a| a.trigger().to_str().unwrap_or("") == trigger).map(|a| {
            assert!(a.commands().is_empty(), "{trigger} must be a script-only action");
            a.script_payload().to_str().unwrap_or("").to_string()
        })
    }
    assert_eq!(script_for(root.as_view(), TRIGGER_END_REACHED).as_deref(), Some("loadMore()"));
    assert!(root.scroll_on_end_reached().is_empty(), "deprecated string field must stay empty");
    assert_eq!(root.scroll_is_loading_key().to_str().unwrap(), "isLoading");

    let card = root.children().get(0).unwrap();
    assert_eq!(script_for(card, TRIGGER_DOUBLE_TAP).as_deref(), Some("likeCard()"));
    assert_eq!(script_for(card, TRIGGER_LONG_PRESS).as_deref(), Some("openMenu()"));
    assert!(!card.has_gesture(), "no GestureConfig should be materialised for script handlers");

    let pb_bytes = transcode_dynamic_layout(json_input);
    assert!(!pb_bytes.is_empty());
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/gestures",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html_out = &artifacts.shell_root_html;
    for attr in [ATTR_END_REACHED, ATTR_DOUBLE_TAP, ATTR_PRESS] {
        // Script-only actions: `s_` (script handler) ids.
        assert!(html_out.contains(&format!(" {}=\"s_", attr)), "expected {} in {}", attr, html_out);
    }
    for script in ["loadMore()", "likeCard()", "openMenu()"] {
        let scripts = &artifacts.route_scripts;
        let code = format!("{}{}", scripts.page_js, scripts.sandbox_js.as_deref().unwrap_or(""));
        assert!(code.contains(script), "expected {} in route scripts {}", script, code);
    }
}

#[test]
fn test_unregistered_native_view_renders_fallback_or_nothing() {
    let mut screen = UIScreen::new();
    screen.set_screen_id("test_native_view_fallback");

    let mut root = UINode::new();
    root.set_id("root_stack");
    root.set_type(NodeType::Stack);

    let mut nv_with_fb = UINode::new();
    nv_with_fb.set_id("nv_with_fb");
    nv_with_fb.set_type(NodeType::NativeView);
    nv_with_fb.set_custom_type("RiveAnimationType");

    let mut fb = UINode::new();
    fb.set_id("fb_wrapper");
    fb.set_type(NodeType::Fallback);
    let mut fb_text = UINode::new();
    fb_text.set_id("fb_text");
    fb_text.set_type(NodeType::Text);
    fb_text.set_text_value("Rive animation fallback");
    fb.children_mut().push(fb_text);
    nv_with_fb.children_mut().push(fb);
    root.children_mut().push(nv_with_fb);

    let mut nv_empty = UINode::new();
    nv_empty.set_id("nv_empty");
    nv_empty.set_type(NodeType::NativeView);
    nv_empty.set_custom_type("VideoPlayerType");
    root.children_mut().push(nv_empty);

    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/native_view_fb",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");

    assert!(
        artifacts.shell_root_html.contains("Rive animation fallback"),
        "Unregistered NativeView with Fallback child must render fallback content, got: {}",
        artifacts.shell_root_html
    );
    assert!(
        !artifacts.shell_root_html.contains("style=\"display: none;\""),
        "Unregistered NativeView fallback must not be hidden with display: none, got: {}",
        artifacts.shell_root_html
    );
    assert!(
        !artifacts.shell_root_html.contains("id=\"nv_empty\""),
        "Unregistered NativeView without Fallback child must render nothing, got: {}",
        artifacts.shell_root_html
    );
}

#[test]
fn test_dialog_sheet_presentation_and_close_top_most() {
    use crate::layout_rust_proto::{
        Command, CommandType, DialogParams, DialogPresentation, NodeType, UINode, UIScreen,
    };
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);

    let mut sheet = UINode::new();
    sheet.set_id("sheet_1");
    sheet.set_type(NodeType::Dialog);
    sheet.set_dialog_presentation(DialogPresentation::BottomSheet);
    sheet.set_dialog_auto_dismiss_ms(2500);
    sheet.set_dialog_scrim_opacity(0.6);
    sheet.set_dialog_sheet_peek_fraction(0.5);
    root.children_mut().push(sheet);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/sheet_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");

    assert!(
        artifacts.shell_root_html.contains("class=\"ae-sheet\""),
        "BottomSheet dialog must emit ae-sheet class, got: {}",
        artifacts.shell_root_html
    );
    assert!(
        artifacts.shell_root_html.contains("ae-auto-dismiss=\"2500\""),
        "BottomSheet dialog must emit ae-auto-dismiss attribute, got: {}",
        artifacts.shell_root_html
    );
    assert!(
        artifacts.shell_root_html.contains("--ae-dialog-scrim: 0.6")
            && artifacts.shell_root_html.contains("--ae-sheet-peek: 0.5"),
        "BottomSheet dialog must emit scrim and peek CSS custom properties, got: {}",
        artifacts.shell_root_html
    );

    let mut close_sheet_cmd = Command::new();
    close_sheet_cmd.set_type(CommandType::Dialog);
    let mut close_sheet_p = DialogParams::new();
    close_sheet_p.set_open(false);
    close_sheet_p.set_presentation(DialogPresentation::BottomSheet);
    close_sheet_cmd.set_dialog_params(close_sheet_p);
    let js = html::commands::extract_single_command_js(&close_sheet_cmd.as_view())
        .expect("empty-target close with BOTTOM_SHEET presentation must lower");
    assert_eq!(js, "window.Aether?.overlays?.closeTopDialog?.(\"bottom_sheet\")");

    let mut close_unspec_cmd = Command::new();
    close_unspec_cmd.set_type(CommandType::Dialog);
    let mut close_unspec_p = DialogParams::new();
    close_unspec_p.set_open(false);
    close_unspec_cmd.set_dialog_params(close_unspec_p);
    assert_eq!(
        html::commands::extract_single_command_js(&close_unspec_cmd.as_view()),
        None,
        "empty-target close with unspecified presentation must not lower to a blank alert"
    );
}

#[test]
fn test_synthetic_auto_ids_omitted_when_unreferenced_and_preserved_when_referenced() {
    use crate::layout_rust_proto::{
        Action, Command, CommandType, CssAlign, CssJustifyContent, LayoutStyle, NodeType,
        ScrollIntoViewParams, UINode, UIScreen,
    };
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("n_000001");
    root.set_type(NodeType::Stack);
    let mut root_style = LayoutStyle::new();
    root_style.set_align_items(CssAlign::Center);
    root_style.set_justify_content(CssJustifyContent::SpaceBetween);
    root.set_layout_style(root_style);

    // 1. Static Box with compiler auto-ID -> id omitted.
    let mut static_box = UINode::new();
    static_box.set_id("n_static");
    static_box.set_type(NodeType::Box);

    // 2. Static Box with human-authored ID -> id preserved.
    let mut named_box = UINode::new();
    named_box.set_id("hero-card");
    named_box.set_type(NodeType::Box);

    // 3. Static Box with compiler auto-ID referenced by ScrollIntoView -> id preserved.
    let mut scroll_target = UINode::new();
    scroll_target.set_id("n_target");
    scroll_target.set_type(NodeType::Box);

    // 4. Static Text with compiler auto-ID referenced by a11y_labelled_by -> id preserved.
    let mut label_text = UINode::new();
    label_text.set_id("n_label3");
    label_text.set_type(NodeType::Text);
    label_text.set_text_value("Section Heading");

    // 5. Button that references `n_target` via ScrollIntoView and `n_label3` via a11y_labelled_by.
    let mut btn = UINode::new();
    btn.set_id("n_btn456");
    btn.set_type(NodeType::Button);
    btn.set_text_value("Jump");
    btn.set_a11y_labelled_by("n_label3");
    let mut act = Action::new();
    act.set_trigger("onClick");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ScrollIntoView);
    let mut p = ScrollIntoViewParams::new();
    p.set_target_node_id("n_target");
    cmd.set_scroll_into_view_params(p);
    act.commands_mut().push(cmd);
    btn.actions_mut().push(act);

    root.children_mut().push(static_box);
    root.children_mut().push(named_box);
    root.children_mut().push(scroll_target);
    root.children_mut().push(label_text);
    root.children_mut().push(btn);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/id_omission_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");

    let html = &artifacts.shell_root_html;
    assert!(
        !html.contains("id=\"n_000001\"") && !html.contains("id=\"n_static\""),
        "Unreferenced static auto-IDs must be omitted, got: {html}"
    );
    assert!(html.contains("id=\"hero-card\""), "Human-authored ID must be preserved, got: {html}");
    assert!(
        html.contains("id=\"n_target\""),
        "Synthetic ID referenced by ScrollIntoView command must be preserved, got: {html}"
    );
    assert!(
        html.contains("id=\"n_label3\""),
        "Synthetic ID referenced by a11y_labelled_by must be preserved, got: {html}"
    );
    assert!(
        html.contains("id=\"n_btn456\""),
        "Interactive Button synthetic ID must be preserved, got: {html}"
    );
    assert!(
        !html.contains("ae-items-center") && !html.contains("ae-justify-between"),
        "Redundant legacy ae-items-* and ae-justify-* classes must not be emitted, got: {html}"
    );
}

#[test]
fn test_semantic_icon_web_ssr_rendering() {
    use crate::layout_rust_proto::{NodeType, UINode, UIScreen};
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);

    let mut overflow_icon = UINode::new();
    overflow_icon.set_id("icon-more");
    overflow_icon.set_type(NodeType::Icon);
    overflow_icon.set_text_value("overflow");

    let mut back_icon = UINode::new();
    back_icon.set_id("icon-back");
    back_icon.set_type(NodeType::Icon);
    back_icon.set_text_value("$sys.icon.back");
    back_icon.set_a11y_label("Go back");

    root.children_mut().push(overflow_icon);
    root.children_mut().push(back_icon);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/icon_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");

    let html = &artifacts.shell_root_html;
    assert!(
        html.contains("class=\"ae-icon\"")
            && html.contains("data-icon=\"more_horiz\"")
            && html.contains("aria-hidden=\"true\"")
            && html.contains("<use href=\"#ae-i-more_horiz\"/>")
            && html.contains("<symbol id=\"ae-i-more_horiz\" viewBox=\"0 0 24 24\">"),
        "Overflow icon must render ae-icon span with more_horiz symbol reference, got: {html}"
    );
    assert!(
        html.contains("data-icon=\"arrow_back\"")
            && html.contains("data-rtl-mirror=\"true\"")
            && html.contains("role=\"img\"")
            && html.contains("aria-label=\"Go back\""),
        "Back icon must render arrow_back with RTL mirroring and role=img, got: {html}"
    );
    assert!(
        !artifacts.required_components.contains(&"Icon".to_string()),
        "Built-in <Icon> must not be added to required_components"
    );
}

#[test]
fn test_icon_names_resolve_through_the_shared_table_and_carry_fill() {
    use crate::layout_rust_proto::{IconFill, NodeType, UINode, UIScreen};
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    for (id, name, fill) in [
        ("sf-value", "chevron.backward", IconFill::Unspecified),
        ("outline", "favorite", IconFill::Outline),
        ("filled", "star", IconFill::Filled),
        ("undo", "undo", IconFill::Unspecified),
        ("raw-sf", "sf:xmark", IconFill::Unspecified),
        ("raw-material", "material:auto_awesome", IconFill::Unspecified),
        ("unknown", "not_an_icon", IconFill::Unspecified),
        ("outline-alias", "favorite_border", IconFill::Unspecified),
        ("alias-filled", "favorite_border", IconFill::Filled),
        ("sf-chevron", "chevron.left", IconFill::Unspecified),
    ] {
        let mut icon = UINode::new();
        icon.set_id(id);
        icon.set_type(NodeType::Icon);
        icon.set_text_value(name);
        icon.set_icon_fill(fill);
        root.children_mut().push(icon);
    }
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/icon_table_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    let span = |id: &str| -> &str {
        let start = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("{id}: {html}"));
        let end = start + html[start..].find("</span>").unwrap();
        &html[start..end]
    };
    // An SF Symbol name finds its entry: Material name, glyph and mirroring follow it.
    let s = span("sf-value");
    assert!(
        s.contains("data-icon=\"arrow_back\"") && s.contains("data-rtl-mirror=\"true\""),
        "{s}"
    );
    // Catalog icons reference their deduplicated `<symbol>` in `#ae-icon-sprite`.
    assert!(
        s.contains("><svg ")
            && s.contains("<use href=\"#ae-i-arrow_back\"/>")
            && s.ends_with("</svg>"),
        "{s}"
    );
    assert!(!s.contains("data-icon-fill"), "{s}");
    let s = span("outline");
    assert!(
        s.contains("data-icon=\"favorite\"") && s.contains("data-icon-fill=\"outline\""),
        "{s}"
    );
    let s = span("filled");
    assert!(s.contains("data-icon-fill=\"filled\"") && s.ends_with("</svg>"), "{s}");
    assert!(span("undo").contains("data-rtl-mirror=\"true\""));
    // `sf:` draws nothing on the web; `material:` names the glyph directly.
    let s = span("raw-sf");
    assert!(s.contains("data-icon=\"\"") && s.ends_with('>'), "{s}");
    let s = span("raw-material");
    assert!(s.contains("data-icon=\"auto_awesome\"") && s.ends_with("</svg>"), "{s}");
    let s = span("unknown");
    assert!(s.contains("data-icon=\"not_an_icon\"") && s.ends_with(">not_an_icon"), "{s}");
    assert!(!s.contains("data-rtl-mirror"), "{s}");
    // An outline alias is the icon drawn as an outline, unless the node sets a fill.
    let s = span("outline-alias");
    assert!(
        s.contains("data-icon=\"favorite\"") && s.contains("data-icon-fill=\"outline\""),
        "{s}"
    );
    let use_ref = |s: &str| s[s.find("<use ").unwrap()..].to_string();
    let alias_filled = span("alias-filled");
    assert!(alias_filled.contains("data-icon-fill=\"filled\""), "{alias_filled}");
    // The outline alias shares `#ae-i-favorite-o` with `outline`; a fill override uses
    // `#ae-i-favorite`.
    assert_eq!(use_ref(s), use_ref(span("outline")));
    assert_ne!(use_ref(s), use_ref(alias_filled));
    assert!(
        html.contains("<symbol id=\"ae-i-favorite-o\" viewBox=\"0 0 24 24\"><path d=\""),
        "{html}"
    );
    assert!(
        html.contains("<symbol id=\"ae-i-favorite\" viewBox=\"0 0 24 24\"><path d=\""),
        "{html}"
    );
    let s = span("sf-chevron");
    assert!(s.contains("data-icon=\"chevron_left\"") && s.contains("data-rtl-mirror"), "{s}");
}

#[test]
fn test_web_ssr_icon_bundle_sprite_deduplication_and_reactive_bindings() {
    use crate::expr_rust_proto::{Constant, Expr};
    use crate::layout_rust_proto::{
        BindingField, IconBundle, IconFill, IconGlyph, IconPath, NodeType, StateBinding, UINode,
        UIScreen,
    };
    use protobuf::prelude::*;

    let mut bundle = IconBundle::new();
    bundle.set_bundle_hash("b889900a");

    let mut rocket = IconGlyph::new();
    rocket.set_name("material:rocket_launch");
    rocket.set_fill(IconFill::Filled);
    let mut rp = IconPath::new();
    rp.set_d("M2 2L22 12L2 22Z");
    rocket.paths_mut().push(rp);
    bundle.glyphs_mut().push(rocket);

    let mut brand = IconGlyph::new();
    brand.set_name("brand_mark");
    brand.set_view_box("0 0 32 32");
    let mut bp = IconPath::new();
    bp.set_d("M0 0H16V16H0Z");
    bp.set_even_odd(true);
    bp.set_argb(0xFF4285F4);
    brand.paths_mut().push(bp);
    bundle.glyphs_mut().push(brand);

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);

    // Two static `material:rocket_launch` nodes -> deduplicated to ONE `<symbol>`!
    for id in ["r1", "r2"] {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(NodeType::Icon);
        n.set_text_value("material:rocket_launch");
        root.children_mut().push(n);
    }

    // Conditional icon: `liked ? "app:brand_mark" : "favorite_border"` with `liked = false` on
    // initial paint — BOTH `#ae-i-brand_mark` AND `#ae-i-favorite-o` must be pre-inlined in the
    // page sprite!
    let mut dyn_icon = UINode::new();
    dyn_icon.set_id("dyn");
    dyn_icon.set_type(NodeType::Icon);
    let mut ternary = Expr::new();
    let mut call = ternary.call_expr_mut();
    call.set_function("_?_:_");
    let mut cond = Expr::new();
    cond.ident_expr_mut().set_name("liked");
    let mut t_branch = Expr::new();
    let mut c1 = Constant::new();
    c1.set_string_value("app:brand_mark");
    t_branch.set_const_expr(c1);
    let mut f_branch = Expr::new();
    let mut c2 = Constant::new();
    c2.set_string_value("favorite_border");
    f_branch.set_const_expr(c2);
    call.args_mut().push(cond);
    call.args_mut().push(t_branch);
    call.args_mut().push(f_branch);
    let mut sb = StateBinding::new();
    sb.set_field(BindingField::FormFieldName);
    sb.set_ast(ternary);
    dyn_icon.state_bindings_mut().push(sb);
    root.children_mut().push(dyn_icon);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("serialize");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development)
        .freeze()
        .with_icon_bundle(bundle.as_view(), None);
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/icons_bundle_test",
        "/_aether/styles/aether.css",
        "css123",
        "{\"liked\":false}",
        true,
        &reg,
    )
    .expect("transcode");

    let html = &artifacts.shell_root_html;
    assert_eq!(html.matches("id=\"ae-i-rocket_launch\"").count(), 1, "{html}");
    assert_eq!(html.matches("<use href=\"#ae-i-rocket_launch\"/>").count(), 2, "{html}");
    // Untaken `app:brand_mark` branch is pre-inlined in `#ae-icon-sprite`!
    assert!(html.contains("<symbol id=\"ae-i-brand_mark\" viewBox=\"0 0 32 32\">"), "{html}");
    assert!(html.contains("<symbol id=\"ae-i-favorite-o\""), "{html}");
    assert!(html.contains(":liked:data-icon:"), "{html}");
    assert!(
        artifacts.lfh_manifest_tag.contains("\"icon_bundle_hash\":\"b889900a\""),
        "{}",
        artifacts.lfh_manifest_tag
    );
}

#[test]
fn test_pressable_chip_gets_no_button_variant_or_size_classes() {
    use crate::layout_rust_proto::{ComponentSize, ComponentVariant, NodeType, UINode, UIScreen};
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    for (id, chip) in [("chip", true), ("button", false)] {
        let mut b = UINode::new();
        b.set_id(id);
        b.set_type(NodeType::Button);
        b.set_text_value("Go");
        b.set_variant(ComponentVariant::Primary);
        b.set_size(ComponentSize::Sm);
        if chip {
            b.class_selectors_mut().push("ae-chip");
            b.class_selectors_mut().push("ae-chip-primary");
        }
        root.children_mut().push(b);
    }
    screen.set_root(root);
    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/chip_class_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    let tag = |id: &str| -> &str {
        let start = html.find(&format!("id=\"{id}\"")).unwrap();
        &html[start..start + html[start..].find('>').unwrap()]
    };
    assert!(
        tag("chip").contains("ae-chip-primary") && !tag("chip").contains("ae-button-"),
        "{html}"
    );
    assert!(tag("button").contains("ae-button-primary") && tag("button").contains("ae-button-sm"));
}

#[test]
fn test_bound_aria_pressed_and_selected_render_and_update() {
    use crate::layout_rust_proto::{NodeType, StateBinding, UINode, UIScreen};
    use protobuf::prelude::*;

    let bound = |id: &str, key: &str, state_key: &str| {
        let mut node = UINode::new();
        node.set_id(id);
        node.set_type(NodeType::Text);
        node.set_text_value("Chip");
        let mut sb = StateBinding::new();
        sb.set_key(key);
        let mut expr = expr_rust_proto::Expr::new();
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name(state_key);
        expr.set_ident_expr(ident);
        sb.set_ast(expr);
        node.state_bindings_mut().push(sb);
        node
    };
    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(bound("pressed", "aria-pressed", "on"));
    root.children_mut().push(bound("selected", "aria-selected", "off"));
    let mut compiled = bound("compiled", "aria-selected", "on");
    compiled.set_a11y_selected(false);
    root.children_mut().push(compiled);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/aria_state_test",
        "/_aether/styles/aether.css",
        "css123",
        r#"{"on": true, "off": false}"#,
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    let tag = |id: &str| -> &str {
        let start = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("{id}: {html}"));
        &html[start..start + html[start..].find('>').unwrap()]
    };
    assert!(tag("pressed").contains("aria-pressed=\"true\""), "{html}");
    assert!(tag("selected").contains("aria-selected=\"false\""), "{html}");
    // A compiled value wins over the binding's first frame, and is written once.
    assert_eq!(tag("compiled").matches("aria-selected=").count(), 1, "{html}");
    assert!(tag("compiled").contains("aria-selected=\"false\""), "{html}");
    // The runtime re-applies both from `ae-attr` comments.
    assert!(html.contains(":on:aria-pressed:"), "{html}");
    assert!(html.contains(":off:aria-selected:"), "{html}");
    // Their manifest entries yield the attribute text, read as the first frame is.
    let js = &artifacts.route_scripts.page_js;
    assert!(js.contains("__s===\"mixed\"?__s:") && js.contains("?\"false\":\"true\""), "{js}");
}

#[test]
fn test_adaptive_control_placement_slots_web_ssr() {
    use crate::layout_rust_proto::{LiteralValue, NodeType, SemanticTag, UINode, UIScreen};
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root_screen");
    root.set_type(NodeType::Screen);

    let mut app_bar = UINode::new();
    app_bar.set_id("top_bar");
    app_bar.set_type(NodeType::AppBar);
    app_bar.set_semantic_tag(SemanticTag::Header);
    let mut icon_lv = LiteralValue::new();
    icon_lv.set_string_value("add");
    app_bar.component_props_mut().insert("primaryActionIcon", icon_lv);
    let mut label_lv = LiteralValue::new();
    label_lv.set_string_value("New Note");
    app_bar.component_props_mut().insert("primaryActionLabel", label_lv);

    let mut dialog = UINode::new();
    dialog.set_id("deploy_dlg");
    dialog.set_type(NodeType::Dialog);
    let mut confirm_lv = LiteralValue::new();
    confirm_lv.set_string_value("Deploy");
    dialog.component_props_mut().insert("confirmText", confirm_lv);
    let mut dismiss_lv = LiteralValue::new();
    dismiss_lv.set_string_value("Cancel");
    dialog.component_props_mut().insert("dismissText", dismiss_lv);

    root.children_mut().push(app_bar);
    root.children_mut().push(dialog);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/slots_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");

    let html = &artifacts.shell_root_html;
    assert!(
        html.contains("ae-primary-action")
            && html.contains("data-icon=\"add\"")
            && html.contains("<span>New Note</span>"),
        "AppBar primaryAction must render ae-primary-action button with add icon and label, got: {html}"
    );
    let dismiss_pos = html.find("ae-dialog-dismiss").expect("Missing dismiss button");
    let confirm_pos = html.find("ae-dialog-confirm").expect("Missing confirm button");
    assert!(
        dismiss_pos < confirm_pos,
        "Dismiss button must precede Confirm button in Dialog actions, got: {html}"
    );
}

#[test]
fn test_state_bound_variant_and_size_ssr_fallbacks_across_components() {
    use crate::layout_rust_proto::{NodeType, StateBinding, UINode, UIScreen};
    use protobuf::prelude::*;

    let bind = |key: &str, state_key: &str| {
        let mut sb = StateBinding::new();
        sb.set_key(key);
        let mut expr = expr_rust_proto::Expr::new();
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name(state_key);
        expr.set_ident_expr(ident);
        sb.set_ast(expr);
        sb
    };

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);

    let mut btn = UINode::new();
    btn.set_id("btn");
    btn.set_type(NodeType::Button);
    btn.set_text_value("Go");
    btn.state_bindings_mut().push(bind("variant", "v"));
    btn.state_bindings_mut().push(bind("size", "s"));
    root.children_mut().push(btn);

    let mut input = UINode::new();
    input.set_id("inp");
    input.set_type(NodeType::Input);
    input.state_bindings_mut().push(bind("variant", "v"));
    input.state_bindings_mut().push(bind("size", "s"));
    root.children_mut().push(input);

    let mut picker = UINode::new();
    picker.set_id("sel");
    picker.set_type(NodeType::Picker);
    picker.state_bindings_mut().push(bind("variant", "v"));
    picker.state_bindings_mut().push(bind("size", "s"));
    root.children_mut().push(picker);

    for (id, ty) in [
        ("sw", NodeType::Switch),
        ("cb", NodeType::Checkbox),
        ("rb", NodeType::RadioButton),
        ("sl", NodeType::Slider),
    ] {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n.state_bindings_mut().push(bind("size", "s"));
        root.children_mut().push(n);
    }

    let mut badge = UINode::new();
    badge.set_id("bdg");
    badge.set_type(NodeType::Text);
    badge.set_text_value("New");
    badge.class_selectors_mut().push("ae-badge");
    badge.state_bindings_mut().push(bind("variant", "v"));
    badge.state_bindings_mut().push(bind("size", "s"));
    root.children_mut().push(badge);

    let mut icon = UINode::new();
    icon.set_id("ico");
    icon.set_type(NodeType::Icon);
    icon.set_text_value("star");
    icon.state_bindings_mut().push(bind("size", "s"));
    root.children_mut().push(icon);

    screen.set_root(root);
    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/bound_variant_size_test",
        "/_aether/styles/aether.css",
        "css123",
        r#"{"v":"outline","s":"lg"}"#,
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    for expected in [
        "ae-button-outline",
        "ae-button-lg",
        ":ae-button-outline ae-button-lg-->",
        "ae-input-outline",
        "ae-input-lg",
        "ae-select-outline",
        "ae-select-lg",
        "ae-switch-lg",
        "ae-checkbox-lg",
        "ae-radio-lg",
        "ae-slider-lg",
        "ae-badge-outline",
        "ae-badge-lg",
        "width: 24px",
        ":ico:s:style.width:",
        ":ico:s:style.height:",
        ":ico:s:style.fontSize:",
    ] {
        assert!(html.contains(expected), "Expected {expected} in SSR HTML, got: {html}");
    }
}

#[test]
fn test_video_playback_rate_and_media_control_commands_ssr() {
    use crate::layout_rust_proto::{
        Action, Command, CommandType, MediaCommand, MediaControlParams, NodeType, UINode, UIScreen,
    };
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    screen.set_screen_id("video_test");
    screen.set_title("Video SSR Test");

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut vid = UINode::new();
    vid.set_id("clip");
    vid.set_type(NodeType::Video);
    vid.set_media_src("https://example.com/clip.mp4");
    vid.set_media_playback_rate(1.5);
    root.children_mut().push(vid);

    let mut btn = UINode::new();
    btn.set_id("btn");
    btn.set_type(NodeType::Button);
    let mut act = Action::new();
    act.set_trigger("onClick");

    let make_media_cmd =
        |cmd_enum: MediaCommand, configure: fn(&mut MediaControlParams)| -> Command {
            let mut c = Command::new();
            c.set_type(CommandType::MediaControl);
            let mut mcp = MediaControlParams::new();
            mcp.set_target_node_id("clip");
            mcp.set_command(cmd_enum);
            configure(&mut mcp);
            c.set_media_control_params(mcp);
            c
        };

    act.commands_mut().push(make_media_cmd(MediaCommand::SetPlaybackRate, |mcp| {
        mcp.set_playback_rate(1.75);
    }));
    act.commands_mut().push(make_media_cmd(MediaCommand::SetPlaybackRate, |mcp| {
        let mut expr = expr_rust_proto::Expr::new();
        let mut id = expr_rust_proto::expr::Ident::new();
        id.set_name("speed");
        expr.set_ident_expr(id);
        mcp.set_playback_rate_expr(expr);
    }));
    act.commands_mut().push(make_media_cmd(MediaCommand::TogglePlay, |_| {}));
    act.commands_mut().push(make_media_cmd(MediaCommand::ToggleMute, |_| {}));
    act.commands_mut().push(make_media_cmd(MediaCommand::SeekRelative, |mcp| {
        mcp.set_seek_time_seconds(-10.0);
    }));
    act.commands_mut().push(make_media_cmd(MediaCommand::EnterFullscreen, |_| {}));
    act.commands_mut().push(make_media_cmd(MediaCommand::ExitFullscreen, |_| {}));
    act.commands_mut().push(make_media_cmd(MediaCommand::ToggleFullscreen, |_| {}));

    btn.actions_mut().push(act);
    root.children_mut().push(btn);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/video_test",
        "/_aether/styles/aether.css",
        "css123",
        r#"{"speed":2.0}"#,
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    assert!(
        html.contains(r#"data-playback-rate="1.5""#),
        "Expected data-playback-rate=\"1.5\" in SSR HTML, got: {html}"
    );
    let manifest = &artifacts.route_scripts.page_js;
    for expected in [
        "c.setPlaybackRate(1.75)",
        "__ae_state?.speed",
        "c.togglePlay()",
        "c.toggleMute()",
        "const d = -10; const c = window.__aetherMediaControllers?.[id]; if(c?.seekBy) c.seekBy(d)",
        "c.enterFullscreen()",
        "c.exitFullscreen()",
        "c.toggleFullscreen()",
    ] {
        assert!(
            manifest.contains(expected),
            "Expected {expected} in SSR manifest_js, got: {manifest}"
        );
    }
}

#[test]
fn test_media_session_attributes_and_commands_ssr() {
    use crate::layout_rust_proto::{
        Action, Command, CommandType, MediaBackgroundPolicy, MediaCommand, MediaControlParams,
        MediaPipPolicy, MediaSessionMetadata, NodeType, UINode, UIScreen,
    };
    use protobuf::prelude::*;

    let mut screen = UIScreen::new();
    screen.set_screen_id("media_session_test");
    screen.set_title("Media Session SSR Test");

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut vid = UINode::new();
    vid.set_id("watch");
    vid.set_type(NodeType::Video);
    vid.set_media_src("https://example.com/watch.mp4");
    let mut meta = MediaSessionMetadata::new();
    meta.set_title("Road Trip");
    meta.set_artist("Aurora");
    meta.set_album("Horizons");
    meta.set_artwork_url("https://example.com/cover.jpg");
    meta.set_duration_seconds(180.0);
    vid.set_media_session(meta);
    vid.set_media_background(MediaBackgroundPolicy::Audio);
    vid.set_media_pip(MediaPipPolicy::Auto);
    vid.set_media_remote_playback(true);
    vid.set_shared_element_tag("watch-player");
    root.children_mut().push(vid);

    let mut aud = UINode::new();
    aud.set_id("clip-audio");
    aud.set_type(NodeType::Audio);
    aud.set_url("https://example.com/clip.mp3");
    root.children_mut().push(aud);

    let mut btn = UINode::new();
    btn.set_id("btn");
    btn.set_type(NodeType::Button);
    let mut act = Action::new();
    act.set_trigger("onClick");
    for cmd_enum in
        [MediaCommand::EnterPip, MediaCommand::ExitPip, MediaCommand::RequestRemotePlayback]
    {
        let mut c = Command::new();
        c.set_type(CommandType::MediaControl);
        let mut mcp = MediaControlParams::new();
        mcp.set_target_node_id("watch");
        mcp.set_command(cmd_enum);
        c.set_media_control_params(mcp);
        act.commands_mut().push(c);
    }
    btn.actions_mut().push(act);
    root.children_mut().push(btn);
    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/media_session_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        true,
        &reg,
    )
    .expect("Transcoding failed");
    let html = &artifacts.shell_root_html;
    for expected in [
        r#"data-media-session=""#,
        r#"data-media-title="Road Trip""#,
        r#"data-media-artist="Aurora""#,
        r#"data-media-album="Horizons""#,
        r#"data-media-artwork="https://example.com/cover.jpg""#,
        r#"data-media-duration="180""#,
        r#"data-media-background="audio""#,
        r#"data-pip="auto""#,
        r#"data-remote-playback="""#,
        r#"ae-shared-tag="watch-player""#,
        "disableremoteplayback",
    ] {
        assert!(html.contains(expected), "Expected {expected} in SSR HTML, got: {html}");
    }
    let manifest = &artifacts.route_scripts.page_js;
    for expected in [
        r#"window.Aether?.mediaSession?.enterPip?.("watch")"#,
        r#"window.Aether?.mediaSession?.exitPip?.("watch")"#,
        r#"window.Aether?.mediaSession?.requestRemotePlayback?.("watch")"#,
    ] {
        assert!(
            manifest.contains(expected),
            "Expected {expected} in SSR manifest_js, got: {manifest}"
        );
    }
}

#[test]
fn test_set_metadata_command_web_ssr_guards_untrusted_routes() {
    use layout_rust_proto::{
        Action, Command, CommandType, NodeType, SetMetadataParams, UINode, UIScreen,
    };

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);

    let mut literal_btn = UINode::new();
    literal_btn.set_id("set-literal-title");
    literal_btn.set_type(NodeType::Button);
    let mut literal_act = Action::new();
    literal_act.set_trigger("onClick");
    let mut literal_cmd = Command::new();
    literal_cmd.set_type(CommandType::SetMetadata);
    let mut literal_p = SetMetadataParams::new();
    literal_p.set_title("Spoofed");
    literal_cmd.set_set_metadata_params(literal_p);
    literal_act.commands_mut().push(literal_cmd);
    literal_btn.actions_mut().push(literal_act);
    root.children_mut().push(literal_btn);

    let mut expr_btn = UINode::new();
    expr_btn.set_id("set-expr-title");
    expr_btn.set_type(NodeType::Button);
    let mut expr_act = Action::new();
    expr_act.set_trigger("onClick");
    let mut expr_cmd = Command::new();
    expr_cmd.set_type(CommandType::SetMetadata);
    let mut expr_p = SetMetadataParams::new();
    expr_p.title_expr_mut().ident_expr_mut().set_name("state.heading");
    expr_cmd.set_set_metadata_params(expr_p);
    expr_act.commands_mut().push(expr_cmd);
    expr_btn.actions_mut().push(expr_act);
    root.children_mut().push(expr_btn);

    screen.set_root(root);

    let pb_bytes = screen.serialize().expect("Protobuf wire serialization failed");
    let reg = css::AtomicStyleRegistry::new(css::CompilationMode::Development).freeze();
    let artifacts = html::entry::transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/untrusted_title_test",
        "/_aether/styles/aether.css",
        "css123",
        "{}",
        false,
        &reg,
    )
    .expect("Transcoding failed");
    let page_js = &artifacts.route_scripts.page_js;
    assert!(
        page_js.contains(
            r#"(window.Aether?.isCurrentRouteTrusted?.() && (document.title = "Spoofed"))"#
        ),
        "Expected literal SetMetadata to be gated by isCurrentRouteTrusted, got: {page_js}"
    );
    assert!(
        page_js.contains(
            r#"(window.Aether?.isCurrentRouteTrusted?.() && (document.title = String(((s?.heading ?? null)) ?? '')))"#
        ),
        "Expected title_expr SetMetadata to be gated by isCurrentRouteTrusted, got: {page_js}"
    );
    // Every `document.title =` emitted into an untrusted route's page script must be guarded.
    assert_eq!(
        page_js.matches("document.title =").count(),
        page_js.matches("window.Aether?.isCurrentRouteTrusted?.() && (document.title =").count(),
        "Found unguarded document.title assignment in SSR page_js: {page_js}"
    );
}
