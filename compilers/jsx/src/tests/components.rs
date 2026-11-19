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

//! Components across files: an imported component inlined with its props bound, destructured props,
//! cross-file stylesheets and aliases, native views and custom nodes, `AE1047` for an unimported
//! tag.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn imported_component_is_inlined_with_its_props_bound() {
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/app/main.tsx"),
        r#"
            import Header from './Header';
            export default function MainApp() {
                return (
                    <Box id="main">
                        <Header title="My Header Title" />
                    </Box>
                );
            }
            "#
        .to_string(),
    );
    files.insert(
        PathBuf::from("/app/Header.tsx"),
        r#"
            export default function Header(props: { title: string }) {
                return (
                    <Box id="hdr">
                        <Text id="hdr_title">{props.title}</Text>
                    </Box>
                );
            }
            "#
        .to_string(),
    );

    let resolver = MemoryFileResolver::new(files);
    let pb_bytes = lower::compile_tsx_file_to_protobuf_with_resolve_dir(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
    )
    .expect("Compilation of TSX with subcomponent failed");

    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    assert_eq!(screen.root().id(), "main");
    assert_eq!(screen.root().children().len(), 1);
    let hdr_node = screen.root().children().get(0).unwrap();
    assert_eq!(hdr_node.id(), "hdr");
    let text_node = hdr_node.children().get(0).unwrap();
    assert_eq!(text_node.id(), "hdr_title");
    assert_eq!(text_node.text_value(), "My Header Title");
}

#[test]
fn test_destructured_component_props_rename_and_nest() {
    // Two idiomatic prop patterns that used to bind nothing usable.
    //
    // `{ title: heading }` bound the value under `title`, the key, rather
    // than under `heading`, the name the author actually wrote -- so
    // `{heading}` resolved to nothing and the compiler said nothing.
    //
    // `{ user: { name } }` was dropped outright, because the old walk
    // never looked past the first level of the pattern.
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/app/main.tsx"),
        r#"
            import Card from './Card';
            export default function MainApp() {
                return (
                    <Box id="main">
                        <Card title="Welcome" user={{ name: 'Ada' }} />
                    </Box>
                );
            }
            "#
        .to_string(),
    );
    files.insert(
        PathBuf::from("/app/Card.tsx"),
        r#"
            export default function Card({ title: heading, user: { name } }) {
                return (
                    <Box id="card">
                        <Text id="card_heading">{heading}</Text>
                        <Text id="card_name">{name}</Text>
                    </Box>
                );
            }
            "#
        .to_string(),
    );

    let resolver = MemoryFileResolver::new(files);
    let pb_bytes = lower::compile_tsx_file_to_protobuf_with_resolve_dir(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
    )
    .expect("Compilation of TSX with destructured props failed");

    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let card = screen.root().children().get(0).unwrap();
    let heading = card.children().get(0).unwrap();
    assert_eq!(heading.id(), "card_heading");
    assert_eq!(heading.text_value(), "Welcome");
    let name = card.children().get(1).unwrap();
    assert_eq!(name.id(), "card_name");
    assert_eq!(name.text_value(), "Ada");
}

