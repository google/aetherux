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

//! Lowerings that keep what the browser renders: a `<button>` laid out as a column, a repeater
//! over a reordered collection, and a ternary of filters over copies of one list.
#![cfg(test)]

use super::*;

/// A `<button>` styled as a column (or holding block content) is a pressable box with button
/// semantics, as in the browser: a `BUTTON` draws its children in one centered row on every
/// client. Form and `disabled` buttons keep the `BUTTON`.
#[test]
fn test_column_html_button_lowers_to_pressable_box() {
    let tsx = r#"
            export default function Rates() {
                const [apy, setApy] = useState(0.04);
                return (
                    <VStack>
                        <button
                            onClick={() => setApy(0.07)}
                            style={{ width: 116, height: 44, display: 'flex', flexDirection: 'column', alignItems: 'center' }}
                        >
                            <span>7% Balanced</span>
                            <span>Index / Blended</span>
                        </button>
                        <button onClick={() => setApy(0.1)}>
                            <div>10%</div>
                        </button>
                        <button onClick={() => setApy(0.04)} style={{ flexDirection: 'row' }}>
                            <span>4%</span>
                            <span>Bonds</span>
                        </button>
                        <button type="submit" style={{ flexDirection: 'column' }}>
                            <span>Save</span>
                        </button>
                        <button disabled style={{ flexDirection: 'column' }}>
                            <span>Off</span>
                        </button>
                        <Button style={{ flexDirection: 'column' }}>Component</Button>
                        <form>
                            <button style={{ flexDirection: 'column' }}><span>Send</span></button>
                            <button type="button" style={{ flexDirection: 'column' }}><span>Help</span></button>
                        </form>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let kids: Vec<_> = root.children().iter().collect();
    assert_eq!(kids.len(), 7);

    for (i, boxed) in [(0, true), (1, true), (2, false), (3, false), (4, false), (5, false)] {
        let n = &kids[i];
        assert_eq!(n.a11y_role().to_str().unwrap(), "button", "child {i}");
        if boxed {
            assert_eq!(n.r#type(), layout_rust_proto::NodeType::Box, "child {i}");
            assert_eq!(n.semantic_tag(), SemanticTag::Button, "child {i}");
            assert_eq!(n.actions().len(), 1, "child {i}: the click still fires");
            assert_eq!(n.actions().get(0).unwrap().trigger().to_str().unwrap(), TRIGGER_CLICK);
        } else {
            assert_eq!(n.r#type(), layout_rust_proto::NodeType::Button, "child {i}");
        }
    }
    assert_eq!(kids[0].children().len(), 2, "both labels stay children of the box");
    assert_eq!(kids[3].button_type(), layout_rust_proto::ButtonType::Submit);
    // In a form, an untyped button submits it (HTML's default type), so it stays a `BUTTON`;
    // `type="button"` does not.
    let form: Vec<_> = kids[6].children().iter().collect();
    assert_eq!(form[0].r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(form[0].button_type(), layout_rust_proto::ButtonType::Submit);
    assert_eq!(form[1].r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(form[1].semantic_tag(), SemanticTag::Button);
}

/// A collection a repeater reorders or extends (`.sort`, `.reverse`, `.concat`) is computed as a
/// whole: binding the root would render `items` unsorted.
#[test]
fn test_repeater_over_reordered_collection_is_computed_whole() {
    for chain in [
        "items.slice().sort((a, b) => a - b)",
        "[...items].sort((a, b) => a - b)",
        "items.slice().reverse()",
        "items.filter((x) => x > 5).sort((a, b) => b - a)",
    ] {
        let tsx = format!(
            r#"
            export default function Sorted() {{
                const [items, setItems] = useState([30, 10, 20]);
                return (
                    <VStack>
                        {{{chain}.map((x) => <Text key={{x}}>{{`v${{x}}`}}</Text>)}}
                    </VStack>
                );
            }}
        "#
        );
        let pb_bytes = compile_str(&tsx).unwrap_or_else(|e| panic!("{chain}: {e:?}"));
        let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
        let each = screen.root().children().get(0).unwrap();
        let key = each.repeater().items_state_key().to_str().unwrap().to_string();
        assert_ne!(key, "items", "{chain}: binding the root drops the reordering");
        assert!(key.starts_with("__ae_derived"), "{chain}: {key}");
        assert!(!each.repeater().has_filter(), "{chain}: the filter is in the computed list");
    }
}

/// A ternary choosing between filters of copies of one list (`[...xs].filter(a)` or `[...xs]`)
/// filters that list by the chosen predicate.
#[test]
fn test_ternary_of_filters_over_spread_copies_is_one_predicate() {
    let tsx = r#"
            export default function Flights() {
                const [mode, setMode] = useState(0);
                const [flights, setFlights] = useState([{ stops: 0, price: 400 }, { stops: 1, price: 500 }]);
                const shown = mode === 1
                    ? [...flights].filter((f) => f.stops === 0)
                    : mode === 2
                        ? [...flights].filter((f) => f.price < 450)
                        : [...flights];
                return (
                    <VStack>
                        {shown.map((f) => <Text>{f.price}</Text>)}
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("flights.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|e| panic!("{e:?}: {:?}", sink.diagnostics()));
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1044"),
        "{:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.repeater().items_state_key().to_str().unwrap(), "flights");
}

/// A constant list the compiler cannot unroll -- filtered by state, then sorted -- is computed
/// as a whole for the repeater rather than refused (`AE1058`): a repeater cannot read a constant
/// from state.
#[test]
fn test_repeater_over_state_filtered_constant_is_computed_whole() {
    let tsx = r#"
            const FLIGHTS = [{ id: 1, stops: 0, price: 400 }, { id: 2, stops: 1, price: 300 }];
            export default function Fares() {
                const [nonstop, setNonstop] = useState(false);
                const filtered = FLIGHTS.filter((f) => {
                    if (nonstop) return f.stops === 0;
                    return true;
                });
                const sorted = [...filtered].sort((a, b) => a.price - b.price);
                return (
                    <VStack>
                        {sorted.map((f) => <Text key={f.id}>{f.price}</Text>)}
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).unwrap_or_else(|e| panic!("{e:?}"));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let first = screen.root().children().get(0).unwrap();
    // Unrolled at compile time (sorted, each row guarded by the filter), or a repeater over the
    // computed list; never a repeater reading the constant from state.
    if first.r#type() == layout_rust_proto::NodeType::Each {
        let key = first.repeater().items_state_key().to_str().unwrap().to_string();
        assert!(key.starts_with("__ae_derived"), "{key}");
    } else {
        assert_eq!(first.text_value().to_str().unwrap(), "300", "sorted by price");
    }
}

/// A constant list concatenated with state renders through a repeater over the computed list.
#[test]
fn test_unrollable_constant_lists_with_inline_callbacks_render_computed() {
    for tsx in [
        r#"
        const ITEMS = ['a', 'b'];
        export default function D() {
            const [more] = useState(['c']);
            return (<VStack>{ITEMS.concat(more).map(x => <Text key={x}>{x}</Text>)}</VStack>);
        }"#,
    ] {
        let pb_bytes = compile_str(tsx).unwrap_or_else(|e| panic!("{e:?}"));
        let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
        let each = screen.root().children().get(0).unwrap();
        assert_eq!(each.r#type(), layout_rust_proto::NodeType::Each);
        let key = each.repeater().items_state_key().to_str().unwrap().to_string();
        assert!(key.starts_with("__ae_derived"), "{key}");
    }
}
