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

//! `useTool`, `<McpApp>`, `export const mcpApp` and the reactive
//! `<LazyView lazyTargetUrl>` (`lower/agents.rs`).
#![cfg(test)]

use super::*;
use aether_web_ssr::DiagnosticSeverity;
use layout_rust_proto::{
    AgentToolExecutionScope, AgentToolParamType, McpAppDisplayMode, McpAppFormat, McpAppSlotRole,
};

/// Compiles `tsx` under `profile` and `trusted`; the screen (when the compile
/// produced one) and the codes of the findings, with their severities.
fn compile_agents(
    tsx: &str,
    profile: CompilerProfile,
    trusted: bool,
) -> (Option<UIScreen>, Vec<(String, DiagnosticSeverity)>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("agents.tsx"),
        &mut sink,
        profile,
        true,
        trusted,
    );
    let codes = sink.diagnostics().iter().map(|d| (d.code.clone(), d.severity)).collect();
    (bytes.ok().map(|b| UIScreen::parse(&b).expect("screen parses")), codes)
}

fn has(codes: &[(String, DiagnosticSeverity)], code: DiagnosticCode) -> bool {
    codes.iter().any(|(c, _)| c == code.as_str())
}

fn find_type<'v>(
    node: layout_rust_proto::UINodeView<'v>,
    ty: NodeType,
) -> Option<layout_rust_proto::UINodeView<'v>> {
    if node.r#type() == ty {
        return Some(node);
    }
    node.children().iter().find_map(|c| find_type(c, ty))
}

