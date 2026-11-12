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

//! Cross-client agent-tool conformance generator and Web SSR gate
//! (`STATE_SEMANTICS.md` §29, `testdata/agent_tools_corpus.json`).
//!
//! Every case is authored as TSX below, compiled through `aether_compiler`
//! into canonical `UIScreen` protobuf bytes, and transcoded through
//! `aether_web_ssr` (`ssr_html` + `ssr_page_js`). The resulting JSON corpus is
//! replayed identically across all five surfaces:
//!
//! 1. Shared Rust Core + Web SSR (`//conformance:agent_tools_conformance_test` and
//!    `//core:aether_core_test`)
//! 2. Web Runtime (`client/web/runtime/test/specs/webmcp_spec.ts`)
//! 3. Android Compose (`client/android/compose/test/AgentToolsTest.kt`)
//! 4. iOS / macOS SwiftUI (`client/ios/swiftui/test/AgentToolsTest.swift`)
//! 5. Flutter (`client/flutter/sdk/test/agent_tool_bridge_test.dart`)
//!
//! Regenerating the corpus after editing a case:
//!
//! ```sh
//! bazel test //conformance:agent_tools_conformance_test \
//!   --test_env=AETHER_UPDATE_AGENT_TOOLS_CORPUS=1
//! ```
//!
//! which writes `agent_tools_corpus.json` to `$TEST_UNDECLARED_OUTPUTS_DIR`.

use std::collections::BTreeMap;
use std::path::Path;

use aether_compiler::{
    compile_screen, CompileOptions, CompilerProfile, DiagnosticSeverity, DiagnosticSink,
    MemoryFileResolver, Source, Trust,
};
use aether_web_ssr::css::{AtomicStyleRegistry, CompilationMode};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use serde::{Deserialize, Serialize};