#[test]
fn test_cross_file_stylesheet_imports_and_aliases() {
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/app/styles.ts"),
        r#"
            import { StyleSheet } from 'react-native';
            export const cardStyles = StyleSheet.create({
                container: {
                    width: 320,
                    height: 240,
                    padding: 16,
                },
                header: {
                    fontSize: 18,
                }
            });
            "#
        .to_string(),
    );

    files.insert(
        PathBuf::from("/app/theme.ts"),
        r#"
            export default stylex.create({
                accent: {
                    width: 100,
                    height: 50,
                }
            });
            "#
        .to_string(),
    );

    files.insert(
        PathBuf::from("/app/main.tsx"),
        r#"
            import { cardStyles as myCard } from './styles';
            import myTheme from './theme';

            export default function MainApp() {
                return (
                    <Box id="root">
                        <Box id="card" style={myCard.container}>
                            <Box id="badge" style={myTheme.accent}>
                                <Text id="label">Hello</Text>
                            </Box>
                        </Box>
                    </Box>
                );
            }
            "#
        .to_string(),
    );

    let resolver = MemoryFileResolver::new(files);
    let pb_bytes = lower::compile_tsx_file_to_protobuf_with_resolve_dir(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
    )
    .expect("Compilation of TSX with cross-file stylesheet imports failed");

    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.id(), "root");
    let card = root.children().get(0).unwrap();
    assert_eq!(card.id(), "card");
    assert_eq!(card.layout_style().width().dp(), 320.0);
    assert_eq!(card.layout_style().height().dp(), 240.0);
    assert_eq!(card.layout_style().padding().top().dp(), 16.0);

    let badge = card.children().get(0).unwrap();
    assert_eq!(badge.id(), "badge");
    assert_eq!(badge.layout_style().width().dp(), 100.0);
    assert_eq!(badge.layout_style().height().dp(), 50.0);
}

