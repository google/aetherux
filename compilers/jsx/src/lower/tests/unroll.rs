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

//! Compile-time unrolling of `.map(...)` over constant arrays: module,
//! imported and local constants, inline literals, and the `.filter(...)`,
//! `.slice(...)`, `.reverse()` and `.concat(...)` steps before them.
#![cfg(test)]

use super::*;

#[test]
fn test_static_array_map_unrolls_module_and_local_constants() {
    let tsx = r#"
            const AVATARS = [7, 6, 5, 4] as const;
            const ITEMS = [
                { id: 'a', label: 'One', enabled: true },
                { id: 'b', label: 'Two', enabled: false },
                { id: 'c', label: 'Three', enabled: true },
            ];
            function StatefulBadge({ label }: { label: string }) {
                const [active] = useState(false);
                return <Text>{label}:{active ? 'on' : 'off'}</Text>;
            }
            export default function Demo() {
                const [query] = useState('');
                const topAvatars = AVATARS.slice(0, 2);
                return (
                    <VStack id="root">
                        {topAvatars.map((idx, i) => (
                            <Image key={idx} src={`/avatar_${idx}.png`} alt={`Avatar ${i}`} />
                        ))}
                        {ITEMS.filter(it => it.enabled).map(({ id, label }) => (
                            <Text key={id} id={id}>{label}</Text>
                        ))}
                        {ITEMS.slice(0, 2).filter(it => it.id === query).map((it) => {
                            return <StatefulBadge key={it.id} label={it.label} />;
                        })}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("demo.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(
        sink.diagnostics().is_empty(),
        "Unrolled static array map should not emit diagnostics: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // 2 images + 2 enabled texts + 2 dynamically guarded StatefulBadge texts = 6 children
    assert_eq!(root.children().len(), 6);
    let img0 = root.children().get(0).unwrap();
    assert_eq!(img0.r#type(), layout_rust_proto::NodeType::Image);
    // Each row's template literals fold to the row's text at build time.
    assert_eq!(binding_atoms(&img0, "url"), ["str:/avatar_7.png"]);
    assert_eq!(binding_atoms(&img0, "alt"), ["str:Avatar 0"]);
    let img1 = root.children().get(1).unwrap();
    assert_eq!(binding_atoms(&img1, "url"), ["str:/avatar_6.png"]);
    assert_eq!(binding_atoms(&img1, "alt"), ["str:Avatar 1"]);

    let t0 = root.children().get(2).unwrap();
    assert_eq!(t0.id().to_str().unwrap(), "a");
    assert_eq!(t0.text_value().to_str().unwrap(), "One");
    let t1 = root.children().get(3).unwrap();
    assert_eq!(t1.id().to_str().unwrap(), "c");
    assert_eq!(t1.text_value().to_str().unwrap(), "Three");

    let b0 = root.children().get(4).unwrap();
    assert!(b0
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
    let b1 = root.children().get(5).unwrap();
    assert!(b1
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
}

#[test]
fn test_static_array_map_edge_cases_unroll_or_are_refused() {
    let compile = |tsx: &str| {
        let mut sink = DiagnosticSink::new();
        let pb = compile_tsx_with_sink(tsx, Path::new("demo.tsx"), &mut sink).ok();
        let codes: Vec<String> = sink.diagnostics().iter().map(|d| d.code.to_string()).collect();
        (pb, codes)
    };
    let texts = |pb: &[u8]| -> Vec<String> {
        let screen = UIScreen::parse(pb).expect("Protobuf parse failed");
        screen
            .root()
            .children()
            .iter()
            .map(|c| c.text_value().to_str().unwrap().to_owned())
            .collect()
    };

    // `.filter(Boolean)` keeps the truthy rows at compile time.
    let (pb, codes) = compile(
        r#"
        const ITEMS = ['a', '', 'c'];
        export default function D() {
            return (<VStack>{ITEMS.filter(Boolean).map(x => <Text key={x}>{x}</Text>)}</VStack>);
        }"#,
    );
    assert!(!codes.iter().any(|c| c == "AE1044" || c == "AE1058"), "{codes:?}");
    assert_eq!(texts(&pb.unwrap()), ["a", "c"]);

    // Nested maps over static sub-arrays unroll at both levels.
    let (pb, codes) = compile(
        r#"
        const ROWS = [{ id: 'r1', cells: ['a', 'b'] }, { id: 'r2', cells: ['c'] }];
        export default function D() {
            return (<VStack>{ROWS.map(r => <HStack key={r.id} id={r.id}>{r.cells.map(c => <Text key={c}>{c}</Text>)}</HStack>)}</VStack>);
        }"#,
    );
    assert!(!codes.iter().any(|c| c == "AE1058"), "{codes:?}");
    let screen = UIScreen::parse(&pb.unwrap()).unwrap();
    let rows = screen.root().children();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.get(0).unwrap().children().len(), 2);
    assert_eq!(rows.get(1).unwrap().children().len(), 1);

    // A runtime filter whose index the callback never reads still unrolls.
    let (pb, codes) = compile(
        r#"
        const ITEMS = ['a', 'b', 'c'];
        export default function D() {
            const [q] = useState('');
            return (<VStack>{ITEMS.filter(x => x !== q).map((x, _i) => <Text key={x}>{x}</Text>)}</VStack>);
        }"#,
    );
    assert!(!codes.iter().any(|c| c == "AE1058"), "{codes:?}");
    assert_eq!(texts(&pb.unwrap()).len(), 3);

    // ...but one that reads it is not unrolled: the position is only known at
    // runtime, so the list goes to the runtime repeater, which numbers the rows
    // that remain (no refusal, no build-time rows).
    let (pb, codes) = compile(
        r#"
        const ITEMS = ['a', 'b', 'c'];
        export default function D() {
            const [q] = useState('');
            return (<VStack>{ITEMS.filter(x => x !== q).map((x, i) => <Text key={x}>{i}:{x}</Text>)}</VStack>);
        }"#,
    );
    assert!(!codes.iter().any(|c| c == "AE1058"), "{codes:?}");
    assert_ne!(texts(&pb.unwrap()).len(), 3, "rows are not unrolled at build time");

    // A `concat` with a list only known at runtime does not unroll: the list is
    // computed for a repeater
    // (`web_fidelity::test_unrollable_constant_lists_with_inline_callbacks_render_computed`).
    // A constant list the compiler cannot unroll and no repeater can template
    // (a named callback) is refused instead of rendering an empty repeater.
    let (_, codes) = compile(
        r#"
        const ITEMS = ['a', 'b'];
        function Row(x: string) { return <Text>{x}</Text>; }
        export default function D() {
            return (<VStack>{ITEMS.map(Row)}</VStack>);
        }"#,
    );
    assert!(codes.iter().any(|c| c == "AE1058"), "{codes:?}");

    // `concat` with plain values appends them.
    let (pb, _) = compile(
        r#"
        const ITEMS = ['a'];
        export default function D() {
            return (<VStack>{ITEMS.concat('b', ['c']).map(x => <Text key={x}>{x}</Text>)}</VStack>);
        }"#,
    );
    assert_eq!(texts(&pb.unwrap()), ["a", "b", "c"]);

    // Conditional expression choosing between static 2D arrays unrolls both
    // branches with runtime conditional render guards.
    let (pb, codes) = compile(
        r#"
        export default function D() {
            const [mode] = useState('123');
            const basicRows = [['7', '8'], ['4', '5']];
            const fxRows = [['sin', 'cos']];
            const activeRows = mode === '123' ? basicRows : fxRows;
            return (
                <VStack>
                    {activeRows.map((row, rIdx) => (
                        <HStack key={rIdx}>
                            {row.map((cell, cIdx) => (
                                <Text key={cIdx}>{cell}</Text>
                            ))}
                        </HStack>
                    ))}
                </VStack>
            );
        }"#,
    );
    assert!(!codes.iter().any(|c| c == "AE1058"), "{codes:?}");
    let screen = UIScreen::parse(&pb.unwrap()).unwrap();
    let rows = screen.root().children();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.get(0).unwrap().children().len(), 2);
    assert_eq!(rows.get(1).unwrap().children().len(), 2);
    assert_eq!(rows.get(2).unwrap().children().len(), 2);
    assert!(rows
        .get(0)
        .unwrap()
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "conditional_render"));
    assert!(rows
        .get(2)
        .unwrap()
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "conditional_render"));
}

/// Rows whose items carry their own handlers (`action: () => ...`), chosen
/// by a condition over two local constants: CEL cannot express the closures,
/// so the alias must stay a build-time choice between static arrays (both
/// branches unrolled under guards) rather than be hoisted into derived
/// state, and `onClick={btn.action}` resolves to the row's own closure.
#[test]
fn test_conditional_alias_of_rows_with_handler_fields_unrolls_and_binds_handlers() {
    let tsx = r#"
        interface KeyDef { label: string; kind: 'digit' | 'op'; action: () => void; }
        export default function D() {
            const [mode, setMode] = useState<'123' | 'fx'>('123');
            const [inv, setInv] = useState(false);
            const [expr, setExpr] = useState('0');
            const basicRows: KeyDef[][] = [
                [
                    {label: '7', kind: 'digit', action: () => setExpr(expr + '7')},
                    {label: '+', kind: 'op', action: () => setExpr(expr + ' + ')},
                ],
                [{label: 'fx', kind: 'op', action: () => setMode('fx')}],
            ];
            const fxRows: KeyDef[][] = [
                [{label: 'Inv', kind: 'op', action: () => setInv(!inv)}],
            ];
            const rows = mode === '123' ? basicRows : fxRows;
            return (
                <VStack>
                    {rows.map((row, rIdx) => (
                        <HStack key={String(rIdx)}>
                            {row.map((btn) => {
                                let bg = '#232730';
                                if (btn.kind === 'op') {
                                    bg = '#282E3D';
                                }
                                return (
                                    <HStack key={btn.label} onClick={btn.action} style={{backgroundColor: bg}}>
                                        <Text>{btn.label}</Text>
                                    </HStack>
                                );
                            })}
                        </HStack>
                    ))}
                </VStack>
            );
        }"#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("demo.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.code.as_ref(), "AE1058" | "AE1076"))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let screen = UIScreen::parse(&pb).unwrap();
    let rows = screen.root().children();
    // Two basic rows and one fx row, each guarded by the mode.
    assert_eq!(rows.len(), 3);
    let buttons: Vec<_> =
        rows.iter().flat_map(|r| r.children().iter().collect::<Vec<_>>()).collect();
    assert_eq!(buttons.len(), 4);
    for button in &buttons {
        let click = button
            .actions()
            .iter()
            .find(|a| a.trigger().to_str().unwrap() == TRIGGER_CLICK)
            .unwrap_or_else(|| panic!("no click action on {:?}", button.id()));
        assert!(
            !click.commands().is_empty() || !click.script_payload().is_empty(),
            "empty click action on {:?}",
            button.id()
        );
    }
}

