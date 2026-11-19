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

//! JSX text: character entities, numeric literals' display text, and which inline values
//! and adjacent static children join into one text node.
//!
//! Split out of `lower/tests/element.rs`; a child of `lower/tests.rs`, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn a_numeric_literal_reads_as_its_display_text_whether_borrowed_or_printed() {
    // `number_text` borrows the source when the literal is spelled the way
    // `f64::Display` prints it and prints the value otherwise; either way
    // the text must be byte-for-byte what `to_string()` gave before (5.7).
    let borrowed = [
        "0",
        "1",
        "12",
        "100",
        "0.5",
        "12.75",
        "0.1",
        "3.14159",
        "0.000001",
        "4.35",
        "2.675",
        "123456789012345",
    ];
    let printed = [
        "1.0",
        "1.50",
        "10.10",
        "0.0",
        "1e3",
        "1E3",
        "1e21",
        "1e-7",
        "0.1e1",
        ".5",
        "5.",
        "0x10",
        "0b101",
        "0o17",
        "1_000",
        "1234567890123456",
        "1000000000000000",
        "0.30000000000000004",
        "9007199254740993",
        "123456789012345678",
    ];
    let allocator = Allocator::default();
    for (literal, expect_borrowed) in
        borrowed.iter().map(|l| (*l, true)).chain(printed.iter().map(|l| (*l, false)))
    {
        let source: &str = allocator.alloc_str(&format!("x = {literal};"));
        let program = Parser::new(&allocator, source, SourceType::default()).parse().program;
        let Some(Statement::ExpressionStatement(statement)) = program.body.first() else {
            panic!("{literal}: not an expression statement")
        };
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            panic!("{literal}: not an assignment")
        };
        let Expression::NumericLiteral(n) = &assignment.right else {
            panic!("{literal}: not a numeric literal")
        };
        let text = number_text(n);
        assert_eq!(text, n.value.to_string(), "{literal}");
        assert_eq!(
            matches!(text, Cow::Borrowed(_)),
            expect_borrowed,
            "{literal}: borrowed only when spelled as it prints"
        );
    }
}

#[test]
fn jsx_text_decodes_html_character_entities() {
    let tsx = r#"
        export default function EntityDemo() {
            return (
                <div>
                    <p>
                        The &lt;ThreeLive&gt; &amp; &apos;canvas&apos; &#x2014; &#65;
                    </p>
                    <p>
                        Prefix <code>&lt;CameraView&gt;</code> suffix
                    </p>
                </div>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let p1 = root.children().get(0).unwrap();
    assert_eq!(p1.text_value().to_str().unwrap(), "The <ThreeLive> & 'canvas' \u{2014} A");

    let p2 = root.children().get(1).unwrap();
    assert_eq!(p2.text_value().to_str().unwrap(), "Prefix <CameraView> suffix");
    assert_eq!(p2.styled_runs().len(), 1);
    let run = p2.styled_runs().get(0).unwrap();
    assert_eq!(run.start_index(), 7);
    assert_eq!(run.length(), 12);
}

#[test]
fn inline_values_join_their_text_but_markup_and_render_nothing_values_do_not() {
    let tsx = r#"
            export default function Feed() {
                const [items, setItems] = useState([{ id: 1, at: '4m' }]);
                const [open, setOpen] = useState(false);
                const n = 3;
                return (
                    <div>
                        <div>Reported {items[0].at} ago</div>
                        <div>Count: {n.toFixed(0)} items</div>
                        <div>Open: {open && 'yes'}</div>
                        <div>Rows {items.map((it) => <span key={it.id}>{it.at}</span>)}</div>
                        <div>{items.length}</div>
                    </div>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let child = |i: usize| root.children().get(i).unwrap();
    // `Reported {at} ago`: one bound text node.
    assert_eq!(child(0).children().len(), 1);
    assert!(!child(0).children().get(0).unwrap().state_bindings().is_empty());
    // A formatting call is a value too.
    assert_eq!(child(1).children().len(), 1);
    // `&&` can render nothing, and `.map` renders markup: neither joins the text.
    assert!(child(2).children().len() >= 2);
    assert!(child(3).children().len() >= 2);
    // A value with no text around it lowers as before.
    assert_eq!(child(4).children().len(), 1);
}

#[test]
fn adjacent_static_children_of_a_container_join_into_one_text_node() {
    let tsx = r#"
            export default function CameraSwitch() {
                const [side, setSide] = useState('back');
                return (
                    <VStack>
                        <Button onClick={() => setSide('front')}>
                            Switch to {side === 'back' ? 'Front' : 'Back'}{' '}
                            Camera
                        </Button>
                        <Box>
                            {'a'}{1}
                            {/* a comment renders nothing */}
                            b
                            <Text>x</Text>
                            {' '}
                        </Box>
                    </VStack>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let texts = |node: layout_rust_proto::UINodeView<'_>| -> Vec<String> {
        node.children()
            .iter()
            .map(|c| {
                if c.state_bindings().is_empty() {
                    c.text_value().to_str().unwrap().to_owned()
                } else {
                    "<bound>".to_owned()
                }
            })
            .collect()
    };

    // Text and the inline value between it are one text node bound to their
    // concatenation, as the browser draws them on one line.
    let button = root.children().get(0).unwrap();
    assert_eq!(button.r#type(), layout_rust_proto::NodeType::Button);
    assert_eq!(texts(button), ["<bound>"]);
    let text = button.children().get(0).unwrap();
    let bound = format!("{:?}", text.state_bindings().get(0).unwrap().ast());
    assert!(bound.contains("Switch to ") && bound.contains(" Camera"), "{bound}");

    // Literals, a comment and text join until an element ends the run.
    let boxed = root.children().get(1).unwrap();
    assert_eq!(texts(boxed), ["a1b", "x", " "]);
    assert!(boxed.children().iter().all(|c| c.r#type() == layout_rust_proto::NodeType::Text));
}