#[test]
fn unimported_camera_tag_is_ae1047() {
    let tsx = r#"
            export default function App() {
                return (
                    <Box id="root">
                        <Camera id="cam" />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        std::path::Path::new("app.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        true,
    );
    let has_ae1047 =
        sink.diagnostics.iter().any(|d| d.code == "AE1047" && d.message.contains("<Camera>"));
    assert!(
        has_ae1047,
        "Expected AE1047 error for unimported legacy <Camera> alias, got: {:?}",
        sink.diagnostics
    );
}

#[test]
fn unimported_component_is_ae1047() {
    let tsx = r#"
            export default function App() {
                return (
                    <Box id="root">
                        <UnknownWidget id="w1" />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        std::path::Path::new("app.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        true,
    );
    let has_ae1047 = sink
        .diagnostics
        .iter()
        .any(|d| d.code == "AE1047" && d.message.contains("<UnknownWidget>"));
    assert!(
        has_ae1047,
        "Expected AE1047 error for unimported <UnknownWidget>, got: {:?}",
        sink.diagnostics
    );
}

#[test]
fn imported_native_view_lowers_to_a_native_view_node() {
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            import { NativeMapView } from "@aether/maps";

            export default function App() {
                return (
                    <Box id="root">
                        <NativeMapView id="map" zoom={12} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("NativeMapView compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let map = screen.root().children().get(0).unwrap();
    assert_eq!(map.r#type(), NodeType::NativeView);
    assert_eq!(map.custom_type().to_str().unwrap(), "NativeMapView");
    assert_eq!(map.id().to_str().unwrap(), "map");

    // Importing a native view from `"aetherux"` or `"aether"` must fail: no
    // native view is exported by the core framework module.
    let bogus_aetherux = r#"
            import { NativeMapView } from "aetherux";

            export default function App() {
                return <Box id="root"><NativeMapView id="map" /></Box>;
            }
        "#;
    let err = compile_str(bogus_aetherux).expect_err("aetherux native view import must fail");
    assert!(err.contains("AE1047"), "Expected AE1047 for aetherux native view import, got: {err}");

    // A local native view folder resolves only when it exists on disk inside
    // `resolve_dir`; a missing local native view folder is an AE1062 error.
    let local_tsx = r#"
            import { CustomCard } from "../native_views/CustomCard";

            export default function App() {
                return (
                    <Box id="root">
                        <CustomCard id="card" title="Hello" />
                    </Box>
                );
            }
        "#;
    let mut files = HashMap::new();
    files.insert(PathBuf::from("/app/src/jsx/screen.tsx"), local_tsx.to_string());
    files.insert(
        PathBuf::from("/app/src/native_views/CustomCard/web.html"),
        "<div>${title}</div>".to_string(),
    );
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app/src")),
        ..CompileOptions::default()
    };
    let mut sink = DiagnosticSink::new();
    let local_pb = compile(
        Source::File { path: Path::new("/app/src/jsx/screen.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .expect("existing local native view should compile");
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let local_screen = UIScreen::parse(&local_pb).expect("Protobuf parse failed");
    let card = local_screen.root().children().get(0).unwrap();
    assert_eq!(card.r#type(), NodeType::NativeView);
    assert_eq!(card.custom_type().to_str().unwrap(), "CustomCard");

    let mut missing_files = HashMap::new();
    missing_files.insert(PathBuf::from("/app/src/jsx/screen.tsx"), local_tsx.to_string());
    let missing_resolver = MemoryFileResolver::new(missing_files);
    let mut missing_sink = DiagnosticSink::new();
    assert!(compile(
        Source::File { path: Path::new("/app/src/jsx/screen.tsx") },
        &missing_resolver,
        &opts,
        &mut missing_sink,
    )
    .is_err());
    assert!(
        missing_sink
            .diagnostics()
            .iter()
            .any(|d| d.code == "AE1062" && d.severity == aether_web_ssr::DiagnosticSeverity::Error),
        "{:?}",
        missing_sink.diagnostics()
    );
}

#[test]
fn imported_custom_component_is_an_error_under_parity_and_recovers_under_permissive() {
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            import CustomBadge from "./custom_types/CustomBadge";

            export default function App() {
                return (
                    <Box id="root">
                        <CustomBadge id="badge1" label="New" />
                    </Box>
                );
            }
        "#;
    let err = compile_str(tsx).expect_err("missing ./custom_types/CustomBadge must fail parity");
    assert!(err.contains("AE1062"), "{err}");

    let resolver = MemoryFileResolver::new(HashMap::new());
    let opts = CompileOptions {
        profile: CompilerProfile::Permissive,
        scripting: true,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let mut sink = DiagnosticSink::new();
    let pb_bytes = compile(
        Source::Text { text: tsx, path: Path::new("in_memory.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .expect("Permissive compilation recovers with AE1062 recorded");
    assert!(
        sink.diagnostics()
            .iter()
            .any(|d| d.code == "AE1062" && d.severity == aether_web_ssr::DiagnosticSeverity::Error),
        "{:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let badge = screen.root().children().get(0).unwrap();
    assert_eq!(badge.r#type(), NodeType::Custom);
    assert_eq!(badge.custom_type().to_str().unwrap(), "CustomBadge");
    assert_eq!(badge.id().to_str().unwrap(), "badge1");
}

#[test]
fn resolve_dir_derives_nested_screen_id_and_relative_links_without_src_segment() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/workspace/pages/dashboard/00_overview.tsx"),
        r#"
            export default function Overview() {
                return (
                    <Box id="root">
                        <Html id="lazy_view" src="01_details" />
                        <Button id="nav_btn" onClick={() => Aether.navigate("01_details")}>Go</Button>
                    </Box>
                );
            }
        "#
        .to_string(),
    );

    let resolver = MemoryFileResolver::new(files);
    let pb_bytes = lower::compile_tsx_file_to_protobuf_with_resolve_dir(
        "/workspace/pages/dashboard/00_overview.tsx",
        Some("/workspace/pages"),
        None,
        &resolver,
    )
    .expect("Compilation with custom resolve_dir failed");

    let screen = UIScreen::parse(&pb_bytes).expect("Failed to parse UIScreen");
    assert_eq!(screen.screen_id().to_str().unwrap(), "/dashboard/00_overview");
    let lazy_view = screen.root().children().get(0).unwrap();
    assert_eq!(lazy_view.url().to_str().unwrap(), "/dashboard/01_details");
    let nav_btn = screen.root().children().get(1).unwrap();
    let cmd = nav_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.navigate_params().screen_id().to_str().unwrap(), "/dashboard/01_details");
}

#[test]
fn nested_components_capture_lexical_scope_and_isolate_instance_state() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let tsx = r#"
        export default function App() {
            const [count, setCount] = useState(3);
            const prefix = "Item:";
            let suffix = "!";
            suffix = "?";

            const Chip = React.memo(({ label }: { label: string }) => {
                const [active, setActive] = useState(false);
                return (
                    <Button
                        id="chip_btn"
                        onClick={() => {
                            setActive(!active);
                            setCount(count + 1);
                        }}
                    >
                        <Text>{`${prefix} ${label} ${count}${suffix} ${active ? "ON" : "OFF"}`}</Text>
                    </Button>
                );
            });

            function Wrapper({ Item, title }: { Item: any; title: string }) {
                function GrandChild({ tag }: { tag: string }) {
                    return <Text id="grand">{`${prefix}${title}:${tag}:${count}`}</Text>;
                }
                return (
                    <Box id="wrap">
                        <Item label={title} />
                        <GrandChild tag="g" />
                    </Box>
                );
            }

            const UnusedNested = ({ orphan }: { orphan: string }) => {
                const localOnly = orphan.toUpperCase();
                return <Text>{localOnly}</Text>;
            };

            return (
                <VStack id="root">
                    <Chip label="A" />
                    <Wrapper Item={Chip} title="B" />
                </VStack>
            );
        }
    "#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Strict,
        scripting: false,
        ..crate::CompileOptions::default()
    };
    let resolver = MemoryFileResolver::new(HashMap::new());
    let pb_bytes = crate::compile(
        crate::Source::Text { text: tsx, path: std::path::Path::new("nested.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| {
        panic!("nested component compilation failed: {} / {:?}", e, sink.diagnostics())
    });
    assert!(sink.diagnostics().is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());

    let screen = UIScreen::parse(&pb_bytes).expect("parse UIScreen");
    // Root `count` + two independent per-instance `active` booleans (`active` and `active_1` or
    // scoped keys).
    assert!(
        screen.initial_state().len() >= 3,
        "expected root count + two independent Chip active states, got {:?}",
        screen.initial_state()
    );
    let html = ssr_artifacts(&pb_bytes, "/test").shell_root_html;
    let mut stripped = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(start) = rest.find("<!--") {
        stripped.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(end) => rest = &rest[start + 4 + end + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    stripped.push_str(rest);
    assert!(stripped.contains("Item: A 3? OFF"), "missing rendered Chip A in SSR HTML:\n{html}");
    assert!(stripped.contains("Item: B 3? OFF"), "missing rendered Chip B in SSR HTML:\n{html}");
    assert!(stripped.contains("Item:B:g:3"), "missing rendered GrandChild in SSR HTML:\n{html}");
}

#[test]
fn nested_component_inside_repeater_and_recursion_guard() {
    let tsx = r#"
        export default function App() {
            const [rows] = useState([{ id: "r1", title: "Alpha" }, { id: "r2", title: "Beta" }]);
            const [multiplier] = useState(2);
            function RowBadge({ text, pos }: { text: string; pos: number }) {
                return <Text id="rb">{`${pos * multiplier}:${text}`}</Text>;
            }
            return (
                <VStack id="root">
                    {rows.map((row, idx) => (
                        <Box key={row.id}>
                            <RowBadge text={row.title} pos={idx} />
                        </Box>
                    ))}
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("nested component in repeater should compile");
    let html = ssr_artifacts(&pb_bytes, "/test").shell_root_html;
    assert!(html.contains("0:Alpha") && html.contains("2:Beta"), "SSR HTML:\n{html}");

    // Direct recursion of a nested component must emit AE1057 instead of hanging.
    let rec_tsx = r#"
        export default function App() {
            function Loop({ n }: { n: number }) {
                return <Box><Loop n={n + 1} /></Box>;
            }
            return <Loop n={0} />;
        }
    "#;
    let mut rec_sink = aether_web_ssr::DiagnosticSink::new();
    let resolver = MemoryFileResolver::new(HashMap::new());
    let _ = crate::compile(
        crate::Source::Text { text: rec_tsx, path: std::path::Path::new("rec.tsx") },
        &resolver,
        &crate::CompileOptions::default(),
        &mut rec_sink,
    );
    assert!(
        rec_sink.diagnostics().iter().any(|d| d.code == "AE1057"),
        "expected AE1057 for recursive nested component, got {:?}",
        rec_sink.diagnostics()
    );
}

#[test]
fn child_position_render_helpers_and_text_nested_jsx_fast_path_guard() {
    let tsx = r#"
        function Price({ cents, currency = "$" }: { cents: number; currency?: string }) {
            return <strong id="price_tag">{`${currency}${cents / 100}`}</strong>;
        }

        export default function App() {
            const [cents] = useState(2500);
            const [urgent] = useState(true);
            const renderBadge = (label: string, hot = false) => (
                <span id="badge_span">{hot ? `[HOT] ${label}` : label}</span>
            );
            const chip = <em id="local_chip">Sale</em>;

            return (
                <VStack id="root">
                    <Box id="b_helper">{renderBadge("Deal", urgent)}</Box>
                    <Box id="b_comp">{Price({ cents })}</Box>
                    <Text id="t_comp">{Price({ cents, currency: "EUR " })}</Text>
                    <Text id="t_local_jsx">{chip}</Text>
                    <span id="s_cond_jsx">{urgent && <b>Urgent!</b>}</span>
                </VStack>
            );
        }
    "#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Strict,
        scripting: false,
        ..crate::CompileOptions::default()
    };
    let resolver = MemoryFileResolver::new(HashMap::new());
    let pb_bytes = crate::compile(
        crate::Source::Text { text: tsx, path: std::path::Path::new("helpers.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| {
        panic!("child-position render helpers failed: {} / {:?}", e, sink.diagnostics())
    });
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());

    let html = ssr_artifacts(&pb_bytes, "/test").shell_root_html;
    assert!(html.contains("[HOT] Deal"), "missing renderBadge output:\n{html}");
    assert!(html.contains("$25"), "missing Box Price({{ cents }}) output:\n{html}");
    assert!(html.contains("EUR 25"), "missing Text Price({{ cents }}) output:\n{html}");
    assert!(
        html.contains("Sale"),
        "Bug B: <Text>{{chip}}</Text> should render Sale, not 'true':\n{html}"
    );
    assert!(
        !html.contains(">true<"),
        "Bug B: <Text>{{chip}}</Text> must not coerce JSX to 'true':\n{html}"
    );
    assert!(html.contains("Urgent!"), "Bug B: <span>{{urgent && <b>Urgent!</b>}}</span>:\n{html}");
}

#[test]
fn static_jsx_lookup_maps_and_arrays_lower_to_guarded_branches_and_strip_from_script() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let tsx = r#"
        const TOP_VIEWS = {
            overview: <Text id="pane_overview">Overview Pane</Text>,
            metrics: <Text id="pane_metrics">Metrics Pane</Text>,
        };

        const LABELS = {
            overview: "Overview Title",
            metrics: "Metrics Title",
        };

        function keepScriptAlive(x: number) {
            return x + 1;
        }

        export default function App() {
            const [tab, setTab] = useState("metrics");
            const [step, setStep] = useState(1);
            const STEPS = [
                { panel: <Text id="step_0">Step Zero</Text> },
                { panel: <Text id="step_1">Step One</Text> },
            ];
            const NUM_MAP = {
                0: <Text id="num_0">Zero</Text>,
                1: <Text id="num_1">One</Text>,
            };

            return (
                <VStack id="root">
                    <Text id="val_lookup">{LABELS[tab]}</Text>
                    <Box id="dyn_map">{TOP_VIEWS[tab] ?? <Text id="pane_fallback">Fallback Pane</Text>}</Box>
                    <Box id="static_map">{TOP_VIEWS["overview"]}</Box>
                    <Box id="arr_proj">{STEPS[step].panel}</Box>
                    <Box id="num_obj">{NUM_MAP[step]}</Box>
                    <p id="p_lookup">{TOP_VIEWS[tab]}</p>
                    <Button id="btn" onClick={() => setTab(String(keepScriptAlive(step)))}>Next</Button>
                </VStack>
            );
        }
    "#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        ..crate::CompileOptions::default()
    };
    let resolver = MemoryFileResolver::new(HashMap::new());
    let pb_bytes = crate::compile(
        crate::Source::Text { text: tsx, path: std::path::Path::new("lookup.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| {
        panic!("static JSX lookup compilation failed: {} / {:?}", e, sink.diagnostics())
    });
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());

    let screen = UIScreen::parse(&pb_bytes).expect("parse UIScreen");
    let script_mod = screen.script_module().to_str().unwrap_or("");
    assert!(
        !script_mod.contains("TOP_VIEWS"),
        "top-level JSX lookup map TOP_VIEWS must be stripped from script_module:\n{script_mod}"
    );

    let html = ssr_artifacts(&pb_bytes, "/test").shell_root_html;
    assert!(html.contains("Metrics Title"), "value lookup LABELS[tab] failed:\n{html}");
    assert!(html.contains("Metrics Pane"), "dynamic JSX lookup TOP_VIEWS[tab] failed:\n{html}");
    assert!(
        html.contains("Overview Pane"),
        "static JSX lookup TOP_VIEWS['overview'] failed:\n{html}"
    );
    assert!(html.contains("Step One"), "array property lookup STEPS[step].panel failed:\n{html}");
    assert!(html.contains("One"), "numeric key object lookup NUM_MAP[step] failed:\n{html}");
}

#[test]
fn test_local_memo_alias_use_callback_component_and_conditional_lookup_fallback() {
    let tsx = r#"
        import React from 'react';
        import { VStack, Box, Text } from 'aether';

        export default function App() {
            const [tab] = useState("cond");
            const [isReady] = useState(false);
            const [prefix] = useState("P:");

            function BaseChip({ label }: { label: string }) {
                return <Text id="base_chip">{`${prefix}${label}`}</Text>;
            }
            const MemoBase = React.memo(BaseChip);
            const CallbackChip = useCallback(({ text }: { text: string }) => (
                <Text id="cb_chip">{`${prefix}${text}`}</Text>
            ), [prefix]);

            const VIEWS = {
                cond: isReady ? <Text id="ready_pane">Ready Pane</Text> : null,
                zero: 0,
            };

            return (
                <VStack id="root">
                    <MemoBase label="MemoOK" />
                    <CallbackChip text="CallbackOK" />
                    <Box id="cond_lookup">{VIEWS[tab] ?? <Text id="cond_fb">Cond Fallback</Text>}</Box>
                    <Box id="zero_lookup">{VIEWS["zero"] || <Text id="zero_fb">Zero Fallback</Text>}</Box>
                </VStack>
            );
        }
    "#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: false,
        ..crate::CompileOptions::default()
    };
    let resolver = MemoryFileResolver::new(HashMap::new());
    let pb_bytes = crate::compile(
        crate::Source::Text { text: tsx, path: std::path::Path::new("edge_cases.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("compilation failed: {} / {:?}", e, sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());

    let html = ssr_artifacts(&pb_bytes, "/test").shell_root_html;
    assert!(
        html.contains("MemoOK") && html.contains("id=\"base_chip\""),
        "local React.memo(BaseChip) failed:\n{html}"
    );
    assert!(
        html.contains("CallbackOK") && html.contains("id=\"cb_chip\""),
        "local useCallback JSX component failed:\n{html}"
    );
    assert!(
        html.contains("<span id=\"cond_fb\">Cond Fallback</span>")
            && html.contains("<span id=\"ready_pane\" style=\"display: none\">Ready Pane</span>"),
        "runtime-nullable lookup entry with isReady=false must render fallback visibly and hide ready_pane:\n{html}"
    );
    assert!(
        html.contains("<div id=\"zero_lookup\" class=\"ae-box\"><span id=\"zero_fb\">Zero Fallback</span></div>"),
        "falsy 0 entry with || fallback must render only fallback without 0:\n{html}"
    );
}
