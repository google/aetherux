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

//! Prop and local bindings: destructuring folds and paths, rest elements, string props.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_destructuring_a_literal_folds_at_build_time() {
    // Bucket (a). The value is right there, so there is nothing to
    // re-evaluate and nothing to emit -- `width` becomes the number 320.
    // Nested patterns fall out of the same walk.
    let tsx = r#"
            export default function Grid() {
                const { width, layout: { columns } } = { width: 320, layout: { columns: 3 } };
                return (
                    <Box id="root">
                        <Text>{width}</Text>
                        <Text>{columns}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("grid.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(offenders.is_empty(), "Destructuring a literal must bind every name: {:?}", offenders);
    assert!(result.is_ok(), "Destructuring a literal must compile");
}

#[test]
fn test_destructuring_a_replayable_path_binds_every_name() {
    // Bucket (b). `Aether.sys` is a member path, so re-reading it per name
    // is free and side-effect-free -- exactly what the emitted binding
    // would do anyway. Both names bind; neither is reported.
    let tsx = r#"
            export default function Banner() {
                const { theme, platform } = Aether.sys;
                return (
                    <Box id="root">
                        <Text>{theme}</Text>
                        <Text>{platform}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("banner.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        offenders.is_empty(),
        "Destructuring a replayable path must bind every name: {:?}",
        offenders
    );
    assert!(result.is_ok(), "Destructuring a member path must compile");
}

#[test]
fn test_destructuring_binds_the_renamed_name_not_the_key() {
    // `const { width: w }` binds `w`. Binding the *key* instead would put
    // the value somewhere the author never named, so `{w}` would resolve
    // to nothing while the compiler reported no problem at all.
    let tsx = r#"
            export default function Sizes() {
                const { width: w } = { width: 42 };
                return (
                    <Box id="root">
                        <Text>{w}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("sizes.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        offenders.is_empty(),
        "A renamed destructured binding must resolve under its new name: {:?}",
        offenders
    );
    assert!(result.is_ok());
}

#[test]
fn test_rest_element_is_reported_as_a_rest_element() {
    // `...rest` collects whatever is left, so there is no build-time path
    // to it -- but that is a different problem from an opaque initializer,
    // and telling the author it is "not available" would leave them
    // guessing at which part of the line to change.
    let tsx = r#"
            export default function Card() {
                const { title, ...rest } = { title: 'Hi', subtitle: 'There' };
                return (
                    <Box id="root">
                        <Text>{title}</Text>
                        <Text>{rest}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("card.tsx"), &mut sink);

    let diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1051" && d.message.contains("rest"))
        .expect("Missing AE1051 for a rest element");
    assert!(
        diag.message.contains("rest element"),
        "A rest element must be reported as one: {:?}",
        diag.message
    );
    // `title` sits next to it in the same pattern and is perfectly
    // reachable. Reporting the whole declaration would be the easy wrong
    // answer.
    let title_reported =
        sink.diagnostics().iter().any(|d| d.code == "AE1051" && d.message.contains("'title'"));
    assert!(!title_reported, "A rest element must not poison the names bound beside it");
}

#[test]
fn test_a_spread_the_compiler_does_not_expand_is_reported() {
    // Three shapes the compiler cannot expand -- a spread on an element, a
    // spread on a component of anything but an object literal (or a name
    // bound to one), and `...rest` in a props pattern -- used to be dropped
    // without a finding, so the component rendered with its props unset
    // and nothing said why. Each is `AE1070` now; the two spreads it does
    // expand stay silent, and the rest element is reported once however
    // many times the component is inlined.
    let tsx = r#"
            const DEFAULTS = { title: 'from module' };
            function Card({ title, ...rest }) {
                return <Box id="card"><Text id="t">{title}</Text></Box>;
            }
            export default function App() {
                const [item] = useState({ title: 'x' });
                const literal = { title: 'lit' };
                return (
                    <Box id="root" {...item}>
                        <Card {...item} />
                        <Card {...DEFAULTS} />
                        <Card {...literal} />
                        <Card {...{ title: 'inline' }} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let permissive = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("spread.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    assert!(permissive.is_ok(), "permissive ships the tree: {:?}", sink.diagnostics());
    let findings: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1070")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(findings.len(), 2, "{findings:#?}");
    assert!(
        findings
            .iter()
            .any(|m| m.starts_with("`{...item}` on <Box>") && m.contains("on an element")),
        "{findings:#?}"
    );
    assert!(
        findings
            .iter()
            .any(|m| m.starts_with("`{...item}` on <Card>") && m.contains("cannot enumerate")),
        "{findings:#?}"
    );
    assert!(
        !findings.iter().any(|m| m.contains("{...DEFAULTS}")
            || m.contains("{...literal}")
            || m.contains("{...{")
            || m.contains("...rest")),
        "{findings:#?}"
    );
    for d in sink.diagnostics().iter().filter(|d| d.code == "AE1070") {
        assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error, "{d:?}");
        assert!(d.span.snippet.contains("{..."), "{d:?}");
    }

    // The tree still has the four cards; their `title` is what the spreads
    // that expanded gave them, and unset -- read as state -- otherwise.
    let screen = UIScreen::parse(&permissive.unwrap_or_default()).expect("Protobuf parse failed");
    let cards: Vec<_> = screen.root().children().iter().collect();
    assert_eq!(cards.len(), 4, "{screen:?}");
    assert_eq!(text_of(&cards[1].children().get(0).unwrap()), "from module");
    assert_eq!(text_of(&cards[2].children().get(0).unwrap()), "lit");
    assert_eq!(text_of(&cards[3].children().get(0).unwrap()), "inline");

    // `parity` (the default) refuses an error.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink(tsx, Path::new("spread.tsx"), &mut sink).is_err());
}

#[test]
fn test_string_props_stay_strings() {
    let screen =
        compile_root(r#"<Box zip="02134" ratio="1.50" flag="true" count="7" tone="Seven" />"#);
    let props = screen.root().component_props();
    let text = |k: &str| {
        let v = props.get(k).unwrap_or_else(|| panic!("no prop `{k}`: {props:?}"));
        assert!(v.has_string_value(), "`{k}` was retyped: {v:?}");
        v.string_value().to_str().unwrap().to_string()
    };
    // D5: `zip="02134"` was the integer 2134, `ratio` the double 1.5,
    // `flag` the boolean true.
    assert_eq!(text("zip"), "02134");
    assert_eq!(text("ratio"), "1.50");
    assert_eq!(text("flag"), "true");
    assert_eq!(text("count"), "7");
    assert_eq!(text("tone"), "Seven");
}

// 3.4: a name in a component body stands for what was written where its
// value was written, and a literal it stands for folds wherever it is used.

/// Compiles `tsx` as a trusted route and returns the screen.
fn screen_of(tsx: &str) -> UIScreen {
    let pb = compile_str(tsx).unwrap_or_else(|e| panic!("{e}"));
    UIScreen::parse(&pb).expect("Protobuf parse failed")
}

/// The static text of a `Text` node.
fn text_of(node: &layout_rust_proto::UINodeView<'_>) -> String {
    node.text_value().to_str().unwrap().to_string()
}

#[test]
fn test_literal_props_and_constants_fold_inside_compound_expressions() {
    // `<Card title="hi" n={3} />`: a bare `{title}` was always substituted,
    // but inside `{title + "!"}` the name lowered as the state key `title`
    // -- one nothing writes -- with no diagnostic under any profile, and
    // `{n * 2}`, a parameter default and the route's own constants had the
    // same gap. A literal bound value lowers to the constant the literal
    // itself would have.
    let tsx = r#"
            function Card({ title, n, unit = 'px' }) {
                return <HStack id="card"><Text id="t">{title + "!"}</Text><Text id="n">{n * 2}</Text><Text id="u">{n + unit}</Text></HStack>;
            }
            export default function App() {
                const size = 12;
                const unit = 'em';
                return <VStack id="root"><Card title="hi" n={3} /><Text id="own">{size + unit}</Text></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    let card = root.children().get(0).unwrap();
    assert_eq!(binding_atoms(&card.children().get(0).unwrap(), "value"), vec!["str:hi!"]);
    assert_eq!(binding_atoms(&card.children().get(1).unwrap(), "value"), vec!["str:6"]);
    assert_eq!(binding_atoms(&card.children().get(2).unwrap(), "value"), vec!["str:3px"]);
    assert_eq!(binding_atoms(&root.children().get(1).unwrap(), "value"), vec!["str:12em"]);
}

#[test]
fn test_a_prop_passed_on_through_a_component_is_read_where_it_was_written() {
    // `x` is written twice, as the route's constant and as Mid's. Leaf's
    // `v` is Mid's `val`, which is the route's `x`: each hop is read where
    // it was written, so Mid's own `x` -- the innermost frame when Leaf
    // renders -- is never consulted, and Mid's `{x}` is still Mid's.
    let tsx = r#"
            function Leaf({ v }) { return <Text id="leaf">{v}</Text>; }
            function Mid({ val }) {
                const x = 'mid';
                return <HStack id="mid"><Leaf v={val} /><Text id="mid_x">{x}</Text></HStack>;
            }
            export default function App() {
                const x = 'route';
                return <VStack id="root"><Mid val={x} /></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let mid = screen.root().children().get(0).unwrap();
    assert_eq!(text_of(&mid.children().get(0).unwrap()), "route");
    assert_eq!(text_of(&mid.children().get(1).unwrap()), "mid");
}

#[test]
fn test_a_component_body_does_not_see_the_callers_constants() {
    // The route's `label` is a body constant; `Card` has no `label` of its
    // own, and its `{label}` is the module's. The frames used to be walked
    // as one stack, so Card rendered the route's `label` -- whichever route
    // happened to be inlining it.
    let tsx = r#"
            const label = 'module';
            function Card() { return <Text id="card">{label}</Text>; }
            export default function App() {
                const label = 'route';
                return <VStack id="root"><Card /><Text id="own">{label}</Text></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    assert_eq!(binding_atoms(&root.children().get(0).unwrap(), "value"), vec!["str:module"]);
    assert_eq!(text_of(&root.children().get(1).unwrap()), "route");
}

#[test]
fn test_markup_passed_as_a_prop_reads_its_names_where_it_was_written() {
    // The route passes `<Text>{n}</Text>` into Card, whose own `n` is a
    // constant. The markup is rendered inside Card's tree but read in the
    // route's view: `n` is the route's state, and Card's `{n * 2}` is 5 * 2.
    let tsx = r#"
            function Card({ slot }) {
                const n = 5;
                return <HStack id="card">{slot}<Text id="card_n">{n * 2}</Text></HStack>;
            }
            export default function App() {
                const [n, setN] = useState(0);
                return <VStack id="root"><Card slot={<Text id="slot">{n}</Text>} /></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(binding_atoms(&card.children().get(0).unwrap(), "value"), vec!["id:n"]);
    assert_eq!(binding_atoms(&card.children().get(1).unwrap(), "value"), vec!["str:10"]);
}

#[test]
fn test_same_named_prop_passthrough_in_child_handler() {
    let tsx = r#"
            function Child({ count, setCount }) {
                return (
                    <Button
                        id="btn"
                        onClick={() => {
                            while (false) {}
                            const next = count + 1;
                            setCount(next);
                        }}>
                        Bump
                    </Button>
                );
            }
            export default function App() {
                const [count, setCount] = useState(0);
                return <VStack id="root"><Child count={count} setCount={setCount} /></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let btn = screen.root().children().get(0).unwrap();
    let payload = btn.actions().get(0).unwrap().script_payload().to_str().unwrap().to_string();
    assert!(
        payload.contains("Aether.read(\"count\")"),
        "expected state read for count prop, got: {payload}"
    );
    assert!(
        payload.contains("Aether.write(\"count\""),
        "expected state write for setCount prop, got: {payload}"
    );
}

#[test]
fn test_deep_member_access_on_non_dotted_prop() {
    let tsx = r#"
            function Card({ user }) {
                return <Text id="title">{user.profile.title}</Text>;
            }
            export default function App() {
                const [users, setUsers] = useState([]);
                return <VStack id="root"><Card user={users[0]} /></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let atoms = binding_atoms(&screen.root().children().get(0).unwrap(), "value");
    assert!(
        !atoms.iter().any(|a| a == "id:user.profile.title"),
        "2+ level member access on non-dotted prop must not fall back to literal path: {atoms:?}"
    );
    assert!(
        atoms.iter().any(|a| a == "str:profile") && atoms.iter().any(|a| a == "str:title"),
        "expected indexed accesses for profile and title, got: {atoms:?}"
    );
}

#[test]
fn test_mixed_static_and_dynamic_children_in_text_node() {
    let tsx = r#"
            export default function App() {
                const [name, setName] = useState('World');
                return <VStack id="root"><Text id="greeting">Hello {name}!</Text></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let node = screen.root().children().get(0).unwrap();
    let atoms = binding_atoms(&node, "value");
    assert_eq!(atoms, vec!["fn:_+_", "fn:_+_", "str:Hello ", "id:name", "str:!"]);
}

#[test]
fn test_two_leading_expressions_in_a_text_node_concatenate() {
    // `{a}{b} items` with two numbers: JavaScript makes `"12 items"`, and
    // `a + b + " items"` would make `"3 items"`. The fold is seeded with an
    // empty string when the first two children are both expressions.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(1);
                const [b, setB] = useState(2);
                return <VStack id="root"><Text id="t">{a}{b} items</Text></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let node = screen.root().children().get(0).unwrap();
    let atoms = binding_atoms(&node, "value");
    assert_eq!(
        atoms,
        vec!["fn:_+_", "fn:_+_", "fn:_+_", "str:", "id:a", "id:b", "str: items"],
        "{atoms:?}"
    );
    assert!(every_add_concatenates(&binding_ast(&node, "value")), "{atoms:?}");
}

#[test]
fn test_a_leading_string_or_a_single_expression_in_a_text_node_is_not_reseeded() {
    // A leading string already makes every addition a concatenation, and a
    // lone expression is bound as it is (a number renders as its digits);
    // neither shape grows an empty-string seed.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(1);
                const [b, setB] = useState(2);
                return (
                    <VStack id="root">
                        <Text id="lead">Total: {a}{b}</Text>
                        <Text id="lone">{a}</Text>
                        <Text id="trail">{a} items</Text>
                    </VStack>
                );
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    let lead = root.children().get(0).unwrap();
    assert_eq!(
        binding_atoms(&lead, "value"),
        vec!["fn:_+_", "fn:_+_", "str:Total: ", "id:a", "id:b"]
    );
    assert!(every_add_concatenates(&binding_ast(&lead, "value")));
    let lone = root.children().get(1).unwrap();
    assert_eq!(binding_atoms(&lone, "value"), vec!["id:a"]);
    let trail = root.children().get(2).unwrap();
    assert_eq!(binding_atoms(&trail, "value"), vec!["fn:_+_", "id:a", "str: items"]);
    assert!(every_add_concatenates(&binding_ast(&trail, "value")));
}

#[test]
fn test_component_children_prop_and_spread_attributes() {
    let tsx = r#"
            function Card({ title, children }) {
                return <VStack id="card"><Text id="hdr">{title}</Text>{children}</VStack>;
            }
            export default function App() {
                return (
                    <VStack id="root">
                        <Card {...{ title: 'Spread Title' }}>
                            <Text id="child_body">Inner Child</Text>
                        </Card>
                    </VStack>
                );
            }
        "#;
    let screen = screen_of(tsx);
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(text_of(&card.children().get(0).unwrap()), "Spread Title");
    assert_eq!(text_of(&card.children().get(1).unwrap()), "Inner Child");
}

#[test]
fn test_several_children_render_in_place_in_order() {
    // `children` is whatever the tag holds: one child as itself, several as
    // the list of them. Several used to bind nothing -- only a lone child
    // did -- so `{children}` rendered nothing and the card came out empty.
    // Text and an expression among the children are children too; a
    // comment (`{/* note */}`) and whitespace are not, so a card with a
    // comment beside its one child is still the one-child case.
    let tsx = r#"
            function Card({ children }) {
                return <VStack id="card"><Text id="hdr">Card</Text>{children}</VStack>;
            }
            function Guarded({ children }) {
                return <VStack id="guarded">{children && <Text id="has">has</Text>}</VStack>;
            }
            export default function App() {
                const [n, setN] = useState(0);
                return (
                    <VStack id="root">
                        <Card>
                            <Text id="first">one</Text>
                            two
                            <Text id="third">{n}</Text>
                            {n}
                        </Card>
                        <Card>
                            {/* a note */}
                            <Text id="only">only</Text>
                        </Card>
                        <Guarded><Text id="a">a</Text><Text id="b">b</Text></Guarded>
                    </VStack>
                );
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    let card = root.children().get(0).unwrap();
    let texts: Vec<String> = card.children().iter().map(|c| text_of(&c)).collect();
    assert_eq!(texts, vec!["Card", "one", "two", "", ""], "{card:?}");
    assert_eq!(binding_atoms(&card.children().get(3).unwrap(), "value"), vec!["id:n"]);
    assert_eq!(binding_atoms(&card.children().get(4).unwrap(), "value"), vec!["id:n"]);
    let lone = root.children().get(1).unwrap();
    assert_eq!(lone.children().len(), 2, "{lone:?}");
    assert_eq!(text_of(&lone.children().get(1).unwrap()), "only");
    let guarded = root.children().get(2).unwrap();
    assert_eq!(guarded.children().len(), 1, "{guarded:?}");
    assert_eq!(text_of(&guarded.children().get(0).unwrap()), "has");
}

#[test]
fn test_cyclic_constant_date_receiver_terminates_cleanly() {
    let tsx = r#"
            export default function App() {
                const d = d;
                return <VStack id="root"><Text id="txt">{d.toLocaleString()}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    assert_eq!(
        binding_atoms(&screen.root().children().get(0).unwrap(), "value"),
        vec!["fn:formatNumber", "id:d"]
    );
}

#[test]
fn test_mutually_cyclic_constants_as_date_receiver_terminate_cleanly() {
    // Two constants that name each other: the resolver has to give up on
    // depth rather than chase the cycle. A single `const d = d` exercises a
    // self-reference; this is the shape that recurses through two bindings.
    let tsx = r#"
            export default function App() {
                const a = b;
                const b = a;
                return <VStack id="root"><Text id="txt">{a.toLocaleString()}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    assert_eq!(
        binding_atoms(&screen.root().children().get(0).unwrap(), "value"),
        vec!["fn:formatNumber", "id:b"]
    );
}

#[test]
fn test_number_and_intl_format_lower_cleanly() {
    let tsx = r#"
            const usdFmt = new Intl.NumberFormat(undefined, { style: 'currency', currency: 'USD' });
            const eurDeFmt = new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' });
            export default function App() {
                const [price] = useState(1234.5);
                const [ts] = useState(1700000000000);
                const pctFmt = Intl.NumberFormat(undefined, { style: 'percent' });
                const dtFmt = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
                return (
                    <VStack id="root">
                        <Text id="t0">{price.toFixed(2)}</Text>
                        <Text id="t1">{price.toLocaleString()}</Text>
                        <Text id="t2">{price.toLocaleString(undefined, { style: 'percent' })}</Text>
                        <Text id="t3">{usdFmt.format(price)}</Text>
                        <Text id="t4">{pctFmt.format(price)}</Text>
                        <Text id="t5">{dtFmt.format(ts)}</Text>
                        <Text id="t6">{formatNumber(price, 'compact')}</Text>
                        <Text id="t7">{eurDeFmt.format(price)}</Text>
                        <Text id="t8">{price.toLocaleString('de-DE')}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let root = screen.root();
    assert_eq!(
        binding_atoms(&root.children().get(0).unwrap(), "value"),
        vec!["fn:toFixed", "id:price", "int:2"]
    );
    assert_eq!(
        binding_atoms(&root.children().get(1).unwrap(), "value"),
        vec!["fn:formatNumber", "id:price"]
    );
    assert_eq!(
        binding_atoms(&root.children().get(2).unwrap(), "value"),
        vec!["fn:formatNumber", "id:price"]
    );
    assert!(binding_ast(&root.children().get(2).unwrap(), "value")
        .call_expr()
        .args()
        .get(1)
        .unwrap()
        .has_struct_expr());
    assert_eq!(
        binding_atoms(&root.children().get(3).unwrap(), "value"),
        vec!["fn:formatNumber", "id:price"]
    );
    assert_eq!(
        binding_ast(&root.children().get(3).unwrap(), "value")
            .call_expr()
            .args()
            .get(1)
            .unwrap()
            .struct_expr()
            .entries()
            .len(),
        2
    );
    assert_eq!(
        binding_atoms(&root.children().get(4).unwrap(), "value"),
        vec!["fn:formatNumber", "id:price"]
    );
    assert_eq!(
        binding_atoms(&root.children().get(5).unwrap(), "value"),
        vec!["fn:formatDateTime", "id:ts"]
    );
    assert!(binding_ast(&root.children().get(5).unwrap(), "value")
        .call_expr()
        .args()
        .get(1)
        .unwrap()
        .has_struct_expr());
    assert_eq!(
        binding_atoms(&root.children().get(6).unwrap(), "value"),
        vec!["fn:formatNumber", "id:price", "str:compact"]
    );
    // t7: eurDeFmt has { style: 'currency', currency: 'EUR', locale: 'de-DE' }
    assert_eq!(
        binding_ast(&root.children().get(7).unwrap(), "value")
            .call_expr()
            .args()
            .get(1)
            .unwrap()
            .struct_expr()
            .entries()
            .len(),
        3
    );
    // t8: price.toLocaleString('de-DE') has { locale: 'de-DE' }
    let t8_entries = binding_ast(&root.children().get(8).unwrap(), "value")
        .call_expr()
        .args()
        .get(1)
        .unwrap()
        .struct_expr()
        .entries();
    assert_eq!(t8_entries.len(), 1);
    assert_eq!(t8_entries.get(0).unwrap().field_key().to_str().unwrap(), "locale");
    assert_eq!(
        t8_entries.get(0).unwrap().value().const_expr().string_value().to_str().unwrap(),
        "de-DE"
    );
}

#[test]
fn test_long_template_of_adjacent_interpolations_still_concatenates() {
    // `${a}${a}...` with nothing between the interpolations. Up to the
    // balanced-fold threshold the left fold keeps a string on the left of
    // every `+`; past it the tree pairs neighbours, and two bare numeric
    // `a`s must not meet as an addition (`"5" + 10` is not `"555"`).
    let tpl = "${a}".repeat(40);
    let tsx = format!(
        r#"
            export default function App() {{
                const [a, setA] = useState(5);
                return <VStack id="root"><Text id="t">{{`{tpl}`}}</Text></VStack>;
            }}
        "#
    );
    let screen = screen_of(&tsx);
    let node = screen.root().children().get(0).unwrap();
    let atoms = binding_atoms(&node, "value");
    assert_eq!(atoms.iter().filter(|a| *a == "id:a").count(), 40, "{atoms:?}");
    let binding = node
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
        .unwrap();
    assert!(every_add_concatenates(&binding.ast()), "{atoms:?}");
}

#[test]
fn test_short_template_of_adjacent_interpolations_still_concatenates() {
    // The same property on the left-fold side of the threshold, so a future
    // change to either path is caught by the same invariant.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(5);
                return <VStack id="root"><Text id="t">{`${a}${a}${a}`}</Text></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let node = screen.root().children().get(0).unwrap();
    let binding = node
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
        .unwrap();
    assert!(every_add_concatenates(&binding.ast()), "{:?}", binding_atoms(&node, "value"));
}

// Round 3, #2 follow-up: `children` is what is nested, as in React.

#[test]
fn test_nested_children_win_over_a_children_attribute() {
    // React hands a component what is nested between its tags; a
    // `children=` attribute on the same tag is overwritten (TS2710). The
    // attribute used to win here. Now the nested element renders where the
    // body writes `{children}`, the attribute's does not, and AE1072 says
    // so once although the call site is inlined twice (through `Pair`).
    let tsx = r#"
            function Card({ children }) {
                return <Box>{children}</Box>;
            }
            function Pair() {
                return <Card children={<Text>attr</Text>}><Text>nested</Text></Card>;
            }
            export default function App() {
                return <VStack id="root"><Pair /><Pair /></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("children.tsx"), &mut sink).unwrap_or_else(|_| {
            panic!("a warning must not stop a parity compile: {:?}", sink.diagnostics())
        });
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(card.children().len(), 1);
    assert_eq!(text_of(&card.children().get(0).unwrap()), "nested");
    let warnings: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1072").collect();
    assert_eq!(warnings.len(), 1, "{:#?}", sink.diagnostics());
    assert_eq!(warnings[0].severity, DiagnosticSeverity::Warning);
    assert!(warnings[0].span.snippet.contains("children="), "{:?}", warnings[0].span);
}

#[test]
fn test_a_children_attribute_alone_still_binds() {
    let tsx = r#"
            function Card({ children }) {
                return <Box id="card">{children}</Box>;
            }
            export default function App() {
                return <VStack id="root"><Card children={<Text id="from_attr">attr</Text>} /></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("children.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(text_of(&card.children().get(0).unwrap()), "attr");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1072"), "{:?}", sink.diagnostics());
}

#[test]
fn test_a_lone_text_child_keeps_its_inline_spaces() {
    // `<Label> Save </Label>` passes `" Save "` in React: text on one line
    // is kept as written. Across lines the JSX rule trims each line and
    // joins them with one space. It used to be trimmed unconditionally.
    let tsx = r#"
            function Label({ children }) {
                return <Text id="label">{children}</Text>;
            }
            export default function App() {
                return (
                    <VStack id="root">
                        <Label> Save </Label>
                        <Label>
                            Save
                            changes
                        </Label>
                    </VStack>
                );
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    assert_eq!(text_of(&root.children().get(0).unwrap()), " Save ");
    assert_eq!(text_of(&root.children().get(1).unwrap()), "Save changes");
}

#[test]
fn test_props_children_by_member_access_renders() {
    // A component that takes `props` whole and writes `{props.children}`
    // renders what is nested, as one that destructures `{ children }` does.
    let tsx = r#"
            function Card(props) {
                return <Box id="card">{props.children}</Box>;
            }
            export default function App() {
                return <VStack id="root"><Card><Text id="nested">nested</Text></Card></VStack>;
            }
        "#;
    let screen = screen_of(tsx);
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(card.children().len(), 1, "props.children rendered nothing");
    assert_eq!(text_of(&card.children().get(0).unwrap()), "nested");
}

#[test]
fn test_text_written_in_a_text_element_keeps_the_jsx_whitespace_rule() {
    // The rule `children` follows (above) holds where the text is written
    // too: a lone child used to be trimmed (`" Save "` rendered `"Save"`),
    // and text across lines kept its line break and indentation.
    let tsx = r#"
            export default function App() {
                return (
                    <VStack id="root">
                        <Text id="inline"> Save </Text>
                        <Text id="lines">
                            Save
                            changes
                        </Text>
                        <Text id="mixed">Total: {1} items</Text>
                    </VStack>
                );
            }
        "#;
    let screen = screen_of(tsx);
    let root = screen.root();
    assert_eq!(text_of(&root.children().get(0).unwrap()), " Save ");
    assert_eq!(text_of(&root.children().get(1).unwrap()), "Save changes");
    assert_eq!(text_of(&root.children().get(2).unwrap()), "Total: 1 items");
}

#[test]
fn test_relative_time_and_list_format_lower_cleanly() {
    let tsx = r#"
            const rtf = new Intl.RelativeTimeFormat('es', { numeric: 'auto' });
            export default function App() {
                const [days] = useState(-1);
                const lf = new Intl.ListFormat(undefined, { type: 'disjunction' });
                return (
                    <VStack id="root">
                        <Text id="t0">{rtf.format(days, 'day')}</Text>
                        <Text id="t1">{lf.format(['a', 'b'])}</Text>
                        <Text id="t2">{formatRelativeTime(days, 'hour')}</Text>
                        <Text id="t3">{formatList(['x', 'y', 'z'])}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let root = screen.root();
    let t0 = binding_atoms(&root.children().get(0).unwrap(), "value");
    assert_eq!(&t0[..3], &["fn:formatRelativeTime", "id:days", "str:day"], "{t0:?}");
    assert!(binding_ast(&root.children().get(0).unwrap(), "value")
        .call_expr()
        .args()
        .get(2)
        .unwrap()
        .has_struct_expr());
    let t1 = binding_atoms(&root.children().get(1).unwrap(), "value");
    assert_eq!(t1[0], "fn:formatList", "{t1:?}");
    assert!(binding_ast(&root.children().get(1).unwrap(), "value")
        .call_expr()
        .args()
        .get(1)
        .unwrap()
        .has_struct_expr());
    assert_eq!(
        binding_atoms(&root.children().get(2).unwrap(), "value"),
        vec!["fn:formatRelativeTime", "id:days", "str:hour"]
    );
    assert_eq!(binding_atoms(&root.children().get(3).unwrap(), "value")[0], "fn:formatList");
}

#[test]
fn test_trans_components_map_lowers_to_rich_text_node() {
    let tsx = r#"
            export default function App() {
                const [n] = useState(2);
                return (
                    <VStack id="root">
                        <Trans
                            i18nKey="legal.terms"
                            values={{ n: n }}
                            components={{ b: <b />, link: <Link href="/terms" /> }}
                        />
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let root = screen.root();
    let node = root.children().get(0).unwrap();
    assert_eq!(node.r#type(), layout_rust_proto::NodeType::Text);
    let value = binding_atoms(&node, "value");
    assert_eq!(&value[..2], &["fn:formatMessage", "str:legal.terms"], "{value:?}");
    let runs = binding_atoms(&node, "__ae_rich_runs");
    assert_eq!(&runs[..2], &["fn:formatMessageRuns", "str:legal.terms"], "{runs:?}");
    let tags: Vec<String> =
        node.rich_text_components().iter().map(|c| c.tag().to_string()).collect();
    assert_eq!(tags, vec!["b".to_string(), "link".to_string()]);
    let link = node.rich_text_components().get(1).unwrap();
    assert_eq!(link.style().link_url().to_string(), "/terms");
}

#[test]
fn test_text_attributed_prop_binds_the_attributed_value() {
    let tsx = r#"
            export default function App() {
                const [msg] = useState({ t: 'Hi @sam', r: [{ s: 3, l: 4, weight: 700 }] });
                return (
                    <VStack id="root">
                        <Text attributed={msg} />
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let node = screen.root().children().get(0).unwrap();
    assert_eq!(node.r#type(), layout_rust_proto::NodeType::Text);
    let atoms = binding_atoms(&node, "__ae_attributed");
    assert!(atoms.iter().any(|a| a.contains("msg")), "{atoms:?}");
    assert!(node.state_bindings().iter().all(|b| b.key() != "attributed"));
}

#[test]
fn test_trans_children_form_is_rejected() {
    let tsx = r#"
            import { Trans } from 'react-i18next';
            export default function App() {
                return (
                    <VStack id="root">
                        <Trans i18nKey="rich">Hello <b>world</b></Trans>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink);
    assert!(
        sink.diagnostics.iter().any(|d| d.message.contains("`<Trans>` children")),
        "{:?}",
        sink.diagnostics
    );
}

/// The `locale` entry of formatter call `node.value`'s options argument at
/// `idx`, if any, plus its `preset` entry.
fn scoped_locale_entries(
    node: &layout_rust_proto::UINodeView<'_>,
    idx: usize,
) -> (Option<String>, Option<String>) {
    let ast = binding_ast(node, "value");
    let Some(opts) = ast.call_expr().args().get(idx) else { return (None, None) };
    if !opts.has_struct_expr() {
        return (None, None);
    }
    let find =
        |key: &str| {
            opts.struct_expr().entries().iter().find(|e| e.field_key().to_str() == Ok(key)).map(
                |e| e.value().const_expr().string_value().to_str().unwrap_or_default().to_string(),
            )
        };
    (find("locale"), find("preset"))
}

#[test]
fn test_static_lang_scopes_the_default_formatting_locale() {
    let tsx = r#"
            export default function App() {
                const [price] = useState(1234.5);
                const [days] = useState(-1);
                return (
                    <VStack id="root">
                        <Box id="merchant" lang="de-DE">
                            <Text id="t0">{formatNumber(price, 'currency:EUR')}</Text>
                            <Text id="t1">{formatNumber(price, { locale: 'en-US' })}</Text>
                            <Text id="t2">{formatRelativeTime(days, 'day')}</Text>
                            <Text id="t3">{price.toLocaleString()}</Text>
                        </Box>
                        <Text id="t4">{formatNumber(price)}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let root = screen.root();
    let merchant = root.children().get(0).unwrap();
    assert_eq!(merchant.language_tag().to_str().unwrap(), "de-DE");
    let kids: Vec<_> = merchant.children().iter().collect();
    // A preset string becomes `{preset, locale}`.
    assert_eq!(
        scoped_locale_entries(&kids[0], 1),
        (Some("de-DE".to_string()), Some("currency:EUR".to_string()))
    );
    // An explicit locale wins.
    assert_eq!(scoped_locale_entries(&kids[1], 1).0.as_deref(), Some("en-US"));
    // formatRelativeTime's options are the third argument.
    assert_eq!(scoped_locale_entries(&kids[2], 2).0.as_deref(), Some("de-DE"));
    // Lowered `toLocaleString()` is scoped too.
    assert_eq!(scoped_locale_entries(&kids[3], 1).0.as_deref(), Some("de-DE"));
    // Outside the subtree nothing changes.
    let outside = root.children().get(1).unwrap();
    assert_eq!(binding_ast(&outside, "value").call_expr().args().len(), 1);
}

#[test]
fn test_scoped_lang_in_event_handlers_and_dynamic_lang() {
    let tsx = r#"
        export default function App() {
            const [price] = useState(1234.5);
            const [activeLocale] = useState('ja-JP');
            const [receipt, setReceipt] = useState('');
            return (
                <VStack id="root">
                    <Box id="static_box" lang="de-DE">
                        <Button
                            id="typed_btn"
                            title="Typed"
                            onClick={() => setReceipt(formatNumber(price, 'currency:EUR'))}
                        />
                        <Button
                            id="script_btn"
                            title="Script"
                            onClick={() => {
                                const a = formatNumber(price, 'currency:EUR');
                                const b = price.toLocaleString();
                                const c = new Intl.NumberFormat(undefined, { style: 'currency', currency: 'EUR' }).format(price);
                                console.log([a, b, c].join(' '));
                                setReceipt(a);
                            }}
                        />
                    </Box>
                    <Box id="dyn_box" lang={activeLocale}>
                        <Text id="dyn_text">{formatNumber(price, 'currency:JPY')}</Text>
                        <Button
                            id="dyn_typed_btn"
                            title="DynTyped"
                            onClick={() => setReceipt(formatNumber(price, 'currency:JPY'))}
                        />
                        <Button
                            id="dyn_script_btn"
                            title="DynScript"
                            onClick={() => {
                                const a = formatNumber(price, 'currency:JPY');
                                console.log(String(a));
                                setReceipt(a);
                            }}
                        />
                    </Box>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    assert!(sink.is_empty(), "{:?}", sink.diagnostics);
    let screen = UIScreen::parse(&bytes).unwrap();
    let root = screen.root();

    let static_box = root.children().get(0).unwrap();
    let typed_btn = static_box.children().get(0).unwrap();
    let typed_action = typed_btn.actions().get(0).unwrap();
    let typed_cmd = typed_action.commands().get(0).unwrap();
    let val_expr = typed_cmd.set_state_params().value_expr();
    let opts_struct = val_expr.call_expr().args().get(1).unwrap().struct_expr();
    let has_de_locale = opts_struct.entries().iter().any(|en| {
        en.field_key().to_str() == Ok("locale")
            && en.value().const_expr().string_value().to_str() == Ok("de-DE")
    });
    assert!(has_de_locale, "expected locale: 'de-DE' in typed action command");

    let script_btn = static_box.children().get(1).unwrap();
    let script_payload = script_btn.actions().get(0).unwrap().script_payload().to_str().unwrap();
    assert!(
        script_payload.contains("locale: \"de-DE\"") || script_payload.contains("locale: 'de-DE'"),
        "expected scoped locale in script handler: {script_payload}"
    );
    assert!(
        script_payload.contains("toLocaleString(\"de-DE\")")
            || script_payload.contains("toLocaleString('de-DE')"),
        "expected scoped toLocaleString in script handler: {script_payload}"
    );
    assert!(
        script_payload.contains("NumberFormat(\"de-DE\"")
            || script_payload.contains("NumberFormat('de-DE'"),
        "expected scoped Intl.NumberFormat in script handler: {script_payload}"
    );

    let dyn_box = root.children().get(1).unwrap();
    assert_eq!(binding_ast(&dyn_box, "lang").ident_expr().name().to_str().unwrap(), "activeLocale");
    let dyn_text = dyn_box.children().get(0).unwrap();
    let dyn_opts = binding_ast(&dyn_text, "value").call_expr().args().get(1).unwrap().struct_expr();
    let has_dyn_locale = dyn_opts.entries().iter().any(|en| {
        en.field_key().to_str() == Ok("locale")
            && en.value().ident_expr().name().to_str() == Ok("activeLocale")
    });
    assert!(has_dyn_locale, "expected locale: activeLocale in dynamic lang subtree");

    let dyn_typed_btn = dyn_box.children().get(1).unwrap();
    let dyn_cmd_expr = dyn_typed_btn
        .actions()
        .get(0)
        .unwrap()
        .commands()
        .get(0)
        .unwrap()
        .set_state_params()
        .value_expr();
    let dyn_cmd_opts = dyn_cmd_expr.call_expr().args().get(1).unwrap().struct_expr();
    assert!(
        dyn_cmd_opts.entries().iter().any(|en| {
            en.field_key().to_str() == Ok("locale")
                && en.value().ident_expr().name().to_str() == Ok("activeLocale")
        }),
        "expected locale: activeLocale in dynamic lang typed handler"
    );

    let dyn_script_btn = dyn_box.children().get(2).unwrap();
    let dyn_script = dyn_script_btn.actions().get(0).unwrap().script_payload().to_str().unwrap();
    assert!(
        dyn_script.contains("locale: Aether.read(\"activeLocale\")")
            || dyn_script.contains("locale: Aether.read('activeLocale')"),
        "expected dynamic locale read in script handler: {dyn_script}"
    );
}

#[test]
fn test_scoped_lang_runtime_options_warns_ae2504_only_in_lang_scope() {
    let tsx = r#"
        export default function App() {
            const [price] = useState(1234.5);
            const [opts] = useState({ style: 'currency', currency: 'EUR' });
            return (
                <VStack id="root">
                    <Text id="outside">{formatNumber(price, opts)}</Text>
                    <Box id="inside" lang="de-DE">
                        <Text id="inside_text">{formatNumber(price, opts)}</Text>
                    </Box>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let _bytes = compile_tsx_with_sink(tsx, std::path::Path::new("test.tsx"), &mut sink).unwrap();
    let ae2504: Vec<_> = sink.diagnostics.iter().filter(|d| d.code == "AE2504").collect();
    assert_eq!(
        ae2504.len(),
        1,
        "expected exactly 1 AE2504 warning (inside lang scope only), got: {:?}",
        sink.diagnostics
    );
}

#[test]
fn test_rest_props_and_spread_forwarding_onto_component_and_host_element() {
    let tsx = r#"
        const DEFAULT_BADGE = { role: 'status', title: 'Badge info' };
        function Inner({ label, ...hostAttrs }) {
            return <Box id="inner" {...hostAttrs}><Text id="lbl">{label}</Text></Box>;
        }
        function Wrapper({ heading, ...rest }) {
            return <Inner label={heading} {...rest} />;
        }
        export default function App() {
            return (
                <VStack id="root">
                    <Wrapper heading="Active" {...DEFAULT_BADGE} aria-label="Active badge" />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("rest_forwarding.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let inner = screen.root().children().get(0).unwrap();
    assert_eq!(inner.id().to_str().unwrap(), "inner");
    assert_eq!(inner.a11y_role().to_str().unwrap(), "status");
    assert_eq!(inner.a11y_label().to_str().unwrap(), "Active badge");
    assert_eq!(inner.a11y_hint().to_str().unwrap(), "Badge info");
    assert_eq!(text_of(&inner.children().get(0).unwrap()), "Active");
}

/// Compiles `tsx` permissively with scripting on: the screen, when the
/// compile produced one, and every finding.
fn compile_scripted(tsx: &str) -> (Option<UIScreen>, Vec<AetherDiagnostic>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("scripted.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        true,
        false,
    );
    let screen = pb.ok().map(|pb| UIScreen::parse(&pb).expect("Protobuf parse failed"));
    (screen, sink.diagnostics().to_vec())
}

#[test]
fn test_cyclic_spreads_through_member_paths_end() {
    // `a.y` is looked up through `a`'s spread of `b.x`, whose value spreads
    // `a.y` again. Each static member lookup used to start a fresh depth
    // budget, so the style, spread and destructuring paths recursed until
    // the compiler's stack overflowed. (The source throws at runtime -- TDZ
    // -- but compiling it must end.)
    let tsx = r#"
        const a = { ...b.x };
        const b = { x: { ...a.y } };
        export default function App() {
            const { z } = a.y;
            return (
                <VStack id="root">
                    <Box id="styled" style={a.y} />
                    <Box id="spread" {...a.y} />
                    <Text id="t">{z}</Text>
                </VStack>
            );
        }
    "#;
    let _ = compile_scripted(tsx);
}

#[test]
fn test_use_memo_block_consts_do_not_shadow_the_body() {
    // The `const total` inside the memo callback is the callback's own; the
    // body's `total` is still 5 after it. Binding the callback's consts into
    // the body's scope made `{total}` render `items.length`.
    let tsx = r#"
        export default function App() {
            const [items] = useState([1, 2, 3]);
            const total = 5;
            const label = useMemo(() => {
                const total = items.length;
                return `${total} items`;
            }, [items]);
            return (
                <VStack id="root">
                    <Text id="outer">{total}</Text>
                    <Text id="memo">{label}</Text>
                </VStack>
            );
        }
    "#;
    let (screen, diagnostics) = compile_scripted(tsx);
    let screen = screen.unwrap_or_else(|| panic!("{diagnostics:?}"));
    let root = screen.root();
    let outer = root.children().get(0).unwrap();
    assert_eq!(outer.id().to_str().unwrap(), "outer");
    assert_eq!(binding_atoms(&outer, "value"), vec!["str:5"], "{outer:?}");

    // The same with the outer name a prop: the callback's const must not
    // rebind it for the rest of the body.
    let tsx = r#"
        function Card({ total, items }) {
            const label = useMemo(() => {
                const total = items.length;
                return `${total} items`;
            }, [items]);
            return <Text id="outer">{total}</Text>;
        }
        export default function App() {
            const [items] = useState([1, 2, 3]);
            return <VStack id="root"><Card total={5} items={items} /></VStack>;
        }
    "#;
    let (screen, diagnostics) = compile_scripted(tsx);
    let screen = screen.unwrap_or_else(|| panic!("{diagnostics:?}"));
    let outer = screen.root().children().get(0).unwrap();
    assert_eq!(outer.id().to_str().unwrap(), "outer");
    let shown = format!("{:?} {:?}", outer, text_of(&outer));
    assert!(
        !shown.contains("items") && !shown.contains("size"),
        "the prop `total` must stay 5, not the memo's `items.length`: {shown}"
    );
}

#[test]
fn test_unresolvable_spread_after_a_property_hides_its_value() {
    // `...props.overrides` may set `text` again at runtime, so `theme.text`
    // is not the literal written before it: no static red.
    let tsx = r#"
        function Card(props) {
            const theme = { text: { color: 'red' }, ...props.overrides };
            return <Text id="t" style={theme.text}>hi</Text>;
        }
        export default function App() {
            const [o] = useState({ text: { color: 'blue' } });
            return <VStack id="root"><Card overrides={o} /></VStack>;
        }
    "#;
    let (screen, diagnostics) = compile_scripted(tsx);
    if let Some(screen) = screen {
        let t = format!("{:?}", screen.root().children().get(0).unwrap());
        // 0xFFFF0000, the literal red, as the node's debug form prints it.
        assert!(
            !t.contains("4294901760"),
            "a spread that may override `text` must not leave the literal red: {t} {diagnostics:?}"
        );
    }
}

#[test]
fn test_static_registry_component_lookup_and_fallback() {
    let tsx = r#"
        function InfoBanner({ title }: { title: string }) {
            return <Text id="info_banner">Info: {title}</Text>;
        }
        function WarnBanner({ title }: { title: string }) {
            return <Text id="warn_banner">Warn: {title}</Text>;
        }
        function DefaultBanner({ title }: { title: string }) {
            return <Text id="default_banner">Default: {title}</Text>;
        }
        const BANNERS = { info: InfoBanner, warn: WarnBanner };

        export default function App() {
            const [kind, setKind] = useState("info");
            const DynamicComp = BANNERS[kind] || DefaultBanner;
            const StaticComp = BANNERS["warn"];
            return (
                <VStack id="root">
                    <DynamicComp title="Alert" />
                    <StaticComp title="Fixed" />
                    <BANNERS.info title="Member" />
                    <Button id="btn" onClick={() => { console.log("clicked"); setKind("warn"); }}>Switch</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("registry.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // 3 DynamicComp branches (info, warn, default) + 1 StaticComp (warn) + 1 <BANNERS.info> + 1
    // Button = 6 children
    assert_eq!(root.children().len(), 6);
    let info_node = root.children().get(0).unwrap();
    let warn_node = root.children().get(1).unwrap();
    let default_node = root.children().get(2).unwrap();
    assert_eq!(info_node.id().to_str().unwrap(), "info_banner");
    assert_eq!(warn_node.id().to_str().unwrap(), "warn_banner");
    assert_eq!(default_node.id().to_str().unwrap(), "default_banner");
    assert_eq!(
        binding_atoms(&info_node, "conditional_render"),
        vec!["fn:_==_", "id:kind", "str:info"]
    );
    assert_eq!(
        binding_atoms(&warn_node, "conditional_render"),
        vec!["fn:_==_", "id:kind", "str:warn"]
    );
    assert!(!binding_atoms(&default_node, "conditional_render").is_empty());

    let static_warn = root.children().get(3).unwrap();
    assert_eq!(static_warn.id().to_str().unwrap(), "warn_banner");
    assert!(static_warn
        .state_bindings()
        .iter()
        .all(|b| aether_style_kv::effective_binding_key(b) != "conditional_render"));

    let member_info = root.children().get(4).unwrap();
    assert_eq!(member_info.id().to_str().unwrap(), "info_banner");
    assert!(member_info
        .state_bindings()
        .iter()
        .all(|b| aether_style_kv::effective_binding_key(b) != "conditional_render"));
}

#[test]
fn test_static_key_helper_spread_on_host_and_component() {
    let tsx = r#"
        function getButtonProps(label: string, disabled = false) {
            const role = "button";
            return {
                role,
                "aria-label": label,
                disabled,
            };
        }
        function ActionCard({ role, disabled, ...rest }: any) {
            return <Box id="card" role={role} {...rest}><Text id="dis">{disabled ? "off" : "on"}</Text></Box>;
        }
        export default function App() {
            const [isOff] = useState(true);
            const cardProps = getButtonProps("Save Card", isOff);
            return (
                <VStack id="root">
                    <Box id="host_box" {...getButtonProps("Primary Action")} />
                    <ActionCard {...cardProps} />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("helper_spread.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let host_box = root.children().get(0).unwrap();
    assert_eq!(host_box.id().to_str().unwrap(), "host_box");
    assert_eq!(host_box.a11y_role().to_str().unwrap(), "button");
    assert_eq!(host_box.a11y_label().to_str().unwrap(), "Primary Action");

    let card = root.children().get(1).unwrap();
    assert_eq!(card.id().to_str().unwrap(), "card");
    assert_eq!(card.a11y_role().to_str().unwrap(), "button");
    assert_eq!(card.a11y_label().to_str().unwrap(), "Save Card");
}

#[test]
fn test_inline_custom_hooks_state_and_mount_effects() {
    let tsx = r#"
        function useCounter(initial = 0, step = 1) {
            const [count, setCount] = useState(initial);
            const doubled = count * 2;
            const applyDelta = (d: number) => setCount(count + d);
            const increment = () => applyDelta(step);
            return { count, setCount, doubled, increment };
        }
        function useAnalytics(pageName: string) {
            useEffect(() => {
                console.log("visited", pageName);
            }, []);
        }
        export default function App() {
            const baseStart = 10;
            const c1 = useCounter(baseStart, 2);
            const [localSeed] = useState(baseStart);
            const { count: c2Count, increment: inc2 } = useCounter(5, 3);
            useAnalytics("home");
            return (
                <VStack id="root">
                    <Text id="t1">{c1.count}</Text>
                    <Text id="t1_double">{c1.doubled}</Text>
                    <Button id="b1" onClick={c1.increment}>Inc 1</Button>
                    <Text id="t2">{c2Count}</Text>
                    <Button id="b2" onClick={() => inc2()}>Inc 2</Button>
                    <Text id="t_seed">{localSeed}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("custom_hooks.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity == crate::DiagnosticSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.initial_state().get("useCounter_0__count").map(|v| v.int_value()), Some(10));
    assert_eq!(screen.initial_state().get("localSeed").map(|v| v.int_value()), Some(10));
    assert_eq!(screen.initial_state().get("useCounter_1__count").map(|v| v.int_value()), Some(5));
    let root = screen.root();
    let t1 = root.children().get(0).unwrap();
    assert_eq!(binding_atoms(&t1, "value"), vec!["id:useCounter_0__count"]);
    let t1_double = root.children().get(1).unwrap();
    assert_eq!(
        binding_atoms(&t1_double, "value"),
        vec!["fn:_*_", "id:useCounter_0__count", "int:2"]
    );
    let b1 = root.children().get(2).unwrap();
    let b1_cmd = b1.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(b1_cmd.set_state_params().key().to_str().unwrap(), "useCounter_0__count");

    let t2 = root.children().get(3).unwrap();
    assert_eq!(binding_atoms(&t2, "value"), vec!["id:useCounter_1__count"]);
    let b2 = root.children().get(4).unwrap();
    let b2_cmd = b2.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(b2_cmd.set_state_params().key().to_str().unwrap(), "useCounter_1__count");

    // The mount effect from `useAnalytics("home")` is the screen's lifecycle.
    let scope = screen.lifecycle_scopes().get(0).expect("the screen's scope");
    assert_eq!(scope.id().to_str().unwrap(), "screen");
    assert!(scope.on_mount().iter().any(|a| a
        .script_payload()
        .to_str()
        .unwrap()
        .contains("__ae_mount_")));
    let script = screen.script_module().to_str().unwrap();
    assert!(script.contains("visited"), "script: {script}");
    assert!(script.contains("home"), "script: {script}");
    // Inlined custom hooks themselves are omitted from `script_module`
    assert!(!script.contains("function useAnalytics"), "script: {script}");
    assert!(!script.contains("function useCounter"), "script: {script}");
}

#[test]
fn test_recursive_custom_hook_emits_ae1057() {
    let tsx = r#"
        function useLoop(n: number): any {
            const [val] = useLoop(n - 1);
            return [val];
        }
        export default function App() {
            const [v] = useLoop(1);
            return <Text>{v}</Text>;
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("rec_hook.tsx"), &mut sink);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE1057"),
        "expected AE1057, got {:?}",
        sink.diagnostics()
    );
}

#[test]
fn test_control_flow_in_an_inlined_custom_hook_is_ae1071() {
    // An early `return` inside an `if` is not modeled; the hook must say
    // so rather than silently take the final `return`.
    let tsx = r#"
        function useLimit(max: number) {
            const [n, setN] = useState(0);
            if (n > max) {
                return { n: max, over: true };
            }
            return { n, over: false };
        }
        export default function App() {
            const { n } = useLimit(3);
            return <Text id="n">{n}</Text>;
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("hook_if.tsx"), &mut sink);
    let found: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1071").collect();
    assert_eq!(found.len(), 1, "{:?}", sink.diagnostics());
    assert!(found[0].message.contains("custom hook `useLimit`"), "{}", found[0].message);
}

#[test]
fn test_static_registry_with_numeric_keys_compares_the_index_as_a_string() {
    let tsx = r#"
        function One() { return <Text id="one">1</Text>; }
        function Two() { return <Text id="two">2</Text>; }
        const STEPS = { 1: One, 2: Two };
        export default function App() {
            const [step] = useState(1);
            const Step = STEPS[step];
            return <VStack id="root"><Step /></VStack>;
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("numeric_registry.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let one = root.children().get(0).unwrap();
    assert_eq!(one.id().to_str().unwrap(), "one");
    // The web client evaluates `_==_` as `===`: without `String(...)` the
    // number `1` would never equal the entry key `"1"`.
    assert!(
        binding_atoms(&one, "conditional_render").contains(&"fn:String".to_owned()),
        "{:?}",
        binding_atoms(&one, "conditional_render")
    );
}

#[test]
fn test_destructuring_impure_helper_call_derives_once_and_projects_members() {
    let tsx = r#"
        function checkWin(board: number[]) {
            let winner = 0;
            for (let i = 0; i < board.length; i++) {
                if (board[i] > 0) {
                    winner = board[i];
                }
            }
            return { winner, winMask: [winner, 1] };
        }
        export default function App() {
            const [board, setBoard] = useState([0, 1, 0]);
            const { winner, winMask: [first] } = checkWin(board);
            const handlePlay = (idx: number) => {
                if (winner !== 0) return;
                setBoard([idx, idx, idx]);
            };
            return (
                <VStack id="root">
                    <Text id="w">{winner}</Text>
                    <Text id="f">{first}</Text>
                    <Button id="btn" onTap={() => handlePlay(2)}>Play</Button>
                </VStack>
            );
        }
    "#;
    let (screen, diagnostics) = compile_scripted(tsx);
    assert!(
        diagnostics.iter().all(|d| d.code != "AE1051"),
        "expected no AE1051 diagnostics: {diagnostics:?}"
    );
    let screen = screen.unwrap_or_else(|| panic!("{diagnostics:?}"));
    let module = readable_js(screen.script_module().to_str().unwrap());
    assert!(
        module.contains("Aether.write(\"__ae_derived_winner_1\", checkWin("),
        "expected derived state key in script module: {module}"
    );
    let root = screen.root();
    let w_node = root.children().get(0).unwrap();
    assert!(
        binding_atoms(&w_node, "value").contains(&"id:__ae_derived_winner_1.winner".to_owned()),
        "{:?}",
        binding_atoms(&w_node, "value")
    );
    let f_node = root.children().get(1).unwrap();
    assert!(
        binding_atoms(&f_node, "value").contains(&"id:__ae_derived_winner_1.winMask".to_owned()),
        "{:?}",
        binding_atoms(&f_node, "value")
    );
}

#[test]
fn test_destructuring_replayable_computed_and_conditional_initializers() {
    let tsx = r#"
        export default function App() {
            const [idx] = useState(0);
            const [items] = useState([{ label: "A", score: 10 }, { label: "B", score: 20 }]);
            const { label, score } = items[idx];
            const { tag } = idx > 0 ? { tag: "pos" } : { tag: "zero" };
            return (
                <VStack id="root">
                    <Text id="lbl">{label}</Text>
                    <Text id="scr">{score}</Text>
                    <Text id="tg">{tag}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("replayable_destructure.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1051"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().children().len(), 3);
}

#[test]
fn test_let_bindings_mutated_in_if_else_and_switch_branches_lower_cleanly() {
    let tsx = r##"
        export default function App() {
            const [winner] = useState(0);
            const [isDraw] = useState(false);
            const [turn] = useState(1);

            let statusText = "";
            let statusColor = "#94a3b8";
            if (winner === 1) {
                statusText = "Player 1 Wins!";
                statusColor = "#f43f5e";
            } else if (winner === 2) {
                statusText = "Player 2 Wins!";
                statusColor = "#facc15";
            } else if (isDraw) {
                statusText = "Draw!";
            } else {
                statusText = turn === 1 ? "Red Turn" : "Yellow Turn";
            }

            let badge: string;
            switch (winner) {
                case 1:
                    badge = "P1";
                    break;
                case 2:
                    badge = "P2";
                    break;
                default:
                    badge = "Live";
                    break;
            }
            badge += "!";

            return (
                <VStack id="root">
                    <Text id="status" style={{ color: statusColor }}>{statusText}</Text>
                    <Text id="badge">{badge}</Text>
                </VStack>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("let_branches.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(
        sink.diagnostics().iter().all(|d| d.code != "AE1051" && d.code != "AE1071"),
        "expected no AE1051 or AE1071 diagnostics: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let status = root.children().get(0).unwrap();
    let status_atoms = binding_atoms(&status, "value");
    assert!(
        status_atoms.contains(&"fn:_?_:_".to_owned())
            && status_atoms.contains(&"str:Player 1 Wins!".to_owned())
            && status_atoms.contains(&"str:Player 2 Wins!".to_owned()),
        "{status_atoms:?}"
    );
    let badge = root.children().get(1).unwrap();
    let badge_atoms = binding_atoms(&badge, "value");
    assert!(
        badge_atoms.contains(&"fn:_?_:_".to_owned())
            && badge_atoms.contains(&"str:P1".to_owned())
            && badge_atoms.contains(&"str:Live".to_owned()),
        "{badge_atoms:?}"
    );
}

#[test]
fn test_let_bindings_in_map_and_use_memo_callbacks_lower_cleanly() {
    let tsx = r#"
        export default function App() {
            const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
            const summary = useMemo(() => {
                let text = "Empty";
                if (items.length > 0) {
                    text = "Has items";
                }
                return text;
            }, [items]);
            return (
                <VStack id="root">
                    <Text id="sum">{summary}</Text>
                    {items.map((item) => {
                        let label = item.name;
                        if (item.hidden) {
                            label = "Hidden";
                        }
                        return <Text key={item.id} id="row">{label}</Text>;
                    })}
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("let_callbacks.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(
        sink.diagnostics().iter().all(|d| d.code != "AE1051" && d.code != "AE1076"),
        "expected no AE1051 or AE1076 diagnostics: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().children().len(), 2);
}
