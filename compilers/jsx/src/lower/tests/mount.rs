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

//! Mount effects (`lower/mount.rs`): `useEffect(fn, [])` lowered to the
//! owning node's `onAppear` / `onDisappear` actions and one wrapper pair in
//! the script module; AE2107 for the hook calls the lowering does not take;
//! the module prologue that reads nothing from the runtime at definition
//! time (web boot design B, §4).
//!
//! A child of `lower/tests.rs`, so `use super::*` sees the compiler's
//! private items and the shared helpers.
#![cfg(test)]

use super::*;
use aether_web_ssr::{DiagnosticSeverity, DiagnosticSink};

/// Compiles `tsx` under `profile` with scripting on and returns the screen
/// and every diagnostic. Permissive lets the artifact through beside an
/// error, which is how a test looks at what an AE2107 left out.
fn compile_with(tsx: &str, profile: CompilerProfile) -> (UIScreen, DiagnosticSink) {
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(tsx, Path::new("mount.tsx"), &mut sink, profile)
        .unwrap_or_else(|_| panic!("compilation failed:\n{}", sink.to_text()));
    (UIScreen::parse(&pb).expect("Protobuf parse failed"), sink)
}

/// `(trigger, payload)` of every action on `node`, in the order emitted.
fn actions_of(node: &layout_rust_proto::UINodeView<'_>) -> Vec<(String, String)> {
    node.actions()
        .iter()
        .map(|a| {
            (
                a.trigger().to_str().unwrap().to_string(),
                a.script_payload().to_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// The lifecycle pair the `n`th wrapper's actions spell on a row node.
fn lifecycle(n: u32) -> Vec<(String, String)> {
    vec![
        (TRIGGER_APPEAR.to_owned(), format!("Aether.helpers.__ae_mount_{n}();")),
        (TRIGGER_DISAPPEAR.to_owned(), format!("Aether.helpers.__ae_mount_{n}_teardown();")),
    ]
}

/// One `LifecycleScope` as `(id, depth, guarded, on_mount, on_unmount)`, each
/// action list spelled as its script payloads and `set <key>` per command.
type ScopeShape = (String, u32, bool, Vec<String>, Vec<String>);

fn scopes_of(screen: &UIScreen) -> Vec<ScopeShape> {
    let spell = |actions: &[layout_rust_proto::ActionView<'_>]| -> Vec<String> {
        let mut out = Vec::new();
        for a in actions {
            for c in a.commands().iter() {
                out.push(format!("set {}", c.set_state_params().key().to_str().unwrap()));
            }
            let script = a.script_payload().to_str().unwrap();
            if !script.is_empty() {
                out.push(script.to_owned());
            }
        }
        out
    };
    screen
        .lifecycle_scopes()
        .iter()
        .map(|s| {
            let mount: Vec<_> = s.on_mount().iter().collect();
            let unmount: Vec<_> = s.on_unmount().iter().collect();
            (
                s.id().to_str().unwrap().to_owned(),
                s.depth(),
                s.has_guard(),
                spell(&mount),
                spell(&unmount),
            )
        })
        .collect()
}

/// The scope an unguarded instance's `n`th wrapper makes.
fn effect_scope(id: &str, depth: u32, n: u32, teardown: bool) -> ScopeShape {
    (
        id.to_owned(),
        depth,
        false,
        vec![format!("Aether.helpers.__ae_mount_{n}();")],
        if teardown { vec![format!("Aether.helpers.__ae_mount_{n}_teardown();")] } else { vec![] },
    )
}

/// The screen's scope when everything it runs on mount is typed.
fn typed_scope(id: &str, mount: &[&str]) -> ScopeShape {
    (id.to_owned(), 0, false, mount.iter().map(|m| (*m).to_owned()).collect(), vec![])
}

fn messages(sink: &DiagnosticSink, code: &str) -> Vec<String> {
    sink.diagnostics().iter().filter(|d| d.code == code).map(|d| d.message.clone()).collect()
}

#[test]
fn mount_effects_lower_to_lifecycle_scopes() {
    // The screen's effects belong to its scope; each inlined `<Card>`'s to
    // the card instance's, numbered as the bodies were lowered: the cards
    // first (their bodies close before the root's JSX does), the screen
    // last. No node carries a lifecycle action. A setup is folded in the body it was written in, so
    // the card's `label` is the literal each `<Card>` passed and the root's
    // setter is the state write.
    let tsx = r#"
            function Card({ label }) {
                useEffect(() => {
                    Aether.write("seen", label);
                    return () => Aether.write("seen", "");
                }, []);
                return <Text>{label}</Text>;
            }
            export default function App() {
                const [status, setStatus] = useState("idle");
                useEffect(() => {
                    setStatus("mounted");
                    return () => setStatus("gone");
                }, []);
                return <VStack id="root"><Card label="a" /><Card label="b" /><Text id="status">{status}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let root = screen.root();
    assert!(actions_of(&root).is_empty());
    assert!(root.children().iter().all(|c| actions_of(&c).is_empty()));
    assert_eq!(
        scopes_of(&screen),
        vec![
            effect_scope("Card_0", 1, 1, true),
            effect_scope("Card_1", 1, 2, true),
            effect_scope("screen", 0, 3, true),
        ]
    );

    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    for n in 1..=3 {
        for needle in [
            format!("let __ae_mount_{n}_cleanup;"),
            format!("function __ae_mount_{n}() {{"),
            format!("__ae_mount_{n}_cleanup = __ae_r;"),
            format!("function __ae_mount_{n}_teardown() {{"),
            format!("const __ae_c = __ae_mount_{n}_cleanup;"),
        ] {
            assert!(module.contains(&needle), "missing `{needle}` in:\n{module}");
        }
        let published = published_helpers(module);
        for name in [format!("__ae_mount_{n}"), format!("__ae_mount_{n}_teardown")] {
            assert!(published.contains(&name), "`{name}` is not published in:\n{module}");
        }
        // Nothing but the lifecycle scopes name a wrapper: it is not
        // installed on the global object as a developer's helper is.
        let installed = format!("__ae_g[\"__ae_mount_{n}\"]");
        assert!(!module.contains(&installed), "found `{installed}` in:\n{module}");
    }
    for needle in [
        "Aether.write(\"seen\", \"a\");",
        "Aether.write(\"seen\", \"b\");",
        "Aether.write(\"status\", \"mounted\");",
        "return () => Aether.write(\"status\", \"gone\");",
        "if (typeof __ae_r === \"function\")",
        "if (typeof __ae_c === \"function\") __ae_c();",
    ] {
        assert!(module.contains(needle), "missing `{needle}` in:\n{module}");
    }
    assert!(!module.contains("useEffect"), "the hook call survived:\n{module}");
    assert!(!module.contains("setStatus("), "the setter call was not folded:\n{module}");

    // One AE1027 per effect, each saying where it went; the card's names
    // its component.
    let lowered: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1027").collect();
    assert_eq!(lowered.len(), 3, "{}", sink.to_text());
    assert!(lowered.iter().all(|d| d.severity == DiagnosticSeverity::Suggestion));
    assert_eq!(lowered.iter().filter(|d| d.component_name.as_deref() == Some("Card")).count(), 2);
    assert!(lowered[0].message.contains(
        "was lowered to the lifecycle of <Card>: the setup runs as 'Aether.helpers.__ae_mount_1' when it mounts, and the function it returns when it unmounts."
    ), "{}", lowered[0].message);
    assert!(lowered[2].message.contains(
        "the lifecycle of the screen's component: the setup runs as 'Aether.helpers.__ae_mount_3' when it mounts"
    ), "{}", lowered[2].message);
    assert!(sink.error_count() == 0 && sink.warning_count() == 0, "{}", sink.to_text());
}

#[test]
fn mount_effect_without_cleanup_has_no_disappear_action() {
    // A setup that cannot return a function -- a block with no `return` of
    // a value that may be one, an `async` arrow -- and has no typed form is
    // called and not captured, and the body gets no teardown and its scope
    // nothing to run on unmount. (A bare setter call cannot return one
    // either, and is typed: `typed_mount_effects_need_no_script_module`.)
    for (label, effect) in [
        ("block without return", "useEffect(() => { console.log(ready); }, []);"),
        ("function expression", "useEffect(function () { console.log(ready); }, []);"),
        ("async arrow", "useEffect(async () => { await Aether.storage.get(\"k\"); }, []);"),
        ("return of a literal", "useEffect(() => { setReady(true); return 1; }, []);"),
        ("return of undefined", "useEffect(() => { if (ready) return undefined; }, []);"),
    ] {
        let tsx = format!(
            r#"
            export default function App() {{
                const [ready, setReady] = useState(false);
                {effect}
                return <VStack id="root"><Text>{{ready}}</Text></VStack>;
            }}
        "#
        );
        let (screen, sink) = compile_with(&tsx, CompilerProfile::Parity);
        assert_eq!(scopes_of(&screen), vec![effect_scope("screen", 0, 1, false)], "{label}");
        let module = &readable_js(screen.script_module().to_str().unwrap());
        assert_valid_js(module, label);
        assert!(module.contains("function __ae_mount_1() {"), "{label}:\n{module}");
        for absent in ["_teardown", "_cleanup", "const __ae_r =", "typeof __ae_"] {
            assert!(!module.contains(absent), "{label}: found `{absent}` in:\n{module}");
        }
        let lowered = messages(&sink, "AE1027");
        assert_eq!(lowered.len(), 1, "{label}: {}", sink.to_text());
        assert!(
            lowered[0].contains("was lowered to the lifecycle of the screen's component")
                && !lowered[0].contains("unmounts"),
            "{label}: {}",
            lowered[0]
        );
    }
}

#[test]
fn mount_effects_of_one_body_share_one_wrapper_pair() {
    // A body's effects become one wrapper, called once per mount: the setups run in source order,
    // the cleanups they returned are collected and run in that order by the
    // one teardown.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(0);
                useEffect(() => {
                    setA(1);
                    return () => setA(0);
                }, []);
                useEffect(() => { Aether.write("b", 1); }, []);
                useEffect(() => {
                    const t = 5;
                    return () => Aether.write("t", t);
                }, []);
                return <VStack id="root"><Text>{a}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    assert_eq!(scopes_of(&screen), vec![effect_scope("screen", 0, 1, true)]);
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    for needle in [
        "const __ae_cleanups = [];",
        "const __ae_r1 = (() => {",
        "if (typeof __ae_r1 === \"function\") __ae_cleanups.push(__ae_r1);",
        "const __ae_r2 = (() => {",
        "if (typeof __ae_r2 === \"function\") __ae_cleanups.push(__ae_r2);",
        "__ae_mount_1_cleanup = () => __ae_cleanups.forEach((__ae_c) => __ae_c());",
        "function __ae_mount_1_teardown() {",
    ] {
        assert!(module.contains(needle), "missing `{needle}` in:\n{module}");
    }
    assert!(!module.contains("__ae_mount_2"), "a second wrapper:\n{module}");
    assert!(!module.contains("__ae_r3"), "the uncapturable setup was captured:\n{module}");
    // Source order: the state write, the plain write, the closure.
    let a = module.find("Aether.write(\"a\", 1)").unwrap();
    let b = module.find("Aether.write(\"b\", 1)").unwrap();
    let t = module.find("const t = 5;").unwrap();
    assert!(a < b && b < t, "{module}");
    assert_eq!(messages(&sink, "AE1027").len(), 3, "{}", sink.to_text());
}

#[test]
fn mount_effect_setup_may_be_the_name_of_a_helper() {
    // `useEffect(boot, [])`: the setup is a helper of the body, called by
    // name from the wrapper -- the module declares it -- and captured,
    // since a named function's returns are not inspected. A name that is
    // not a function the module will have is AE2107.
    let tsx = r#"
            function warm() { Aether.write("warm", true); }
            export default function App() {
                const [n, setN] = useState(0);
                const limit = 3;
                function boot() { setN(limit); return () => setN(0); }
                useEffect(boot, []);
                useEffect(warm, []);
                useEffect(limit, []);
                return <VStack id="root"><Text>{n}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Permissive);
    assert_eq!(scopes_of(&screen), vec![effect_scope("screen", 0, 1, true)]);
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    for needle in [
        "const __ae_r1 = boot();",
        "const __ae_r2 = warm();",
        "function boot() {",
        "function warm() {",
    ] {
        assert!(module.contains(needle), "missing `{needle}` in:\n{module}");
    }
    let refused = messages(&sink, "AE2107");
    assert_eq!(refused.len(), 1, "{}", sink.to_text());
    assert!(
        refused[0].contains("'useEffect(...)' was omitted")
            && refused[0].contains("'limit' is not a known helper function or function prop"),
        "{}",
        refused[0]
    );
    assert_eq!(messages(&sink, "AE1027").len(), 2, "{}", sink.to_text());
}

#[test]
fn mount_effect_in_lean_mode_reports_ae2101() {
    // With scripting off a mount effect with no typed form is script that
    // cannot ship, as any handler is: AE2101 per effect, nothing lowered, no
    // module.
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                useEffect(() => { console.log(ready); }, []);
                React.useLayoutEffect(() => { console.log(ready); }, []);
                return <VStack id="root"><Text>{ready}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("lean.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    )
    .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(actions_of(&screen.root()).is_empty());
    assert!(scopes_of(&screen).is_empty());
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    let omitted = messages(&sink, "AE2101");
    assert_eq!(omitted.len(), 2, "{}", sink.to_text());
    assert!(
        omitted[0].starts_with("Mount effect 'useEffect(..., [])' runs as script when the screen's component mounts and was omitted because"),
        "{}",
        omitted[0]
    );
    assert!(
        omitted[1].starts_with("Mount effect 'React.useLayoutEffect(..., [])'"),
        "{}",
        omitted[1]
    );
    assert!(messages(&sink, "AE1027").is_empty(), "{}", sink.to_text());
    assert!(messages(&sink, "AE2107").is_empty(), "{}", sink.to_text());
}

#[test]
fn surviving_hook_call_is_ae2107_and_omitted() {
    // A framework hook called as a statement that the lowering did not take
    // used to be hoisted into the module as written, where it was a
    // ReferenceError before boot (finding 2 of the boot test). It is AE2107
    // and left out; the effects with no dependency array are AE1002 as well,
    // from the validation walk. A reactive effect whose dependency has no
    // binding expression is AE2107 alone.
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                useLayoutEffect(() => { setN(1); });
                useEffect(() => { setN(n + 1); }, [() => n]);
                React.useEffect(() => { setN(2); });
                useMemo(() => n * 2, [n]);
                useEffect(() => { setN(3); track(n); }, []);
                return <VStack id="root"><Text>{n}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Permissive);
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    for absent in [
        "useLayoutEffect",
        "useEffect",
        "useMemo",
        "Aether.write(\"n\", 1)",
        "Aether.write(\"n\", 2)",
    ] {
        assert!(!module.contains(absent), "`{absent}` survived into:\n{module}");
    }
    // The mount effect beside them is lowered as usual.
    assert!(module.contains("Aether.write(\"n\", 3)"), "{module}");
    assert_eq!(scopes_of(&screen), vec![effect_scope("screen", 0, 1, false)]);

    let refused: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2107").collect();
    assert_eq!(refused.len(), 4, "{}", sink.to_text());
    assert!(refused
        .iter()
        .all(|d| d.severity == DiagnosticSeverity::Error && d.title == "Unsupported Hook Call"));
    let reactive = "was omitted because it has no dependency array";
    assert!(
        refused[0].message.starts_with("'useLayoutEffect(...)' was omitted"),
        "{}",
        refused[0].message
    );
    assert!(refused[0].message.contains(reactive), "{}", refused[0].message);
    assert!(refused[1].message.starts_with("'React.useEffect(...)'"), "{}", refused[1].message);
    assert!(
        refused[2].message.contains("'useMemo(...)' was omitted")
            && refused[2].message.contains("because it has no native form as a statement"),
        "{}",
        refused[2].message
    );
    // The reactive effect is refused once the body is lowered, with why.
    assert!(
        refused[3].message.starts_with("'useEffect(...)'")
            && refused[3].message.contains("holds a function literal"),
        "{}",
        refused[3].message
    );
    assert!(refused.iter().all(|d| d.span.line > 0), "{}", sink.to_text());
    // The validation walk still explains the reactive effects.
    let reactive = messages(&sink, "AE1002");
    assert_eq!(
        reactive.iter().filter(|m| m.contains("useLayoutEffect")).count(),
        1,
        "{reactive:?}"
    );
    assert_eq!(
        reactive.iter().filter(|m| m.contains("'useEffect' without a dependency array")).count(),
        1,
        "{reactive:?}"
    );
    assert_eq!(messages(&sink, "AE1027").len(), 1, "{}", sink.to_text());
}

#[test]
fn mount_effect_owns_no_node_whatever_its_component_renders() {
    // A component's lifecycle is its scope's, not a node's: whether its body
    // renders two nodes (a top-level ternary), none (`return null`), or its
    // `children`, the effects run when it mounts and the tree is as written
    // -- no wrapper, nothing on the nodes.
    let tsx = r#"
            function Pair({ on }) {
                useEffect(() => { Aether.write("pair", true); }, []);
                return on ? <Text id="a">a</Text> : <Text id="b">b</Text>;
            }
            function Nothing() {
                useEffect(() => { Aether.write("nothing", true); }, []);
                return null;
            }
            function Tracked({ children }) {
                useEffect(() => { Aether.write("seen", true); }, []);
                return children;
            }
            export default function App() {
                const [on, setOn] = useState(false);
                return (
                    <HStack id="root">
                        <Pair on={on} />
                        <Nothing />
                        <Tracked><Text id="c">c</Text><Text id="d">d</Text></Tracked>
                    </HStack>
                );
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Permissive);
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_owned()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"], "{root:?}");
    assert!(root.children().iter().all(|c| actions_of(&c).is_empty()));
    assert_eq!(
        scopes_of(&screen),
        vec![
            effect_scope("Pair_0", 1, 1, false),
            effect_scope("Nothing_0", 1, 2, false),
            effect_scope("Tracked_0", 1, 3, false),
        ]
    );
    assert!(messages(&sink, "AE2107").is_empty(), "{}", sink.to_text());
    assert_eq!(messages(&sink, "AE1027").len(), 3, "{}", sink.to_text());
}

#[test]
fn mount_effect_beside_the_nodes_own_on_appear_both_run() {
    // The developer's `onAppear={..}` stays the node's; the mount effect is
    // the component's lifecycle -- here typed, so nothing is said about it
    // -- and the two no longer compete.
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                useEffect(() => { setN(1); }, []);
                return <VStack id="root" onAppear={() => setN(2)}><Text>{n}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Permissive);
    let actions = actions_of(&screen.root());
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0].0, TRIGGER_APPEAR);
    assert_eq!(scopes_of(&screen), vec![typed_scope("screen", &["set n"])]);
    assert!(messages(&sink, "AE2107").is_empty(), "{}", sink.to_text());
    assert!(messages(&sink, "AE1027").is_empty(), "{}", sink.to_text());
}

#[test]
fn guarded_component_scope_carries_its_conditions() {
    // An instance under `{open && ..}` inside a ternary branch mounts while
    // both hold; its child, inlined in its body, under the same conditions
    // and one level deeper.
    let tsx = r#"
            function Inner() {
                useEffect(() => { Aether.write("inner", true); }, []);
                return <Text id="inner">in</Text>;
            }
            function Panel() {
                useEffect(() => { Aether.write("panel", true); return () => Aether.write("panel", false); }, []);
                return <VStack id="panel"><Inner /></VStack>;
            }
            export default function App() {
                const [open, setOpen] = useState(false);
                const [mode, setMode] = useState("a");
                return (
                    <VStack id="root">
                        {mode === "a" ? (open && <Panel />) : <Text id="other">b</Text>}
                    </VStack>
                );
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let scopes = scopes_of(&screen);
    assert_eq!(scopes.len(), 2, "{scopes:?}");
    assert_eq!((scopes[0].0.as_str(), scopes[0].1, scopes[0].2), ("Panel_0__Inner_0", 2, true));
    assert_eq!((scopes[1].0.as_str(), scopes[1].1, scopes[1].2), ("Panel_0", 1, true));
    assert_eq!(scopes[1].4, vec!["Aether.helpers.__ae_mount_2_teardown();".to_owned()]);
    let guard = screen.lifecycle_scopes().get(1).unwrap().guard();
    let mut atoms = Vec::new();
    cel_atoms(&guard, &mut atoms);
    for atom in ["id:open", "id:mode", "str:a"] {
        assert!(atoms.contains(&atom.to_owned()), "{atoms:?}");
    }
    assert!(sink.error_count() == 0, "{}", sink.to_text());
}

#[test]
fn mount_effect_in_a_repeater_row_stays_on_the_row_node() {
    // A row mounts and unmounts per item, which no scope carries yet: the
    // row's node keeps the lifecycle actions, and the screen has no scope.
    let tsx = r#"
            function Row({ title }) {
                useEffect(() => { Aether.write("row", title); return () => Aether.write("row", ""); }, []);
                return <Text>{title}</Text>;
            }
            export default function App() {
                const [items] = useState([{ id: "r1", title: "One" }]);
                return <VStack id="root">{items.map((it) => <Row key={it.id} title={it.title} />)}</VStack>;
            }
        "#;
    let (screen, _sink) = compile_with(tsx, CompilerProfile::Parity);
    assert!(scopes_of(&screen).is_empty());
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(actions_of(&each.children().get(0).unwrap()), lifecycle(1));
}

#[test]
fn module_prologue_has_no_definition_time_runtime_reads() {
    // The module is evaluated when the page's scripts load, which on the
    // web is before the runtime has booted -- and once, so a value read
    // then is stale for the life of the page (findings 4-6 of the boot
    // test). Every runtime value the prelude offers is read at call time.
    let tsx = r#"
            export function greet() { return Platform.OS + useColorScheme(); }
            export default function App() {
                const router = useRouter();
                return <VStack id="root" onClick={() => router.push("/x")}><Text>hi</Text></VStack>;
            }
        "#;
    let (screen, _) = compile_with(tsx, CompilerProfile::Parity);
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    for absent in [
        "g.Aether?.sys || {}",
        "const __ae_sys =",
        "g.Aether?.router ||",
        "g.Aether.router = __ae_router",
        "__ae_state",
        "const _plat = String(",
        "OS: _plat,",
    ] {
        assert!(!module.contains(absent), "`{absent}` is read at definition time in:\n{module}");
    }
    for present in ["const __ae_sysv = (k) =>", "get OS() {"] {
        assert!(module.contains(present), "missing `{present}` in:\n{module}");
    }
    // The handler lowers to a typed navigation, so nothing in the module
    // routes: the alias and the router shim it would pull in are left out.
    for absent in ["const router = __ae_router;", "const __ae_live_router", "const __ae_router"] {
        assert!(!module.contains(absent), "`{absent}` shipped unused in:\n{module}");
    }
}

/// `(commands, script)` of each action a scope runs on mount, in order: the
/// keys its `SetState` commands write, and its script payload.
fn mount_actions(screen: &UIScreen, scope: usize) -> Vec<(Vec<String>, String)> {
    let scope = screen.lifecycle_scopes().get(scope).expect("no such scope");
    scope
        .on_mount()
        .iter()
        .map(|a| {
            let keys = a
                .commands()
                .iter()
                .map(|c| c.set_state_params().key().to_str().unwrap().to_owned())
                .collect();
            (keys, a.script_payload().to_str().unwrap().to_owned())
        })
        .collect()
}

#[test]
fn typed_mount_effects_need_no_script_module() {
    // Setups that cannot return a cleanup and lower to typed commands as a
    // handler would -- a block of setter calls, a bare setter call -- run
    // as one typed action on the scope, in source order. Nothing goes into
    // the module, and nothing is said about script.
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                const [count, setCount] = useState(0);
                useEffect(() => { setReady(true); setCount(5); }, []);
                React.useLayoutEffect(() => setCount(7), []);
                return <VStack id="root"><Text>{count}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    assert_eq!(
        mount_actions(&screen, 0),
        vec![(vec!["ready".to_owned(), "count".to_owned(), "count".to_owned()], String::new())]
    );
    assert!(screen.lifecycle_scopes().get(0).unwrap().on_unmount().is_empty());
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    assert!(messages(&sink, "AE1027").is_empty(), "{}", sink.to_text());
    assert!(sink.error_count() == 0 && sink.warning_count() == 0, "{}", sink.to_text());
}

#[test]
fn typed_mount_effects_are_the_run_before_the_first_script_one() {
    // Effects run in source order, so only those before the first that
    // needs script are typed; the rest -- typed or not -- run from the
    // wrapper, called after the typed action.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(0);
                const [b, setB] = useState(0);
                useEffect(() => { setA(1); }, []);
                useEffect(() => { console.log(a); }, []);
                useEffect(() => { setB(2); }, []);
                return <VStack id="root"><Text>{a}</Text><Text>{b}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    assert_eq!(
        mount_actions(&screen, 0),
        vec![
            (vec!["a".to_owned()], String::new()),
            (vec![], "Aether.helpers.__ae_mount_1();".to_owned()),
        ]
    );
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "the script module");
    assert!(module.contains("Aether.write(\"b\", 2)"), "{module}");
    assert!(
        !module.contains("Aether.write(\"a\", 1)"),
        "the typed effect is in the module:\n{module}"
    );
    assert_eq!(messages(&sink, "AE1027").len(), 2, "{}", sink.to_text());
}

#[test]
fn mount_effect_with_a_cleanup_or_a_stale_read_keeps_the_wrapper() {
    // A cleanup closes over the mounting render, which unmount commands
    // would not see: the effect stays script even when both halves have a
    // typed form. And an effect reading a key an earlier effect's command
    // wrote would see the write, where React's sees the render: it ends the
    // typed run.
    let cleanup = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                useEffect(() => { setReady(true); return () => setReady(false); }, []);
                return <VStack id="root"><Text>{ready}</Text></VStack>;
            }
        "#;
    let (screen, _) = compile_with(cleanup, CompilerProfile::Parity);
    assert_eq!(scopes_of(&screen), vec![effect_scope("screen", 0, 1, true)]);

    let stale = r#"
            export default function App() {
                const [count, setCount] = useState(0);
                const [label, setLabel] = useState("");
                useEffect(() => { setCount(1); }, []);
                useEffect(() => { setLabel(`n=${count}`); }, []);
                return <VStack id="root"><Text>{label}</Text></VStack>;
            }
        "#;
    let (screen, _) = compile_with(stale, CompilerProfile::Parity);
    assert_eq!(
        mount_actions(&screen, 0),
        vec![
            (vec!["count".to_owned()], String::new()),
            (vec![], "Aether.helpers.__ae_mount_1();".to_owned()),
        ]
    );
}

#[test]
fn typed_mount_effects_in_a_row_are_all_or_none() {
    // A row node dispatches one `onAppear`: typed when every effect of the
    // row's body is, else the wrapper call for all of them.
    let row = |second: &str| {
        format!(
            r#"
            function Row({{ title }}) {{
                useEffect(() => {{ Aether.clipboard.writeText("seen"); }}, []);
                {second}
                return <Text>{{title}}</Text>;
            }}
            export default function App() {{
                const [items] = useState([{{ id: "r1", title: "One" }}]);
                return <VStack id="root">{{items.map((it) => <Row key={{it.id}} title={{it.title}} />)}}</VStack>;
            }}
        "#
        )
    };
    let (screen, sink) = compile_with(&row(""), CompilerProfile::Parity);
    assert!(scopes_of(&screen).is_empty());
    let node = screen.root().children().get(0).unwrap().children().get(0).unwrap();
    let actions: Vec<_> = node.actions().iter().collect();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].trigger().to_str().unwrap(), TRIGGER_APPEAR);
    assert!(
        actions[0].script_payload().is_empty() && actions[0].commands().len() == 1,
        "{:?} / {}",
        actions[0],
        sink.to_text()
    );
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    assert!(messages(&sink, "AE1027").is_empty(), "{}", sink.to_text());

    let (screen, _) = compile_with(
        &row("useEffect(() => { console.log(title); }, []);"),
        CompilerProfile::Parity,
    );
    let node = screen.root().children().get(0).unwrap().children().get(0).unwrap();
    assert_eq!(
        actions_of(&node),
        vec![(TRIGGER_APPEAR.to_owned(), "Aether.helpers.__ae_mount_1();".to_owned())]
    );
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(module.contains("writeText"), "the typed setup is missing from the wrapper:\n{module}");
}

