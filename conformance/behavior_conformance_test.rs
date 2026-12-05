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

//! Cross-Platform Behavioral Conformance Gate (Phase 2 — Web SSR & Canonical Corpus Validator).
//!
//! Reads `conformance/testdata/client_behavior_corpus.json` — the single source of truth shared by:
//!   1. `//conformance:behavior_conformance_test` (Web SSR + Corpus Gate)
//!   2. `//client/android/compose:aether_client_conformance_test`
//!   3. `//client/ios/swiftui:aether_client_conformance_test`
//!   4. `//client/flutter/sdk:client_conformance_test`
//!
//! Each test case in `client_behavior_corpus.json` carries a serialized `UIScreen` protobuf
//! (`screen_pb_base64`), initial state, an optional action trigger (`node_id` + `event`), an
//! optional repeater visibility assertion, canonical `expected_state`, and expected Web SSR
//! HTML/JS substrings. Every case must hold on every platform: there is no per-platform escape
//! hatch.
//!
//! Optional fields, read identically by the Android and iOS runners:
//!
//! - `expected_state_immediate`: state checked synchronously right after the trigger's dispatch
//!   returns, before any timer, request continuation or main-thread task runs.
//! - `expected_state`: state checked once the case settles. The runners pump the main thread (a
//!   virtual clock on Android, the run loop on iOS) until every key matches or a deadline passes,
//!   so asynchronous work (`DELAYED`, `SET_TIMER`, `SERVER_ACTION`) is asserted on its outcome.
//!   Cases that assert something must *not* happen later also wait for a sentinel write from a
//!   longer `DELAYED`, so the order of deadlines (not wall-clock luck) decides the result.
//! - `mock_http_response`: the one response every HTTP request of the case receives (status, body,
//!   latency, or a DNS failure), installed through each platform's transport test seam.
//! - `allowed_rpc`: the untrusted route's RPC allowlist.
//! - `host_functions`: host functions the runner registers for the case. Each one returns a
//!   `StateDelta` that replaces `host.<arg>` with the evaluated value of every argument.
//! - `expected_clipboard_text`: the system clipboard after the case settles (the runners clear it
//!   before each case).
//!
//! Regenerating the corpus: the cases are built in code by [`build_canonical_corpus`] (and
//! `behavior_corpus_cases.rs`). After changing them, run
//!
//! ```sh
//! AETHER_UPDATE_BEHAVIOR_CORPUS=1 bazel run \
//!   //conformance:behavior_conformance_test
//! ```
//!
//! which rewrites `testdata/client_behavior_corpus.json` in the workspace and prints each
//! case's lowered web handler.

mod behavior_corpus_cases;

use aether_web_ssr::expr_rust_proto::{
    expr::{Call as ExprCall, Ident as ExprIdent},
    Constant as ExprConstant, Expr,
};
use aether_web_ssr::layout_rust_proto::{
    self, camera_params, clipboard_params, dialog_params, Action, BatchParams, BlurNodeParams,
    CameraParams, ClipboardParams, Command, CommandType, ConditionalParams, DialogParams,
    DialogPresentation, FetchResourceParams, FilterInfo, FocusNodeParams,
    InvalidateResourcesParams, LiteralValue, MatchMode, MediaCommand, MediaControlParams,
    NavigateParams, NodeType, ParallelCommandParams, PrefetchStrategy, RepeaterInfo,
    ScrollIntoViewParams, ScrollNodeParams, SerializeFormParams, SetMetadataParams, SetStateParams,
    ToggleClassParams, ToggleStateParams, UINode, UIScreen,
};
use protobuf::{Parse, Serialize};
use serde::{Deserialize, Serialize as SerdeSerialize};
use std::collections::BTreeMap;
use std::path::Path;

const CORPUS_JSON: &str = include_str!("testdata/client_behavior_corpus.json");
const LAYOUT_PROTO: &str = include_str!("../protocol/layout.proto");

/// Marks a key the platform must not have written.
const ABSENT: &str = "__ABSENT__";

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct CorpusFile {
    cases: Vec<BehaviorCase>,
}

#[derive(Debug, Clone, Default, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct BehaviorCase {
    id: String,
    description: String,
    is_trusted: bool,
    initial_state: BTreeMap<String, String>,
    screen_pb_base64: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    allowed_rpc: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mock_http_response: Option<MockHttpResponse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    host_functions: Vec<HostFunctionSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trigger: Option<TriggerSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repeater_check: Option<RepeaterCheckSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    expected_state_immediate: BTreeMap<String, String>,
    expected_state: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_clipboard_text: Option<String>,
    expected_web_ssr_substrings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_web_action_js_substrings: Option<Vec<String>>,
}

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct TriggerSpec {
    node_id: String,
    event: String,
}

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct RepeaterCheckSpec {
    repeater_node_id: String,
    expected_visible_count: usize,
}

/// The response every HTTP request of a case receives.
#[derive(Debug, Clone, Default, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct MockHttpResponse {
    status: u16,
    body: String,
    /// How long the transport waits before answering, so `expected_state_immediate` can observe
    /// optimistic writes before the response lands.
    #[serde(default, skip_serializing_if = "is_zero")]
    latency_ms: u32,
    /// The request fails before any response: a DNS failure (`Network error: dns`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    dns_failure: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A host function the runner registers (`HostFunctionRegistry`) for one case.
#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct HostFunctionSpec {
    function_id: String,
    allow_untrusted: bool,
}

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in s.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            other => panic!("Invalid base64 byte: {other}"),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

fn lit_str(s: &str) -> LiteralValue {
    let mut v = LiteralValue::new();
    v.set_string_value(s);
    v
}

fn lit_int(n: i64) -> LiteralValue {
    let mut v = LiteralValue::new();
    v.set_int_value(n);
    v
}

fn lit_bool(b: bool) -> LiteralValue {
    let mut v = LiteralValue::new();
    v.set_bool_value(b);
    v
}

fn cmd_set_state_lit(key: &str, val: LiteralValue) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    let mut p = SetStateParams::new();
    p.set_key(key);
    p.set_value(val);
    cmd.set_set_state_params(p);
    cmd
}

fn cmd_toggle_state(key: &str) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ToggleState);
    let mut p = ToggleStateParams::new();
    p.set_key(key);
    cmd.set_toggle_state_params(p);
    cmd
}

fn expr_ident(name: &str) -> Expr {
    let mut ident = ExprIdent::new();
    ident.set_name(name);
    let mut e = Expr::new();
    e.set_ident_expr(ident);
    e
}

fn expr_bool(b: bool) -> Expr {
    let mut c = ExprConstant::new();
    c.set_bool_value(b);
    let mut e = Expr::new();
    e.set_const_expr(c);
    e
}

fn expr_call(function: &str, args: Vec<Expr>) -> Expr {
    let mut call = ExprCall::new();
    call.set_function(function);
    for a in args {
        call.args_mut().push(a);
    }
    let mut e = Expr::new();
    e.set_call_expr(call);
    e
}

/// A `COMMAND_TYPE_CONDITIONAL` (STATE_SEMANTICS.md §18).
fn cmd_conditional(
    condition: Option<Expr>,
    then: Vec<Command>,
    otherwise: Vec<Command>,
) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Conditional);
    let mut p = ConditionalParams::new();
    if let Some(c) = condition {
        p.set_condition(c);
    }
    for c in then {
        p.then_commands_mut().push(c);
    }
    for c in otherwise {
        p.else_commands_mut().push(c);
    }
    cmd.set_conditional_params(p);
    cmd
}

fn build_screen_with_button_commands(
    screen_id: &str,
    title: &str,
    button_id: &str,
    trigger: &str,
    commands: Vec<Command>,
) -> UIScreen {
    let mut screen = UIScreen::new();
    screen.set_screen_id(screen_id);
    screen.set_title(title);

    let mut root = UINode::new();
    root.set_id("root_box");
    root.set_type(NodeType::Box);

    let mut btn = UINode::new();
    btn.set_id(button_id);
    btn.set_type(NodeType::Button);
    btn.set_text_value("Run Action");

    let mut act = Action::new();
    act.set_trigger(trigger);
    for c in commands {
        act.commands_mut().push(c);
    }
    btn.actions_mut().push(act);
    root.children_mut().push(btn);
    screen.set_root(root);
    screen
}