#[test]
fn test_filtered_slice_sort_block_filter_and_type_annotated_object_switch_helpers_unroll() {
    let tsx = r#"
        interface LogEntry {
            id: string;
            severity: 'ERROR' | 'WARN' | 'INFO';
            service: string;
            message: string;
            order: number;
        }
        const ALL_LOGS: LogEntry[] = [
            { id: '1', severity: 'ERROR', service: 'auth', message: 'Token expired', order: 2 },
            { id: '2', severity: 'WARN', service: 'api', message: 'Slow query', order: 1 },
            { id: '3', severity: 'INFO', service: 'auth', message: 'Login ok', order: 3 },
        ];
        function getSeverityColor(severity: LogEntry['severity']) {
            switch (severity) {
                case 'ERROR':
                    return { bg: '#3B1219', text: '#F87171', border: '#7F1D1D' };
                case 'WARN':
                    return { bg: '#3B2510', text: '#FBBF24', border: '#78350F' };
                case 'INFO':
                    return { bg: '#102A3B', text: '#38BDF8', border: '#0C4A6E' };
            }
        }
        export default function LogViewer() {
            const [selectedSeverity] = useState<'ALL' | LogEntry['severity']>('ALL');
            const [search] = useState('');
            const filtered = ALL_LOGS.filter((log) => {
                if (selectedSeverity !== 'ALL' && log.severity !== selectedSeverity) {
                    return false;
                }
                if (search !== '' && !log.message.toLowerCase().includes(search.toLowerCase())) {
                    return false;
                }
                return true;
            });
            const visible = [...filtered].sort((a, b) => a.order - b.order).slice(0, 10);
            return (
                <VStack id="root">
                    {visible.map((log) => {
                        const colors = getSeverityColor(log.severity);
                        return (
                            <HStack
                                key={log.id}
                                id={log.id}
                                style={{
                                    backgroundColor: colors.bg,
                                    borderColor: getSeverityColor(log.severity).border,
                                }}
                            >
                                <Text style={{ color: colors.text }}>{log.message}</Text>
                            </HStack>
                        );
                    })}
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("log_viewer.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(
        sink.diagnostics().is_empty(),
        "Expected zero diagnostics for filtered+sorted+sliced static unroll: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let rows = screen.root().children();
    assert_eq!(rows.len(), 3);
    // Sorted by `order` ascending: id '2' (order 1), id '1' (order 2), id '3' (order 3).
    assert_eq!(
        rows.get(0).unwrap().children().get(0).unwrap().text_value().to_str().unwrap(),
        "Slow query"
    );
    assert_eq!(
        rows.get(1).unwrap().children().get(0).unwrap().text_value().to_str().unwrap(),
        "Token expired"
    );
    assert_eq!(
        rows.get(2).unwrap().children().get(0).unwrap().text_value().to_str().unwrap(),
        "Login ok"
    );
    for row in rows {
        assert!(row
            .state_bindings()
            .iter()
            .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
    }
}

/// An index range built with `Array` -- `Array.from({ length: n }, (_, i) => ...)` and
/// `[...Array(n).keys()]`, with `n` a count the compiler folds (`list.length`, `Math.max`,
/// arithmetic) -- unrolls to one row per index, as `ForEach(0..<list.count)` lowers to.
#[test]
fn test_array_index_ranges_unroll_one_row_per_index() {
    for range in [
        "Array.from({ length: 3 }, (_, i) => i)",
        "Array.from({ length: MODES.length }, (_, i) => i)",
        "Array.from({ length: Math.max(0, (MODES.length) - (0)) }, (_, __i) => (0) + __i)",
        "[...Array(MODES.length).keys()]",
    ] {
        let tsx = format!(
            r#"
            const MODES = ['Seq Scan', 'B-Tree', 'Covering'];
            export default function Demo() {{
                return (
                    <VStack id="root">
                        {{{range}.map((i) => <Text key={{i}}>{{MODES[i]}}</Text>)}}
                    </VStack>
                );
            }}
        "#
        );
        let mut sink = DiagnosticSink::new();
        let pb = compile_tsx_with_sink(&tsx, Path::new("demo.tsx"), &mut sink)
            .unwrap_or_else(|_| panic!("{range}: {:?}", sink.diagnostics()));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let texts: Vec<String> = screen
            .root()
            .children()
            .iter()
            .map(|c| c.text_value().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(texts, ["Seq Scan", "B-Tree", "Covering"], "{range}");
    }
}

#[test]
fn test_static_array_map_unrolls_with_element_and_index_bindings() {
    let tsx = r#"
        const TABS = {
            all: 'All',
            active: 'Active',
        };
        export default function App() {
            const [selected, setSelected] = useState('all');
            return (
                <HStack id="tabs">
                    {Object.entries(TABS).map(([id, label], idx) => {
                        const isSelected = selected === id;
                        return (
                            <Button
                                key={id}
                                id={id}
                                onTap={() => setSelected(id)}
                            >
                                <Text id="lbl">{isSelected ? `*${label}` : label}</Text>
                            </Button>
                        );
                    })}
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("static_map.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // Unrolled at compile time into 2 Button children (not a NodeType::Each repeater)
    assert_eq!(root.children().len(), 2);
    let btn0 = root.children().get(0).unwrap();
    let btn1 = root.children().get(1).unwrap();
    assert_eq!(btn0.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(btn0.id().to_str().unwrap(), "all");
    assert_eq!(btn1.id().to_str().unwrap(), "active");
    let cmd0 = btn0.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(
        cmd0.set_state_params().value_expr().const_expr().string_value().to_str().unwrap(),
        "all"
    );
    let cmd1 = btn1.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(
        cmd1.set_state_params().value_expr().const_expr().string_value().to_str().unwrap(),
        "active"
    );
}
