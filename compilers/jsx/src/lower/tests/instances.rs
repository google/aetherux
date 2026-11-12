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

//! Instance-scoped state: an inlined component's `useState`-family keys are
//! its call site's (`Accordion_0__open`), in every tier that names them --
//! the initial state, typed `SetState` commands, CEL bindings and script
//! handlers -- so two instances of one component keep two states.
//!
//! A child of `lower/tests.rs`, so `use super::*` sees the compiler's
//! private items and the shared helpers.
#![cfg(test)]

use super::*;

/// Compiles `tsx`, failing the test with every finding if it does not.
fn compile_screen(tsx: &str) -> UIScreen {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("instances.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    UIScreen::parse(&pb).expect("Protobuf parse failed")
}

/// The node with id `id` under `node`, depth first.
fn node_with_id<'v>(
    node: &layout_rust_proto::UINodeView<'v>,
    id: &str,
) -> Option<layout_rust_proto::UINodeView<'v>> {
    if node.id().to_str().unwrap() == id {
        return Some(*node);
    }
    node.children().iter().find_map(|child| node_with_id(&child, id))
}

/// The node with id `id` in `screen`, which must have one.
fn node<'v>(screen: &'v UIScreen, id: &str) -> layout_rust_proto::UINodeView<'v> {
    node_with_id(&screen.root(), id).unwrap_or_else(|| panic!("no node `{id}`"))
}

/// The keys the `SetState` and `ToggleState` commands of the first action
/// of node `id` write, in order.
fn set_state_keys(screen: &UIScreen, id: &str) -> Vec<String> {
    let node = node(screen, id);
    let action = node.actions().get(0).unwrap_or_else(|| panic!("no action on `{id}`"));
    action
        .commands()
        .iter()
        .filter_map(|cmd| match cmd.r#type() {
            CommandType::SetState => Some(cmd.set_state_params().key()),
            CommandType::ToggleState => Some(cmd.toggle_state_params().key()),
            _ => None,
        })
        .map(|key| key.to_str().unwrap().to_owned())
        .collect()
}