const CORPUS_JSON: &str = include_str!("testdata/agent_tools_corpus.json");

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64_CHARS[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 { B64_CHARS[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    let mut table = [255u8; 256];
    for (i, &c) in B64_CHARS.iter().enumerate() {
        table[c as usize] = i as u8;
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        let c0 = u32::from(table[chunk[0] as usize]);
        let c1 = u32::from(table[chunk[1] as usize]);
        let c2 = if chunk[2] == b'=' { 0 } else { u32::from(table[chunk[2] as usize]) };
        let c3 = if chunk[3] == b'=' { 0 } else { u32::from(table[chunk[3] as usize]) };
        let triple = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((triple & 0xFF) as u8);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct AgentToolsCorpusFile {
    cases: Vec<AgentToolCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct AgentToolCase {
    id: String,
    description: String,
    is_trusted: bool,
    initial_state: BTreeMap<String, String>,
    screen_pb_base64: String,
    ssr_html: String,
    ssr_page_js: String,
    ssr_state_json: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sub_screens: BTreeMap<String, AgentToolSubScreen>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    expected_ssr_substrings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    forbidden_ssr_substrings: Vec<String>,
    steps: Vec<AgentToolStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct AgentToolSubScreen {
    screen_pb_base64: String,
    ssr_html: String,
    ssr_page_js: String,
    ssr_state_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ExpectedCatalogTool {
    name: String,
    wire_name: String,
    description: String,
    available: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    consequential_hint: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    read_only_hint: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum AgentToolStep {
    AssertCatalog {
        all_wire_names: Vec<String>,
        available_wire_names: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        expected_tools: Vec<ExpectedCatalogTool>,
    },
    SetState {
        key: String,
        value: String,
        is_json: bool,
    },
    EditControl {
        viewport: String,
        form_id: String,
        node_id: String,
        state_key: String,
        implicit_state_key: String,
        value: String,
    },
    AssertState {
        expected: BTreeMap<String, String>,
    },
    InvokeOk {
        tool: String,
        args_json: String,
        expected_result: String,
    },
    InvokeErr {
        tool: String,
        args_json: String,
        expected_error_substring: String,
    },
    StartPendingInvoke {
        call_id: String,
        tool: String,
        args_json: String,
    },
    AssertPending {
        call_id: String,
    },
    SubmitForm {
        viewport: String,
        form_id: String,
    },
    AwaitCallOk {
        call_id: String,
        expected_result: String,
    },
    AwaitCallErr {
        call_id: String,
        expected_error_substring: String,
    },
    MountSubScreen {
        slot: String,
        sub_screen_id: String,
    },
    UnmountSubScreen {
        slot: String,
    },
    ReplaceRootScreen {
        sub_screen_id: String,
    },
}

struct CompiledArtifacts {
    screen: UIScreen,
    pb_base64: String,
    ssr_html: String,
    ssr_page_js: String,
    ssr_state_json: String,
    diagnostic_codes: Vec<String>,
}

fn compile_and_render(
    id: &str,
    tsx: &str,
    compile_trust: Trust,
    ssr_trusted: bool,
    initial_state: &BTreeMap<String, String>,
) -> CompiledArtifacts {
    let mut sink = DiagnosticSink::new();
    let resolver = MemoryFileResolver::new(std::collections::HashMap::new());
    let file_name = format!("{id}.tsx");
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: false,
        trust: compile_trust,
        resolve_dir: None,
        initial_state: None,
        component_libraries: &[],
    };
    let compiled = compile_screen(
        Source::Text { text: tsx, path: Path::new(&file_name) },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("[{id}] TSX compile failed:\n{}", e.describe(&sink)));

    for d in sink.diagnostics() {
        assert_ne!(
            d.severity,
            DiagnosticSeverity::Error,
            "[{id}] unexpected compiler error diagnostic: {d:?}"
        );
    }

    let reg = AtomicStyleRegistry::new(CompilationMode::Development).freeze();
    let mut merged_state = match compiled.initial_state {
        serde_json::Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    for (k, v) in initial_state {
        let parsed =
            serde_json::from_str(v).unwrap_or_else(|_| serde_json::Value::String(v.clone()));
        merged_state.insert(k.clone(), parsed);
    }
    let state_json = serde_json::Value::Object(merged_state).to_string();
    let ssr = aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
        &compiled.bytes,
        &format!("/conformance/{id}"),
        "/_aether/styles/aether.css",
        "conformance_hash",
        &state_json,
        true,
        &reg,
        ssr_trusted,
    )
    .unwrap_or_else(|e| panic!("[{id}] Web SSR transcode failed: {e}"));

    let ssr_state_json = ssr.dynamic_state.to_string();
    CompiledArtifacts {
        screen: compiled.screen,
        pb_base64: base64_encode(&compiled.bytes),
        ssr_html: ssr.shell_root_html,
        ssr_page_js: ssr.route_scripts.page_js,
        ssr_state_json,
        diagnostic_codes: sink.diagnostics().iter().map(|d| d.code.clone()).collect(),
    }
}

fn sub_screen(id: &str, tsx: &str, ssr_trusted: bool) -> AgentToolSubScreen {
    let art = compile_and_render(id, tsx, Trust::Trusted, ssr_trusted, &BTreeMap::new());
    AgentToolSubScreen {
        screen_pb_base64: art.pb_base64,
        ssr_html: art.ssr_html,
        ssr_page_js: art.ssr_page_js,
        ssr_state_json: art.ssr_state_json,
    }
}

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
}

fn build_canonical_corpus() -> AgentToolsCorpusFile {
    let mut cases = Vec::new();

    // -----------------------------------------------------------------------
    // Case 1: AE1098 >30-char wire aliases (tool, parameter, nested object
    // property), invoking by both wireName and author name, and React render
    // snapshot (`_ae_snap_*`) semantics in value-returning `execute`.
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function FlightSearch() {
                const [origin, setOrigin] = useState('LAX');
                const [calls, setCalls] = useState(0);
                const [summary, setSummary] = useState('');
                useTool('search_available_flights_across_partner_carriers', {
                    description: 'Search flights across partner carriers with passenger counts.',
                    readOnly: true,
                    parameters: {
                        departure_airport_iata_location_code: {
                            type: 'string',
                            description: 'Three-letter IATA origin airport code.',
                            required: true,
                            bind: origin,
                        },
                        passenger_itinerary_preferences: {
                            type: 'object',
                            description: 'Passenger count details.',
                            properties: {
                                adults_traveling_on_this_booking_today: {
                                    type: 'integer',
                                    description: 'Number of adult travelers.',
                                },
                            },
                        },
                    },
                    execute: (args) => {
                        setCalls(calls + 1);
                        setSummary(
                            origin + ':' +
                            args.departure_airport_iata_location_code + ':' +
                            args.passenger_itinerary_preferences.adults_traveling_on_this_booking_today
                        );
                        return (
                            calls + ':' +
                            args.departure_airport_iata_location_code + ':' +
                            args.passenger_itinerary_preferences.adults_traveling_on_this_booking_today
                        );
                    },
                });
                return <Text>{summary}</Text>;
            }
        "#;
        let art = compile_and_render(
            "wire_alias_and_nested_object",
            tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );
        assert!(
            art.diagnostic_codes.iter().any(|c| c == "AE1098"),
            "expected AE1098 budget diagnostic for >30-char identifiers, got {:?}",
            art.diagnostic_codes
        );
        let tool = art.screen.agent_tools().get(0).expect("tool emitted");
        let tool_wire = tool.wire_name().to_str().unwrap().to_string();
        assert_eq!(tool_wire.len(), 30);
        let origin_param = tool.parameters().get(0).expect("origin param");
        let origin_wire = origin_param.wire_name().to_str().unwrap().to_string();
        assert_eq!(origin_wire.len(), 30);
        let prefs_param = tool.parameters().get(1).expect("prefs param");
        let prefs_wire = prefs_param.wire_name().to_str().unwrap().to_string();
        assert_eq!(prefs_wire.len(), 30);
        let adults_prop = prefs_param.properties().get(0).expect("adults nested prop");
        let adults_wire = adults_prop.wire_name().to_str().unwrap().to_string();
        assert_eq!(adults_wire.len(), 30);

        let wire_call_args = serde_json::json!({
            (&origin_wire): "SFO",
            (&prefs_wire): {
                (&adults_wire): 2,
                "stray_nested": 99
            },
            "stray_top": true
        })
        .to_string();

        let author_call_args = serde_json::json!({
            "departure_airport_iata_location_code": "NRT",
            "passenger_itinerary_preferences": {
                "adults_traveling_on_this_booking_today": 3
            }
        })
        .to_string();

        cases.push(AgentToolCase {
            id: "wire_alias_and_nested_object".to_string(),
            description: "AE1098 >30-char wire aliases remap nested object properties, support both wireName and author-name invocation, and preserve React render-snapshot reads in value-returning execute.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens: BTreeMap::new(),
            expected_ssr_substrings: vec![
                "data-ae-tools".to_string(),
                tool_wire.clone(),
                adults_wire,
            ],
            forbidden_ssr_substrings: vec![],
            steps: vec![
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![tool_wire.clone()],
                    available_wire_names: vec![tool_wire.clone()],
                    expected_tools: vec![ExpectedCatalogTool {
                        name: "search_available_flights_across_partner_carriers".to_string(),
                        wire_name: tool_wire.clone(),
                        description: "Search flights across partner carriers with passenger counts.".to_string(),
                        available: true,
                        consequential_hint: false,
                        read_only_hint: true,
                    }],
                },
                AgentToolStep::InvokeOk {
                    tool: tool_wire,
                    args_json: wire_call_args,
                    expected_result: "0:SFO:2".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[
                        ("origin", "SFO"),
                        ("calls", "1"),
                        ("summary", "SFO:SFO:2"),
                    ]),
                },
                AgentToolStep::InvokeOk {
                    tool: "search_available_flights_across_partner_carriers".to_string(),
                    args_json: author_call_args,
                    expected_result: "1:NRT:3".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[
                        ("origin", "NRT"),
                        ("calls", "2"),
                        ("summary", "NRT:NRT:3"),
                    ]),
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 2: Result formatting (`null` -> "", structured JSON object, and
    // 1500 Unicode scalar code-point budget on astral '😀' emoji).
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function ResultBudget() {
                useTool('return_null', {
                    description: 'Return an empty null result.',
                    readOnly: true,
                    execute: () => null,
                });
                useTool('return_object', {
                    description: 'Return a structured JSON object.',
                    readOnly: true,
                    parameters: {
                        echo: { type: 'string', description: 'Echo value.', required: true },
                    },
                    execute: (args) => ({ echo: args.echo, ok: true }),
                });
                useTool('echo_payload', {
                    description: 'Return payload string verbatim.',
                    readOnly: true,
                    parameters: {
                        payload: { type: 'string', description: 'Payload string.', required: true },
                    },
                    execute: (args) => args.payload,
                });
                return <Text>Ready</Text>;
            }
        "#;
        let art = compile_and_render(
            "result_budget_truncation",
            tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );
        let emoji_1499 = "😀".repeat(1499);
        let emoji_1500 = "😀".repeat(1500);
        let emoji_1501 = "😀".repeat(1501);
        let truncated_1501 = format!("{}…", "😀".repeat(1499));

        cases.push(AgentToolCase {
            id: "result_budget_truncation".to_string(),
            description: "Null results format as empty string, structured objects format as JSON, and strings over 1500 Unicode scalar code points truncate to 1499 code points plus ellipsis without splitting astral UTF-16 surrogate pairs.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens: BTreeMap::new(),
            expected_ssr_substrings: vec!["data-ae-tools".to_string()],
            forbidden_ssr_substrings: vec![],
            steps: vec![
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![
                        "return_null".to_string(),
                        "return_object".to_string(),
                        "echo_payload".to_string(),
                    ],
                    available_wire_names: vec![
                        "return_null".to_string(),
                        "return_object".to_string(),
                        "echo_payload".to_string(),
                    ],
                    expected_tools: vec![],
                },
                AgentToolStep::InvokeOk {
                    tool: "return_null".to_string(),
                    args_json: "{}".to_string(),
                    expected_result: String::new(),
                },
                AgentToolStep::InvokeOk {
                    tool: "return_object".to_string(),
                    args_json: r#"{"echo":"hi"}"#.to_string(),
                    expected_result: r#"{"echo":"hi","ok":true}"#.to_string(),
                },
                AgentToolStep::InvokeOk {
                    tool: "echo_payload".to_string(),
                    args_json: serde_json::json!({ "payload": emoji_1499 }).to_string(),
                    expected_result: emoji_1499,
                },
                AgentToolStep::InvokeOk {
                    tool: "echo_payload".to_string(),
                    args_json: serde_json::json!({ "payload": emoji_1500 }).to_string(),
                    expected_result: emoji_1500,
                },
                AgentToolStep::InvokeOk {
                    tool: "echo_payload".to_string(),
                    args_json: serde_json::json!({ "payload": emoji_1501 }).to_string(),
                    expected_result: truncated_1501,
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 3: Reactive CEL `availability_guard` (`false` -> `true` -> `false`)
    // and refusal invariants with zero state side effects.
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function GuardedPromo() {
                const [loggedIn, setLoggedIn] = useState(false);
                const [appliedCode, setAppliedCode] = useState('');
                useTool('apply_promo', {
                    description: 'Apply a promo code when signed in.',
                    available: loggedIn,
                    parameters: {
                        code: {
                            type: 'string',
                            description: 'Promo code string.',
                            required: true,
                            bind: appliedCode,
                        },
                    },
                    execute: (args) => 'applied:' + args.code,
                });
                return <Text>{appliedCode}</Text>;
            }
        "#;
        let art = compile_and_render(
            "availability_guard_and_refusals",
            tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );

        cases.push(AgentToolCase {
            id: "availability_guard_and_refusals".to_string(),
            description: "Reactive availability_guard toggles tool availability dynamically, and refused calls (unavailable, unknown, non-object JSON, missing required parameter) perform zero state writes.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens: BTreeMap::new(),
            expected_ssr_substrings: vec!["data-ae-tools".to_string()],
            forbidden_ssr_substrings: vec!["toolname=".to_string()],
            steps: vec![
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["apply_promo".to_string()],
                    available_wire_names: vec![],
                    expected_tools: vec![ExpectedCatalogTool {
                        name: "apply_promo".to_string(),
                        wire_name: "apply_promo".to_string(),
                        description: "Apply a promo code when signed in.".to_string(),
                        available: false,
                        consequential_hint: false,
                        read_only_hint: false,
                    }],
                },
                AgentToolStep::InvokeErr {
                    tool: "apply_promo".to_string(),
                    args_json: r#"{"code":"SAVE10"}"#.to_string(),
                    expected_error_substring: "not available".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("appliedCode", "")]),
                },
                AgentToolStep::InvokeErr {
                    tool: "unknown_tool".to_string(),
                    args_json: "{}".to_string(),
                    expected_error_substring: "Unknown tool".to_string(),
                },
                AgentToolStep::SetState {
                    key: "loggedIn".to_string(),
                    value: "true".to_string(),
                    is_json: true,
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["apply_promo".to_string()],
                    available_wire_names: vec!["apply_promo".to_string()],
                    expected_tools: vec![ExpectedCatalogTool {
                        name: "apply_promo".to_string(),
                        wire_name: "apply_promo".to_string(),
                        description: "Apply a promo code when signed in.".to_string(),
                        available: true,
                        consequential_hint: false,
                        read_only_hint: false,
                    }],
                },
                AgentToolStep::InvokeErr {
                    tool: "apply_promo".to_string(),
                    args_json: "[1]".to_string(),
                    expected_error_substring: "JSON object".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("appliedCode", "")]),
                },
                AgentToolStep::InvokeErr {
                    tool: "apply_promo".to_string(),
                    args_json: "{}".to_string(),
                    expected_error_substring: "Missing required argument: code".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("appliedCode", "")]),
                },
                AgentToolStep::InvokeOk {
                    tool: "apply_promo".to_string(),
                    args_json: r#"{"code":"SAVE10"}"#.to_string(),
                    expected_result: "applied:SAVE10".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("appliedCode", "SAVE10")]),
                },
                AgentToolStep::SetState {
                    key: "loggedIn".to_string(),
                    value: "false".to_string(),
                    is_json: true,
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["apply_promo".to_string()],
                    available_wire_names: vec![],
                    expected_tools: vec![],
                },
                AgentToolStep::InvokeErr {
                    tool: "apply_promo".to_string(),
                    args_json: r#"{"code":"LATE"}"#.to_string(),
                    expected_error_substring: "not available".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("appliedCode", "SAVE10")]),
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 4: Form-linked `autoSubmit: true` with both state-bound and unbound
    // controls, declarative WebMCP `<form>` stamps, and `<label>` deduplication.
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function AutoBook() {
                const [origin, setOrigin] = useState('LAX');
                const [submittedRoute, setSubmittedRoute] = useState('');
                useTool('quick_book', {
                    description: 'Quickly book a flight route.',
                    form: 'auto_form',
                    autoSubmit: true,
                    parameters: {
                        seats: {
                            type: 'integer',
                            description: 'Seat count for the booking.',
                            required: true,
                        },
                    },
                    result: (args) => submittedRoute + ':' + args.seats,
                });
                return (
                    <form id="auto_form" onSubmit={() => setSubmittedRoute('booked:' + origin)}>
                        <input id="origin_in" name="origin" label="Origin airport code" value={origin} onChange={(e) => setOrigin(e.target.value)} required />
                        <input id="seats_in" name="seats" type="number" required />
                        <Button id="auto_submit_btn" type="submit">Book</Button>
                    </form>
                );
            }
        "#;
        let art = compile_and_render(
            "form_bound_and_unbound_autosubmit",
            tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );

        cases.push(AgentToolCase {
            id: "form_bound_and_unbound_autosubmit".to_string(),
            description: "Form-linked tool with autoSubmit stamps declarative WebMCP attributes (deduplicating toolparamdescription when <label> matches), fills bound and unbound controls, runs onSubmit immediately, and evaluates result.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens: BTreeMap::new(),
            expected_ssr_substrings: vec![
                r#"toolname="quick_book""#.to_string(),
                r#"tooldescription="Quickly book a flight route.""#.to_string(),
                "toolautosubmit".to_string(),
                r#"toolparamdescription="Seat count for the booking.""#.to_string(),
            ],
            forbidden_ssr_substrings: vec![
                r#"toolparamdescription="Origin airport code""#.to_string(),
            ],
            steps: vec![
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["quick_book".to_string()],
                    available_wire_names: vec!["quick_book".to_string()],
                    expected_tools: vec![],
                },
                AgentToolStep::InvokeOk {
                    tool: "quick_book".to_string(),
                    args_json: r#"{"origin":"SFO","seats":4}"#.to_string(),
                    expected_result: "booked:SFO:4".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[
                        ("origin", "SFO"),
                        ("submittedRoute", "booked:SFO"),
                    ]),
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 5: Form fill-and-wait lifecycle (`autoSubmit: false`), superseding
    // waiting calls, ignoring unrelated form submits, user editing both bound
    // string and unbound integer controls ("7" -> 7), and cancelling on root
    // screen replacement.
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function ManualCheckout() {
                const [note, setNote] = useState('');
                const [submittedCount, setSubmittedCount] = useState(0);
                useTool('prepare_order', {
                    description: 'Prepare an order for review before submitting.',
                    form: 'order_form',
                    parameters: {
                        amount: {
                            type: 'integer',
                            description: 'Order quantity.',
                            required: true,
                        },
                    },
                });
                return (
                    <form id="order_form" onSubmit={() => setSubmittedCount(submittedCount + 1)}>
                        <input id="note_in" name="note" label="Delivery note" value={note} onChange={(e) => setNote(e.target.value)} required />
                        <input id="amount_in" name="amount" type="number" required />
                        <Button id="order_submit_btn" type="submit">Place Order</Button>
                    </form>
                );
            }
        "#;
        let art = compile_and_render(
            "form_fill_and_wait_lifecycle",
            tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );
        let mut sub_screens = BTreeMap::new();
        sub_screens.insert(
            "replacement_root".to_string(),
            sub_screen(
                "replacement_root",
                r#"export default function Done() { return <Text>Complete</Text>; }"#,
                true,
            ),
        );

        cases.push(AgentToolCase {
            id: "form_fill_and_wait_lifecycle".to_string(),
            description: "Form-linked tool without autoSubmit waits for user submission, supersedes older calls, ignores non-matching forms, coerces user-edited unbound integer controls from string '7' to 7, and cancels pending waits when the screen changes.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens,
            expected_ssr_substrings: vec![r#"toolname="prepare_order""#.to_string()],
            forbidden_ssr_substrings: vec!["toolautosubmit".to_string()],
            steps: vec![
                AgentToolStep::StartPendingInvoke {
                    call_id: "c1".to_string(),
                    tool: "prepare_order".to_string(),
                    args_json: r#"{"note":"first","amount":2}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "c1".to_string() },
                AgentToolStep::AssertState {
                    expected: map(&[("note", "first"), ("submittedCount", "0")]),
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "c2".to_string(),
                    tool: "prepare_order".to_string(),
                    args_json: r#"{"note":"ring bell","amount":3}"#.to_string(),
                },
                AgentToolStep::AwaitCallErr {
                    call_id: "c1".to_string(),
                    expected_error_substring: "Superseded".to_string(),
                },
                AgentToolStep::AssertPending { call_id: "c2".to_string() },
                AgentToolStep::SubmitForm {
                    viewport: "root".to_string(),
                    form_id: "other_form".to_string(),
                },
                AgentToolStep::AssertPending { call_id: "c2".to_string() },
                AgentToolStep::EditControl {
                    viewport: "root".to_string(),
                    form_id: "order_form".to_string(),
                    node_id: "note_in".to_string(),
                    state_key: "note".to_string(),
                    implicit_state_key: String::new(),
                    value: "leave at door".to_string(),
                },
                AgentToolStep::EditControl {
                    viewport: "root".to_string(),
                    form_id: "order_form".to_string(),
                    node_id: "amount_in".to_string(),
                    state_key: String::new(),
                    implicit_state_key: "amount".to_string(),
                    value: "7".to_string(),
                },
                AgentToolStep::SubmitForm {
                    viewport: "root".to_string(),
                    form_id: "order_form".to_string(),
                },
                AgentToolStep::AwaitCallOk {
                    call_id: "c2".to_string(),
                    expected_result: r#"The user submitted the form with {"amount":7,"note":"leave at door"}."#.to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("note", "leave at door"), ("submittedCount", "1")]),
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "c3".to_string(),
                    tool: "prepare_order".to_string(),
                    args_json: r#"{"note":"late","amount":1}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "c3".to_string() },
                AgentToolStep::ReplaceRootScreen {
                    sub_screen_id: "replacement_root".to_string(),
                },
                AgentToolStep::AwaitCallErr {
                    call_id: "c3".to_string(),
                    expected_error_substring: "The screen changed".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![],
                    available_wire_names: vec![],
                    expected_tools: vec![],
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 6: Untrusted route consequential tool policy (`is_trusted: false`).
    // Compiled with `Trust::Trusted` to simulate a wire payload declaring
    // `consequential_hint: true` + `auto_submit: true` (and an execute-only
    // consequential tool) served on an untrusted route.
    // -----------------------------------------------------------------------
    {
        let tsx = r#"
            export default function UntrustedPay() {
                const [payee, setPayee] = useStorage('');
                const [memo, setMemo] = useStorage('');
                const [deleted, setDeleted] = useState('no');
                useTool('pay_invoice', {
                    description: 'Submit invoice payment after confirmation.',
                    form: 'pay_form',
                    autoSubmit: true,
                    consequential: true,
                });
                useTool('delete_account', {
                    description: 'Delete the account permanently.',
                    consequential: true,
                    execute: () => {
                        setDeleted('yes');
                    },
                });
                return (
                    <form id="pay_form">
                        <input id="payee_in" name="payee" label="Payee name" value={payee} onChange={(e) => setPayee(e.target.value)} required />
                        <input id="memo_in" name="memo" label="Payment memo" value={memo} onChange={(e) => setMemo(e.target.value)} />
                        <Button id="pay_submit_btn" type="submit">Pay</Button>
                    </form>
                );
            }
        "#;
        let seeded_host =
            map(&[("storage.payee", "HostPayee"), ("storage.memo", "HostSecretMemo")]);
        let art = compile_and_render(
            "untrusted_consequential_policy",
            tsx,
            Trust::Trusted,
            false,
            &BTreeMap::new(),
        );

        cases.push(AgentToolCase {
            id: "untrusted_consequential_policy".to_string(),
            description: "On an untrusted route, consequential execute-only tools are refused without touching state, consequential form tools omit toolautosubmit in SSR and force fill-and-wait at runtime, and storage.* writes stay isolated in sandbox.storage.* without leaking host storage.* values.".to_string(),
            is_trusted: false,
            initial_state: seeded_host,
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens: BTreeMap::new(),
            expected_ssr_substrings: vec![r#"toolname="pay_invoice""#.to_string()],
            forbidden_ssr_substrings: vec!["toolautosubmit".to_string()],
            steps: vec![
                AgentToolStep::InvokeErr {
                    tool: "delete_account".to_string(),
                    args_json: "{}".to_string(),
                    expected_error_substring: "This tool needs a trusted screen.".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[
                        ("deleted", "no"),
                        ("storage.payee", "HostPayee"),
                        ("storage.memo", "HostSecretMemo"),
                        ("sandbox.storage.payee", "__ABSENT__"),
                        ("sandbox.storage.memo", "__ABSENT__"),
                    ]),
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "pay1".to_string(),
                    tool: "pay_invoice".to_string(),
                    args_json: r#"{"payee":"Acme"}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "pay1".to_string() },
                AgentToolStep::AssertState {
                    expected: map(&[
                        ("storage.payee", "HostPayee"),
                        ("storage.memo", "HostSecretMemo"),
                        ("sandbox.storage.payee", "Acme"),
                        ("sandbox.storage.memo", "__ABSENT__"),
                    ]),
                },
                AgentToolStep::SubmitForm {
                    viewport: "root".to_string(),
                    form_id: "pay_form".to_string(),
                },
                AgentToolStep::AwaitCallOk {
                    call_id: "pay1".to_string(),
                    expected_result: r#"The user submitted the form with {"payee":"Acme"}."#.to_string(),
                },
            ],
        });
    }

    // -----------------------------------------------------------------------
    // Case 7: `<LazyView>` sub-screen tool merging, shared-store guard
    // reactivity when root has zero tools, duplicate wireName precedence (root
    // wins even when guarded off, then mount order), scoped form submission
    // when two sub-screens share `<form id="shared_form">`, and in-place
    // sub-screen reload cancellation.
    // -----------------------------------------------------------------------
    {
        let root_empty_tsx = r#"
            export default function ShellRoot() {
                return (
                    <div>
                        <LazyView id="lv_a" src="/sub_a" loading="eager" />
                        <LazyView id="lv_b" src="/sub_b" loading="eager" />
                    </div>
                );
            }
        "#;
        let art = compile_and_render(
            "lazy_view_subscreen_precedence",
            root_empty_tsx,
            Trust::Trusted,
            true,
            &BTreeMap::new(),
        );

        let mut sub_screens = BTreeMap::new();
        sub_screens.insert(
            "sub_guarded".to_string(),
            sub_screen(
                "sub_guarded",
                r#"
                    export default function SubGuarded() {
                        const [loggedIn, setLoggedIn] = useState(false);
                        const [origin, setOrigin] = useState('');
                        useTool('lazy_search', {
                            description: 'Guarded search in a lazy sub-screen.',
                            available: loggedIn,
                            parameters: {
                                origin: {
                                    type: 'string',
                                    description: 'Origin code.',
                                    required: true,
                                    bind: origin,
                                },
                            },
                            execute: (args) => 'lazy:' + args.origin,
                        });
                        return <Text>{origin}</Text>;
                    }
                "#,
                true,
            ),
        );
        sub_screens.insert(
            "root_with_guarded_dup".to_string(),
            sub_screen(
                "root_with_guarded_dup",
                r#"
                    export default function RootWithDup() {
                        const [loggedIn, setLoggedIn] = useState(false);
                        const [origin, setOrigin] = useState('');
                        useTool('search_flights', {
                            description: 'root_desc',
                            available: loggedIn,
                            parameters: {
                                origin: {
                                    type: 'string',
                                    description: 'Origin code.',
                                    required: true,
                                    bind: origin,
                                },
                            },
                            execute: (args) => 'root:' + args.origin,
                        });
                        return (
                            <div>
                                <LazyView id="lv_a" src="/sub_a" loading="eager" />
                                <LazyView id="lv_b" src="/sub_b" loading="eager" />
                            </div>
                        );
                    }
                "#,
                true,
            ),
        );
        sub_screens.insert(
            "sub_a".to_string(),
            sub_screen(
                "sub_a",
                r#"
                    export default function SubA() {
                        const [origin, setOrigin] = useState('');
                        useTool('search_flights', {
                            description: 'sub_a_desc',
                            parameters: {
                                origin: {
                                    type: 'string',
                                    description: 'Origin code.',
                                    required: true,
                                    bind: origin,
                                },
                            },
                            execute: (args) => 'sub_a_dup:' + args.origin,
                        });
                        useTool('shared_lazy', {
                            description: 'first_lazy',
                            form: 'shared_form',
                            result: 'sub_a:' + origin,
                        });
                        return (
                            <form id="shared_form">
                                <input id="shared_origin_a" name="origin" label="Origin" value={origin} onChange={(e) => setOrigin(e.target.value)} required />
                                <Button id="submit_a" type="submit">Go A</Button>
                            </form>
                        );
                    }
                "#,
                true,
            ),
        );
        sub_screens.insert(
            "sub_b".to_string(),
            sub_screen(
                "sub_b",
                r#"
                    export default function SubB() {
                        const [origin, setOrigin] = useState('');
                        useTool('shared_lazy', {
                            description: 'second_lazy',
                            form: 'shared_form',
                            result: 'sub_b:' + origin,
                        });
                        return (
                            <form id="shared_form">
                                <input id="shared_origin_b" name="origin" label="Origin" value={origin} onChange={(e) => setOrigin(e.target.value)} required />
                                <Button id="submit_b" type="submit">Go B</Button>
                            </form>
                        );
                    }
                "#,
                true,
            ),
        );
        sub_screens.insert(
            "sub_reloaded".to_string(),
            sub_screen(
                "sub_reloaded",
                r#"
                    export default function SubReloaded() {
                        const [origin, setOrigin] = useState('');
                        useTool('reloaded_lazy', {
                            description: 'reloaded_desc',
                            form: 'reloaded_form',
                            result: 'reloaded:' + origin,
                        });
                        return (
                            <form id="reloaded_form">
                                <input id="rel_origin" name="origin" label="Origin" value={origin} onChange={(e) => setOrigin(e.target.value)} required />
                                <Button id="submit_rel" type="submit">Go Rel</Button>
                            </form>
                        );
                    }
                "#,
                true,
            ),
        );

        cases.push(AgentToolCase {
            id: "lazy_view_subscreen_precedence".to_string(),
            description: "LazyView sub-screens merge tools in mount order with root winning on duplicate wireName even when guarded off, isolate same-id forms across sub-viewports, and cancel pending calls on unmount or in-place reload.".to_string(),
            is_trusted: true,
            initial_state: BTreeMap::new(),
            screen_pb_base64: art.pb_base64,
            ssr_html: art.ssr_html,
            ssr_page_js: art.ssr_page_js,
            ssr_state_json: art.ssr_state_json,
            sub_screens,
            expected_ssr_substrings: vec![],
            forbidden_ssr_substrings: vec!["data-ae-tools".to_string()],
            steps: vec![
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![],
                    available_wire_names: vec![],
                    expected_tools: vec![],
                },
                AgentToolStep::MountSubScreen {
                    slot: "lv_a".to_string(),
                    sub_screen_id: "sub_guarded".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["lazy_search".to_string()],
                    available_wire_names: vec![],
                    expected_tools: vec![],
                },
                AgentToolStep::SetState {
                    key: "loggedIn".to_string(),
                    value: "true".to_string(),
                    is_json: true,
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec!["lazy_search".to_string()],
                    available_wire_names: vec!["lazy_search".to_string()],
                    expected_tools: vec![],
                },
                AgentToolStep::InvokeOk {
                    tool: "lazy_search".to_string(),
                    args_json: r#"{"origin":"DEN"}"#.to_string(),
                    expected_result: "lazy:DEN".to_string(),
                },
                AgentToolStep::AssertState {
                    expected: map(&[("origin", "DEN")]),
                },
                AgentToolStep::UnmountSubScreen {
                    slot: "lv_a".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![],
                    available_wire_names: vec![],
                    expected_tools: vec![],
                },
                AgentToolStep::SetState {
                    key: "loggedIn".to_string(),
                    value: "false".to_string(),
                    is_json: true,
                },
                AgentToolStep::ReplaceRootScreen {
                    sub_screen_id: "root_with_guarded_dup".to_string(),
                },
                AgentToolStep::MountSubScreen {
                    slot: "lv_a".to_string(),
                    sub_screen_id: "sub_a".to_string(),
                },
                AgentToolStep::MountSubScreen {
                    slot: "lv_b".to_string(),
                    sub_screen_id: "sub_b".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![
                        "search_flights".to_string(),
                        "shared_lazy".to_string(),
                    ],
                    available_wire_names: vec!["shared_lazy".to_string()],
                    expected_tools: vec![
                        ExpectedCatalogTool {
                            name: "search_flights".to_string(),
                            wire_name: "search_flights".to_string(),
                            description: "root_desc".to_string(),
                            available: false,
                            consequential_hint: false,
                            read_only_hint: false,
                        },
                        ExpectedCatalogTool {
                            name: "shared_lazy".to_string(),
                            wire_name: "shared_lazy".to_string(),
                            description: "first_lazy".to_string(),
                            available: true,
                            consequential_hint: false,
                            read_only_hint: false,
                        },
                    ],
                },
                AgentToolStep::InvokeErr {
                    tool: "search_flights".to_string(),
                    args_json: r#"{"origin":"SFO"}"#.to_string(),
                    expected_error_substring: "not available".to_string(),
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "w_a".to_string(),
                    tool: "shared_lazy".to_string(),
                    args_json: r#"{"origin":"PDX"}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "w_a".to_string() },
                AgentToolStep::SubmitForm {
                    viewport: "lv_b".to_string(),
                    form_id: "shared_form".to_string(),
                },
                AgentToolStep::AssertPending { call_id: "w_a".to_string() },
                AgentToolStep::UnmountSubScreen {
                    slot: "lv_a".to_string(),
                },
                AgentToolStep::AwaitCallErr {
                    call_id: "w_a".to_string(),
                    expected_error_substring: "The screen changed".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![
                        "search_flights".to_string(),
                        "shared_lazy".to_string(),
                    ],
                    available_wire_names: vec!["shared_lazy".to_string()],
                    expected_tools: vec![
                        ExpectedCatalogTool {
                            name: "search_flights".to_string(),
                            wire_name: "search_flights".to_string(),
                            description: "root_desc".to_string(),
                            available: false,
                            consequential_hint: false,
                            read_only_hint: false,
                        },
                        ExpectedCatalogTool {
                            name: "shared_lazy".to_string(),
                            wire_name: "shared_lazy".to_string(),
                            description: "second_lazy".to_string(),
                            available: true,
                            consequential_hint: false,
                            read_only_hint: false,
                        },
                    ],
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "w_b".to_string(),
                    tool: "shared_lazy".to_string(),
                    args_json: r#"{"origin":"SEA"}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "w_b".to_string() },
                AgentToolStep::SubmitForm {
                    viewport: "lv_b".to_string(),
                    form_id: "shared_form".to_string(),
                },
                AgentToolStep::AwaitCallOk {
                    call_id: "w_b".to_string(),
                    expected_result: "sub_b:SEA".to_string(),
                },
                AgentToolStep::MountSubScreen {
                    slot: "lv_b".to_string(),
                    sub_screen_id: "sub_reloaded".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![
                        "search_flights".to_string(),
                        "reloaded_lazy".to_string(),
                    ],
                    available_wire_names: vec!["reloaded_lazy".to_string()],
                    expected_tools: vec![],
                },
                AgentToolStep::StartPendingInvoke {
                    call_id: "w_rel".to_string(),
                    tool: "reloaded_lazy".to_string(),
                    args_json: r#"{"origin":"BOS"}"#.to_string(),
                },
                AgentToolStep::AssertPending { call_id: "w_rel".to_string() },
                AgentToolStep::MountSubScreen {
                    slot: "lv_b".to_string(),
                    sub_screen_id: "sub_b".to_string(),
                },
                AgentToolStep::AwaitCallErr {
                    call_id: "w_rel".to_string(),
                    expected_error_substring: "The screen changed".to_string(),
                },
                AgentToolStep::AssertCatalog {
                    all_wire_names: vec![
                        "search_flights".to_string(),
                        "shared_lazy".to_string(),
                    ],
                    available_wire_names: vec!["shared_lazy".to_string()],
                    expected_tools: vec![],
                },
            ],
        });
    }

    AgentToolsCorpusFile { cases }
}

#[test]
fn agent_tools_corpus_matches_jsx_and_web_ssr_invariants() {
    let canonical = build_canonical_corpus();
    let rendered_json = format!(
        "{}\n",
        serde_json::to_string_pretty(&canonical).expect("canonical corpus serializes")
    );

    if std::env::var_os("AETHER_UPDATE_AGENT_TOOLS_CORPUS").is_some() {
        if let Some(dir) = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR") {
            let out_path = Path::new(&dir).join("agent_tools_corpus.json");
            std::fs::write(&out_path, &rendered_json)
                .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
        }
        if let Some(out_file) = std::env::var_os("AETHER_AGENT_TOOLS_CORPUS_OUT") {
            let out_path = Path::new(&out_file);
            std::fs::write(out_path, &rendered_json)
                .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
        }
        return;
    }

    let checked_in: AgentToolsCorpusFile =
        serde_json::from_str(CORPUS_JSON).expect("agent_tools_corpus.json is valid JSON");
    assert_eq!(
        checked_in, canonical,
        "conformance/testdata/agent_tools_corpus.json is out of sync; regenerate with \
         AETHER_UPDATE_AGENT_TOOLS_CORPUS=1"
    );

    let mut seen_ids = std::collections::BTreeSet::new();
    for case in &checked_in.cases {
        assert!(seen_ids.insert(case.id.as_str()), "duplicate case id `{}`", case.id);
        let pb = base64_decode(&case.screen_pb_base64);
        let _screen = UIScreen::parse(&pb)
            .unwrap_or_else(|e| panic!("[{}] invalid UIScreen protobuf: {e:?}", case.id));
        for sub in &case.expected_ssr_substrings {
            assert!(
                case.ssr_html.contains(sub),
                "[{}] SSR HTML missing expected substring `{sub}`.\nHTML:\n{}",
                case.id,
                case.ssr_html
            );
        }
        for bad in &case.forbidden_ssr_substrings {
            assert!(
                !case.ssr_html.contains(bad),
                "[{}] SSR HTML unexpectedly contained `{bad}`.\nHTML:\n{}",
                case.id,
                case.ssr_html
            );
        }
        for (sub_id, sub_screen) in &case.sub_screens {
            let sub_pb = base64_decode(&sub_screen.screen_pb_base64);
            UIScreen::parse(&sub_pb).unwrap_or_else(|e| {
                panic!("[{}:{sub_id}] invalid sub-screen UIScreen protobuf: {e:?}", case.id)
            });
        }
    }
}
