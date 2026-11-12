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

//! Binding expressions: what lowers to the expression language and what is `AE1058` -- template
//! literals, optional calls, TypeScript wrappers, `encodeURIComponent`, locale arguments.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_encode_uri_component_tsx() {
    let tsx = r#"
            export default function SearchPage() {
                return (
                    <Box id="container">
                        <Link id="searchLink" href={`/search?q=${encodeURIComponent(state.query)}&tag=${encodeURIComponent('/news/tech')}`}>
                            Search
                        </Link>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 1);

    let link_node = root.children().get(0).unwrap();
    let binding = link_node
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .expect("Missing url binding");
    let ast = binding.ast();
    assert!(ast.has_call_expr());

    // Evaluate with state
    let state = serde_json::json!({ "query": "hello world & more" });
    let evaluated = aether_web_ssr::evaluate_proto_expr_value(&ast, Some(&state));
    assert_eq!(
        evaluated,
        Some("/search?q=hello%20world%20%26%20more&tag=%2Fnews%2Ftech".to_string())
    );
}

#[test]
fn test_unsupported_binding_syntax_runs_as_script_and_is_an_ae1058_error_without_one() {
    use aether_web_ssr::DiagnosticSeverity;
    // Column-exact source: `count << 1` starts at line 3, column 19.
    let tsx = "export default function App() {\n    const [count, setCount] = useState(1);\n    return <Text>{count << 1}</Text>;\n}\n";

    // With a script module the binding runs as JavaScript: no finding, even
    // in a parity build, and the text reads the derived key.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("shift.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .expect("a binding CEL cannot express runs as script");
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let atoms = binding_atoms(&screen.root(), "value");
    assert!(atoms.len() == 1 && atoms[0].starts_with("id:__ae_derived_"), "{atoms:?}");
    assert!(screen.script_module().to_str().unwrap().contains("<<1"));

    // Without one (a lean build) nothing can stand in for it. Parity: the
    // error aborts the compile.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let parity = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("shift.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        false,
    );
    assert!(parity.is_err(), "an unsupported binding must fail a parity build");
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1058").collect();
    assert_eq!(errors.len(), 1, "exactly one AE1058: {:?}", sink.diagnostics());
    let d = errors[0];
    assert_eq!(d.severity, DiagnosticSeverity::Error);
    assert!(d.message.contains("the `<<` operator"), "names the syntax: {}", d.message);
    assert_eq!(
        (d.span.line, d.span.column, d.span.length),
        (3, 19, "count << 1".len()),
        "{:?}",
        d.span
    );
    assert!(!d.explanation.is_empty());
    assert!(d.doc_url.as_deref().unwrap_or("").ends_with("/state"), "{:?}", d.doc_url);

    // Permissive: the screen ships with the placeholder, and the error is
    // still reported -- never a silent `unknown`.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("shift.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    )
    .expect("permissive builds ship");
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1058"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(binding_atoms(&screen.root(), "value"), vec!["id:unknown".to_string()]);
}

#[test]
fn test_bindings_cel_cannot_express_run_as_script_instead_of_being_refused() {
    for (what, expr) in [
        ("loose equality", "n == '2'"),
        ("a comparator sort", "items.toSorted((a, b) => b - a).join(',')"),
        ("JSON.parse", "JSON.parse(s)"),
        ("radix toString", "n.toString(2)"),
        ("a regex split", "s.split(/,/).length"),
        ("a rest parameter", "items.map((...rest) => rest.length).join(',')"),
        ("a bitwise operator", "n | 1"),
    ] {
        let tsx = format!(
            "export default function App() {{\n    const [n] = useState(2);\n    const [s] = useState('a,b');\n    const [items] = useState([3, 1, 2]);\n    return <Text>{{{expr}}}</Text>;\n}}\n"
        );
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let pb = compile_tsx_with_sink_and_profile(
            &tsx,
            Path::new("fallback.tsx"),
            &mut sink,
            CompilerProfile::Parity,
        )
        .unwrap_or_else(|_| panic!("{what}: {:?}", sink.diagnostics()));
        assert!(sink.diagnostics().is_empty(), "{what}: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let atoms = binding_atoms(&screen.root(), "value");
        assert!(atoms.len() == 1 && atoms[0].starts_with("id:__ae_derived_"), "{what}: {atoms:?}");
    }
}

#[test]
fn test_exponent_operator_is_pow() {
    // `a ** b ** c` is right-associative: `pow(a, pow(b, c))`.
    let tsx = "export default function App() {\n    const [n, setN] = useState(2);\n    return <Text>{n ** 2 ** n}</Text>;\n}\n";
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("pow.tsx"), &mut sink).expect("compiles");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(
        binding_atoms(&screen.root(), "value"),
        vec!["fn:pow", "id:n", "fn:pow", "int:2", "id:n"]
    );
}

