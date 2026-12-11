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

//! JSX values and render conditions: JSX variables and fragments, ternaries and `&&`
//! children, values that render nothing, and the order nodes take their ids in.
//!
//! Split out of `lower/tests/element.rs`; a child of `lower/tests.rs`, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_jsx_variable_inlining() {
    let tsx = r#"
            export default function App() {
                const headerContent = (
                    <HStack>
                        <Text>Studio Header</Text>
                    </HStack>
                );

                const footerContent = <Box><Text>Footer</Text></Box>;

                return (
                    <VStack>
                        {headerContent}
                        <Box><Text>Body</Text></Box>
                        {footerContent}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 3);

    let header = root.children().get(0).unwrap();
    assert_eq!(header.r#type(), NodeType::Stack);
    assert_eq!(header.children().len(), 1);
    let header_text = header.children().get(0).unwrap();
    assert_eq!(header_text.text_value().to_str().unwrap(), "Studio Header");

    let body = root.children().get(1).unwrap();
    assert_eq!(body.r#type(), NodeType::Box);

    let footer = root.children().get(2).unwrap();
    assert_eq!(footer.r#type(), NodeType::Box);
    assert_eq!(footer.children().len(), 1);
    let footer_text = footer.children().get(0).unwrap();
    assert_eq!(footer_text.text_value().to_str().unwrap(), "Footer");
}

#[test]
fn test_jsx_variable_return_direct() {
    let tsx = r#"
            export default function App() {
                const mainLayout = (
                    <VStack>
                        <Text>Main Layout</Text>
                    </VStack>
                );
                return mainLayout;
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 1);
    let text = root.children().get(0).unwrap();
    assert_eq!(text.text_value().to_str().unwrap(), "Main Layout");
}

#[test]
fn test_jsx_fragment_variable_inlining() {
    let tsx = r#"
            export default function App() {
                const navItems = (
                    <>
                        <Text>Item 1</Text>
                        <Text>Item 2</Text>
                    </>
                );
                return (
                    <VStack>
                        {navItems}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    // A fragment adds no node: its children are the stack's own items.
    assert_eq!(root.children().len(), 2);
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "Item 1");
    assert_eq!(root.children().get(1).unwrap().text_value().to_str().unwrap(), "Item 2");
}

#[test]
fn test_fragments_add_no_node_wherever_they_are_written() {
    // `<>`, `<Fragment>` and `<React.Fragment key>` splice their children
    // into the parent: a stack, a repeater row template, the screen root, a
    // component's return; an `<option>` in a fragment still folds into its
    // picker.
    let tsx = r#"
            import React, { Fragment } from "react";
            function Pair({ a }) {
                return <><Text id="p1">{a}</Text><Text id="p2">{a}</Text></>;
            }
            export default function App() {
                const [items] = useState([{ id: "x" }]);
                const [v, setV] = useState("a");
                return (
                    <HStack id="root">
                        <Fragment><Text id="f1">f1</Text><Text id="f2">f2</Text></Fragment>
                        <Pair a="q" />
                        {items.map((it) => (
                            <React.Fragment key={it.id}>
                                <Text>head</Text>
                                <Text>body</Text>
                            </React.Fragment>
                        ))}
                        <select id="pick" value={v} onChange={(e) => setV(e.target.value)}>
                            <><option value="a">A</option><option value="b">B</option></>
                        </select>
                    </HStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_owned()).collect();
    assert_eq!(&ids[..4], ["f1", "f2", "p1", "p2"], "{ids:?}");
    let each = root.children().get(4).unwrap();
    assert_eq!(each.r#type(), NodeType::Each, "{root:?}");
    assert_eq!(each.children().len(), 2, "{each:?}");
    assert!(each.children().iter().all(|c| c.r#type() == NodeType::Text), "{each:?}");
    let picker = root.children().get(5).unwrap();
    assert_eq!(picker.children().len(), 0, "{picker:?}");
    assert_eq!(picker.select_options().len(), 2, "{picker:?}");
}

#[test]
fn test_jsx_variable_conditional_logical_and() {
    let tsx = r#"
            export default function App() {
                const [showBanner, setShowBanner] = useState(true);
                const banner = (
                    <Box>
                        <Text>Special Offer</Text>
                    </Box>
                );
                return (
                    <VStack>
                        {showBanner && banner}
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Stack);
    assert_eq!(root.children().len(), 1);
    let banner_node = root.children().get(0).unwrap();
    assert_eq!(banner_node.r#type(), NodeType::Box);
    assert_eq!(banner_node.children().len(), 1);
    assert_eq!(
        banner_node.children().get(0).unwrap().text_value().to_str().unwrap(),
        "Special Offer"
    );
    let has_cond = banner_node
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER);
    assert!(has_cond);
}

#[test]
fn test_dynamic_ternary_child_keeps_both_branches() {
    let tsx = r#"
            export default function App() {
                const [open, setOpen] = useState(false);
                return (
                    <VStack>
                        {open ? <Text>Shown</Text> : <Text>Hidden</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2, "both branches must survive: {root:?}");

    let shown = root.children().get(0).unwrap();
    let hidden = root.children().get(1).unwrap();
    assert_eq!(shown.text_value().to_str().unwrap(), "Shown");
    assert_eq!(hidden.text_value().to_str().unwrap(), "Hidden");

    let shown_conds = render_conditions(&shown);
    assert_eq!(shown_conds.len(), 1, "one render condition on the consequent");
    let hidden_conds = render_conditions(&hidden);
    assert_eq!(
        hidden_conds,
        vec![Some(("!_".to_string(), 1))],
        "the alternate is guarded by the negated test"
    );

    // The negation wraps exactly the consequent's condition.
    let shown_ast = format!("{:?}", shown.state_bindings().get(0).unwrap().ast());
    let negated = hidden.state_bindings().get(0).unwrap().ast();
    let operand = format!("{:?}", negated.call_expr().args().get(0).unwrap());
    assert_eq!(operand, shown_ast);
}

#[test]
fn test_ternary_with_a_null_branch_guards_the_other() {
    let tsx = r#"
            export default function App() {
                const [open, setOpen] = useState(false);
                return (
                    <VStack>
                        {open ? <Text>Shown</Text> : null}
                        {open ? null : <Text>Hidden</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let shown = root.children().get(0).unwrap();
    let hidden = root.children().get(1).unwrap();
    assert_eq!(shown.text_value().to_str().unwrap(), "Shown");
    assert_eq!(render_conditions(&shown).len(), 1);
    assert_ne!(render_conditions(&shown)[0], Some(("!_".to_string(), 1)));
    assert_eq!(hidden.text_value().to_str().unwrap(), "Hidden");
    assert_eq!(render_conditions(&hidden), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn test_nested_render_conditions_fold_into_one_binding() {
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(false);
                return (
                    <VStack>
                        {a ? (b && <Text>Both</Text>) : <Text>Not a</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let both = root.children().get(0).unwrap();
    assert_eq!(both.text_value().to_str().unwrap(), "Both");
    // One binding, `a && b`, not two `conditional_render` entries: the
    // renderers only honour the first one on a node.
    assert_eq!(render_conditions(&both), vec![Some(("_&&_".to_string(), 2))]);
    let not_a = root.children().get(1).unwrap();
    assert_eq!(render_conditions(&not_a), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn test_static_ternary_still_picks_a_branch_at_compile_time() {
    let tsx = r#"
            export default function App() {
                const show = true;
                const label = "";
                return (
                    <VStack>
                        {show ? <Text>A</Text> : <Text>B</Text>}
                        {label ? <Text>C</Text> : <Text>D</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let a = root.children().get(0).unwrap();
    let d = root.children().get(1).unwrap();
    assert_eq!(a.text_value().to_str().unwrap(), "A");
    assert_eq!(d.text_value().to_str().unwrap(), "D");
    assert!(render_conditions(&a).is_empty(), "a compile-time choice needs no runtime guard");
    assert!(render_conditions(&d).is_empty());
}

#[test]
fn test_component_and_repeater_bodies_may_render_two_nodes() {
    let tsx = r#"
            function Badge({ on }) {
                return on ? <Text>On</Text> : <Text>Off</Text>;
            }
            export default function App() {
                const [on, setOn] = useState(true);
                const [items] = useState([{ done: true }, { done: false }]);
                return (
                    <VStack>
                        <Badge on={on} />
                        {items.map(item => item.done ? <Text>done</Text> : <Text>todo</Text>)}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(
        root.children().len(),
        3,
        "Badge renders two guarded nodes into its parent, plus the list: {root:?}"
    );
    let on = root.children().get(0).unwrap();
    let off = root.children().get(1).unwrap();
    assert_eq!(on.text_value().to_str().unwrap(), "On");
    assert_eq!(off.text_value().to_str().unwrap(), "Off");
    assert_eq!(render_conditions(&on).len(), 1);
    assert_eq!(render_conditions(&off), vec![Some(("!_".to_string(), 1))]);
    // Each node the component call rendered is a component subtree with its own content LFH.
    assert_eq!(on.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(on));
    assert_eq!(off.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(off));
    assert_ne!(on.lfh(), off.lfh(), "different subtrees, different LFHs");

    let list = root.children().get(2).unwrap();
    assert_eq!(list.r#type(), NodeType::Each);
    assert_eq!(list.children().len(), 2, "the repeater template keeps both rows");
    assert_eq!(
        render_conditions(&list.children().get(1).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

#[test]
fn test_screen_root_ternary_is_boxed() {
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                return ready ? <Text>Ready</Text> : <Text>Loading</Text>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box, "a screen needs one root node");
    assert_eq!(root.children().len(), 2);
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "Ready");
    assert_eq!(
        render_conditions(&root.children().get(1).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

/// The ids of `node` and everything under it, in document order.
fn ids_in_document_order(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    out.push(node.id().to_str().unwrap().to_string());
    for child in node.children().iter() {
        ids_in_document_order(&child, out);
    }
}

#[test]
fn node_ids_follow_the_order_nodes_join_the_tree() {
    // 5.6: a node takes its id as it is emitted under its parent, before
    // its children -- the numbering the bottom-up build produced by
    // assigning ids before recursing.
    let tsx = r#"
            export default function App() {
                return (
                    <VStack>
                        <Text>a</Text>
                        <Box><Text>b</Text></Box>
                        <Text>c</Text>
                    </VStack>
                );
            }
        "#;
    let expected = |seq: usize| -> String {
        let mut buf = [0u8; 8];
        aether_common::base62::node_id_seq(b"/index", seq, &mut buf).to_string()
    };
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut ids = Vec::new();
    ids_in_document_order(&screen.root(), &mut ids);
    assert_eq!(ids, [expected(1), expected(2), expected(3), expected(4), expected(5)]);

    // The screen's wrapper box is the exception: it exists only once the
    // body has rendered a second node, and is numbered after both.
    let tsx = r#"
            export default function App() {
                const [ready, setReady] = useState(false);
                return ready ? <Text>Ready</Text> : <Text>Loading</Text>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut ids = Vec::new();
    ids_in_document_order(&screen.root(), &mut ids);
    assert_eq!(ids, [expected(3), expected(1), expected(2)]);
}

#[test]
fn a_screen_that_renders_nothing_has_an_empty_box_root() {
    let tsx = r#"
            export default function App() {
                return null;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let mut buf = [0u8; 8];
    assert_eq!(root.r#type(), NodeType::Box, "{root:?}");
    assert_eq!(
        root.id().to_str().unwrap(),
        aether_common::base62::node_id_seq(b"/index", 1, &mut buf)
    );
    assert_eq!(root.children().len(), 0);
}

#[test]
fn a_component_inlined_at_the_screen_root_stamps_its_lfh_on_what_it_rendered() {
    let expected = |seq: usize| -> String {
        let mut buf = [0u8; 8];
        aether_common::base62::node_id_seq(b"/index", seq, &mut buf).to_string()
    };
    // One node: it is the root itself, no wrapper.
    let tsx = r#"
            function Card() {
                return <Box><Text>hi</Text></Box>;
            }
            export default function App() {
                return <Card />;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.id().to_str().unwrap(), expected(1));
    assert_eq!(root.children().len(), 1, "{root:?}");
    assert!(!root.lfh().is_empty(), "the component's LFH goes on the root it rendered: {root:?}");
    assert!(root.children().get(0).unwrap().lfh().is_empty());

    // Two nodes: the wrapper box is not the component's, its children are.
    let tsx = r#"
            function Badge({ on }) {
                return on ? <Text>On</Text> : <Text>Off</Text>;
            }
            export default function App() {
                const [on, setOn] = useState(true);
                return <Badge on={on} />;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box);
    assert_eq!(root.id().to_str().unwrap(), expected(3));
    assert!(root.lfh().is_empty(), "{root:?}");
    assert_eq!(root.children().len(), 2);
    let on = root.children().get(0).unwrap();
    let off = root.children().get(1).unwrap();
    assert_eq!(on.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(on));
    assert_eq!(off.lfh().to_str().unwrap(), aether_lfh::subtree_lfh(off));
    assert_eq!(render_conditions(&off), vec![Some(("!_".to_string(), 1))]);
}

#[test]
fn a_ternary_branch_that_renders_two_nodes_guards_each_of_them() {
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(false);
                return (
                    <VStack>
                        {a ? (b ? <Text>X</Text> : <Text>Y</Text>) : <Text>Z</Text>}
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3, "{root:?}");
    let texts: Vec<String> =
        root.children().iter().map(|n| n.text_value().to_str().unwrap().to_string()).collect();
    assert_eq!(texts, ["X", "Y", "Z"]);
    // The outer test is conjoined onto both nodes of the consequent -- the
    // first as a copy, the last as the condition itself -- and negated
    // onto the alternate.
    for i in 0..2 {
        let node = root.children().get(i).unwrap();
        assert_eq!(render_conditions(&node), vec![Some(("_&&_".to_string(), 2))], "{node:?}");
    }
    assert_eq!(
        render_conditions(&root.children().get(2).unwrap()),
        vec![Some(("!_".to_string(), 1))]
    );
}

#[test]
fn options_rendered_under_a_condition_still_fold_into_the_picker() {
    // An `<option>` is never a child: whether it came straight from the
    // markup, from an `<optgroup>`, or from an `&&` or ternary, it folds
    // into `select_options`, in document order.
    let tsx = r#"
            export default function App() {
                const [more, setMore] = useState(false);
                return (
                    <select>
                        <option value="a">A</option>
                        {more && <option value="b">B</option>}
                        <optgroup label="G"><option value="c">C</option></optgroup>
                        {more ? <option value="d">D</option> : <option value="e">E</option>}
                    </select>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 0, "{root:?}");
    let options: Vec<(String, String)> = root
        .select_options()
        .iter()
        .map(|o| {
            (o.value().to_str().unwrap().to_string(), o.group_label().to_str().unwrap().to_string())
        })
        .collect();
    let expected = [("a", ""), ("b", ""), ("c", "G"), ("d", ""), ("e", "")];
    assert_eq!(options, expected.map(|(v, g)| (v.to_string(), g.to_string())));
}

#[test]
fn test_boolean_and_null_literals_render_nothing() {
    let tsx = r#"
            export default function App() {
                return (
                    <VStack>
                        {true}
                        {false}
                        {null}
                        <Text>only</Text>
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 1, "{root:?}");
    assert_eq!(root.children().get(0).unwrap().text_value().to_str().unwrap(), "only");
}

#[test]
fn test_function_prop_in_logical_and_renders_element() {
    let tsx = r#"
        function Inner({
            fn,
            namedFn,
            declFn,
            missing,
        }: {
            fn?: () => void;
            namedFn?: () => void;
            declFn?: () => void;
            missing?: () => void;
        }) {
            return (
                <div>
                    {fn && <p>inline arrow</p>}
                    {namedFn && <p>named arrow</p>}
                    {declFn && <p>function decl</p>}
                    {!fn && <p>negated arrow</p>}
                    {missing && <p>omitted prop</p>}
                    {0 && <p>zero</p>}
                </div>
            );
        }

        export default function Probe() {
            const onNamed = () => {};
            function onDecl() {}
            return <Inner fn={() => {}} namedFn={onNamed} declFn={onDecl} />;
        }
    "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let texts: Vec<String> = root
        .children()
        .iter()
        .map(|c| c.text_value().to_str().unwrap().to_string())
        .collect();
    assert_eq!(texts, vec!["inline arrow", "named arrow", "function decl", "0"]);
    for i in 0..3 {
        let child = root.children().get(i).unwrap();
        assert!(
            render_conditions(&child).is_empty(),
            "function-prop guard should fold away at compile time: {child:?}"
        );
    }
}