/// Every key the first action of node `id` writes, typed or scripted: its
/// `SetState` / `ToggleState` keys, then each `Aether.write("K"` of its
/// script payload, sorted.
fn written_keys(screen: &UIScreen, id: &str) -> Vec<String> {
    let mut keys = set_state_keys(screen, id);
    let script = payload(screen, id);
    let mut rest = script.as_str();
    while let Some(at) = rest.find("Aether.write(\"") {
        rest = &rest[at + "Aether.write(\"".len()..];
        if let Some(end) = rest.find('"') {
            keys.push(rest[..end].to_owned());
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

/// The atoms of the value the first command of node `id` writes; the
/// command must be a `SetState`.
fn set_state_value(screen: &UIScreen, id: &str) -> Vec<String> {
    let node = node(screen, id);
    let cmd = node.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState, "{cmd:?}");
    let mut atoms = Vec::new();
    cel_atoms(&cmd.set_state_params().value_expr(), &mut atoms);
    atoms
}

/// The script payload of the first action of node `id`.
fn payload(screen: &UIScreen, id: &str) -> String {
    let node = node(screen, id);
    let action = node.actions().get(0).unwrap_or_else(|| panic!("no action on `{id}`"));
    action.script_payload().to_str().unwrap().to_owned()
}

/// The initial state keys of `screen`, sorted.
fn state_keys(screen: &UIScreen) -> Vec<String> {
    let mut keys: Vec<String> =
        screen.initial_state().iter().map(|(k, _)| k.to_str().unwrap().to_owned()).collect();
    keys.sort();
    keys
}

#[test]
fn test_two_instances_of_one_component_toggle_independently() {
    // Both `<Accordion>`s used to share the one key `open`: tapping either
    // opened both. Each call site now has a key of its own, in the typed
    // command (`tap`), the script handler (`log`) and the binding (`label`).
    let tsx = r#"
            function Accordion({ tap, log, label }) {
                const [open, setOpen] = useState(false);
                return (
                    <VStack>
                        <Button id={tap} onTap={() => setOpen(!open)}>toggle</Button>
                        <Button id={log} onTap={() => { console.log(String(open)); setOpen(!open); }}>log</Button>
                        <Text id={label}>{open ? "open" : "closed"}</Text>
                    </VStack>
                );
            }
            export default function App() {
                const [open, setOpen] = useState(true);
                return (
                    <Box id="root">
                        <Accordion tap="a-tap" log="a-log" label="a-label" />
                        <Accordion tap="b-tap" log="b-log" label="b-label" />
                        <Button id="root-tap" onTap={() => setOpen(!open)}>root</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_screen(tsx);
    let keys = state_keys(&screen);
    assert!(keys.contains(&"Accordion_0__open".to_owned()), "{keys:?}");
    assert!(keys.contains(&"Accordion_1__open".to_owned()), "{keys:?}");
    // The screen's own state keeps its bare key.
    assert!(keys.contains(&"open".to_owned()), "{keys:?}");
    assert_eq!(set_state_keys(&screen, "root-tap"), ["open"]);

    for (name, key) in [("a", "Accordion_0__open"), ("b", "Accordion_1__open")] {
        // Typed tier: the toggle flips this instance's key.
        assert_eq!(set_state_keys(&screen, &format!("{name}-tap")), [key]);
        // Script tier.
        let script = payload(&screen, &format!("{name}-log"));
        assert!(script.contains(&format!("Aether.read(\"{key}\")")), "{name}: {script}");
        assert!(script.contains(&format!("Aether.write(\"{key}\"")), "{name}: {script}");
        assert_valid_js(&script, "an instance's handler");
        // Binding tier.
        let atoms = binding_atoms(&node(&screen, &format!("{name}-label")), "value");
        assert!(atoms.contains(&format!("id:{key}")), "{name}: {atoms:?}");
    }
}

#[test]
fn test_each_instance_is_seeded_with_its_own_initial_value() {
    // One key could hold one seed: the last `<Counter>` inlined used to win.
    let tsx = r#"
            function Counter({ id, start }) {
                const [n, setN] = useState(start);
                return <Button id={id} onTap={() => setN(n + 1)}>more</Button>;
            }
            export default function App() {
                return (
                    <Box id="root">
                        <Counter id="c3" start={3} />
                        <Counter id="c7" start={7} />
                    </Box>
                );
            }
        "#;
    let screen = compile_screen(tsx);
    let state = screen.initial_state();
    let get = |k: &str| state.get(k).unwrap_or_else(|| panic!("no initial state `{k}`: {state:?}"));
    assert_eq!(get("Counter_0__n").int_value(), 3);
    assert_eq!(get("Counter_1__n").int_value(), 7);
    assert!(state.get("n").is_none(), "{state:?}");
    // The typed command writes and reads this instance's key.
    for (id, key) in [("c3", "Counter_0__n"), ("c7", "Counter_1__n")] {
        assert_eq!(set_state_keys(&screen, id), [key]);
        assert!(set_state_value(&screen, id).contains(&format!("id:{key}")), "{id}");
    }
}

#[test]
fn test_a_parent_and_its_child_both_declaring_open_keep_two_states() {
    // `Panel` renders `Chevron`; both call their state `open`. The child's
    // key nests under the parent's instance, and the parent's reads inside
    // the markup it passes down stay the parent's.
    let tsx = r#"
            function Chevron({ onFlip }) {
                const [open, setOpen] = useState(false);
                return <Button id="chevron" onTap={() => { setOpen(!open); onFlip(); }}>flip</Button>;
            }
            function Panel() {
                const [open, setOpen] = useState(true);
                return (
                    <VStack>
                        <Chevron onFlip={() => setOpen(!open)} />
                        <Text id="body">{open ? "shown" : "hidden"}</Text>
                    </VStack>
                );
            }
            export default function App() {
                return <Box id="root"><Panel /></Box>;
            }
        "#;
    let screen = compile_screen(tsx);
    let keys = state_keys(&screen);
    assert!(keys.contains(&"Panel_0__open".to_owned()), "{keys:?}");
    assert!(keys.contains(&"Panel_0__Chevron_0__open".to_owned()), "{keys:?}");
    assert!(!keys.contains(&"open".to_owned()), "{keys:?}");
    assert_eq!(written_keys(&screen, "chevron"), ["Panel_0__Chevron_0__open", "Panel_0__open"]);
    let atoms = binding_atoms(&node(&screen, "body"), "value");
    assert!(atoms.contains(&"id:Panel_0__open".to_owned()), "{atoms:?}");
}

#[test]
fn test_nested_instances_are_numbered_per_parent_instance() {
    // Two cards of two toggles each: the toggle index counts within its
    // card, and the card's path prefixes it.
    let tsx = r#"
            function Toggle({ id, label }) {
                const [on, setOn] = useState(false);
                return (
                    <VStack>
                        <Button id={id} onTap={() => setOn(!on)}>flip</Button>
                        <Text id={label}>{on ? "on" : "off"}</Text>
                    </VStack>
                );
            }
            function Card({ first, firstLabel, second, secondLabel }) {
                return (
                    <VStack>
                        <Toggle id={first} label={firstLabel} />
                        <Toggle id={second} label={secondLabel} />
                    </VStack>
                );
            }
            export default function App() {
                return (
                    <Box id="root">
                        <Card first="x1" firstLabel="x1-label" second="x2" secondLabel="x2-label" />
                        <Card first="y1" firstLabel="y1-label" second="y2" secondLabel="y2-label" />
                    </Box>
                );
            }
        "#;
    let screen = compile_screen(tsx);
    for (id, key) in [
        ("x1", "Card_0__Toggle_0__on"),
        ("x2", "Card_0__Toggle_1__on"),
        ("y1", "Card_1__Toggle_0__on"),
        ("y2", "Card_1__Toggle_1__on"),
    ] {
        assert_eq!(set_state_keys(&screen, id), [key], "{id}");
        let atoms = binding_atoms(&node(&screen, &format!("{id}-label")), "value");
        assert!(atoms.contains(&format!("id:{key}")), "{id}: {atoms:?}");
    }
    assert_eq!(state_keys(&screen).len(), 4, "{:?}", state_keys(&screen));
}

#[test]
fn test_a_body_helper_reading_instance_state_is_written_out_per_instance() {
    // `report` reads `n` and calls `setN`. Hoisted once into the module it
    // could name only one instance's key, so it is a capture: taken back
    // and written out, with each instance's key, where it is called.
    let tsx = r#"
            function Counter({ id }) {
                const [n, setN] = useState(0);
                function report() { console.log(String(n)); setN(n + 1); }
                return <Button id={id} onTap={report}>report</Button>;
            }
            export default function App() {
                return (
                    <Box id="root">
                        <Counter id="first" />
                        <Counter id="second" />
                    </Box>
                );
            }
        "#;
    let (result, diagnostics) = {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let result = compile_tsx_with_sink_and_profile(
            tsx,
            Path::new("instances.tsx"),
            &mut sink,
            CompilerProfile::Parity,
        );
        (result, sink.diagnostics().to_vec())
    };
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    for (id, key) in [("first", "Counter_0__n"), ("second", "Counter_1__n")] {
        let script = payload(&screen, id);
        assert!(script.contains(&format!("Aether.read(\"{key}\")")), "{id}: {script}");
        assert!(script.contains(&format!("Aether.write(\"{key}\"")), "{id}: {script}");
        assert_valid_js(&script, "a helper written out per instance");
    }
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("function report("), "{module}");
    // No module-wide `const setN` stands for one of the two instances.
    assert!(!module.contains("const setN"), "{module}");
}

#[test]
fn test_session_and_storage_state_of_an_inlined_component_stay_global() {
    // `useSession` / `useStorage` name a store shared on purpose: every
    // instance reads and writes the one key.
    let tsx = r#"
            function Prefs({ id }) {
                const [theme, setTheme] = useSession("light");
                const [draft, setDraft] = useStorage("");
                return <Button id={id} onTap={() => { setTheme("dark"); setDraft("x"); }}>save</Button>;
            }
            export default function App() {
                return (
                    <Box id="root">
                        <Prefs id="p1" />
                        <Prefs id="p2" />
                    </Box>
                );
            }
        "#;
    let screen = compile_screen(tsx);
    for id in ["p1", "p2"] {
        assert_eq!(set_state_keys(&screen, id), ["session.theme", "storage.draft"], "{id}");
    }
}

#[test]
fn test_component_state_inside_repeater_emits_ae1090_warning() {
    let tsx = r#"
        function Row({ title }) {
            const [open, setOpen] = useState(false);
            return <Button onTap={() => setOpen(!open)}>{title}</Button>;
        }
        export default function App() {
            const [items] = useState([{ id: "1", title: "A" }]);
            return (
                <Box id="root">
                    {items.map((item) => <Row title={item.title} />)}
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("repeater_state.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1090").collect();
    assert_eq!(warnings.len(), 1, "{:?}", sink.diagnostics());
    assert!(warnings[0].message.contains("`open` in `<Row>`"), "{}", warnings[0].message);
}

#[test]
fn test_component_state_inside_keyed_repeater_auto_scopes_by_row_key() {
    let tsx = r#"
        function Row({ title }) {
            const [open, setOpen] = useState(false);
            return (
                <Box>
                    <Button id="btn" onTap={() => setOpen(!open)}>{title}</Button>
                    <Text id="status">{open ? "open" : "closed"}</Text>
                </Box>
            );
        }
        export default function App() {
            const [items] = useState([
                { id: "r1", title: "First" },
                { id: "r2", title: "Second" },
            ]);
            return (
                <Box id="root">
                    {items.map((item) => <Row key={item.id} title={item.title} />)}
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("keyed_repeater_state.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1090").collect();
    assert!(warnings.is_empty(), "keyed repeater must not emit AE1090: {warnings:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let row_state =
        screen.initial_state().get("Row_0__open").expect("Row_0__open in initial_state");
    assert!(row_state.has_struct_value(), "expected empty map seed for Row_0__open: {row_state:?}");
    assert_eq!(set_state_keys(&screen, "btn"), ["Row_0__open"]);
    let status_atoms = binding_atoms(&node(&screen, "status"), "value");
    assert!(status_atoms.contains(&"id:Row_0__open".to_owned()), "{status_atoms:?}");
    assert!(status_atoms.contains(&"fn:??".to_owned()), "{status_atoms:?}");
}

#[test]
fn test_keyed_repeater_state_read_or_written_by_a_script_is_refused() {
    // Per-row state lives in one map keyed by the row's key. A typed
    // handler addresses its row's entry; a script cannot name the row, and
    // `Aether.read` / `Aether.write` would see or replace every row's value.
    let tsx = r#"
        function Row({ title }) {
            const [open, setOpen] = useState(false);
            return (
                <Box>
                    <Button id="btn" onTap={() => { if (open) { alert([title] as any); } setOpen(!open); }}>{title}</Button>
                    <Text id="status">{open ? "open" : "closed"}</Text>
                </Box>
            );
        }
        export default function App() {
            const [items] = useState([{ id: "r1", title: "First" }]);
            return (
                <Box id="root">
                    {items.map((item) => <Row key={item.id} title={item.title} />)}
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("keyed_repeater_script.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(
        sink.diagnostics()
            .iter()
            .any(|d| d.message.contains("per-row state of a keyed repeater item")),
        "{:?}",
        sink.diagnostics()
    );
}