#[test]
fn test_locale_argument_is_not_the_date_format() {
    let tsx = r#"
            export default function App() {
                const [when, setWhen] = useState(0);
                return (
                    <VStack>
                        <Text>{when.toLocaleDateString("en-US")}</Text>
                        <Text>{when.toLocaleDateString(undefined, { month: "short" })}</Text>
                        <Text>{new Date(when).toLocaleTimeString("de-DE")}</Text>
                        <Text>{new Date(when).toLocaleString("fr-FR")}</Text>
                        <Text>{when.toLocaleDateString()}</Text>
                        <Text>{when.toLocaleString("en-US", { dateStyle: "medium" })}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("locale.tsx"), &mut sink).expect("Compilation failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let text = |i: usize| binding_atoms(&root.children().get(i).unwrap(), "value");
    let struct_entries = |i: usize| -> Vec<(String, String)> {
        binding_ast(&root.children().get(i).unwrap(), "value")
            .call_expr()
            .args()
            .get(1)
            .unwrap()
            .struct_expr()
            .entries()
            .iter()
            .map(|e| {
                (
                    e.field_key().to_str().unwrap().to_string(),
                    e.value().const_expr().string_value().to_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    // The locale tag used to ship as the bare preset (`formatDateTime(when, "en-US")`);
    // now it is merged into the options struct alongside the default preset.
    assert_eq!(text(0), vec!["fn:formatDateTime", "id:when"]);
    assert_eq!(
        struct_entries(0),
        vec![
            ("preset".to_string(), "date".to_string()),
            ("locale".to_string(), "en-US".to_string())
        ]
    );
    // The options object is the second argument, whatever the first.
    assert_eq!(text(1), vec!["fn:formatDateTime", "id:when"]);
    assert_eq!(struct_entries(1), vec![("month".to_string(), "short".to_string())]);
    assert_eq!(text(2), vec!["fn:formatDateTime", "id:when"]);
    assert_eq!(
        struct_entries(2),
        vec![
            ("preset".to_string(), "time".to_string()),
            ("locale".to_string(), "de-DE".to_string())
        ]
    );
    assert_eq!(text(3), vec!["fn:formatDateTime", "id:when"]);
    assert_eq!(
        struct_entries(3),
        vec![
            ("preset".to_string(), "datetime".to_string()),
            ("locale".to_string(), "fr-FR".to_string())
        ]
    );
    assert_eq!(text(4), vec!["fn:formatDateTime", "id:when", "str:date"]);
    assert_eq!(text(5), vec!["fn:formatDateTime", "id:when"]);
    assert_eq!(
        struct_entries(5),
        vec![
            ("dateStyle".to_string(), "medium".to_string()),
            ("locale".to_string(), "en-US".to_string())
        ]
    );
}

#[test]
fn test_a_date_from_components_warns_that_it_is_read_as_utc() {
    let tsx = r#"
            export default function App() {
                const [year, setYear] = useState(2024);
                return (
                    <VStack>
                        <Text>{new Date(year, 0, 1).getFullYear()}</Text>
                        <Text>{new Date(Date.UTC(year, 0, 1)).getFullYear()}</Text>
                        <Text>{new Date(year).getFullYear()}</Text>
                        <Button onTap={() => setYear(new Date(2024, 5, 1).getFullYear())}>x</Button>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    compile_tsx_with_sink(tsx, Path::new("dates.tsx"), &mut sink).expect("Compilation failed");
    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1079").collect();
    // The binding and the typed command; not the explicit `Date.UTC`, not
    // the timestamp.
    assert_eq!(warnings.len(), 2, "{:?}", sink.diagnostics());
    let mut lines: Vec<usize> = warnings.iter().map(|w| w.span.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, vec![6, 9], "{:?}", sink.diagnostics());
    assert!(warnings.iter().all(|w| w.severity == aether_web_ssr::DiagnosticSeverity::Warning));
    let fix = warnings[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("Date.UTC"), "{fix}");
}

#[test]
fn test_optional_call_lowers_like_the_unconditional_call() {
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState([]);
                const [when, setWhen] = useState(0);
                return (
                    <VStack>
                        <Text>{items?.filter(i => i.done)}</Text>
                        <Text>{items.filter(i => i.done)}</Text>
                        <Text>{when?.toLocaleDateString()}</Text>
                        <Text>{when.toLocaleDateString()}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("chain.tsx"), &mut sink).expect("Compilation failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let value_ast = |i: usize| {
        let node = root.children().get(i).unwrap();
        let binding = node
            .state_bindings()
            .iter()
            .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
            .unwrap();
        format!("{:?}", binding.ast())
    };
    // `items?.filter(...)` used to go through a copy of the call arm
    // that knew no special form, so it was a plain `filter` call with a
    // function argument rather than the comprehension.
    assert_eq!(value_ast(0), value_ast(1));
    let is_comprehension = |i: usize| {
        let node = root.children().get(i).unwrap();
        let binding = node
            .state_bindings()
            .iter()
            .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
            .unwrap();
        binding.ast().has_comprehension_expr()
    };
    assert!(is_comprehension(0), "{}", value_ast(0));
    assert_eq!(value_ast(2), value_ast(3));
    assert_eq!(
        binding_atoms(&root.children().get(2).unwrap(), "value"),
        vec!["fn:formatDateTime", "id:when", "str:date"]
    );
}

#[test]
fn test_typescript_wrappers_lower_instead_of_miscompiling() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(2);
                const [user, setUser] = useState({ name: "Ann" });
                return (
                    <VStack>
                        <Text>{(n as number) + 1}</Text>
                        <Text>{user!.name}</Text>
                        <Text>{(n satisfies number) * 3}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("ts.tsx"), &mut sink).expect("Compilation failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let texts: Vec<Vec<String>> =
        (0..3).map(|i| binding_atoms(&root.children().get(i).unwrap(), "value")).collect();
    assert_eq!(texts[0][0], "fn:_+_", "{:?}", texts[0]);
    assert_eq!(texts[2][0], "fn:_*_", "{:?}", texts[2]);
    for atoms in &texts {
        assert!(!atoms.iter().any(|a| a == "id:unknown"), "{atoms:?}");
    }
    assert!(texts[1].iter().any(|a| a.ends_with("user.name") || a == "str:name"), "{:?}", texts[1]);
}

#[test]
fn test_template_literal_binding_uses_cooked_text() {
    let tsx = r#"
            export default function App() {
                const [name, setName] = useState("x");
                return <Text>{`Hi\t${name}\u00e9`}</Text>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let atoms = binding_atoms(&screen.root(), "value");
    // The raw chunk text was emitted before: a literal backslash-t.
    assert!(atoms.contains(&"str:Hi\t".to_string()), "{atoms:?}");
    assert!(atoms.contains(&"str:\u{e9}".to_string()), "{atoms:?}");
    assert!(!atoms.iter().any(|a| a.contains("\\t") || a.contains("\\u00e9")), "{atoms:?}");
}

#[test]
fn test_binding_callback_destructuring_and_const_preamble() {
    let tsx = r#"
        export default function App() {
            const [items] = useState([{ price: 10, qty: 2, active: true }]);
            return (
                <VStack id="root">
                    <Text id="filtered">{items.filter(({ active }) => active).length}</Text>
                    <Text id="mapped">{items.map(({ price, qty = 1 }) => {
                        const line = price * qty;
                        return line;
                    }).join(', ')}</Text>
                    <Text id="reduced">{items.reduce((sum, { price, qty }) => {
                        const line = price * qty;
                        return sum + line;
                    }, 0)}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("callback_ergonomics.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);
    let mapped_atoms = binding_atoms(&root.children().get(1).unwrap(), "value");
    assert!(mapped_atoms.contains(&"fn:join".to_string()), "{mapped_atoms:?}");
}

#[test]
fn test_static_constant_lookup_and_dynamic_computed_member() {
    let tsx = r#"
        const TONES = {
            ok: { bg: '#e6f4ea', label: 'Healthy' },
            err: { bg: '#fce8e6', label: 'Degraded' },
        };
        const LABELS = ['Zero', 'One', 'Two'];
        export default function App() {
            const [status] = useState('ok');
            return (
                <VStack id="root">
                    <Text id="static_dot">{TONES.ok.label}</Text>
                    <Text id="static_idx">{LABELS[1]}</Text>
                    <Text id="dynamic_lookup">{TONES[status].label}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("lookup.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let c0 = root.children().get(0).unwrap();
    let c1 = root.children().get(1).unwrap();
    let c2 = root.children().get(2).unwrap();
    assert_eq!(binding_atoms(&c0, "value"), vec!["str:Healthy"]);
    assert_eq!(binding_atoms(&c1, "value"), vec!["str:One"]);
    let dyn_atoms = binding_atoms(&c2, "value");
    assert!(dyn_atoms.contains(&"fn:_[_]".to_string()), "{dyn_atoms:?}");
    assert!(dyn_atoms.contains(&"id:status".to_string()), "{dyn_atoms:?}");
}

#[test]
fn test_extended_binding_vocabulary_methods_and_predicates() {
    let tsx = r#"
        export default function App() {
            const [tags] = useState(['ux', 'rust']);
            const [items] = useState([{ id: 1, done: true }, { id: 2, done: false }]);
            const [code] = useState('7');
            return (
                <VStack id="root">
                    <Text id="join">{tags.join(' / ')}</Text>
                    <Text id="some">{items.some(x => x.done) ? 'yes' : 'no'}</Text>
                    <Text id="every">{items.every(x => x.done) ? 'all' : 'not all'}</Text>
                    <Text id="find">{items.find(x => x.done)?.id ?? 0}</Text>
                    <Text id="pad">{code.padStart(3, '0').padEnd(4, '!').repeat(2)} {tags.at(-1)}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("vocab_ext.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 5);
}

/// Compiles `tsx` (permissive) with scripting on or off: the screen, when
/// the compile produced one, and every finding.
fn compile_lean_or_scripted(
    tsx: &str,
    scripting: bool,
) -> (Option<UIScreen>, Vec<AetherDiagnostic>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("ergonomics.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        scripting,
        false,
    );
    let screen = pb.ok().map(|pb| UIScreen::parse(&pb).expect("Protobuf parse failed"));
    (screen, sink.diagnostics().to_vec())
}

/// The child of `root` with id `id`.
fn child_with_id<'v>(
    root: &layout_rust_proto::UINodeView<'v>,
    id: &str,
) -> layout_rust_proto::UINodeView<'v> {
    root.children()
        .iter()
        .find(|c| c.id().to_str().unwrap() == id)
        .unwrap_or_else(|| panic!("no child `{id}` in {root:?}"))
}

/// The atoms of the binding `key` on the child of `root` with id `id`.
fn child_atoms(root: &layout_rust_proto::UINodeView<'_>, id: &str, key: &str) -> Vec<String> {
    binding_atoms(&child_with_id(root, id), key)
}

/// The function of the loop step of the comprehension that is the receiver
/// of the method call `binding` is (`xs.flatMap(...).join(',')`).
fn receiver_loop_step_function(binding: &expr_rust_proto::ExprView<'_>) -> String {
    let receiver = binding.call_expr().target();
    assert!(receiver.has_comprehension_expr(), "{receiver:?}");
    let step = receiver.comprehension_expr().loop_step();
    step.call_expr().function().to_str().unwrap().to_string()
}

#[test]
fn test_array_spread_and_flat_map_lower_to_concat_and_render_as_lists() {
    // M8: `[...a, x, ...b]` and `.flatMap()` used to be AE1058. They lower
    // through `concat`, which every client runs as list concatenation; `+`
    // on two lists would have been text on the web client.
    let tsx = r#"
        export default function App() {
            const [a] = useState([1, 2]);
            const [b] = useState([4]);
            const [sections] = useState([{ items: [1, 2] }, { items: [3] }]);
            return (
                <VStack id="root">
                    <Text id="spread">{[...a, 3, ...b].join(',')}</Text>
                    <Text id="copy">{[...a].length}</Text>
                    <Text id="flat">{sections.flatMap(s => s.items).join(',')}</Text>
                    <Text id="pairs">{a.flatMap(x => [x, x * 10]).join(',')}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("spread.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let spread = child_atoms(&root, "spread", "value");
    assert_eq!(
        spread,
        vec!["fn:join", "fn:concat", "id:a", "int:3", "id:b", "str:,"],
        "`[...a, 3, ...b]` is `[].concat(a, [3], b)`"
    );
    assert_eq!(child_atoms(&root, "copy", "value"), vec!["fn:size", "fn:concat", "id:a"]);
    for id in ["flat", "pairs"] {
        let node = child_with_id(&root, id);
        assert_eq!(receiver_loop_step_function(&binding_ast(&node, "value")), "concat", "{id}");
    }
}

#[test]
fn test_pure_helper_calls_are_inlined_into_bindings_without_a_script() {
    // M6: a module helper called in a binding is inlined -- a default
    // parameter, a `const` in its body, and a helper as the argument of
    // another -- so the binding works with scripting off, and lean mode
    // does not report the inlined helpers as omitted (AE2102).
    let tsx = r#"
        function formatPrice(cents, symbol = '$') {
            const dollars = cents / 100;
            return `${symbol}${dollars}`;
        }
        const clamp = (v) => Math.min(100, Math.max(0, v));
        function tone(n) {
            if (n > 100) return 'high';
            return 'ok';
        }
        export default function App() {
            const [price] = useState(250);
            return (
                <VStack id="root">
                    <Text id="fmt">{formatPrice(clamp(price))}</Text>
                    <Text id="eur">{formatPrice(price, 'EUR ')}</Text>
                    <Text id="tone">{tone(price)}</Text>
                </VStack>
            );
        }
    "#;
    for scripting in [false, true] {
        let (screen, diagnostics) = compile_lean_or_scripted(tsx, scripting);
        assert!(diagnostics.is_empty(), "scripting={scripting}: {diagnostics:?}");
        let screen = screen.expect("compiles");
        let root = screen.root();
        let fmt = child_atoms(&root, "fmt", "value");
        for atom in ["str:$", "fn:_/_", "fn:min", "fn:max", "id:price"] {
            assert!(fmt.contains(&atom.to_string()), "scripting={scripting}: {atom} in {fmt:?}");
        }
        assert!(!fmt.iter().any(|a| a.contains("formatPrice") || a.contains("clamp")), "{fmt:?}");
        let eur = child_atoms(&root, "eur", "value");
        // The default (`'$'`) is the fallback of a null test on the argument.
        assert!(eur.contains(&"str:EUR ".to_string()), "{eur:?}");
        assert_eq!(
            child_atoms(&root, "tone", "value"),
            vec!["fn:_?_:_", "fn:_>_", "id:price", "int:100", "str:high", "str:ok"],
            "scripting={scripting}"
        );
    }
}

#[test]
fn test_helpers_that_cannot_be_inlined_are_reported_in_lean_mode_and_derived_when_scripted() {
    // M6: unbounded recursion and `while` cannot be expressed in a pure CEL binding. With
    // scripting off, each is reported against the call (AE1058) instead of
    // hanging or emitting a call no client can run; with scripting on, the
    // script module computes it (`__ae_derive`).
    let tsx = r#"
        function f(n) { return n <= 0 ? 0 : f(n - 1); }
        function impure(x) { while (x > 0) { x -= 1; } return x; }
        export default function App() {
            const [n] = useState(3);
            return (
                <VStack id="root">
                    <Text id="rec">{f(n)}</Text>
                    <Text id="imp">{impure(n)}</Text>
                </VStack>
            );
        }
    "#;
    let (_, diagnostics) = compile_lean_or_scripted(tsx, false);
    let ae1058: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1058").collect();
    assert_eq!(ae1058.len(), 2, "{diagnostics:?}");
    assert!(ae1058[0].message.contains("recursive helper `f()`"), "{:?}", ae1058[0]);
    assert!(ae1058[1].message.contains("in the helper `impure()`"), "{:?}", ae1058[1]);

    // Phase 4: with scripting enabled, non-inlinable helpers in JSX bindings
    // automatically derive state via `__ae_derive` in `script_module`.
    let (res, scripted_diags) = compile_lean_or_scripted(tsx, true);
    let scripted_ae1058: Vec<&AetherDiagnostic> =
        scripted_diags.iter().filter(|d| d.code == "AE1058").collect();
    assert!(scripted_ae1058.is_empty(), "{scripted_diags:?}");
    let screen = res.expect("scripted compilation should succeed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(
        module.contains("const __ae_derive = () =>")
            && module.contains("Aether.write(\"__ae_derived_1\", f(Aether.read(\"n\")))")
            && module.contains("Aether.write(\"__ae_derived_2\", impure(Aether.read(\"n\")))"),
        "expected __ae_derive in script_module:\n{module}"
    );
}

#[test]
fn test_object_member_that_cannot_be_inlined_is_not_a_builtin_method_call() {
    // A member of a constant object is the function called, whatever its
    // name: one that cannot be inlined (`this`) is refused, never lowered
    // as the builtin `.trim()` of the object.
    let tsx = r#"
        const Str = { p: 'x', trim(s) { return this.p + s; } };
        export default function App() {
            const [s] = useState(' a ');
            return <VStack id="root"><Text id="t">{Str.trim(s)}</Text></VStack>;
        }
    "#;
    let (screen, diagnostics) = compile_lean_or_scripted(tsx, false);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "AE1058" && d.message.contains("object member `.trim()`")),
        "{diagnostics:?}"
    );
    if let Some(screen) = screen {
        let atoms = child_atoms(&screen.root(), "t", "value");
        assert!(!atoms.iter().any(|a| a.contains("trim")), "{atoms:?}");
    }
}

#[test]
fn test_module_namespace_is_not_a_value() {
    // `import * as lib`: a constant it exports reads as that constant; the
    // namespace itself, a missing export, or a helper read as a value is
    // not a state read of the name.
    let lib = r#"
        export const TAX = 2;
        export function fmt(x) { return x + 1; }
    "#;
    let main = r#"
        import * as lib from './lib';
        export default function App() {
            return (
                <VStack id="root">
                    <Text id="tax">{lib.TAX}</Text>
                    <Text id="ns">{lib}</Text>
                    <Text id="missing">{lib.missing}</Text>
                    <Text id="fn">{lib.fmt}</Text>
                    <Text id="call">{lib.includes(1)}</Text>
                </VStack>
            );
        }
    "#;
    let sources: HashMap<PathBuf, String> = [("/app/main.tsx", main), ("/app/lib.ts", lib)]
        .iter()
        .map(|(path, source)| (PathBuf::from(*path), (*source).to_string()))
        .collect();
    let resolver = MemoryFileResolver::new(sources);
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_file_with_sink_and_profile(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
        CompilerProfile::Permissive,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(child_atoms(&root, "tax", "value"), vec!["str:2"]);
    for id in ["ns", "missing", "fn", "call"] {
        let atoms = child_atoms(&root, id, "value");
        assert!(!atoms.iter().any(|a| a.starts_with("id:lib")), "{id}: {atoms:?}");
        assert!(!atoms.iter().any(|a| a.contains("includes")), "{id}: {atoms:?}");
    }
}

#[test]
fn test_imported_helper_reading_its_module_constant_is_inlined() {
    // M6: a helper imported from another module is inlined with that
    // module's constants, not the caller's.
    let lib = r#"
        export const TAX = 0.5;
        export function withTax(p) {
            return p * (1 + TAX);
        }
    "#;
    let main = r#"
        import { withTax } from './lib';
        const TAX = 100;
        export default function App() {
            const [price] = useState(10);
            return <VStack id="root"><Text id="tax">{withTax(price)}</Text></VStack>;
        }
    "#;
    let sources: HashMap<PathBuf, String> = [("/app/main.tsx", main), ("/app/lib.ts", lib)]
        .iter()
        .map(|(path, source)| (PathBuf::from(*path), (*source).to_string()))
        .collect();
    let resolver = MemoryFileResolver::new(sources);
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_file_with_sink_and_profile(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
        CompilerProfile::Strict,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // `p * (1 + TAX)` with lib's `TAX` (0.5, a double the atoms do not
    // list), not main's `100`.
    let tax = child_atoms(&root, "tax", "value");
    assert!(
        tax.contains(&"fn:_*_".to_string()) && tax.contains(&"id:price".to_string()),
        "{tax:?}"
    );
    assert!(!tax.contains(&"int:100".to_string()), "{tax:?}");
    assert!(!tax.iter().any(|a| a.contains("withTax")), "{tax:?}");
}

#[test]
fn test_cyclic_module_constant_spreads_do_not_overflow() {
    // M2 audit: `resolve_static_object_entries` followed `...B` into `...A`
    // and back with no budget, overflowing the stack. The cycle now runs
    // out of budget and the map falls back to its dynamic form or a finding.
    let tsx = r#"
        const A = { a: 1, ...B };
        const B = { b: 2, ...A };
        export default function App() {
            return (
                <VStack id="root">
                    {Object.entries(A).map(([k, v]) => <Text key={k} id={k}>{v}</Text>)}
                </VStack>
            );
        }
    "#;
    // Completing at all is the assertion; the findings are whatever the
    // dynamic path reports.
    let _ = compile_lean_or_scripted(tsx, true);
}

#[test]
fn indexed_array_mutation_swaps_and_in_place_methods_lower_to_commands() {
    let tsx = r#"
        export default function App() {
            const [items, setItems] = useState([10, 20, 30, 40]);
            const [grid, setGrid] = useState([[1, 2], [3, 4]]);
            const [lastPopped, setLastPopped] = useState(0);

            const handleSwapTemp = (i: number, j: number) => {
                const next = [...items];
                const temp = next[i];
                next[i] = next[j];
                next[j] = temp;
                setItems(next);
            };

            const handleSwapDestruct = (i: number, j: number) => {
                const next = [...items];
                [next[i], next[j]] = [next[j], next[i]];
                setItems(next);
            };

            const handleMutateMethods = () => {
                const next = [...items];
                next[0] += 5;
                next[1]++;
                next.push(50);
                next.unshift(0);
                const popped = next.pop();
                const [removed] = next.splice(2, 1);
                setLastPopped(popped + removed);
                setItems(next);
            };

            const handleGridWrite = (r: number, c: number) => {
                const nextGrid = [...grid];
                nextGrid[r][c] = 99;
                setGrid(nextGrid);
            };

            return (
                <Box id="root">
                    <Button id="swap1" onTap={() => handleSwapTemp(0, 2)}>Swap1</Button>
                    <Button id="swap2" onTap={() => handleSwapDestruct(1, 3)}>Swap2</Button>
                    <Button id="mut" onTap={() => handleMutateMethods()}>Mutate</Button>
                    <Button id="grid" onTap={() => handleGridWrite(1, 0)}>Grid</Button>
                    <Button id="with" onTap={() => setItems(items.with(2, 999))}>With</Button>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert!(
        screen.script_module().is_empty(),
        "Expected empty script_module, got {:?}",
        screen.script_module()
    );
    let root = screen.root();
    for i in 0..5 {
        let (cmds, script) = super::commands::tiers_of(&root, i);
        assert!(script.is_empty(), "child {i}: expected pure commands, got script: {script}");
        assert!(!cmds.is_empty(), "child {i}: expected SetState commands");
    }
}

#[test]
fn bounded_for_and_for_of_loops_lower_to_commands() {
    let tsx = r#"
        interface TrackItem {
            id: number;
            title: string;
            category: string;
            duration: number;
            pinned: boolean;
        }
        const INITIAL_TRACKS: TrackItem[] = [
            { id: 1, title: 'Rust WASM Signals', category: 'Tech', duration: 8, pinned: false },
            { id: 2, title: 'Lo-Fi Coding Beats', category: 'Music', duration: 6, pinned: false },
        ];
        const INITIAL_BOARD: number[] = [
            0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0,
        ];
        const INITIAL_WIN_MASK: boolean[] = [
            false, false, false, false, false, false, false,
            false, false, false, false, false, false, false,
            false, false, false, false, false, false, false,
            false, false, false, false, false, false, false,
            false, false, false, false, false, false, false,
            false, false, false, false, false, false, false,
        ];

        export default function App() {
            const [tracks, setTracks] = useState<TrackItem[]>(INITIAL_TRACKS);
            const [activeFilter, setActiveFilter] = useState('All');
            const [visibleTracks, setVisibleTracks] = useState<TrackItem[]>(INITIAL_TRACKS);
            const [summaryText, setSummaryText] = useState('2 tracks · 14m');
            const [board, setBoard] = useState<number[]>(INITIAL_BOARD);
            const [winMask, setWinMask] = useState<boolean[]>(INITIAL_WIN_MASK);
            const [turn, setTurn] = useState<number>(1);
            const [winner, setWinner] = useState<number>(0);

            function syncQueue(nextTracks: TrackItem[], nextFilter: string) {
                setTracks(nextTracks);
                setActiveFilter(nextFilter);
                const filtered: TrackItem[] = [];
                let totalMinutes = 0;
                for (let i = 0; i < nextTracks.length; i += 1) {
                    const item = nextTracks[i];
                    if (nextFilter === 'All' || item.category === nextFilter) {
                        filtered.push(item);
                        totalMinutes += item.duration;
                    }
                }
                setVisibleTracks(filtered);
                setSummaryText(`${filtered.length} tracks · ${totalMinutes}m`);
            }

            function moveUp(slot: number) {
                if (slot <= 0 || slot >= visibleTracks.length) return;
                const targetId = visibleTracks[slot].id;
                const prevId = visibleTracks[slot - 1].id;
                const nextTracks: TrackItem[] = [];
                for (const item of tracks) {
                    nextTracks.push(item);
                }
                let targetIdx = -1;
                let prevIdx = -1;
                for (let i = 0; i < nextTracks.length; i += 1) {
                    if (nextTracks[i].id === targetId) targetIdx = i;
                    if (nextTracks[i].id === prevId) prevIdx = i;
                }
                if (targetIdx > 0 && prevIdx >= 0) {
                    const temp = nextTracks[prevIdx];
                    nextTracks[prevIdx] = nextTracks[targetIdx];
                    nextTracks[targetIdx] = temp;
                }
                syncQueue(nextTracks, activeFilter);
            }

            const handleDrop = (col: number) => {
                if (winner !== 0) return;
                let targetRow = -1;
                for (let r = 5; r >= 0; r = r - 1) {
                    if (board[r * 7 + col] === 0) {
                        targetRow = r;
                        break;
                    }
                }
                if (targetRow === -1) return;
                const nextBoard = board.slice();
                nextBoard[targetRow * 7 + col] = turn;
                const nextWinMask = INITIAL_WIN_MASK.slice();
                let foundWinner = 0;
                for (let r = 0; r < 6; r = r + 1) {
                    for (let c = 0; c < 4; c = c + 1) {
                        const idx = r * 7 + c;
                        const p = nextBoard[idx];
                        if (
                            p !== 0 &&
                            nextBoard[idx + 1] === p &&
                            nextBoard[idx + 2] === p &&
                            nextBoard[idx + 3] === p
                        ) {
                            foundWinner = p;
                            nextWinMask[idx] = true;
                            nextWinMask[idx + 1] = true;
                            nextWinMask[idx + 2] = true;
                            nextWinMask[idx + 3] = true;
                        }
                    }
                }
                setBoard(nextBoard);
                setWinMask(nextWinMask);
                if (foundWinner !== 0) {
                    setWinner(foundWinner);
                } else {
                    setTurn(turn === 1 ? 2 : 1);
                }
            };

            return (
                <Box id="root">
                    <Button id="move" onTap={() => moveUp(1)}>Move</Button>
                    <Button id="drop" onTap={() => handleDrop(3)}>Drop</Button>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert!(
        screen.script_module().is_empty(),
        "Expected empty script_module, got {:?}",
        screen.script_module()
    );
    let root = screen.root();
    for i in 0..2 {
        let (cmds, script) = super::commands::tiers_of(&root, i);
        assert!(script.is_empty(), "child {i}: expected pure commands, got script: {script}");
        assert!(!cmds.is_empty(), "child {i}: expected SetState commands");
    }
}

#[test]
fn test_action_lowering_audit_fixes_continue_switch_2d_and_loop_dedup() {
    let tsx = r#"
        import { useState } from 'react';
        import { Box, Button } from '@aether/ui';

        export default function AuditFixesApp() {
            const [items, setItems] = useState<number[]>([1, -2, 3, -4, 5]);
            const [grid, setGrid] = useState<number[][]>([[1, 2], [3, 4]]);
            const [mode, setMode] = useState<number>(1);
            const [summary, setSummary] = useState<string>('');

            function labelForMode(m: number): string {
                const prefix = 'mode:';
                switch (m) {
                    case 0:
                        return 'off';
                    case 1:
                    case 2:
                        return `active:${m}`;
                }
                return `${prefix}${m}`;
            }

            const handleRun = () => {
                let posSum = 0;
                let posCount = 0;
                for (const x of items) {
                    if (x < 0) continue;
                    posSum += x;
                    posCount += 1;
                }
                const nextGrid = grid.slice();
                nextGrid[0][1] += 10;
                nextGrid[1][0]++;
                setGrid(nextGrid);

                let tag = labelForMode(mode);
                switch (mode) {
                    case 0:
                        setSummary('disabled');
                        return;
                    case 1:
                    case 2:
                        tag = `${tag}!`;
                        break;
                    default:
                        tag = `${tag}?`;
                        break;
                }
                setSummary(`${tag}:${posSum}/${posCount}:${posSum + posCount}`);
            };

            return (
                <Box id="root">
                    <Button id="run" onTap={() => handleRun()}>{labelForMode(mode)}</Button>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert!(
        screen.script_module().is_empty(),
        "Expected empty script_module, got {:?}",
        screen.script_module()
    );
    let root = screen.root();
    let (cmds, script) = super::commands::tiers_of(&root, 0);
    assert!(script.is_empty(), "expected pure commands, got script: {script}");
    assert_eq!(cmds.len(), 3, "expected 3 SetState commands (grid, switch summary, final summary)");
    let grid_cmd_debug = format!("{:?}", cmds[0]);
    assert!(
        grid_cmd_debug.contains("_ssa_row_"),
        "expected 2D row update to factor _ssa_row_, got: {grid_cmd_debug}"
    );
    let summary_cmd_debug = format!("{:?}", cmds[2]);
    assert!(
        summary_cmd_debug.contains("_ssa_loop_"),
        "expected multi-var loop comprehension to be deduplicated with _ssa_loop_, got: {summary_cmd_debug}"
    );
}

#[test]
fn test_clsx_and_classnames_static_and_dynamic_lowering() {
    let tsx = r#"
        import clsx from 'clsx';
        import cn from 'classnames';

        export default function App() {
            const [active] = useState(true);
            const [open] = useState(false);
            return (
                <Box
                    id="static-box"
                    className={clsx("card", ["p-4", false && "hidden"], { rounded: true, shadow: false })}
                >
                    <Text
                        id="dyn-text"
                        className={cn("btn", active && "btn-active", { open: open, disabled: false })}
                    >
                        Hello
                    </Text>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("clsx_demo.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let static_classes: Vec<_> =
        root.class_selectors().iter().map(|s| s.to_str().unwrap().to_owned()).collect();
    assert!(static_classes.contains(&"card".to_owned()), "{static_classes:?}");
    assert!(static_classes.contains(&"p-4".to_owned()), "{static_classes:?}");
    assert!(static_classes.contains(&"rounded".to_owned()), "{static_classes:?}");
    assert!(!static_classes.contains(&"shadow".to_owned()), "{static_classes:?}");

    let child = root.children().get(0).unwrap();
    assert!(child.has_class_expr(), "expected dynamic class_expr on child");
    let state = serde_json::json!({ "active": true, "open": false });
    let eval_true = aether_web_ssr::evaluate_proto_expr_value(&child.class_expr(), Some(&state));
    assert_eq!(eval_true.as_deref(), Some("btn btn-active"));

    let state2 = serde_json::json!({ "active": false, "open": true });
    let eval_open = aether_web_ssr::evaluate_proto_expr_value(&child.class_expr(), Some(&state2));
    assert_eq!(eval_open.as_deref(), Some("btn open"));
}

#[test]
fn test_dynamic_object_spread_and_computed_property_key_in_bindings() {
    let tsx = r#"
        export default function App() {
            const [base] = useState({ a: 1 });
            const [dynKey] = useState("b");
            return (
                <Box id="root">
                    <Text id="val">{({ ...base, [dynKey]: 42 })[dynKey]}</Text>
                    <Text id="base-val">{({ ...base, [dynKey]: 42 }).a}</Text>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("dyn_obj.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let state = serde_json::json!({ "base": { "a": 1 }, "dynKey": "b" });
    let root = screen.root();
    let val_node = root.children().get(0).unwrap();
    let base_node = root.children().get(1).unwrap();
    let val_expr = binding_ast(&val_node, "value");
    let base_expr = binding_ast(&base_node, "value");
    assert_eq!(
        aether_web_ssr::evaluate_proto_expr_value(&val_expr, Some(&state)).as_deref(),
        Some("42")
    );
    assert_eq!(
        aether_web_ssr::evaluate_proto_expr_value(&base_expr, Some(&state)).as_deref(),
        Some("1")
    );
}

#[test]
fn test_unrolled_map_body_const_helper_and_distinct_derived_frame_epochs() {
    let tsx = r#"
        function impureBg(kind: string) {
            while (false) {}
            let color = '#111111';
            if (kind === 'eq') color = '#6366f1';
            if (kind === 'op') color = '#4f46e5';
            return color;
        }
        export default function App() {
            const [mode] = useState('Deg');
            const isFx = mode === 'Fx';
            const getKeyBg = (kind: string) => {
                if (kind === 'eq') return '#6366f1';
                if (kind === 'op') return isFx ? '#ec4899' : '#4f46e5';
                return '#27272a';
            };
            const keys = [
                { id: 'k0', kind: 'util' },
                { id: 'k1', kind: 'op' },
                { id: 'k2', kind: 'eq' },
            ];
            return (
                <VStack id="root">
                    {keys.map((k) => {
                        const inlineBg = getKeyBg(k.kind);
                        const derivedBg = impureBg(k.kind);
                        return (
                            <Text id={k.id} key={k.id}>
                                {inlineBg}:{derivedBg}
                            </Text>
                        );
                    })}
                </VStack>
            );
        }
    "#;
    let (res, diags) = compile_lean_or_scripted(tsx, true);
    assert!(diags.is_empty(), "{diags:?}");
    let screen = res.expect("compilation should succeed");
    let root = screen.root();
    let k0_atoms = binding_atoms(&root.children().get(0).unwrap(), "value");
    let k1_atoms = binding_atoms(&root.children().get(1).unwrap(), "value");
    let k2_atoms = binding_atoms(&root.children().get(2).unwrap(), "value");
    // Each unrolled map iteration must get its own derived state slot, not reuse iteration 0's.
    assert!(k0_atoms.contains(&"id:__ae_derived_1".to_owned()), "k0: {k0_atoms:?}");
    assert!(k1_atoms.contains(&"id:__ae_derived_2".to_owned()), "k1: {k1_atoms:?}");
    assert!(k2_atoms.contains(&"id:__ae_derived_3".to_owned()), "k2: {k2_atoms:?}");
    // And `getKeyBg` reading sibling `BodyConst` `isFx` inlines directly into CEL / static
    // literals.
    assert!(k0_atoms.contains(&"str:#27272a:".to_owned()), "k0: {k0_atoms:?}");
    assert!(k1_atoms.contains(&"id:mode".to_owned()), "k1 should inline isFx: {k1_atoms:?}");
    assert!(k2_atoms.contains(&"str:#6366f1:".to_owned()), "k2: {k2_atoms:?}");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(
        module.contains("Aether.write(\"__ae_derived_1\", impureBg(")
            && module.contains("kind: \"util\"")
            && module.contains("Aether.write(\"__ae_derived_2\", impureBg(")
            && module.contains("kind: \"op\"")
            && module.contains("Aether.write(\"__ae_derived_3\", impureBg(")
            && module.contains("kind: \"eq\""),
        "expected distinct per-item derivations in script_module:\n{module}"
    );
}

/// A long chain of one logical operator lowers as a balanced tree, so a
/// hand-unrolled check of every line on a board (dozens of `||` terms)
/// stays within the wire format's nesting limit instead of failing AE1056.
#[test]
fn long_logical_chains_lower_balanced() {
    let terms: Vec<String> = (0..80).map(|i| format!("s{i}")).collect();
    let states: String =
        terms.iter().map(|t| format!("const [{t}, set_{t}] = useState(false);\n")).collect();
    let tsx = format!(
        r##"
        export default function App() {{
            {states}
            const any = {chain};
            return <Box id="root"><Text>{{any ? 'yes' : 'no'}}</Text></Box>;
        }}
    "##,
        chain = terms.join(" || ")
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    compile_tsx_with_sink(&tsx, Path::new("chain.tsx"), &mut sink).expect("compile");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1056"), "{:?}", sink.diagnostics());
}

/// Top-level accumulator and `push` loops lift into `reduce` (no AE1071);
/// loops that do not fit get an AE1071 that says why and what to write.
#[test]
fn component_body_loops_lift_to_reduce_or_say_why_not() {
    let lifted = r##"
        export default function App() {
            const [tracks, setTracks] = useState([{ id: 1, minutes: 3, pinned: true }]);
            let total = 0;
            for (let i = 0; i < tracks.length; i++) {
                total += tracks[i].minutes;
            }
            let count = 0;
            let pinned = 0;
            for (const t of tracks) {
                count = count + 1;
                if (t.pinned) {
                    pinned += t.minutes;
                }
            }
            const ids = [];
            for (const t of tracks) {
                const id = t.id;
                if (t.pinned) ids.push(id);
            }
            let squares = 0;
            for (let k = 1; k < 4; k++) squares += k * k;
            return <Text id="root">{`${total} ${count} ${pinned} ${ids.join(',')} ${squares}`}</Text>;
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    compile_tsx_with_sink(lifted, Path::new("loops.tsx"), &mut sink).expect("compile");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1071"), "{:?}", sink.diagnostics());

    let refused = r##"
        export default function App() {
            const [xs, setXs] = useState([1, 2, 3]);
            let first = 0;
            for (const x of xs) { if (x > 1) { first = x; break; } }
            let a = 0;
            let b = 0;
            for (const x of xs) { a += x; b += a; }
            let n = 0;
            for (let i = 0; i < xs.length; i++) { n += i; }
            return <Text id="root">{`${first} ${a} ${b} ${n}`}</Text>;
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(refused, Path::new("loops.tsx"), &mut sink);
    let messages: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1071")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[0].contains("`break`"), "{}", messages[0]);
    assert!(messages[1].contains("`b` is computed from `a`"), "{}", messages[1]);
    assert!(messages[2].contains("other than as `xs[i]`"), "{}", messages[2]);
}

/// `const xs = []; if (c) xs.push(x);` at the top of a component body folds
/// like a `let`: no AE1071, and the array reads its pushed value.
#[test]
fn conditional_push_onto_a_const_array_folds() {
    let tsx = r##"
        export default function App() {
            const [a, setA] = useState(true);
            const [b, setB] = useState(false);
            const names: string[] = [];
            if (a) {
                names.push('Watch later');
            }
            if (b) names.push('Playlist 1');
            return <Text id="root">{names.join(', ')}</Text>;
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    compile_tsx_with_sink(tsx, Path::new("push.tsx"), &mut sink).expect("compile");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1071"), "{:?}", sink.diagnostics());
}

#[test]
fn early_return_branch_with_mutated_locals_and_dynamic_for_loops_lower_to_cel() {
    let tsx = r##"
        export default function App() {
            const [isOpen, setIsOpen] = useState(true);
            const [watchLater, setWatchLater] = useState(true);
            const [currentNum, setCurrentNum] = useState(5);
            const [display, setDisplay] = useState('0');

            if (!isOpen) {
                const preview: string[] = ['Base'];
                preview.push('Always');
                if (watchLater) {
                    preview.push('Watch later');
                }
                return <Text id="closed_text">{preview.join(', ')}</Text>;
            }

            const selectedNames: string[] = [];
            selectedNames.push('Pinned');
            if (watchLater) {
                selectedNames.push('Watch later');
            }

            let bodyFact = 1;
            for (let i = 1; i <= currentNum; i++) {
                bodyFact = bodyFact * i;
            }

            return (
                <View id="open_root">
                    <Text id="summary">{`${selectedNames.join(', ')}:${bodyFact}`}</Text>
                    <Button
                        id="calc_btn"
                        onTap={() => {
                            let fact = 1;
                            for (let i = 1; i <= currentNum; i++) {
                                fact = fact * i;
                            }
                            let downSum = 0;
                            for (let k = currentNum; k >= 1; k--) {
                                downSum = downSum + k;
                            }
                            setDisplay(`${fact}:${downSum}`);
                        }}
                    >
                        <Text>Calc</Text>
                    </Button>
                </View>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("early_return_and_loops.tsx"), &mut sink)
        .expect("compile");
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1071" || d.code == "AE2101"),
        "{:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    fn find_node<'v>(
        node: &layout_rust_proto::UINodeView<'v>,
        id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'v>> {
        if node.id().to_str().unwrap_or("") == id {
            return Some(*node);
        }
        node.children().iter().find_map(|c| find_node(&c, id))
    }
    let calc_btn = find_node(&screen.root(), "calc_btn").expect("calc_btn");
    assert_eq!(calc_btn.actions().len(), 1);
    let action = calc_btn.actions().get(0).expect("action");
    assert_eq!(action.commands().len(), 1);
    let cmd = action.commands().get(0).expect("cmd");
    let expr_debug = format!("{:?}", cmd.set_state_params().value_expr());
    assert!(
        expr_debug.contains("_loop_it_"),
        "expected CEL comprehension in action set_state expr: {expr_debug}"
    );
}

#[test]
fn test_imperative_helper_with_let_and_for_loop_inlines_to_cel() {
    let tsx = r#"
        function formatCurrency(val: number): string {
            const isNegative = val < 0;
            const absVal = Math.abs(val);
            const fixed = absVal.toFixed(2);
            const dotIndex = fixed.indexOf('.');
            const intPart = dotIndex >= 0 ? fixed.slice(0, dotIndex) : fixed;
            const decPart = dotIndex >= 0 ? fixed.slice(dotIndex) : '';
            let result = '';
            let count = 0;
            for (let i = intPart.length - 1; i >= 0; i--) {
                result = intPart[i] + result;
                count++;
                if (count % 3 === 0 && i > 0) {
                    result = ',' + result;
                }
            }
            return (isNegative ? '-$' : '$') + result + decPart;
        }

        function formatWithCommas(val: number): string {
            if (val < 0) return '-' + formatWithCommas(-val);
            const s = String(val);
            let out = '';
            for (let i = 0; i < s.length; i++) {
                if (i > 0 && (s.length - i) % 3 === 0) {
                    out += ',';
                }
                out += s[i];
            }
            return out;
        }

        export default function App() {
            const [revenue] = useState(1234567.89);
            return (
                <VStack id="root">
                    <Text id="curr">{formatCurrency(revenue)}</Text>
                    <Text id="commas">{formatWithCommas(-987654)}</Text>
                </VStack>
            );
        }
    "#;
    let (screen, diagnostics) = compile_lean_or_scripted(tsx, false);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles cleanly in lean mode");
    let root = screen.root();
    let curr_node = root.children().get(0).unwrap();
    let curr_ast = binding_ast(&curr_node, "value");
    assert!(
        format!("{curr_ast:?}").contains("_hloop_it_"),
        "expected loop comprehension in curr binding: {curr_ast:?}"
    );
    let commas_node = root.children().get(1).unwrap();
    let commas_ast = binding_ast(&commas_node, "value");
    assert!(
        format!("{commas_ast:?}").contains("_hloop_it_"),
        "expected loop comprehension in commas binding: {commas_ast:?}"
    );
}

#[test]
fn test_repeater_block_filter_and_third_array_param_and_same_type_loose_eq() {
    let tsx = r#"
        export default function App() {
            const [items] = useState([
                { id: "a", score: 5, kind: "promo" },
                { id: "b", score: 25, kind: "core" },
                { id: "c", score: 40, kind: "core" },
            ]);
            const [targetScore] = useState(25);
            const [targetKind] = useState("core");
            const [enabled] = useState(true);

            return (
                <VStack id="root">
                    <Text id="same_eq">
                        {targetScore == 25 && targetKind == "core" && enabled != false ? "match" : "miss"}
                    </Text>
                    {items
                        .filter((item, idx, all) => {
                            if (item.kind == "promo") return false;
                            let minScore = 10;
                            if (all.length >= 3 && idx > 0) {
                                minScore = 20;
                            }
                            return item.score >= minScore;
                        })
                        .map((item, idx, all) => (
                            <Text key={item.id} id="row">
                                {`${idx + 1}/${all.length}:${item.id}`}
                            </Text>
                        ))}
                </VStack>
            );
        }
    "#;
    let (screen, diagnostics) = compile_lean_or_scripted(tsx, false);
    assert!(diagnostics.is_empty(), "expected clean lean compile, got {diagnostics:?}");
    let screen = screen.expect("lean screen");
    let repeater_node = screen.root().children().get(1).expect("repeater node");
    let row_tmpl = repeater_node.children().get(0).expect("repeater row template");
    assert!(
        !binding_atoms(&row_tmpl, "conditional_render").is_empty(),
        "expected lowered repeater filter predicate"
    );

    // Cross-type `==` (number vs string) must still be refused in lean mode with AE1058.
    let cross_tsx = r#"
        export default function App() {
            const [count] = useState(0);
            return <Text>{count == "0" ? "yes" : "no"}</Text>;
        }
    "#;
    let (_, cross_diags) = compile_lean_or_scripted(cross_tsx, false);
    assert!(
        cross_diags.iter().any(|d| d.code == "AE1058"),
        "expected AE1058 for cross-type loose equality, got {cross_diags:?}"
    );

    // User state named `index` that is a string must NOT be misclassified as numeric.
    let str_index_tsx = r#"
        export default function App() {
            const [index] = useState("home");
            return <Text>{index == 0 ? "zero" : "other"}</Text>;
        }
    "#;
    let (_, str_index_diags) = compile_lean_or_scripted(str_index_tsx, false);
    assert!(
        str_index_diags.iter().any(|d| d.code == "AE1058"),
        "expected AE1058 when string state `index` is compared to 0 with `==`, got {str_index_diags:?}"
    );

    // Destructured parameter with heterogeneous default (`{ score = "N/A" }`) must not retain
    // numeric kind.
    let het_def_tsx = r#"
        export default function App() {
            const [items] = useState([{ score: 10 }]);
            return <Text>{items.some(({ score = "N/A" }) => score == 10) ? "y" : "n"}</Text>;
        }
    "#;
    let (_, het_def_diags) = compile_lean_or_scripted(het_def_tsx, false);
    assert!(
        het_def_diags.iter().any(|d| d.code == "AE1058"),
        "expected AE1058 for heterogeneous default on destructured param, got {het_def_diags:?}"
    );
}

#[test]
fn test_comprehension_destructured_hygiene_and_try_fallthrough() {
    let tsx = r#"
        export default function App() {
            const [items] = useState([{ offset: 10 }]);
            const [pairs] = useState([{ a: 5 }]);
            return (
                <Text id="out">
                    {String(
                        items.map((item) =>
                            pairs.map(({ a }) => {
                                let v = a;
                                try {
                                    v = v + item.offset;
                                } catch {
                                    return -1;
                                }
                                return v;
                            })
                        )
                    )}
                </Text>
            );
        }
    "#;
    let (screen, diagnostics) = compile_lean_or_scripted(tsx, false);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles cleanly in lean mode");
    let ast = binding_ast(&screen.root(), "value");
    let rendered = format!("{ast:?}");
    assert!(
        rendered.contains("item.offset"),
        "outer `item.offset` must not be captured by inner destructured `.map(({{ a }}) => ...)`: {rendered}"
    );
}
