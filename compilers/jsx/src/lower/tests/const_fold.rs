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

//! What is known at build time stays at build time: constant bindings fold
//! to their value (static text, no binding), render conditions decided by a
//! constant render their branch alone, and a script's reads of constants the
//! script module does not carry (component registries, arrays holding
//! markup) fold to the value read or bring the constant back without its
//! markup.
#![cfg(test)]

use super::*;

fn compiled(tsx: &str) -> (UIScreen, Vec<AetherDiagnostic>) {
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("demo.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    (UIScreen::parse(&pb).expect("Protobuf parse failed"), sink.diagnostics().to_vec())
}

fn is_guarded(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER)
}

#[test]
fn constant_bindings_become_static_text() {
    let (screen, _) = compiled(
        r#"
        const ITEMS = ['item_1', 'item_3'];
        export default function D() {
            return (
                <VStack id="root">
                    {ITEMS.map((id, i) => (
                        <Text key={id}>{id === 'item_1' ? 'Coffee Maker' : id === 'item_2' ? 'Earbuds' : 'Keyboard'}</Text>
                    ))}
                    <Text id="sum">{`Total: ${2 * 3 + 1}`}</Text>
                    <Text id="cmp">{1 < 2 ? 'yes' : 'no'}</Text>
                </VStack>
            );
        }"#,
    );
    let root = screen.root();
    let texts: Vec<String> =
        root.children().iter().map(|c| c.text_value().to_str().unwrap().to_owned()).collect();
    assert_eq!(texts, ["Coffee Maker", "Keyboard", "Total: 7", "yes"]);
    for child in root.children().iter() {
        assert!(child.state_bindings().is_empty(), "{child:?}");
    }
}

#[test]
fn render_conditions_decided_by_a_constant_render_one_branch_unguarded() {
    let (screen, _) = compiled(
        r#"
        const SHOW = true;
        const COUNT = 0;
        export default function D() {
            const [on] = useState(false);
            return (
                <VStack id="root">
                    {SHOW ? <Text id="shown">a</Text> : <Text id="hidden">b</Text>}
                    {!SHOW && <Text id="never">c</Text>}
                    {COUNT && <Text id="zero_guard">d</Text>}
                    {'x' === 'x' && <Text id="always">e</Text>}
                    {on ? <Text id="on">f</Text> : null}
                </VStack>
            );
        }"#,
    );
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_owned()).collect();
    // `COUNT && …` renders `0`, as React does: a text node, not the branch.
    assert_eq!(ids.len(), 4, "{ids:?}");
    assert_eq!(ids[0], "shown");
    assert_eq!(root.children().get(1).unwrap().text_value().to_str().unwrap(), "0");
    assert_eq!(ids[2], "always");
    assert_eq!(ids[3], "on");
    for i in 0..3 {
        assert!(!is_guarded(&root.children().get(i).unwrap()), "{ids:?}");
    }
    assert!(is_guarded(&root.children().get(3).unwrap()));
}

#[test]
fn handler_reads_of_a_stripped_constant_fold_to_the_value_read() {
    let (screen, diags) = compiled(
        r#"
        const TABS = [
            { id: 'a', icon: <Text>i</Text> },
            { id: 'b', icon: <Text>j</Text> },
        ];
        export default function D() {
            const [tab, setTab] = useState('');
            return (
                <VStack id="root">
                    {TABS.map((t) => (
                        <Button key={t.id} onClick={() => { setTab(TABS[0].id + TABS.length); console.log(tab); }}>{t.icon}</Button>
                    ))}
                </VStack>
            );
        }"#,
    );
    assert!(!diags.iter().any(|d| d.code == "AE2106"), "{diags:?}");
    let button = screen.root().children().get(0).unwrap();
    let script = button.actions().get(0).unwrap().script_payload().to_str().unwrap().to_owned();
    assert!(script.contains("\"a\" + 2"), "{script}");
    assert!(!script.contains("TABS"), "{script}");
    // Nothing reads the constant at runtime, so the module has no copy.
    assert!(!screen.script_module().to_str().unwrap().contains("TABS"));
}

#[test]
fn a_whole_value_read_brings_the_constant_back_without_its_markup() {
    let (screen, diags) = compiled(
        r#"
        const TABS = [
            { id: 'a', icon: <Text>i</Text> },
            { id: 'b', icon: <Text>j</Text> },
        ];
        export default function D() {
            const [tab, setTab] = useState('');
            return (
                <VStack id="root">
                    {TABS.map((t) => (
                        <Button key={t.id} onClick={() => { const next = TABS.find((x) => x.id !== tab); setTab(next.id); }}>{t.icon}</Button>
                    ))}
                </VStack>
            );
        }"#,
    );
    assert!(!diags.iter().any(|d| d.code == "AE2106"), "{diags:?}");
    let button = screen.root().children().get(0).unwrap();
    let script = button.actions().get(0).unwrap().script_payload().to_str().unwrap().to_owned();
    assert!(script.contains("Aether.helpers.TABS"), "{script}");
    let module = screen.script_module().to_str().unwrap().to_owned();
    assert!(module.contains("TABS"), "{module}");
    assert!(module.contains("icon:null"), "{module}");
    assert!(!module.contains("<Text"), "{module}");
}

#[test]
fn a_handler_reading_markup_out_of_a_constant_is_reported() {
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(
        r#"
        const TABS = [{ id: 'a', icon: <Text>i</Text> }];
        export default function D() {
            const [v, setV] = useState(null);
            return (
                <VStack id="root">
                    {TABS.map((t) => (
                        <Button key={t.id} onClick={() => { setV(TABS[0].icon); console.log(v); }}>{t.icon}</Button>
                    ))}
                </VStack>
            );
        }"#,
        Path::new("demo.tsx"),
        &mut sink,
    );
    assert!(
        sink.diagnostics()
            .iter()
            .any(|d| d.code == "AE2106" && d.message.contains("only at build time")),
        "{:?}",
        sink.diagnostics()
    );
}