/// Every identifier a list of commands' `SetState` value expressions read.
fn set_state_reads(commands: &[layout_rust_proto::Command]) -> Vec<(String, String)> {
    commands
        .iter()
        .filter(|c| c.r#type() == layout_rust_proto::CommandType::SetState)
        .map(|c| {
            let p = c.set_state_params();
            let v = p.value_expr();
            let read = if v.has_ident_expr() {
                v.ident_expr().name().to_str().unwrap().to_string()
            } else {
                format!("{:?}", v)
            };
            (p.key().to_str().unwrap().to_string(), read)
        })
        .collect()
}

#[test]
fn standalone_tool_lowers_parameters_guard_and_handler() {
    let tsx = r#"
        export default function Cart() {
            const [items, setItems] = useState([]);
            const [coupon, setCoupon] = useState('');
            useTool('apply_coupon', {
                description: 'Apply a promotional discount code to the active cart',
                available: items.length > 0,
                readOnly: false,
                consequential: true,
                exposedTo: ['https://agent.example'],
                parameters: {
                    code: { type: 'string', description: 'Uppercase promo code', required: true, pattern: '^[A-Z0-9]+$' },
                    tier: { type: 'string', enum: ['gold', 'silver'] },
                },
                execute: (args) => { setCoupon(args.code); },
            });
            return <Text>{coupon}</Text>;
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    // `tier` has no description: the derived one is the only finding.
    assert!(
        codes.iter().all(|(c, _)| c == DiagnosticCode::AgentToolBudgetExceeded.as_str()),
        "{codes:?}"
    );
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    assert_eq!(screen.agent_tools().len(), 1);
    let tool = screen.agent_tools().get(0).unwrap();
    assert_eq!(tool.name(), "apply_coupon");
    assert!(tool.wire_name().is_empty());
    assert_eq!(tool.description(), "Apply a promotional discount code to the active cart");
    assert!(tool.has_availability_guard());
    assert!(tool.consequential_hint());
    assert!(!tool.read_only_hint());
    assert_eq!(tool.execution_scope(), AgentToolExecutionScope::ForegroundUi);
    assert_eq!(tool.exposed_to().get(0).unwrap(), "https://agent.example");
    assert_eq!(tool.parameters().len(), 2);
    let code = tool.parameters().get(0).unwrap();
    assert_eq!(code.name(), "code");
    assert_eq!(code.r#type(), AgentToolParamType::String);
    assert!(code.required());
    assert_eq!(code.pattern(), "^[A-Z0-9]+$");
    let tier = tool.parameters().get(1).unwrap();
    assert_eq!(tier.enum_values().len(), 2);
    assert_eq!(tier.description(), "Apply coupon tier");

    let action = tool.on_execute();
    assert_eq!(action.trigger(), "onExecute");
    let commands: Vec<_> = action.commands().iter().map(|c| c.to_owned()).collect();
    let reads = set_state_reads(&commands);
    assert_eq!(reads.len(), 1, "{commands:?}");
    assert_eq!(reads[0].1, "$event.args.code");
}

#[test]
fn form_linked_tool_harvests_named_controls_and_runs_on_submit() {
    let tsx = r#"
        export default function Search() {
            const [origin, setOrigin] = useState('SFO');
            const [cabin, setCabin] = useState('economy');
            const [pin, setPin] = useState('');
            const [submitted, setSubmitted] = useState(false);
            useTool('search_flights', {
                description: 'Search flights for the route and cabin',
                form: 'flightSearchForm',
                autoSubmit: true,
            });
            return (
                <form id="flightSearchForm" onSubmit={() => setSubmitted(true)}>
                    <input name="origin" label="Origin airport (IATA code)" value={origin} onChange={(e) => setOrigin(e.target.value)} required />
                    <select name="cabin" value={cabin} onChange={(e) => setCabin(e.target.value)}>
                        <option value="economy">Economy</option>
                        <option value="business">Business</option>
                    </select>
                    <input name="pin" type="password" value={pin} onChange={(e) => setPin(e.target.value)} />
                    <Button type="submit">Search</Button>
                </form>
            );
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let tool = screen.agent_tools().get(0).unwrap();
    assert_eq!(tool.source_form_node_id(), "flightSearchForm");
    assert!(tool.auto_submit());
    let names: Vec<String> =
        tool.parameters().iter().map(|p| p.name().to_str().unwrap().to_string()).collect();
    assert_eq!(names, vec!["origin", "cabin"], "password inputs are never harvested");
    let origin = tool.parameters().get(0).unwrap();
    assert_eq!(origin.description(), "Origin airport (IATA code)");
    assert!(origin.required());
    assert!(!origin.bound_state_key().is_empty());
    let cabin = tool.parameters().get(1).unwrap();
    let choices: Vec<String> =
        cabin.enum_values().iter().map(|v| v.to_str().unwrap().to_string()).collect();
    assert_eq!(choices, vec!["economy", "business"]);
    // The select has no label: its description is derived, with AE1098.
    assert!(has(&codes, DiagnosticCode::AgentToolBudgetExceeded), "{codes:?}");

    // Without `execute`, the tool runs the form's own onSubmit, unchanged:
    // clients write the arguments into the bound state before running it.
    let action = tool.on_execute();
    assert_eq!(action.trigger(), "onExecute");
    let commands: Vec<_> = action.commands().iter().map(|c| c.to_owned()).collect();
    let reads = set_state_reads(&commands);
    assert_eq!(reads.len(), 1, "{reads:?}");
    assert!(reads.iter().all(|(_, r)| !r.contains("$event.args")), "{reads:?}");
}

#[test]
fn over_budget_names_and_descriptions_fall_back_with_ae1098() {
    let long_name = "search_available_flights_for_the_selected_route";
    let long_desc = "word ".repeat(150);
    let tsx = format!(
        r#"
        export default function S() {{
            const [q, setQ] = useState('');
            useTool('{long_name}', {{
                description: '{long_desc}',
                execute: (args) => {{ setQ('x'); }},
            }});
            return <Text>{{q}}</Text>;
        }}
    "#
    );
    let (screen, codes) = compile_agents(&tsx, CompilerProfile::Parity, true);
    assert!(has(&codes, DiagnosticCode::AgentToolBudgetExceeded));
    assert!(codes.iter().all(|(_, s)| *s != DiagnosticSeverity::Error), "{codes:?}");
    let screen = screen.expect("parity ships the fallback");
    let tool = screen.agent_tools().get(0).unwrap();
    assert_eq!(tool.name(), long_name);
    assert_eq!(tool.wire_name().len(), 30);
    assert!(tool.description().to_str().unwrap().chars().count() <= 500);
    assert!(tool.description().to_str().unwrap().ends_with('\u{2026}'));

    let (strict, _) = compile_agents(&tsx, CompilerProfile::Strict, true);
    assert!(strict.is_none(), "strict refuses AE1098");
}

#[test]
fn untrusted_consequential_auto_submit_is_ae1099() {
    let tsx = r#"
        export default function Pay() {
            useTool('pay_now', {
                description: 'Pay the open invoice',
                form: 'payForm',
                autoSubmit: true,
                consequential: true,
            });
            return <form id="payForm"><input name="amount" label="Amount" /></form>;
        }
    "#;
    let (_, untrusted) = compile_agents(tsx, CompilerProfile::Parity, false);
    assert!(has(&untrusted, DiagnosticCode::UntrustedConsequentialAutoSubmit), "{untrusted:?}");
    let (_, trusted) = compile_agents(tsx, CompilerProfile::Parity, true);
    assert!(!has(&trusted, DiagnosticCode::UntrustedConsequentialAutoSubmit), "{trusted:?}");

    let exec_only = r#"
        export default function DeleteAccount() {
            useTool('delete_account', {
                description: 'Delete the account permanently',
                consequential: true,
                execute: () => {},
            });
            return <Text>Account</Text>;
        }
    "#;
    let (_, untrusted_exec) = compile_agents(exec_only, CompilerProfile::Parity, false);
    assert!(
        has(&untrusted_exec, DiagnosticCode::UntrustedConsequentialAutoSubmit),
        "{untrusted_exec:?}"
    );
    let (_, trusted_exec) = compile_agents(exec_only, CompilerProfile::Parity, true);
    assert!(
        !has(&trusted_exec, DiagnosticCode::UntrustedConsequentialAutoSubmit),
        "{trusted_exec:?}"
    );
}

#[test]
fn invalid_tool_declarations_are_ae1100() {
    for (why, body) in [
        ("duplicate", "useTool('t', { description: 'd', execute: () => {} }); useTool('t', { description: 'd', execute: () => {} });"),
        ("no form, no execute", "useTool('t', { description: 'd' });"),
        ("missing form", "useTool('t', { description: 'd', form: 'nope' });"),
        ("bad name", "useTool('has space', { description: 'd', execute: () => {} });"),
        ("unknown option", "useTool('t', { description: 'd', execute: () => {}, retries: 3 });"),
        ("dynamic name", "const n = Math.random() > 0.5 ? 'a' : 'b'; useTool(n, { description: 'd', execute: () => {} });"),
        ("bad type", "useTool('t', { description: 'd', execute: () => {}, parameters: { x: { type: 'date' } } });"),
    ] {
        let tsx = format!("export default function S() {{ {body} return <Text>x</Text>; }}");
        let (_, codes) = compile_agents(&tsx, CompilerProfile::Permissive, true);
        assert!(has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{why}: {codes:?}");
    }
}

#[test]
fn mcp_app_auto_lowers_to_host_box_with_html_and_aether_slots() {
    let tsx = r#"
        export default function Workspace() {
            const [args, setArgs] = useState({ flightId: 'UA123' });
            const [log, setLog] = useState('');
            return (
                <VStack>
                    <McpApp
                        id="seat_map"
                        uri="ui://flights/seat-map"
                        server="flights"
                        displayMode="pip"
                        input={args}
                        onToolCall={(e) => setLog(e.name)}
                        onMessage={(e) => setLog(e.role)}
                        style={{ height: 360 }}
                    />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let compiled = crate::compile_screen(
        crate::Source::Text { text: tsx, path: Path::new("agents.tsx") },
        &crate::MemoryFileResolver::new(std::collections::HashMap::new()),
        &crate::CompileOptions {
            profile: CompilerProfile::Parity,
            scripting: true,
            trust: crate::Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    )
    .expect("compile_screen succeeds");
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = &compiled.screen;
    let prepass_check = aether_web_ssr::ScreenPrepassMeta::from_screen_view(&screen.as_view());
    assert_eq!(compiled.prepass.node_count, prepass_check.node_count);
    assert_eq!(compiled.prepass.tree_depth, prepass_check.tree_depth);

    let host = screen.root().children().get(0).expect("host Box");
    assert_eq!(host.id(), "seat_map");
    assert_eq!(host.r#type(), NodeType::Box);
    assert!(host.sandbox().is_empty());
    assert_eq!(host.mcp_app_slot().embed_id(), "seat_map");
    assert_eq!(host.mcp_app_slot().role(), McpAppSlotRole::Host);
    assert!(host.actions().is_empty(), "handlers belong to the embed");
    assert_eq!(host.children().len(), 2);

    let html_child = host.children().get(0).expect("HTML_CONTENT child");
    assert_eq!(html_child.id(), "seat_map_html");
    assert_eq!(html_child.r#type(), NodeType::Html);
    assert_eq!(html_child.sandbox(), "allow-scripts");
    assert!(html_child.html_source().is_empty() && html_child.url().is_empty());
    assert_eq!(html_child.mcp_app_slot().embed_id(), "seat_map");
    assert_eq!(html_child.mcp_app_slot().role(), McpAppSlotRole::HtmlContent);
    assert_eq!(html_child.state_bindings().len(), 1);
    assert_eq!(
        html_child.state_bindings().get(0).unwrap().field(),
        layout_rust_proto::BindingField::ConditionalRender
    );

    let pb_child = host.children().get(1).expect("AETHER_CONTENT child");
    assert_eq!(pb_child.id(), "seat_map_pb");
    assert_eq!(pb_child.r#type(), NodeType::LazyView);
    assert!(pb_child.url().is_empty());
    assert_eq!(pb_child.mcp_app_slot().embed_id(), "seat_map");
    assert_eq!(pb_child.mcp_app_slot().role(), McpAppSlotRole::AetherContent);
    assert_eq!(pb_child.state_bindings().len(), 1);
    assert_eq!(
        pb_child.state_bindings().get(0).unwrap().field(),
        layout_rust_proto::BindingField::ConditionalRender
    );

    assert_eq!(screen.mcp_app_embeds().len(), 1);
    let embed = screen.mcp_app_embeds().get(0).unwrap();
    assert_eq!(embed.id(), "seat_map");
    assert_eq!(embed.resource_uri(), "ui://flights/seat-map");
    assert_eq!(embed.server(), "flights");
    assert_eq!(embed.display_mode(), McpAppDisplayMode::Pip);
    assert_eq!(embed.static_format(), McpAppFormat::Unspecified);
    assert_eq!(embed.accepted_formats().len(), 2);
    assert_eq!(embed.accepted_formats().get(0), Some(McpAppFormat::AetherPb));
    assert_eq!(embed.accepted_formats().get(1), Some(McpAppFormat::Html));
    assert!(embed.has_input_expr());
    let triggers: Vec<String> =
        embed.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert_eq!(triggers, vec!["onToolCall", "onMessage"]);
}

#[test]
fn mcp_app_aether_format_and_same_app_auto_promotion() {
    // 1. Explicit `format="aether"` lowers to 1x SOLE LazyView.
    let explicit_tsx = r#"
        export default function W() {
            return <McpApp id="seat_map" uri="ui://flights/seat-map" server="flights" format="aether" />;
        }
    "#;
    let (screen, codes) = compile_agents(explicit_tsx, CompilerProfile::Parity, true);
    assert!(!has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{codes:?}");
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let node = screen.root();
    assert_eq!(node.id(), "seat_map");
    assert_eq!(node.r#type(), NodeType::LazyView);
    assert!(node.sandbox().is_empty());
    assert!(node.url().is_empty());
    assert_eq!(node.mcp_app_slot().embed_id(), "seat_map");
    assert_eq!(node.mcp_app_slot().role(), McpAppSlotRole::Sole);
    let embed = screen.mcp_app_embeds().get(0).unwrap();
    assert_eq!(embed.static_format(), McpAppFormat::AetherPb);
    assert!(embed.accepted_formats().is_empty());

    // 2. Same-app producer screen URI auto-promotes `format="auto"` when `server` is omitted, but
    //    stays `HOST` when `server="external"` is explicitly provided.
    let producer_src = r#"
        export const mcpApp = { uri: 'ui://app/seat-map' } as const;
        export default function SeatMap() { return <Text>seats</Text>; }
    "#;
    let scanned = crate::scan_exported_mcp_app_uri(Path::new("seat_map.tsx"), producer_src);
    assert_eq!(scanned.as_deref(), Some("ui://app/seat-map"));

    let resolver = crate::MemoryFileResolver::new(std::collections::HashMap::new())
        .with_known_mcp_app_uris(scanned);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let promoted = crate::compile_screen(
        crate::Source::Text {
            text: r#"export default function C() { return <McpApp id="local_map" uri="ui://app/seat-map" />; }"#,
            path: Path::new("consumer.tsx"),
        },
        &resolver,
        &crate::CompileOptions {
            profile: CompilerProfile::Parity,
            scripting: true,
            trust: crate::Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    )
    .expect("compile_screen succeeds");
    assert_eq!(promoted.screen.root().r#type(), NodeType::LazyView);
    assert_eq!(promoted.screen.root().mcp_app_slot().role(), McpAppSlotRole::Sole);
    assert_eq!(
        promoted.screen.mcp_app_embeds().get(0).unwrap().static_format(),
        McpAppFormat::AetherPb
    );

    let external = crate::compile_screen(
        crate::Source::Text {
            text: r#"export default function C() { return <McpApp id="ext_map" uri="ui://app/seat-map" server="remote" />; }"#,
            path: Path::new("consumer_ext.tsx"),
        },
        &resolver,
        &crate::CompileOptions {
            profile: CompilerProfile::Parity,
            scripting: true,
            trust: crate::Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    )
    .expect("compile_screen succeeds");
    assert_eq!(external.screen.root().r#type(), NodeType::Box);
    assert_eq!(external.screen.root().mcp_app_slot().role(), McpAppSlotRole::Host);
}

#[test]
fn mcp_app_dynamic_uri_and_html_format() {
    let tsx = r#"
        export default function W() {
            const [uri, setUri] = useState('ui://a/b');
            return <McpApp id="dyn_html" uri={uri} format="html" />;
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    assert!(!has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{codes:?}");
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let node = screen.root();
    assert_eq!(node.r#type(), NodeType::Html);
    assert_eq!(node.sandbox(), "allow-scripts");
    assert_eq!(node.mcp_app_slot().role(), McpAppSlotRole::Sole);
    let embed = screen.mcp_app_embeds().get(0).unwrap();
    assert!(embed.has_resource_uri_expr());
    assert!(embed.resource_uri().is_empty());
    assert_eq!(embed.static_format(), McpAppFormat::Html);
    assert!(embed.accepted_formats().is_empty());
}

#[test]
fn invalid_mcp_apps_are_ae1100() {
    for (why, jsx) in [
        ("no uri", "<McpApp />"),
        ("not ui://", "<McpApp uri=\"https://example.com\" />"),
        ("bad format", "<McpApp uri=\"ui://a/b\" format=\"pdf\" />"),
        ("handler typo", "<McpApp uri=\"ui://a/b\" onToolcall={() => {}} />"),
        ("managed attr", "<McpApp uri=\"ui://a/b\" src=\"/x\" />"),
        ("children", "<McpApp uri=\"ui://a/b\"><Text>x</Text></McpApp>"),
        ("bad id", "<McpApp id=\"seat.map\" uri=\"ui://a/b\" />"),
    ] {
        let tsx = format!("export default function W() {{ return {jsx}; }}");
        let (_, codes) = compile_agents(&tsx, CompilerProfile::Permissive, true);
        assert!(has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{why}: {codes:?}");
    }
}

#[test]
fn mcp_app_export_fills_producer_metadata() {
    let tsx = r#"
        export const mcpApp = {
            uri: 'ui://flights/seat-map',
            prefersBorder: false,
            visibility: ['model', 'app'],
            permissions: ['clipboardWrite'],
            csp: { connectDomains: ['https://api.example'], frameDomains: ['https://maps.example'] },
            entrypoints: [{ type: 'aux_pane', title: 'Seat map', defaultArguments: { flightId: 'UA123' } }],
        };
        export default function SeatMap() { return <Text>seats</Text>; }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    assert!(codes.is_empty(), "{codes:?}");
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    assert!(screen.has_mcp_app_meta());
    let meta = screen.mcp_app_meta();
    assert_eq!(meta.resource_uri(), "ui://flights/seat-map");
    assert!(meta.has_prefers_border() && !meta.prefers_border());
    assert_eq!(meta.visibility().len(), 2);
    assert_eq!(meta.permissions().get(0).unwrap(), "clipboardWrite");
    assert_eq!(meta.csp_connect_domains().get(0).unwrap(), "https://api.example");
    assert_eq!(meta.csp_frame_domains().get(0).unwrap(), "https://maps.example");
    let ep = meta.entrypoints().get(0).unwrap();
    assert_eq!(ep.r#type(), "aux_pane");
    assert_eq!(ep.default_arguments().get("flightId").unwrap(), "UA123");

    let bad = "export const mcpApp = { uri: 'https://x', colour: 'red' }; export default function S() { return <Text>s</Text>; }";
    let (screen, codes) = compile_agents(bad, CompilerProfile::Permissive, true);
    assert!(has(&codes, DiagnosticCode::InvalidMcpDeclaration));
    assert!(!screen.unwrap().has_mcp_app_meta(), "no metadata without a valid uri");
}

#[test]
fn lazy_view_lazy_target_url_binds_reactively() {
    let tsx = r#"
        export default function Tabs() {
            const [tab, setTab] = useState('overview');
            return <LazyView lazyTargetUrl={`/flights/${tab}`} />;
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    assert!(codes.iter().all(|(_, s)| *s != DiagnosticSeverity::Error), "{codes:?}");
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let node = find_type(screen.root(), NodeType::LazyView).expect("a LazyView");
    let bound: Vec<String> = node
        .state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect();
    assert!(bound.iter().any(|k| k == "url"), "{bound:?}");
}

#[test]
fn lazy_view_loading_lowers_to_its_loading_strategy() {
    let tsx = r#"
        export default function Feed() {
            return (
                <VStack>
                    <LazyView id="eager" lazyTargetUrl="/a" loading="eager" />
                    <LazyView id="lazy" lazyTargetUrl="/b" loading="lazy" />
                    <LazyView id="default" lazyTargetUrl="/c" />
                </VStack>
            );
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    assert!(codes.iter().all(|(_, s)| *s != DiagnosticSeverity::Error), "{codes:?}");
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let mut strategies = Vec::new();
    let mut stack = vec![screen.root()];
    while let Some(n) = stack.pop() {
        if n.r#type() == NodeType::LazyView {
            strategies.push((n.id().to_str().unwrap().to_string(), n.loading_strategy()));
        }
        stack.extend(n.children().iter());
    }
    strategies.sort_by(|a, b| a.0.cmp(&b.0));
    use layout_rust_proto::LoadingStrategy;
    // Unset means lazy (STATE_SEMANTICS.md "Lazy view loading").
    assert_eq!(
        strategies,
        [
            ("default".to_string(), LoadingStrategy::Unspecified),
            ("eager".to_string(), LoadingStrategy::Eager),
            ("lazy".to_string(), LoadingStrategy::Lazy),
        ]
    );
}

#[test]
fn declared_form_parameters_gain_the_control_bindings() {
    let tsx = r#"
        export default function Search() {
            const [origin, setOrigin] = useState('SFO');
            useTool('search', {
                description: 'Search flights',
                form: 'f',
                parameters: { origin: { type: 'string', description: 'IATA code of the departure airport' } },
                execute: (args) => setOrigin(args.origin),
            });
            return (
                <form id="f">
                    <input name="origin" label="Origin" value={origin} onChange={(e) => setOrigin(e.target.value)} />
                </form>
            );
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Parity, true);
    let screen = screen.unwrap_or_else(|| panic!("no screen: {codes:?}"));
    let tool = screen.agent_tools().get(0).unwrap();
    assert_eq!(tool.parameters().len(), 1, "the control is not added twice");
    let origin = tool.parameters().get(0).unwrap();
    assert_eq!(origin.description(), "IATA code of the departure airport");
    assert!(!origin.bound_node_id().is_empty());
    assert!(!origin.bound_state_key().is_empty());
    assert_eq!(tool.on_execute().commands().len(), 1, "the author's execute is kept");
}

#[test]
fn wire_name_collisions_are_ae1100() {
    let long = "search_available_flights_for_the_selected_route";
    let wire = super::super::agents::wire_name(long).unwrap();
    let tsx = format!(
        "export default function S() {{ useTool('{long}', {{ description: 'a', execute: () => {{}} }}); \
         useTool('{wire}', {{ description: 'b', execute: () => {{}} }}); return <Text>x</Text>; }}"
    );
    let (_, codes) = compile_agents(&tsx, CompilerProfile::Permissive, true);
    assert!(has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{codes:?}");
}

#[test]
fn mcp_app_in_a_runtime_list_is_ae1100_and_still_sandboxed() {
    let tsx = r#"
        export default function W() {
            const [apps, setApps] = useState([]);
            return <VStack>{apps.map((a) => <McpApp key={a.id} uri={a.uri} />)}</VStack>;
        }
    "#;
    let (screen, codes) = compile_agents(tsx, CompilerProfile::Permissive, true);
    assert!(has(&codes, DiagnosticCode::InvalidMcpDeclaration), "{codes:?}");
    if let Some(screen) = screen {
        assert!(screen.mcp_app_embeds().is_empty());
        if let Some(node) = find_type(screen.root(), NodeType::Html) {
            assert_eq!(node.sandbox(), "allow-scripts");
        }
    }
}

#[test]
fn execute_returning_value_lowers_to_typed_commands_and_result_expr() {
    let tsx = r#"
        export default function Checkout() {
            const [coupon, setCoupon] = useState('');
            const [count, setCount] = useState(1);
            useTool('apply_coupon', {
                description: 'Apply coupon code',
                parameters: { code: { type: 'string', required: true } },
                execute: (args) => {
                    setCoupon(args.code);
                    setCount(count + 1);
                    return `Applied ${args.code} (was ${count})`;
                },
            });
            useTool('quote', {
                description: 'Quote coupon',
                parameters: { code: { type: 'string', required: true } },
                execute: (args) => ({ echoed: args.code }),
            });
            useTool('clear', {
                description: 'Return null explicitly',
                execute: () => null,
            });
            return <Text>{coupon}</Text>;
        }
    "#;
    for scripting in [false, true] {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
            tsx,
            Path::new("checkout.tsx"),
            &mut sink,
            CompilerProfile::Parity,
            scripting,
            true,
        )
        .unwrap_or_else(|()| panic!("scripting={scripting}: {:?}", sink.diagnostics()));
        assert!(
            sink.diagnostics().iter().all(|d| d.severity != DiagnosticSeverity::Error),
            "scripting={scripting}: {:?}",
            sink.diagnostics()
        );
        let screen = UIScreen::parse(&bytes).expect("screen parses");
        assert_eq!(screen.agent_tools().len(), 3);

        let apply = screen.agent_tools().get(0).unwrap();
        assert_eq!(apply.on_execute().commands().len(), 3, "snapshot + 2 SetState commands");
        assert!(apply.on_execute().script_payload().is_empty());
        assert!(apply.has_result_expr(), "block return lowered to result_expr");

        let quote = screen.agent_tools().get(1).unwrap();
        assert!(quote.on_execute().commands().is_empty());
        assert!(quote.has_result_expr(), "concise arrow lowered to result_expr");

        let clear = screen.agent_tools().get(2).unwrap();
        assert!(clear.on_execute().commands().is_empty());
        assert!(clear.has_result_expr(), "null return preserved as result_expr");
    }
}

#[test]
fn use_tool_result_option_and_mcp_app_on_tool_call_result_lower_in_no_script_mode() {
    let tsx = r#"
        export default function Host() {
            const [cabin, setCabin] = useState('economy');
            const [lastTool, setLastTool] = useState('');
            useTool('book_flight', {
                description: 'Book cabin',
                form: 'f',
                autoSubmit: true,
                result: `Booked ${cabin}`,
            });
            return (
                <VStack>
                    <form id="f" onSubmit={() => {}}>
                        <input name="cabin" label="Cabin" value={cabin} onChange={(e) => setCabin(e.target.value)} />
                    </form>
                    <McpApp
                        id="flights"
                        uri="ui://flights/map"
                        onToolCall={(e) => {
                            setLastTool(e.name);
                            return { handled: e.name };
                        }}
                    />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("host.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        false,
        true,
    )
    .unwrap_or_else(|()| panic!("{:?}", sink.diagnostics()));
    assert!(
        sink.diagnostics().iter().all(|d| d.severity != DiagnosticSeverity::Error),
        "{:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&bytes).expect("screen parses");
    let tool = screen.agent_tools().get(0).unwrap();
    assert!(tool.has_result_expr());

    let embed = screen.mcp_app_embeds().get(0).unwrap();
    assert_eq!(embed.actions().len(), 1);
    assert_eq!(embed.actions().get(0).unwrap().commands().len(), 1);
    assert!(embed.has_tool_call_result_expr());
}