/// Builds the canonical cross-platform behavioral conformance cases.
fn build_canonical_corpus() -> CorpusFile {
    let mut cases = Vec::new();

    // 1. initial_screen_state_hydration
    {
        let mut screen = UIScreen::new();
        screen.set_screen_id("hydration_screen");
        screen.set_title("Hydration Test");

        let mut root = UINode::new();
        root.set_id("hydration_root");
        root.set_type(NodeType::Box);
        let mut txt = UINode::new();
        txt.set_id("hydration_label");
        txt.set_type(NodeType::Text);
        txt.set_text_value("Hydrated Label");
        root.children_mut().push(txt);
        screen.set_root(root);

        // Serialize each initial_state map entry individually in fixed order so UPB's
        // per-process randomized map hash seed never changes the canonical wire bytes.
        let mut pb = screen.serialize().unwrap();
        for (k, v) in [
            ("retry_count", lit_int(3)),
            ("welcome_text", lit_str("Hello Aether")),
            ("dark_mode", lit_bool(true)),
        ] {
            let mut entry_screen = UIScreen::new();
            entry_screen.initial_state_mut().insert(k, v.as_view());
            pb.extend_from_slice(&entry_screen.serialize().unwrap());
        }
        cases.push(BehaviorCase {
            id: "initial_screen_state_hydration".to_string(),
            description: "UIScreen.initial_state hydrates string, int, and bool literals into StateStore identically across platforms.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: None,
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("welcome_text".to_string(), "Hello Aether".to_string()),
                ("retry_count".to_string(), "3".to_string()),
                ("dark_mode".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec![
                "id=\"hydration_root\"".to_string(),
                "Hydrated Label".to_string(),
            ],
            expected_web_action_js_substrings: None,
            ..Default::default()
        });
    }

    // 2. command_set_state_literal_and_toggle
    {
        let screen = build_screen_with_button_commands(
            "set_toggle_screen",
            "Set & Toggle",
            "btn_set_toggle",
            "onClick",
            vec![
                cmd_set_state_lit("tab", lit_str("profile")),
                cmd_set_state_lit("step", lit_int(7)),
                cmd_toggle_state("drawer_open"),
            ],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_set_state_literal_and_toggle".to_string(),
            description: "COMMAND_TYPE_SET_STATE (string & int literals) and COMMAND_TYPE_TOGGLE_STATE mutate StateStore identically.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("drawer_open".to_string(), "false".to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_set_toggle".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("tab".to_string(), "profile".to_string()),
                ("step".to_string(), "7".to_string()),
                ("drawer_open".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_set_toggle\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"tab\"] = \"profile\"".to_string(),
                "Aether.state[\"step\"] = 7".to_string(),
                "Aether.state[\"drawer_open\"] = !Aether.state[\"drawer_open\"]".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 3. command_set_state_string_value_state_ref
    // A string literal that looks like a binding (`"state.<key>"`) is stored as written on every
    // platform.
    {
        let screen = build_screen_with_button_commands(
            "state_ref_screen",
            "State Ref",
            "btn_state_ref",
            "onClick",
            vec![cmd_set_state_lit("copied_name", lit_str("state.source_name"))],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_set_state_string_value_state_ref".to_string(),
            description: "COMMAND_TYPE_SET_STATE with string_value='state.source_name' stores the literal string ('state.source_name') on Android, iOS, and Web; only value_expr is evaluated.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("source_name".to_string(), "Alice".to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_state_ref".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("source_name".to_string(), "Alice".to_string()),
                ("copied_name".to_string(), "state.source_name".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_state_ref\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"copied_name\"] = \"state.source_name\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 4. command_batch_and_parallel_execution
    {
        let mut batch_cmd = Command::new();
        batch_cmd.set_type(CommandType::Batch);
        let mut bp = BatchParams::new();
        bp.commands_mut().push(cmd_set_state_lit("batch_a", lit_str("one")));
        bp.commands_mut().push(cmd_set_state_lit("batch_b", lit_str("two")));

        let mut par_cmd = Command::new();
        par_cmd.set_type(CommandType::Parallel);
        let mut pp = ParallelCommandParams::new();
        pp.commands_mut().push(cmd_toggle_state("parallel_flag"));
        par_cmd.set_parallel_command_params(pp);
        bp.commands_mut().push(par_cmd);
        batch_cmd.set_batch_params(bp);

        let screen = build_screen_with_button_commands(
            "batch_parallel_screen",
            "Batch & Parallel",
            "btn_batch_parallel",
            "onClick",
            vec![batch_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_batch_and_parallel_execution".to_string(),
            description: "COMMAND_TYPE_BATCH and nested COMMAND_TYPE_PARALLEL execute all child commands across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("parallel_flag".to_string(), "false".to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_batch_parallel".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("batch_a".to_string(), "one".to_string()),
                ("batch_b".to_string(), "two".to_string()),
                ("parallel_flag".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_batch_parallel\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "window.Aether?.beginBatch?.()".to_string(),
                "Aether.state[\"batch_a\"] = \"one\"".to_string(),
                "Aether.state[\"batch_b\"] = \"two\"".to_string(),
                "Promise.all([".to_string(),
                "Aether.state[\"parallel_flag\"] = !Aether.state[\"parallel_flag\"]".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 5. command_focus_and_stale_blur_preservation
    {
        let mut focus_cmd = Command::new();
        focus_cmd.set_type(CommandType::FocusNode);
        let mut fp = FocusNodeParams::new();
        fp.set_target_node_id("email_input");
        fp.set_select_all(true);
        focus_cmd.set_focus_node_params(fp);

        let mut blur_cmd = Command::new();
        blur_cmd.set_type(CommandType::BlurNode);
        let mut blp = BlurNodeParams::new();
        blp.set_target_node_id("other_input");
        blur_cmd.set_blur_node_params(blp);

        let screen = build_screen_with_button_commands(
            "focus_blur_screen",
            "Focus & Blur",
            "btn_focus_blur",
            "onClick",
            vec![focus_cmd, blur_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_focus_and_stale_blur_preservation".to_string(),
            description: "COMMAND_TYPE_FOCUS_NODE sets sys.focus_target_id, sys.focused_node_id, and sys.focus.select_all, and a subsequent COMMAND_TYPE_BLUR_NODE for a different target does not clobber the active focus.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_focus_blur".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("sys.focus_target_id".to_string(), "email_input".to_string()),
                ("sys.focused_node_id".to_string(), "email_input".to_string()),
                ("sys.blur_target_id".to_string(), "other_input".to_string()),
                ("sys.focus.select_all".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_focus_blur\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"email_input\")?.select?.()".to_string(),
                "document.getElementById(\"other_input\")?.blur()".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 6. command_scroll_into_view_and_scroll_node
    // Pins the scroll.<id>.align_block and scroll.<id>.x / .y state writes (once an Android vs
    // iOS divergence).
    {
        let mut siv_cmd = Command::new();
        siv_cmd.set_type(CommandType::ScrollIntoView);
        let mut siv = ScrollIntoViewParams::new();
        siv.set_target_node_id("sec_pricing");
        siv.set_align_block("center");
        siv.set_animated(true);
        siv_cmd.set_scroll_into_view_params(siv);

        let mut sn_cmd = Command::new();
        sn_cmd.set_type(CommandType::ScrollNode);
        let mut snp = ScrollNodeParams::new();
        snp.set_target_node_id("main_feed");
        snp.set_x(0.0);
        snp.set_y(240.0);
        snp.set_relative(false);
        snp.set_animated(false);
        sn_cmd.set_scroll_node_params(snp);

        let screen = build_screen_with_button_commands(
            "scroll_screen",
            "Scroll Commands",
            "btn_scroll",
            "onClick",
            vec![siv_cmd, sn_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_scroll_into_view_and_scroll_node".to_string(),
            description: "COMMAND_TYPE_SCROLL_INTO_VIEW and COMMAND_TYPE_SCROLL_NODE state-store observability across Android and iOS.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_scroll".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("scroll.sec_pricing.align_block".to_string(), "center".to_string()),
                ("scroll.main_feed.x".to_string(), "0.0".to_string()),
                ("scroll.main_feed.y".to_string(), "240.0".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_scroll\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"sec_pricing\")?.scrollIntoView({ behavior: \"smooth\", block: \"center\" })".to_string(),
                "document.getElementById(\"main_feed\")?.scrollTo({ left: 0, top: 240, behavior: \"auto\" })".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 7. command_media_control_play_and_seek
    // Pins media.<id>.playing and media.<id>.seekTimeSeconds (once an Android vs iOS divergence).
    {
        let mut play_cmd = Command::new();
        play_cmd.set_type(CommandType::MediaControl);
        let mut mp1 = MediaControlParams::new();
        mp1.set_target_node_id("hero_video");
        mp1.set_command(MediaCommand::Play);
        play_cmd.set_media_control_params(mp1);

        let mut seek_cmd = Command::new();
        seek_cmd.set_type(CommandType::MediaControl);
        let mut mp2 = MediaControlParams::new();
        mp2.set_target_node_id("hero_video");
        mp2.set_command(MediaCommand::Seek);
        mp2.set_seek_time_seconds(42.5);
        seek_cmd.set_media_control_params(mp2);

        let screen = build_screen_with_button_commands(
            "media_screen",
            "Media Control",
            "btn_media",
            "onClick",
            vec![play_cmd, seek_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_media_control_play_and_seek".to_string(),
            description: "COMMAND_TYPE_MEDIA_CONTROL (PLAY followed by SEEK) state keys across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_media".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("media.hero_video.command".to_string(), "seek".to_string()),
                ("media.hero_video.playing".to_string(), "true".to_string()),
                ("media.hero_video.time".to_string(), "42.5".to_string()),
                ("media.hero_video.seekTimeSeconds".to_string(), "42.5".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_media\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "const id = \"hero_video\"".to_string(),
                "el.play?.()".to_string(),
                "el.currentTime = Math.max(0, 42.5)".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 8. command_custom_dialog_open_with_target_state_key
    // A CUSTOM node-targeted dialog writes modal.<id>.open, dialog.<id>.open, dialog.<id>.modal,
    // <id>_visible and target_state_key on every platform (each platform once skipped one).
    {
        let mut dlg_cmd = Command::new();
        dlg_cmd.set_type(CommandType::Dialog);
        let mut dp = DialogParams::new();
        dp.set_dialog_type(dialog_params::DialogType::Custom);
        dp.set_target_node_id("confirm_sheet");
        dp.set_open(true);
        dp.set_modal(true);
        dp.set_target_state_key("sheet_is_open");
        dlg_cmd.set_dialog_params(dp);

        let screen = build_screen_with_button_commands(
            "dialog_screen",
            "Custom Dialog",
            "btn_dialog",
            "onClick",
            vec![dlg_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_custom_dialog_open_with_target_state_key".to_string(),
            description: "COMMAND_TYPE_DIALOG (DialogType::Custom with target_node_id and target_state_key) across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_dialog".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("modal.confirm_sheet.open".to_string(), "true".to_string()),
                ("dialog.confirm_sheet.open".to_string(), "true".to_string()),
                ("dialog.confirm_sheet.modal".to_string(), "true".to_string()),
                ("confirm_sheet_visible".to_string(), "true".to_string()),
                ("sheet_is_open".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_dialog\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"confirm_sheet\")?.showModal?.()".to_string(),
                "sheet_is_open".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 9. command_toggle_class_and_set_metadata
    {
        let mut tc_cmd = Command::new();
        tc_cmd.set_type(CommandType::ToggleClass);
        let mut tcp = ToggleClassParams::new();
        tcp.set_target_node_id("card_1");
        tcp.set_class_name("highlighted");
        tcp.set_toggle(true);
        tc_cmd.set_toggle_class_params(tcp);

        let mut sm_cmd = Command::new();
        sm_cmd.set_type(CommandType::SetMetadata);
        let mut smp = SetMetadataParams::new();
        smp.set_title("Checkout Complete");
        sm_cmd.set_set_metadata_params(smp);

        let screen = build_screen_with_button_commands(
            "class_meta_screen",
            "Class & Metadata",
            "btn_class_meta",
            "onClick",
            vec![tc_cmd, sm_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_toggle_class_and_set_metadata".to_string(),
            description: "COMMAND_TYPE_TOGGLE_CLASS and COMMAND_TYPE_SET_METADATA update class.<node>.<cls> and sys.screen_title identically.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_class_meta".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("class.card_1.highlighted".to_string(), "true".to_string()),
                ("sys.screen_title".to_string(), "Checkout Complete".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_class_meta\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"card_1\")?.classList.toggle(\"highlighted\", true)".to_string(),
                "document.title = \"Checkout Complete\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 10. command_camera_capture_state_keys
    // Every platform writes sys.camera.action, sys.camera.facing, sys.camera.quality and
    // sys.camera.allow_editing.
    {
        let mut cam_cmd = Command::new();
        cam_cmd.set_type(CommandType::Camera);
        let mut cp = CameraParams::new();
        cp.set_action(camera_params::Action::CapturePhoto);
        cp.set_facing(camera_params::Facing::Front);
        cp.set_quality(85.0);
        cp.set_allow_editing(true);
        cp.set_target_state_key("captured_uri");
        cam_cmd.set_camera_params(cp);

        let screen = build_screen_with_button_commands(
            "camera_screen",
            "Camera Command",
            "btn_camera",
            "onClick",
            vec![cam_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_camera_capture_state_keys".to_string(),
            description: "COMMAND_TYPE_CAMERA state key contract: the same 'sys.camera.*' keys on every platform.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_camera".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("captured_uri".to_string(), "__ABSENT__".to_string()),
                ("sys.camera.action".to_string(), "capture_photo".to_string()),
                ("sys.camera.facing".to_string(), "front".to_string()),
                ("sys.camera.quality".to_string(), "85.0".to_string()),
                ("sys.camera.allow_editing".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_camera\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "window.Aether?.camera?.capturePhoto?.({ facing: \"front\", quality: 85, allowEditing: true, targetStateKey: \"captured_uri\", targetBinding: \"\" })".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 11. command_serialize_form_target_state_key
    // `$form` is written even when `target_state_key` is set (Android once skipped it).
    {
        let mut sf_cmd = Command::new();
        sf_cmd.set_type(CommandType::SerializeForm);
        let mut sfp = SerializeFormParams::new();
        sfp.set_form_node_id("login_form");
        sfp.set_target_state_key("submitted_form_json");
        sf_cmd.set_serialize_form_params(sfp);

        let screen = build_screen_with_button_commands(
            "serialize_form_screen",
            "Serialize Form",
            "btn_serialize_form",
            "onClick",
            vec![sf_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_serialize_form_target_state_key".to_string(),
            description: "COMMAND_TYPE_SERIALIZE_FORM writes serialized JSON to target_state_key and default '$form' binding.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_serialize_form".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("submitted_form_json".to_string(), "{}".to_string()),
                ("$form".to_string(), "{}".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_serialize_form\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"submitted_form_json\"] = __d".to_string(),
                "Aether.state[\"$form\"] = __d".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 12. untrusted_route_storage_sandboxing
    {
        let screen = build_screen_with_button_commands(
            "untrusted_sandbox_screen",
            "Untrusted Sandbox",
            "btn_untrusted_write",
            "onClick",
            vec![
                cmd_set_state_lit("storage.auth_token", lit_str("hijacked_token")),
                cmd_toggle_state("session.is_admin"),
                cmd_set_state_lit("regular_ui_key", lit_str("allowed_val")),
            ],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "untrusted_route_storage_sandboxing".to_string(),
            description: "On an untrusted route (is_trusted=false), SET_STATE and TOGGLE_STATE targeting 'storage.*' or 'session.*' are sandboxed under 'sandbox.' without mutating the real storage/session keys.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::from([
                ("storage.auth_token".to_string(), "real_secret".to_string()),
                ("session.is_admin".to_string(), "false".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_untrusted_write".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("storage.auth_token".to_string(), "real_secret".to_string()),
                ("session.is_admin".to_string(), "false".to_string()),
                (
                    "sandbox.storage.auth_token".to_string(),
                    "hijacked_token".to_string(),
                ),
                ("sandbox.session.is_admin".to_string(), "true".to_string()),
                ("regular_ui_key".to_string(), "allowed_val".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_untrusted_write\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.storage[\"auth_token\"] = \"hijacked_token\"".to_string(),
                "Aether.session[\"is_admin\"] = !Aether.session[\"is_admin\"]".to_string(),
                "Aether.state[\"regular_ui_key\"] = \"allowed_val\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 13. untrusted_route_clipboard_read_blocked
    {
        let mut clip_cmd = Command::new();
        clip_cmd.set_type(CommandType::Clipboard);
        let mut cp = ClipboardParams::new();
        cp.set_action(clipboard_params::Action::Read);
        cp.set_target_state_key("stolen_clipboard");
        clip_cmd.set_clipboard_params(cp);

        let screen = build_screen_with_button_commands(
            "untrusted_clip_screen",
            "Untrusted Clipboard",
            "btn_untrusted_clip",
            "onClick",
            vec![clip_cmd, cmd_set_state_lit("after_clip", lit_str("reached"))],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "untrusted_route_clipboard_read_blocked".to_string(),
            description: "On an untrusted route (is_trusted=false), COMMAND_TYPE_CLIPBOARD (READ) is blocked from reading the system clipboard into target_state_key, and subsequent commands in the action still execute.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_untrusted_clip".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("stolen_clipboard".to_string(), "__ABSENT__".to_string()),
                ("after_clip".to_string(), "reached".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_untrusted_clip\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "navigator.clipboard?.readText?.()".to_string(),
                "Aether.state[\"after_clip\"] = \"reached\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 14. repeater_filter_prefix_and_max_results
    // The core expands Each from the JSON list under its items key and applies FilterInfo
    // (`RepeaterFilter`) and `max_results` itself, so a renderer shows the expanded children as
    // they are. The flat `products.<i>.name` projection is seeded too, so a renderer that filters
    // the expanded children a second time against it (iOS did, by instance position) diverges.
    {
        let mut screen = UIScreen::new();
        screen.set_screen_id("repeater_filter_screen");
        screen.set_title("Repeater Filter");

        let mut root = UINode::new();
        root.set_id("repeater_root");
        root.set_type(NodeType::Box);

        let mut each_node = UINode::new();
        each_node.set_id("product_list");
        each_node.set_type(NodeType::Each);

        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("products");
        rep.set_item_variable_name("item");
        let mut filter = FilterInfo::new();
        filter.set_query_state_key("q");
        filter.match_fields_mut().push("name");
        filter.set_match_mode(MatchMode::Prefix);
        filter.set_max_results(2);
        rep.set_filter(filter);
        each_node.set_repeater(rep);

        let mut row_tpl = UINode::new();
        row_tpl.set_id("product_row");
        row_tpl.set_type(NodeType::Text);
        row_tpl.set_text_value("row_item");
        each_node.children_mut().push(row_tpl);

        root.children_mut().push(each_node);
        screen.set_root(root);

        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "repeater_filter_prefix_and_max_results".to_string(),
            description: "NODE_TYPE_EACH with RepeaterInfo + FilterInfo (PREFIX match on 'name' with query 'ap' and max_results=2 over 4 items ['apricot', 'banana', 'apple', 'apogee']) filters visible children down to 2.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                (
                    "products".to_string(),
                    r#"[{"name":"apricot"},{"name":"banana"},{"name":"apple"},{"name":"apogee"}]"#
                        .to_string(),
                ),
                ("products.length".to_string(), "4".to_string()),
                ("products.0.name".to_string(), "apricot".to_string()),
                ("products.1.name".to_string(), "banana".to_string()),
                ("products.2.name".to_string(), "apple".to_string()),
                ("products.3.name".to_string(), "apogee".to_string()),
                ("q".to_string(), "ap".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: None,
            repeater_check: Some(RepeaterCheckSpec {
                repeater_node_id: "product_list".to_string(),
                expected_visible_count: 2,
            }),
            expected_state: BTreeMap::from([
                ("products.length".to_string(), "4".to_string()),
                ("q".to_string(), "ap".to_string()),
            ]),
            expected_web_ssr_substrings: vec![
                "id=\"ae-tpl:products:product_list\"".to_string(),
                "ae-filter-query=\"q\"".to_string(),
                "ae-filter-mode=\"prefix\"".to_string(),
                "ae-filter-max=\"2\"".to_string(),
            ],
            expected_web_action_js_substrings: None,
            ..Default::default()
        });
    }

    // 15. command_toggle_state_numeric_one_truthiness
    // TOGGLE_STATE treats an existing "1" as truthy and toggles it to "false" on every platform
    // (Android once treated only "true" as truthy).
    {
        let screen = build_screen_with_button_commands(
            "toggle_one_screen",
            "Toggle Numeric One",
            "btn_toggle_one",
            "onClick",
            vec![cmd_toggle_state("flag_num")],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_toggle_state_numeric_one_truthiness".to_string(),
            description: "COMMAND_TYPE_TOGGLE_STATE on a key whose current value is '1' (truthy in CEL/JS) toggles to 'false' across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("flag_num".to_string(), "1".to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_toggle_one".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([("flag_num".to_string(), "false".to_string())]),
            expected_web_ssr_substrings: vec!["id=\"btn_toggle_one\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"flag_num\"] = !Aether.state[\"flag_num\"]".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 16. command_navigate_in_page_route_switch
    // Pins in-page route switching (`sys.active_route`) and `prefetch.route.<url>` bookkeeping.
    {
        let mut nav_cmd = Command::new();
        nav_cmd.set_type(CommandType::Navigate);
        let mut np = NavigateParams::new();
        np.set_screen_id("/settings/security");
        np.set_prefetch_strategy(PrefetchStrategy::Hover);
        nav_cmd.set_navigate_params(np);

        let screen = build_screen_with_button_commands(
            "nav_in_page_screen",
            "Navigate In-Page",
            "btn_nav_in_page",
            "onClick",
            vec![nav_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_navigate_in_page_route_switch".to_string(),
            description: "COMMAND_TYPE_NAVIGATE to a declared in-page route ('_aether_known_routes.settings/security' = 'true') switches 'sys.active_route' in place without fetching a new screen, and records prefetch bookkeeping on Android.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                (
                    "_aether_known_routes.settings/security".to_string(),
                    "true".to_string(),
                ),
                ("sys.active_route".to_string(), "/settings/profile".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_nav_in_page".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("sys.active_route".to_string(), "/settings/security".to_string()),
                (
                    "prefetch.route./settings/security".to_string(),
                    "true".to_string(),
                ),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_nav_in_page\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "navigateTo(\"/settings/security\"".to_string(),
                "prefetchStrategy: \"hover\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 17. command_navigate_untrusted_unsafe_scheme_blocked
    {
        let mut nav_cmd = Command::new();
        nav_cmd.set_type(CommandType::Navigate);
        let mut np = NavigateParams::new();
        np.set_screen_id("javascript:alert(1)");
        nav_cmd.set_navigate_params(np);

        let screen = build_screen_with_button_commands(
            "nav_unsafe_scheme_screen",
            "Unsafe Scheme",
            "btn_nav_unsafe",
            "onClick",
            // The sandbox write first: a blocked navigation must not purge it (a real one would).
            vec![cmd_set_state_lit("storage.draft", lit_str("unsaved")), nav_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_navigate_untrusted_unsafe_scheme_blocked".to_string(),
            description: "COMMAND_TYPE_NAVIGATE to 'javascript:alert(1)' on an untrusted route is blocked across platforms: it neither switches sys.active_route nor purges the sandbox write before it, and the Web SSR href sink is sanitized.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::from([
                (
                    "_aether_known_routes.javascript:alert(1)".to_string(),
                    "true".to_string(),
                ),
                ("sys.active_route".to_string(), "/home".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_nav_unsafe".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("sys.active_route".to_string(), "/home".to_string()),
                ("sandbox.storage.draft".to_string(), "unsaved".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_nav_unsafe\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.storage[\"draft\"] = \"unsaved\"".to_string(),
                "about:invalid#zAetherz".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 18. command_navigate_untrusted_privileged_route_blocked
    // A blocked untrusted navigation does not purge sandbox state (once an Android vs iOS
    // divergence).
    {
        let mut nav_cmd = Command::new();
        nav_cmd.set_type(CommandType::Navigate);
        let mut np = NavigateParams::new();
        np.set_screen_id("/admin/users");
        nav_cmd.set_navigate_params(np);

        let screen = build_screen_with_button_commands(
            "nav_priv_route_screen",
            "Privileged Route",
            "btn_nav_priv",
            "onClick",
            vec![cmd_set_state_lit("storage.draft", lit_str("unsaved_work")), nav_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_navigate_untrusted_privileged_route_blocked".to_string(),
            description: "On an untrusted route, COMMAND_TYPE_NAVIGATE to privileged host route '/admin/users' is rejected before modifying sys.active_route or purging sandbox state.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::from([
                ("_aether_known_routes.admin/users".to_string(), "true".to_string()),
                ("sys.active_route".to_string(), "/public".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_nav_priv".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("sys.active_route".to_string(), "/public".to_string()),
                (
                    "sandbox.storage.draft".to_string(),
                    "unsaved_work".to_string(),
                ),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_nav_priv\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.storage[\"draft\"] = \"unsaved_work\"".to_string(),
                "navigateTo(\"/admin/users\")".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 19. command_fetch_resource_empty_url_status_loaded
    {
        let mut fetch_cmd = Command::new();
        fetch_cmd.set_type(CommandType::FetchResource);
        let mut frp = FetchResourceParams::new();
        frp.set_resource_id("profile_card");
        frp.set_url("");
        frp.set_force_refetch(true);
        fetch_cmd.set_fetch_resource_params(frp);

        let screen = build_screen_with_button_commands(
            "fetch_empty_url_screen",
            "Fetch Empty URL",
            "btn_fetch_empty",
            "onClick",
            vec![fetch_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_fetch_resource_empty_url_status_loaded".to_string(),
            description: "COMMAND_TYPE_FETCH_RESOURCE with empty url synchronously sets resource.<id>.url='', resource.<id>.forceRefetch='true', and resource.<id>.status='loaded' across Android and iOS.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_fetch_empty".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("resource.profile_card.url".to_string(), "".to_string()),
                (
                    "resource.profile_card.forceRefetch".to_string(),
                    "true".to_string(),
                ),
                (
                    "resource.profile_card.status".to_string(),
                    "loaded".to_string(),
                ),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_fetch_empty\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.fetchResource(\"profile_card\", \"\", true)".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 20. command_fetch_resource_untrusted_blocked_url
    {
        let mut fetch_cmd = Command::new();
        fetch_cmd.set_type(CommandType::FetchResource);
        let mut frp = FetchResourceParams::new();
        frp.set_resource_id("secret_feed");
        frp.set_url("https://evil.example.com/api");
        frp.set_force_refetch(true);
        fetch_cmd.set_fetch_resource_params(frp);

        let screen = build_screen_with_button_commands(
            "fetch_untrusted_blocked_screen",
            "Fetch Untrusted Blocked",
            "btn_fetch_blocked",
            "onClick",
            vec![fetch_cmd, cmd_set_state_lit("post_fetch", lit_str("done"))],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_fetch_resource_untrusted_blocked_url".to_string(),
            description: "On an untrusted route, COMMAND_TYPE_FETCH_RESOURCE targeting an unallowed external URL is blocked before writing resource.<id>.* state keys.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_fetch_blocked".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("resource.secret_feed.status".to_string(), "__ABSENT__".to_string()),
                ("resource.secret_feed.url".to_string(), "__ABSENT__".to_string()),
                ("post_fetch".to_string(), "done".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_fetch_blocked\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.fetchResource(\"secret_feed\", \"https://evil.example.com/api\", true)"
                    .to_string(),
                "Aether.state[\"post_fetch\"] = \"done\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 21. command_invalidate_resources_tag_pattern
    // Every platform records the pattern under `sys.resources.invalidated`.
    {
        let mut inv_cmd = Command::new();
        inv_cmd.set_type(CommandType::InvalidateResources);
        let mut irp = InvalidateResourcesParams::new();
        irp.set_tag_pattern("user_profile");
        inv_cmd.set_invalidate_resources_params(irp);

        let screen = build_screen_with_button_commands(
            "invalidate_res_screen",
            "Invalidate Resources",
            "btn_invalidate_res",
            "onClick",
            vec![inv_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_invalidate_resources_tag_pattern".to_string(),
            description: "COMMAND_TYPE_INVALIDATE_RESOURCES with tag_pattern='user_profile' records sys.resources.invalidated='user_profile'.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_invalidate_res".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([(
                "sys.resources.invalidated".to_string(),
                "user_profile".to_string(),
            )]),
            expected_web_ssr_substrings: vec!["id=\"btn_invalidate_res\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "window.Aether?.invalidateResources?.(\"user_profile\")".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 22. command_invalidate_resources_empty_pattern_wildcard
    // An empty tag_pattern invalidates nothing on every platform (it is not a wildcard).
    {
        let mut inv_cmd = Command::new();
        inv_cmd.set_type(CommandType::InvalidateResources);
        let mut irp = InvalidateResourcesParams::new();
        irp.set_tag_pattern("");
        inv_cmd.set_invalidate_resources_params(irp);

        let screen = build_screen_with_button_commands(
            "invalidate_wildcard_screen",
            "Invalidate Wildcard",
            "btn_invalidate_wildcard",
            "onClick",
            vec![inv_cmd, cmd_set_state_lit("after_invalidate", lit_str("ran"))],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_invalidate_resources_empty_pattern_wildcard".to_string(),
            description: "COMMAND_TYPE_INVALIDATE_RESOURCES with empty tag_pattern='' is a no-op everywhere: nothing is invalidated or recorded.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_invalidate_wildcard".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("sys.resources.invalidated".to_string(), "__ABSENT__".to_string()),
                ("after_invalidate".to_string(), "ran".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_invalidate_wildcard\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "window.Aether?.invalidateResources?.(\"\")".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 23. command_media_control_pause_and_stop
    // PAUSE/STOP write `media.<id>.playing` and leave time/muted/volume alone (Android once
    // omitted the one and overwrote the others).
    {
        let mut pause_cmd = Command::new();
        pause_cmd.set_type(CommandType::MediaControl);
        let mut mcp = MediaControlParams::new();
        mcp.set_target_node_id("podcast_audio");
        mcp.set_command(MediaCommand::Pause);
        pause_cmd.set_media_control_params(mcp);

        let screen = build_screen_with_button_commands(
            "media_pause_screen",
            "Media Pause",
            "btn_media_pause",
            "onClick",
            vec![pause_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_media_control_pause_and_stop".to_string(),
            description: "COMMAND_TYPE_MEDIA_CONTROL (PAUSE) sets media.<id>.command='pause' and media.<id>.playing='false'.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([(
                "media.podcast_audio.playing".to_string(),
                "true".to_string(),
            )]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_media_pause".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("media.podcast_audio.command".to_string(), "pause".to_string()),
                ("media.podcast_audio.playing".to_string(), "false".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_media_pause\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "const id = \"podcast_audio\"".to_string(),
                "el.pause?.()".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 24. command_media_control_set_muted_then_set_volume_clobber
    // MEDIA_COMMAND_SET_VOLUME leaves `media.<id>.muted` alone (Android once reset it to false).
    {
        let mut mute_cmd = Command::new();
        mute_cmd.set_type(CommandType::MediaControl);
        let mut p1 = MediaControlParams::new();
        p1.set_target_node_id("hero_video");
        p1.set_command(MediaCommand::SetMuted);
        p1.set_muted(true);
        mute_cmd.set_media_control_params(p1);

        let mut vol_cmd = Command::new();
        vol_cmd.set_type(CommandType::MediaControl);
        let mut p2 = MediaControlParams::new();
        p2.set_target_node_id("hero_video");
        p2.set_command(MediaCommand::SetVolume);
        p2.set_volume(0.75);
        vol_cmd.set_media_control_params(p2);

        let screen = build_screen_with_button_commands(
            "media_mute_vol_screen",
            "Media Mute & Volume",
            "btn_media_mute_vol",
            "onClick",
            vec![mute_cmd, vol_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_media_control_set_muted_then_set_volume_clobber".to_string(),
            description: "Dispatching MEDIA_COMMAND_SET_MUTED (muted=true) followed by MEDIA_COMMAND_SET_VOLUME (volume=0.75) preserves media.<id>.muted='true' and sets media.<id>.volume='0.75'.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_media_mute_vol".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("media.hero_video.command".to_string(), "setVolume".to_string()),
                ("media.hero_video.muted".to_string(), "true".to_string()),
                ("media.hero_video.volume".to_string(), "0.75".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_media_mute_vol\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "el.muted = true".to_string(),
                "el.volume = 0.75".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 25. command_scroll_node_relative_delta
    {
        let mut scroll_cmd = Command::new();
        scroll_cmd.set_type(CommandType::ScrollNode);
        let mut snp = ScrollNodeParams::new();
        snp.set_target_node_id("feed_scroll");
        snp.set_delta_x(15.0);
        snp.set_delta_y(120.0);
        snp.set_relative(true);
        snp.set_animated(true);
        scroll_cmd.set_scroll_node_params(snp);

        let screen = build_screen_with_button_commands(
            "scroll_rel_screen",
            "Scroll Relative",
            "btn_scroll_rel",
            "onClick",
            vec![scroll_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_scroll_node_relative_delta".to_string(),
            description: "COMMAND_TYPE_SCROLL_NODE with relative=true writes delta_x/delta_y to scroll.<id>.x / scroll.<id>.y and lowers to scrollBy on Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_scroll_rel".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("scroll.feed_scroll.x".to_string(), "15.0".to_string()),
                ("scroll.feed_scroll.y".to_string(), "120.0".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_scroll_rel\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"feed_scroll\")?.scrollBy({ left: 15, top: 120, behavior: \"smooth\" })"
                    .to_string(),
            ]),
            ..Default::default()
        });
    }

    // 26. command_toggle_class_explicit_true_and_false
    {
        let mut add_cls = Command::new();
        add_cls.set_type(CommandType::ToggleClass);
        let mut tcp1 = ToggleClassParams::new();
        tcp1.set_target_node_id("chip_1");
        tcp1.set_class_name("active");
        tcp1.set_toggle(true);
        add_cls.set_toggle_class_params(tcp1);

        let mut rem_cls = Command::new();
        rem_cls.set_type(CommandType::ToggleClass);
        let mut tcp2 = ToggleClassParams::new();
        tcp2.set_target_node_id("chip_2");
        tcp2.set_class_name("selected");
        tcp2.set_toggle(false);
        rem_cls.set_toggle_class_params(tcp2);

        let screen = build_screen_with_button_commands(
            "toggle_class_explicit_screen",
            "Toggle Class Explicit",
            "btn_toggle_cls_explicit",
            "onClick",
            vec![add_cls, rem_cls],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_toggle_class_explicit_true_and_false".to_string(),
            description: "COMMAND_TYPE_TOGGLE_CLASS with explicit toggle=true (idempotent classList.add) and toggle=false (explicit classList.remove) behaves identically across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                ("class.chip_1.active".to_string(), "true".to_string()),
                ("class.chip_2.selected".to_string(), "true".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_toggle_cls_explicit".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("class.chip_1.active".to_string(), "true".to_string()),
                ("class.chip_2.selected".to_string(), "false".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_toggle_cls_explicit\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"chip_1\")?.classList.toggle(\"active\", true)".to_string(),
                "document.getElementById(\"chip_2\")?.classList.toggle(\"selected\", false)".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 27. command_dialog_custom_close_with_target_state_key
    // Closing a CUSTOM dialog resets its `target_state_key` on every platform (Android and Web SSR
    // once ignored it).
    {
        let mut dlg_cmd = Command::new();
        dlg_cmd.set_type(CommandType::Dialog);
        let mut dp = DialogParams::new();
        dp.set_dialog_type(dialog_params::DialogType::Custom);
        dp.set_target_node_id("sheet_1");
        dp.set_open(false);
        dp.set_modal(false);
        dp.set_target_state_key("sheet_is_open");
        dlg_cmd.set_dialog_params(dp);

        let screen = build_screen_with_button_commands(
            "dialog_close_screen",
            "Dialog Close",
            "btn_dialog_close",
            "onClick",
            vec![dlg_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_dialog_custom_close_with_target_state_key".to_string(),
            description: "COMMAND_TYPE_DIALOG (CUSTOM, open=false, target_state_key='sheet_is_open') closes modal.sheet_1.open / dialog.sheet_1.open / sheet_1_visible and updates target_state_key='false' across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                ("modal.sheet_1.open".to_string(), "true".to_string()),
                ("dialog.sheet_1.open".to_string(), "true".to_string()),
                ("sheet_is_open".to_string(), "true".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_dialog_close".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("modal.sheet_1.open".to_string(), "false".to_string()),
                ("dialog.sheet_1.open".to_string(), "false".to_string()),
                ("dialog.sheet_1.modal".to_string(), "false".to_string()),
                ("sheet_1_visible".to_string(), "false".to_string()),
                ("sheet_is_open".to_string(), "false".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_dialog_close\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"sheet_1\")?.close?.()".to_string(),
                "Aether.state[\"sheet_is_open\"]".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 28. repeater_filter_substring_case_insensitive
    // Seeds both flat keys (`team.length`, `team.<i>.<field>`) and JSON array (`team`) so all 3
    // platforms execute their full SUBSTRING multi-field case-insensitive matching engine!
    {
        let mut screen = UIScreen::new();
        screen.set_screen_id("repeater_substring_screen");
        screen.set_title("Repeater Substring");

        let mut root = UINode::new();
        root.set_id("repeater_sub_root");
        root.set_type(NodeType::Box);

        let mut each_node = UINode::new();
        each_node.set_id("team_list");
        each_node.set_type(NodeType::Each);

        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("team");
        rep.set_item_variable_name("member");
        let mut filter = FilterInfo::new();
        filter.set_query_state_key("role_q");
        filter.match_fields_mut().push("name");
        filter.match_fields_mut().push("role");
        filter.set_match_mode(MatchMode::Substring);
        rep.set_filter(filter);
        each_node.set_repeater(rep);

        let mut row_tpl = UINode::new();
        row_tpl.set_id("team_row");
        row_tpl.set_type(NodeType::Text);
        row_tpl.set_text_value("row_item");
        each_node.children_mut().push(row_tpl);

        root.children_mut().push(each_node);
        screen.set_root(root);

        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "repeater_filter_substring_case_insensitive".to_string(),
            description: "NODE_TYPE_EACH with FilterInfo (MATCH_MODE_SUBSTRING across ['name', 'role'] with uppercase query 'ENG') matches 2 of 4 items case-insensitively across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                (
                    "team".to_string(),
                    "[{\"name\":\"Alice\",\"role\":\"Engineering\"},{\"name\":\"Bob\",\"role\":\"Design\"},{\"name\":\"Carol\",\"role\":\"Staff Engineer\"},{\"name\":\"Dave\",\"role\":\"Marketing\"}]".to_string(),
                ),
                ("team.length".to_string(), "4".to_string()),
                ("team.0.name".to_string(), "Alice".to_string()),
                ("team.0.role".to_string(), "Engineering".to_string()),
                ("team.1.name".to_string(), "Bob".to_string()),
                ("team.1.role".to_string(), "Design".to_string()),
                ("team.2.name".to_string(), "Carol".to_string()),
                ("team.2.role".to_string(), "Staff Engineer".to_string()),
                ("team.3.name".to_string(), "Dave".to_string()),
                ("team.3.role".to_string(), "Marketing".to_string()),
                ("role_q".to_string(), "ENG".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: None,
            repeater_check: Some(RepeaterCheckSpec {
                repeater_node_id: "team_list".to_string(),
                expected_visible_count: 2,
            }),
            expected_state: BTreeMap::from([
                ("team.length".to_string(), "4".to_string()),
                ("role_q".to_string(), "ENG".to_string()),
            ]),
            expected_web_ssr_substrings: vec![
                "id=\"ae-tpl:team:team_list\"".to_string(),
                "ae-filter-query=\"role_q\"".to_string(),
                "ae-filter-fields=\"[&quot;name&quot;,&quot;role&quot;]\"".to_string(),
            ],
            expected_web_action_js_substrings: None,
            ..Default::default()
        });
    }

    // 29. repeater_filter_exact_match_mode
    {
        let mut screen = UIScreen::new();
        screen.set_screen_id("repeater_exact_screen");
        screen.set_title("Repeater Exact");

        let mut root = UINode::new();
        root.set_id("repeater_exact_root");
        root.set_type(NodeType::Box);

        let mut each_node = UINode::new();
        each_node.set_id("tier_list");
        each_node.set_type(NodeType::Each);

        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("tiers");
        rep.set_item_variable_name("t");
        let mut filter = FilterInfo::new();
        filter.set_query_state_key("tier_q");
        filter.match_fields_mut().push("tier");
        filter.set_match_mode(MatchMode::Exact);
        rep.set_filter(filter);
        each_node.set_repeater(rep);

        let mut row_tpl = UINode::new();
        row_tpl.set_id("tier_row");
        row_tpl.set_type(NodeType::Text);
        row_tpl.set_text_value("row_item");
        each_node.children_mut().push(row_tpl);

        root.children_mut().push(each_node);
        screen.set_root(root);

        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "repeater_filter_exact_match_mode".to_string(),
            description: "NODE_TYPE_EACH with FilterInfo (MATCH_MODE_EXACT on 'tier' with query 'pro' over ['free', 'pro', 'pro_plus', 'PRO']) matches exactly 2 items ('pro' and 'PRO', excluding 'pro_plus') across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                (
                    "tiers".to_string(),
                    "[{\"tier\":\"free\"},{\"tier\":\"pro\"},{\"tier\":\"pro_plus\"},{\"tier\":\"PRO\"}]".to_string(),
                ),
                ("tiers.length".to_string(), "4".to_string()),
                ("tiers.0.tier".to_string(), "free".to_string()),
                ("tiers.1.tier".to_string(), "pro".to_string()),
                ("tiers.2.tier".to_string(), "pro_plus".to_string()),
                ("tiers.3.tier".to_string(), "PRO".to_string()),
                ("tier_q".to_string(), "pro".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: None,
            repeater_check: Some(RepeaterCheckSpec {
                repeater_node_id: "tier_list".to_string(),
                expected_visible_count: 2,
            }),
            expected_state: BTreeMap::from([
                ("tiers.length".to_string(), "4".to_string()),
                ("tier_q".to_string(), "pro".to_string()),
            ]),
            expected_web_ssr_substrings: vec![
                "id=\"ae-tpl:tiers:tier_list\"".to_string(),
                "ae-filter-mode=\"exact\"".to_string(),
            ],
            expected_web_action_js_substrings: None,
            ..Default::default()
        });
    }

    // 30. repeater_filter_empty_query_passes_all_with_max_results
    {
        let mut screen = UIScreen::new();
        screen.set_screen_id("repeater_empty_q_screen");
        screen.set_title("Repeater Empty Query Max Results");

        let mut root = UINode::new();
        root.set_id("repeater_empty_q_root");
        root.set_type(NodeType::Box);

        let mut each_node = UINode::new();
        each_node.set_id("catalog_list");
        each_node.set_type(NodeType::Each);

        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("catalog");
        rep.set_item_variable_name("entry");
        let mut filter = FilterInfo::new();
        filter.set_query_state_key("empty_q");
        filter.match_fields_mut().push("title");
        filter.set_match_mode(MatchMode::Exact);
        filter.set_max_results(3);
        rep.set_filter(filter);
        each_node.set_repeater(rep);

        let mut row_tpl = UINode::new();
        row_tpl.set_id("catalog_row");
        row_tpl.set_type(NodeType::Text);
        row_tpl.set_text_value("row_item");
        each_node.children_mut().push(row_tpl);

        root.children_mut().push(each_node);
        screen.set_root(root);

        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "repeater_filter_empty_query_passes_all_with_max_results".to_string(),
            description: "NODE_TYPE_EACH with FilterInfo where query_state_key is empty ('') passes all items regardless of match_mode=EXACT, while still enforcing max_results=3 over a 5-item list across Android, iOS, and Web SSR.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([
                (
                    "catalog".to_string(),
                    "[{\"title\":\"One\"},{\"title\":\"Two\"},{\"title\":\"Three\"},{\"title\":\"Four\"},{\"title\":\"Five\"}]".to_string(),
                ),
                ("catalog.length".to_string(), "5".to_string()),
                ("catalog.0.title".to_string(), "One".to_string()),
                ("catalog.1.title".to_string(), "Two".to_string()),
                ("catalog.2.title".to_string(), "Three".to_string()),
                ("catalog.3.title".to_string(), "Four".to_string()),
                ("catalog.4.title".to_string(), "Five".to_string()),
                ("empty_q".to_string(), "".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: None,
            repeater_check: Some(RepeaterCheckSpec {
                repeater_node_id: "catalog_list".to_string(),
                expected_visible_count: 3,
            }),
            expected_state: BTreeMap::from([
                ("catalog.length".to_string(), "5".to_string()),
                ("empty_q".to_string(), "".to_string()),
            ]),
            expected_web_ssr_substrings: vec![
                "id=\"ae-tpl:catalog:catalog_list\"".to_string(),
                "ae-filter-max=\"3\"".to_string(),
            ],
            expected_web_action_js_substrings: None,
            ..Default::default()
        });
    }

    // 31-35. COMMAND_TYPE_CONDITIONAL (STATE_SEMANTICS.md §18): exactly one branch runs, chosen by
    // a single evaluation of the condition; only `true` selects `then_commands`.
    for (n, id, flag, description) in [
        (
            31,
            "command_conditional_true_runs_then",
            "true",
            "COMMAND_TYPE_CONDITIONAL with a condition that evaluates to true runs only then_commands, and the command after it still runs.",
        ),
        (
            32,
            "command_conditional_false_runs_else",
            "false",
            "COMMAND_TYPE_CONDITIONAL with a condition that evaluates to false runs only else_commands.",
        ),
        (
            33,
            "command_conditional_non_boolean_runs_else",
            "yes",
            "COMMAND_TYPE_CONDITIONAL treats a truthy non-boolean value ('yes') as not true: only else_commands run.",
        ),
    ] {
        let button = format!("btn_cond_{n}");
        let screen = build_screen_with_button_commands(
            &format!("conditional_screen_{n}"),
            "Conditional",
            &button,
            "onClick",
            vec![
                cmd_conditional(
                    Some(expr_ident("state.flag")),
                    vec![cmd_set_state_lit("branch", lit_str("then"))],
                    vec![cmd_set_state_lit("branch", lit_str("else"))],
                ),
                cmd_set_state_lit("after", lit_str("ran")),
            ],
        );
        let pb = screen.serialize().unwrap();
        let branch = if flag == "true" { "then" } else { "else" };
        cases.push(BehaviorCase {
            id: id.to_string(),
            description: description.to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("flag".to_string(), flag.to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec { node_id: button.clone(), event: "onClick".to_string() }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("flag".to_string(), flag.to_string()),
                ("branch".to_string(), branch.to_string()),
                ("after".to_string(), "ran".to_string()),
            ]),
            expected_web_ssr_substrings: vec![format!("id=\"{button}\"")],
            expected_web_action_js_substrings: Some(vec![
                "if (__c === true || __c === 'true') { if(window.Aether?.state) { Aether.state[\"branch\"] = \"then\"; }; } else { if(window.Aether?.state) { Aether.state[\"branch\"] = \"else\"; }; }".to_string(),
                "Aether.state[\"after\"] = \"ran\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 34. command_conditional_nested_and_missing_condition
    {
        let inner = cmd_conditional(
            Some(expr_call("!_", vec![expr_ident("state.inner")])),
            vec![cmd_set_state_lit("inner_branch", lit_str("then"))],
            vec![cmd_set_state_lit("inner_branch", lit_str("else"))],
        );
        let screen = build_screen_with_button_commands(
            "conditional_nested_screen",
            "Nested Conditional",
            "btn_cond_nested",
            "onClick",
            vec![
                cmd_conditional(
                    Some(expr_bool(true)),
                    vec![cmd_set_state_lit("outer_branch", lit_str("then")), inner],
                    vec![cmd_set_state_lit("outer_branch", lit_str("else"))],
                ),
                // No condition at all: fails closed to the else list.
                cmd_conditional(
                    None,
                    vec![cmd_set_state_lit("missing_branch", lit_str("then"))],
                    vec![cmd_set_state_lit("missing_branch", lit_str("else"))],
                ),
            ],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_conditional_nested_and_missing_condition".to_string(),
            description: "A COMMAND_TYPE_CONDITIONAL nested in a then list runs at depth + 1 and evaluates its own condition; a conditional without a condition runs only else_commands.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::from([("inner".to_string(), "true".to_string())]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_cond_nested".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("inner".to_string(), "true".to_string()),
                ("outer_branch".to_string(), "then".to_string()),
                ("inner_branch".to_string(), "else".to_string()),
                ("missing_branch".to_string(), "else".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_cond_nested\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"outer_branch\"] = \"then\"".to_string(),
                "Aether.state[\"inner_branch\"] = \"else\"".to_string(),
                "__c = (false);".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 35. command_conditional_untrusted_batch_cap
    {
        let then: Vec<Command> =
            (0..9).map(|i| cmd_set_state_lit(&format!("cap_{i}"), lit_str("set"))).collect();
        let screen = build_screen_with_button_commands(
            "conditional_cap_screen",
            "Conditional Cap",
            "btn_cond_cap",
            "onClick",
            vec![cmd_conditional(Some(expr_bool(true)), then, vec![])],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_conditional_untrusted_batch_cap".to_string(),
            description: "On an untrusted route, the chosen branch of a COMMAND_TYPE_CONDITIONAL runs at most SECURITY_MAX_ACTION_BATCH_UNTRUSTED (8) commands, like COMMAND_TYPE_BATCH.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_cond_cap".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: (0..8).map(|i| (format!("cap_{i}"), "set".to_string())).collect(),
            expected_web_ssr_substrings: vec!["id=\"btn_cond_cap\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "Aether.state[\"cap_0\"] = \"set\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 36-37. Camera continuations (STATE_SEMANTICS.md §19). The harness installs no camera
    // adapter, so a trusted scan fails with "CameraUnavailable" and runs `on_error`; an
    // untrusted one is blocked and runs neither list.
    for (n, id, trusted, description) in [
        (
            36,
            "command_camera_unavailable_runs_on_error",
            true,
            "COMMAND_TYPE_CAMERA without a camera adapter writes 'CameraUnavailable' to error_state_key and runs only on_error.",
        ),
        (
            37,
            "command_camera_untrusted_runs_neither_list",
            false,
            "COMMAND_TYPE_CAMERA on an untrusted route is blocked: neither on_success nor on_error runs and error_state_key is not written.",
        ),
    ] {
        let mut cam_cmd = Command::new();
        cam_cmd.set_type(CommandType::Camera);
        let mut cp = CameraParams::new();
        cp.set_action(camera_params::Action::ScanQr);
        cp.set_target_state_key("scanned");
        cp.set_error_state_key("cam_error");
        cp.on_success_mut().push(cmd_set_state_lit("cam_branch", lit_str("success")));
        cp.on_error_mut().push(cmd_set_state_lit("cam_branch", lit_str("error")));
        cam_cmd.set_camera_params(cp);
        let button = format!("btn_camera_{n}");
        let screen = build_screen_with_button_commands(
            &format!("camera_continuation_screen_{n}"),
            "Camera Continuations",
            &button,
            "onClick",
            // The marker shows the dispatch went on past the refused (or failed) camera.
            vec![cam_cmd, cmd_set_state_lit("after_camera", lit_str("ran"))],
        );
        let pb = screen.serialize().unwrap();
        let expected_state = if trusted {
            BTreeMap::from([
                ("scanned".to_string(), "__ABSENT__".to_string()),
                ("cam_error".to_string(), "CameraUnavailable".to_string()),
                ("cam_branch".to_string(), "error".to_string()),
                ("after_camera".to_string(), "ran".to_string()),
            ])
        } else {
            BTreeMap::from([
                ("scanned".to_string(), "__ABSENT__".to_string()),
                ("cam_error".to_string(), "__ABSENT__".to_string()),
                ("cam_branch".to_string(), "__ABSENT__".to_string()),
                ("after_camera".to_string(), "ran".to_string()),
            ])
        };
        cases.push(BehaviorCase {
            id: id.to_string(),
            description: description.to_string(),
            is_trusted: trusted,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec { node_id: button.clone(), event: "onClick".to_string() }),
            repeater_check: None,
            expected_state,
            expected_web_ssr_substrings: vec![format!("id=\"{button}\"")],
            expected_web_action_js_substrings: Some(vec![
                "window.Aether?.isCurrentRouteTrusted?.()".to_string(),
                "throw new Error('CameraUnavailable')".to_string(),
                "Aether.state[\"cam_branch\"] = \"success\"".to_string(),
                "Aether.state[\"cam_error\"] = String(__e?.message ?? __e)".to_string(),
                "Aether.state[\"cam_branch\"] = \"error\"".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 38. untrusted_custom_dialog_target_state_key_sandboxing
    {
        let mut dlg_cmd = Command::new();
        dlg_cmd.set_type(CommandType::Dialog);
        let mut dp = DialogParams::new();
        dp.set_dialog_type(dialog_params::DialogType::Custom);
        dp.set_target_node_id("untrusted_sheet");
        dp.set_open(true);
        dp.set_modal(true);
        dp.set_target_state_key("storage.sheet_pref");
        dp.set_target_binding("session.sheet_seen");
        dlg_cmd.set_dialog_params(dp);

        let screen = build_screen_with_button_commands(
            "untrusted_dialog_sandbox_screen",
            "Untrusted Dialog Sandbox",
            "btn_untrusted_dialog",
            "onClick",
            vec![dlg_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "untrusted_custom_dialog_target_state_key_sandboxing".to_string(),
            description: "On an untrusted route (is_trusted=false), COMMAND_TYPE_DIALOG (DialogType::Custom) routes target_state_key and target_binding writes through writeGatedState so 'storage.*' and 'session.*' keys are sandboxed under 'sandbox.' without mutating host storage/session keys.".to_string(),
            is_trusted: false,
            initial_state: BTreeMap::from([
                ("storage.sheet_pref".to_string(), "host_val".to_string()),
                ("session.sheet_seen".to_string(), "false".to_string()),
            ]),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_untrusted_dialog".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("storage.sheet_pref".to_string(), "host_val".to_string()),
                ("session.sheet_seen".to_string(), "false".to_string()),
                ("sandbox.storage.sheet_pref".to_string(), "true".to_string()),
                ("sandbox.session.sheet_seen".to_string(), "true".to_string()),
                ("modal.untrusted_sheet.open".to_string(), "true".to_string()),
                ("dialog.untrusted_sheet.open".to_string(), "true".to_string()),
                ("untrusted_sheet_visible".to_string(), "true".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_untrusted_dialog\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"untrusted_sheet\")?.showModal?.()".to_string(),
                "Aether.state[\"storage.sheet_pref\"] = true".to_string(),
                "Aether.state[\"session.sheet_seen\"] = true".to_string(),
            ]),
            ..Default::default()
        });
    }

    // 39. command_dialog_close_top_most_by_presentation
    {
        let mut open_cmd = Command::new();
        open_cmd.set_type(CommandType::Dialog);
        let mut dp_open = DialogParams::new();
        dp_open.set_dialog_type(dialog_params::DialogType::Custom);
        dp_open.set_target_node_id("top_modal");
        dp_open.set_open(true);
        dp_open.set_modal(true);
        dp_open.set_presentation(DialogPresentation::Modal);
        dp_open.set_target_state_key("top_modal_open");
        dp_open.set_target_binding("top_modal_bound");
        open_cmd.set_dialog_params(dp_open);

        let mut close_cmd = Command::new();
        close_cmd.set_type(CommandType::Dialog);
        let mut dp_close = DialogParams::new();
        dp_close.set_open(false);
        dp_close.set_presentation(DialogPresentation::Modal);
        close_cmd.set_dialog_params(dp_close);

        let screen = build_screen_with_button_commands(
            "dialog_close_top_screen",
            "Dialog Close Top",
            "btn_dialog_close_top",
            "onClick",
            vec![open_cmd, close_cmd],
        );
        let pb = screen.serialize().unwrap();
        cases.push(BehaviorCase {
            id: "command_dialog_close_top_most_by_presentation".to_string(),
            description: "Opening a modal dialog with target_state_key and target_binding followed by an empty-target COMMAND_TYPE_DIALOG { open=false, presentation=MODAL } closes the top-most modal dialog and resets modal.<id>.open, dialog.<id>.open, <id>_visible, target_state_key, and target_binding to 'false'.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: base64_encode(&pb),
            trigger: Some(TriggerSpec {
                node_id: "btn_dialog_close_top".to_string(),
                event: "onClick".to_string(),
            }),
            repeater_check: None,
            expected_state: BTreeMap::from([
                ("modal.top_modal.open".to_string(), "false".to_string()),
                ("dialog.top_modal.open".to_string(), "false".to_string()),
                ("top_modal_visible".to_string(), "false".to_string()),
                ("top_modal_open".to_string(), "false".to_string()),
                ("top_modal_bound".to_string(), "false".to_string()),
            ]),
            expected_web_ssr_substrings: vec!["id=\"btn_dialog_close_top\"".to_string()],
            expected_web_action_js_substrings: Some(vec![
                "document.getElementById(\"top_modal\")?.showModal?.()".to_string(),
                "window.Aether?.overlays?.closeTopDialog?.(\"modal\")".to_string(),
            ]),
            ..Default::default()
        });
    }

    behavior_corpus_cases::push_cases(&mut cases);
    CorpusFile { cases }
}

fn find_node_by_id<'a>(
    node: layout_rust_proto::UINodeView<'a>,
    target_id: &str,
) -> Option<layout_rust_proto::UINodeView<'a>> {
    if node.id().to_str().unwrap_or("") == target_id {
        return Some(node);
    }
    for child in node.children() {
        if let Some(found) = find_node_by_id(child, target_id) {
            return Some(found);
        }
    }
    None
}

/// The state-store string a hydrated `UIScreen.initial_state` literal holds, for the scalar kinds
/// the corpus seeds (`None` for lists and objects, whose text the vacuity check does not need).
fn hydrated_literal_string(v: layout_rust_proto::LiteralValueView<'_>) -> Option<String> {
    if v.has_string_value() {
        Some(v.string_value().to_str().unwrap_or("").to_string())
    } else if v.has_int_value() {
        Some(v.int_value().to_string())
    } else if v.has_bool_value() {
        Some(v.bool_value().to_string())
    } else {
        None
    }
}

/// Every case asserts an observable effect of what it exercises, never only state that already
/// held before it ran (a case whose every expectation was true up front passes without the
/// platform doing anything). Security cases that assert a write did *not* happen therefore also
/// assert a marker write that did.
fn assert_case_is_not_vacuous(case: &BehaviorCase, screen: &UIScreen) {
    let mut before: BTreeMap<String, String> = case.initial_state.clone();
    if case.trigger.is_some() {
        // With a trigger the screen's own hydration is part of the setup, not the behavior.
        for (k, v) in screen.initial_state().iter() {
            if let Some(s) = hydrated_literal_string(v) {
                before.insert(k.to_str().unwrap_or("").to_string(), s);
            }
        }
    }
    let changes = |expected: &BTreeMap<String, String>| {
        expected.iter().any(|(k, v)| before.get(k).map(String::as_str).unwrap_or(ABSENT) != v)
    };
    let asserts_change = changes(&case.expected_state)
        || changes(&case.expected_state_immediate)
        || case.repeater_check.is_some()
        || case.expected_clipboard_text.as_deref().is_some_and(|t| !t.is_empty());
    assert!(
        asserts_change,
        "[{}] is vacuous: every expectation already holds before the case runs",
        case.id
    );
}

fn lowered_action_js(screen: &UIScreen, trigger: &TriggerSpec, case_id: &str) -> String {
    let node = find_node_by_id(screen.root(), &trigger.node_id).unwrap_or_else(|| {
        panic!("[{}] Trigger node `{}` not found in UIScreen", case_id, trigger.node_id)
    });
    let action = node
        .actions()
        .iter()
        .find(|a| a.trigger().to_str().unwrap_or("") == trigger.event)
        .unwrap_or_else(|| {
            panic!(
                "[{}] Action trigger `{}` not found on node `{}`",
                case_id, trigger.event, trigger.node_id
            )
        });
    aether_web_ssr::extract_action_string(&action).unwrap_or_default()
}

/// `AETHER_UPDATE_BEHAVIOR_CORPUS=1 bazel run` mode: rewrites the checked-in corpus from
/// [`build_canonical_corpus`] and prints every case's lowered web handler.
fn update_corpus_in_workspace(canonical: &CorpusFile) {
    let workspace = std::env::var("BUILD_WORKSPACE_DIRECTORY")
        .expect("AETHER_UPDATE_BEHAVIOR_CORPUS needs `bazel run` (BUILD_WORKSPACE_DIRECTORY)");
    // `file!()` is this source's path from the workspace root, wherever the project sits.
    let corpus = Path::new(file!()).with_file_name("testdata/client_behavior_corpus.json");
    let path = format!("{workspace}/{}", corpus.display());
    let mut json = serde_json::to_string_pretty(canonical).unwrap();
    json.push('\n');
    std::fs::write(&path, json).unwrap_or_else(|e| panic!("writing {path}: {e}"));
    for case in &canonical.cases {
        if let Some(trigger) = &case.trigger {
            let screen = UIScreen::parse(&base64_decode(&case.screen_pb_base64)).unwrap();
            println!("[{}] {}", case.id, lowered_action_js(&screen, trigger, &case.id));
        }
    }
    println!("Wrote {} cases to {path}", canonical.cases.len());
}

/// Every `CommandType` value `layout.proto` declares, by name.
fn declared_command_types() -> BTreeMap<i32, String> {
    let start =
        LAYOUT_PROTO.find("\nenum CommandType {").expect("layout.proto declares CommandType");
    let body = &LAYOUT_PROTO[start..];
    let body = &body[..body.find("\n}").expect("CommandType closes")];
    body.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (name, rest) = line.split_once('=')?;
            let name = name.trim();
            if !name.starts_with("COMMAND_TYPE_") {
                return None;
            }
            let n = rest.trim().trim_end_matches(';').trim().parse::<i32>().ok()?;
            Some((n, name.to_string()))
        })
        .collect()
}

/// Records the type of `cmd` and of every command nested in it.
fn collect_command_types(
    cmd: layout_rust_proto::CommandView<'_>,
    out: &mut std::collections::BTreeSet<i32>,
) {
    out.insert(i32::from(cmd.r#type()));
    let mut lists: Vec<::protobuf::RepeatedView<'_, Command>> = Vec::new();
    if cmd.has_delayed_command_params() && cmd.delayed_command_params().has_command() {
        collect_command_types(cmd.delayed_command_params().command(), out);
    }
    if cmd.has_parallel_command_params() {
        let p = cmd.parallel_command_params();
        lists.extend([p.commands(), p.on_success(), p.on_error()]);
    }
    if cmd.has_batch_params() {
        lists.push(cmd.batch_params().commands());
    }
    if cmd.has_conditional_params() {
        let p = cmd.conditional_params();
        lists.extend([p.then_commands(), p.else_commands()]);
    }
    if cmd.has_set_timer_params() {
        lists.push(cmd.set_timer_params().commands());
    }
    if cmd.has_for_each_params() {
        lists.push(cmd.for_each_params().commands());
    }
    if cmd.has_let_params() {
        lists.push(cmd.let_params().commands());
    }
    if cmd.has_server_action_params() {
        let p = cmd.server_action_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    if cmd.has_fetch_resource_params() {
        let p = cmd.fetch_resource_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    if cmd.has_clipboard_params() {
        let p = cmd.clipboard_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    if cmd.has_camera_params() {
        let p = cmd.camera_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    if cmd.has_dialog_params() {
        let p = cmd.dialog_params();
        lists.extend([p.on_confirm(), p.on_cancel()]);
    }
    if cmd.has_auth_params() {
        let p = cmd.auth_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    if cmd.has_notifications_params() {
        let p = cmd.notifications_params();
        lists.extend([p.on_success(), p.on_error()]);
    }
    for list in lists {
        for c in list.iter() {
            collect_command_types(c, out);
        }
    }
}

fn collect_node_command_types(
    node: layout_rust_proto::UINodeView<'_>,
    out: &mut std::collections::BTreeSet<i32>,
) {
    for action in node.actions() {
        for c in action.commands() {
            collect_command_types(c, out);
        }
    }
    for child in node.children() {
        collect_node_command_types(child, out);
    }
}

/// The corpus exercises every `CommandType` `layout.proto` declares, so a new command type
/// cannot ship without a cross-platform case.
#[test]
fn test_corpus_covers_every_command_type() {
    let corpus: CorpusFile = serde_json::from_str(CORPUS_JSON).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for case in &corpus.cases {
        let screen = UIScreen::parse(&base64_decode(&case.screen_pb_base64)).unwrap();
        collect_node_command_types(screen.root(), &mut seen);
        for (_, list) in screen.command_table().iter() {
            for c in list.commands() {
                collect_command_types(c, &mut seen);
            }
        }
    }
    let declared = declared_command_types();
    assert!(declared.len() >= 32, "parsed only {} CommandType values", declared.len());
    let missing: Vec<&String> =
        declared.iter().filter(|(n, _)| !seen.contains(n)).map(|(_, name)| name).collect();
    assert!(missing.is_empty(), "client_behavior_corpus.json has no case for {missing:?}");
}

#[test]
fn test_client_behavior_corpus_and_web_ssr_conformance() {
    let canonical = build_canonical_corpus();
    if std::env::var_os("AETHER_UPDATE_BEHAVIOR_CORPUS").is_some() {
        update_corpus_in_workspace(&canonical);
        return;
    }
    let parsed: CorpusFile =
        serde_json::from_str(CORPUS_JSON).expect("client_behavior_corpus.json is valid JSON");

    if parsed != canonical {
        panic!(
            "conformance/testdata/client_behavior_corpus.json is out of sync with the canonical \
             definition. Regenerate it with `AETHER_UPDATE_BEHAVIOR_CORPUS=1 bazel run \
             //conformance:behavior_conformance_test`.\n\
             Expected JSON:\n{}",
            serde_json::to_string_pretty(&canonical).unwrap()
        );
    }

    let mut ids = std::collections::BTreeSet::new();
    for case in &parsed.cases {
        assert!(ids.insert(case.id.as_str()), "duplicate case id `{}`", case.id);
    }

    let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();

    for case in &parsed.cases {
        let pb_bytes = base64_decode(&case.screen_pb_base64);
        let screen = UIScreen::parse(&pb_bytes)
            .unwrap_or_else(|e| panic!("[{}] Failed to parse UIScreen proto: {:?}", case.id, e));
        assert_case_is_not_vacuous(case, &screen);
        assert!(
            case.expected_state_immediate.is_empty() || case.trigger.is_some(),
            "[{}] expected_state_immediate needs a trigger",
            case.id
        );

        // 1. Verify Web SSR HTML rendering (`transcode_protobuf_direct_single_pass`)
        let state_json = serde_json::to_string(&case.initial_state).unwrap();
        let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
            &pb_bytes,
            "/conformance",
            "/_aether/styles/aether.css",
            "conformance_hash",
            &state_json,
            true,
            &reg,
        )
        .unwrap_or_else(|e| panic!("[{}] Web SSR transcode failed: {}", case.id, e));

        for expected_sub in &case.expected_web_ssr_substrings {
            assert!(
                artifacts.shell_root_html.contains(expected_sub),
                "[{}] Web SSR HTML missing expected substring `{}`.\nActual HTML:\n{}",
                case.id,
                expected_sub,
                artifacts.shell_root_html
            );
        }

        // 2. Verify Web SSR Action/Command lowering (`extract_action_string`).
        if let Some(trigger) = &case.trigger {
            let lowered_js = lowered_action_js(&screen, trigger, &case.id);
            assert!(!lowered_js.is_empty(), "[{}] the web SSR dropped the handler", case.id);
            for sub in case.expected_web_action_js_substrings.iter().flatten() {
                assert!(
                    lowered_js.contains(sub),
                    "[{}] Web SSR lowered action JS missing expected substring `{}`.\nActual JS: `{}`",
                    case.id,
                    sub,
                    lowered_js
                );
            }
        }
    }
}