#[test]
fn typed_mount_effect_ships_with_scripting_off() {
    // With scripting off, every effect with a typed form runs; the rest are
    // AE2101.
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                useEffect(() => { console.log(ready); }, []);
                useEffect(() => { setReady(true); }, []);
                return <VStack id="root"><Text>{ready}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("lean.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    )
    .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(scopes_of(&screen), vec![typed_scope("screen", &["set ready"])]);
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    assert_eq!(messages(&sink, "AE2101").len(), 1, "{}", sink.to_text());
}

/// `(type, timer id, repeat, interval)` of a timer command.
fn timer_of(cmd: layout_rust_proto::CommandView<'_>) -> (CommandType, String, bool, i32) {
    match cmd.r#type() {
        CommandType::SetTimer => {
            let p = cmd.set_timer_params();
            (cmd.r#type(), p.timer_id().to_str().unwrap().to_owned(), p.repeat(), p.interval_ms())
        }
        _ => (
            cmd.r#type(),
            cmd.cancel_timer_params().timer_id().to_str().unwrap().to_owned(),
            false,
            0,
        ),
    }
}

#[test]
fn timer_mount_effect_is_typed() {
    // The setup starts one timer and returns the cleanup that clears it: a
    // SET_TIMER on mount and its CANCEL_TIMER on unmount, no script module.
    let tsx = r#"
            export default function App() {
                const [tick, setTick] = useState(0);
                useEffect(() => {
                    const id = setInterval(() => setTick((t) => t + 1), 1000);
                    return () => clearInterval(id);
                }, []);
                return <VStack id="root"><Text>{tick}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let scope = screen.lifecycle_scopes().get(0).expect("a scope");
    let mount: Vec<_> = scope
        .on_mount()
        .iter()
        .flat_map(|a| a.commands().iter().map(timer_of).collect::<Vec<_>>())
        .collect();
    assert_eq!(mount, vec![(CommandType::SetTimer, "screen:id#1".to_owned(), true, 1000)]);
    let set = scope.on_mount().get(0).unwrap().commands().get(0).unwrap();
    let run = set.set_timer_params().commands();
    assert_eq!(run.len(), 1);
    assert_eq!(run.get(0).unwrap().set_state_params().key().to_str().unwrap(), "tick");
    let unmount: Vec<_> = scope
        .on_unmount()
        .iter()
        .flat_map(|a| a.commands().iter().map(timer_of).collect::<Vec<_>>())
        .collect();
    assert_eq!(unmount, vec![(CommandType::CancelTimer, "screen:id#1".to_owned(), false, 0)]);
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    assert!(sink.error_count() == 0 && sink.warning_count() == 0, "{}", sink.to_text());
}

#[test]
fn reactive_effect_lowers_to_a_watcher() {
    // `useEffect(fn, [deps])` with an expression per dependency and a typed
    // setup is a watcher of the scope; the setter in the list never changes
    // and is left out. No AE1002, no AE2107, no script.
    let tsx = r#"
            export default function App() {
                const [count, setCount] = useState(0);
                const [label, setLabel] = useState("");
                useEffect(() => { setLabel(`n=${count}`); }, [count, setLabel]);
                return <VStack id="root"><Text>{label}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let scope = screen.lifecycle_scopes().get(0).expect("a scope");
    assert_eq!(scope.watchers().len(), 1);
    let watch = scope.watchers().get(0).unwrap();
    assert_eq!(watch.id().to_str().unwrap(), "w1");
    assert_eq!(watch.deps().len(), 1);
    assert_eq!(watch.commands().len(), 1);
    assert_eq!(
        watch.commands().get(0).unwrap().set_state_params().key().to_str().unwrap(),
        "label"
    );
    assert!(watch.on_cleanup().is_empty());
    assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
    assert!(
        messages(&sink, "AE1002").is_empty() && messages(&sink, "AE2107").is_empty(),
        "{}",
        sink.to_text()
    );
}

#[test]
fn reactive_timer_effect_cleans_up_its_timer() {
    // A reactive effect that restarts a timer when its interval changes:
    // the watcher's cleanup cancels the timer its run started.
    let tsx = r#"
            export default function App() {
                const [ms, setMs] = useState(500);
                const [tick, setTick] = useState(0);
                useEffect(() => {
                    const t = setTimeout(() => setTick(tick + 1), ms);
                    return () => clearTimeout(t);
                }, [ms]);
                return <VStack id="root"><Text>{tick}</Text></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let watch = screen.lifecycle_scopes().get(0).unwrap().watchers().get(0).expect("a watcher");
    let run: Vec<_> = watch.commands().iter().map(timer_of).collect();
    assert_eq!(run.len(), 1);
    assert_eq!(run[0].0, CommandType::SetTimer);
    assert!(!run[0].2, "setTimeout does not repeat");
    assert!(watch.commands().get(0).unwrap().set_timer_params().has_interval_ms_expr());
    let cleanup: Vec<_> = watch.on_cleanup().iter().map(timer_of).collect();
    assert_eq!(cleanup, vec![(CommandType::CancelTimer, run[0].1.clone(), false, 0)]);
    assert!(messages(&sink, "AE2107").is_empty(), "{}", sink.to_text());
}

#[test]
fn set_interval_in_a_handler_is_an_anonymous_timer() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                return <VStack id="root"><Button onClick={() => setInterval(() => setN(n + 1), 250)}>Go</Button></VStack>;
            }
        "#;
    let (screen, sink) = compile_with(tsx, CompilerProfile::Parity);
    let mut timers = Vec::new();
    fn walk(
        node: layout_rust_proto::UINodeView<'_>,
        out: &mut Vec<(CommandType, String, bool, i32)>,
    ) {
        for a in node.actions().iter() {
            for c in a.commands().iter() {
                if c.r#type() == CommandType::SetTimer {
                    out.push(timer_of(c));
                }
            }
        }
        for child in node.children().iter() {
            walk(child, out);
        }
    }
    walk(screen.root(), &mut timers);
    assert_eq!(
        timers,
        vec![(CommandType::SetTimer, String::new(), true, 250)],
        "{}",
        sink.to_text()
    );
}
