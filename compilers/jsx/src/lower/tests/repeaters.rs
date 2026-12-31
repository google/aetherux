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

//! Repeaters: `.map(...)` callbacks over runtime lists (constants, shadowing, keys,
//! destructuring) and the `.filter(...)` steps before them.
//!
//! Split out of `lower/tests/element.rs`; a child of `lower/tests.rs`, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_list_filter_becomes_typed_filter_info() {
    // The predicate is written the way an author would write it, wrappers
    // and all, and has to reduce to the query key and the two fields.
    let tsx = r#"
            export default function Feed() {
                const [searchQuery, setSearchQuery] = useState('');
                return (
                    <Box id="root">
                        {(props.news_feed || [])
                            .filter(
                                (item) =>
                                    !searchQuery ||
                                    (item.title || '')
                                        .toLowerCase()
                                        .includes(searchQuery.toLowerCase()) ||
                                    (item.source || '')
                                        .toLowerCase()
                                        .includes(searchQuery.toLowerCase()),
                            )
                            .map((item) => (
                                <Text id="row">{item.title}</Text>
                            ))}
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .expect("A recognised filter must not fail a strict build");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    let rep = each.repeater();
    assert_eq!(rep.items_state_key().to_str().unwrap(), "news_feed");
    assert!(rep.has_filter(), "The filter must survive as a typed message");
    let filter = rep.filter();
    assert_eq!(filter.query_state_key().to_str().unwrap(), "searchQuery");
    let fields: Vec<&str> = filter.match_fields().iter().map(|f| f.to_str().unwrap()).collect();
    assert_eq!(fields, vec!["title", "source"]);
    assert_eq!(sink.error_count(), 0);
    assert_eq!(sink.warning_count(), 0);

    // A list with no filter must not gain an empty one, or every reader
    // would have to tell "filters on nothing" apart from "does not filter".
    let plain = r#"
            export default function Plain() {
                return (
                    <Box id="root">
                        {(props.news_feed || []).map((item) => (
                            <Text id="row">{item.title}</Text>
                        ))}
                    </Box>
                );
            }
        "#;
    let mut plain_sink = aether_web_ssr::DiagnosticSink::new();
    let plain_bytes = compile_tsx_with_sink(plain, Path::new("plain.tsx"), &mut plain_sink)
        .expect("Compilation failed");
    let plain_screen = UIScreen::parse(&plain_bytes).expect("Protobuf parse failed");
    assert!(!plain_screen.root().children().get(0).unwrap().repeater().has_filter());
}

#[test]
fn test_unsupported_list_filter_is_reported_not_dropped() {
    // An imperative `.filter(...)` callback cannot be lowered to a CEL
    // expression or `FilterInfo`, and must be reported with AE1044 rather than
    // discarded in silence.
    let tsx = r#"
            export default function Feed() {
                return (
                    <Box id="root">
                        {(props.news_feed || [])
                            .filter((item) => {
                                console.log(item.score);
                                return item.score > 10;
                            })
                            .map((item) => (
                                <Text id="row">{item.title}</Text>
                            ))}
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("Permissive must still produce bytes");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    assert!(!screen.root().children().get(0).unwrap().repeater().has_filter());
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1044"));
    assert_eq!(sink.error_count(), 1);

    // Permissive still produces bytes; parity does not.
    let mut parity_sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("feed.tsx"),
        &mut parity_sink,
        CompilerProfile::Parity,
    )
    .is_err());
}

#[test]
fn test_list_filter_predicate_and_conditional_collection_become_conditional_render() {
    let tsx = r#"
            export default function TodoFeed() {
                const [todos] = useState([
                    { id: 1, title: 'A', completed: false, score: 20 },
                    { id: 2, title: 'B', completed: true, score: 5 },
                ]);
                const [filter] = useState('all');
                const activeTodos = todos.filter((t) => !t.completed);
                const completedTodos = todos.filter((t) => t.completed);
                const filteredTodos =
                    filter === 'active'
                        ? activeTodos
                        : filter === 'completed'
                            ? completedTodos
                            : todos;
                return (
                    <VStack id="root">
                        {todos
                            .filter((row) => row.score > 10)
                            .map((item) => (
                                <Text id="scored" key={item.id}>{item.title}</Text>
                            ))}
                        {filteredTodos.map((item) => (
                            <Box id="todo_row" key={item.id}>
                                <Text id="todo_title">{item.title}</Text>
                            </Box>
                        ))}
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("todo_feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Direct boolean predicate `.filter((row) => row.score > 10)`
    let scored_each = root.children().get(0).unwrap();
    assert_eq!(scored_each.repeater().items_state_key().to_str().unwrap(), "todos");
    assert!(!scored_each.repeater().has_filter());
    let scored_row = scored_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&scored_row), vec![Some(("_>_".to_string(), 2))]);
    let scored_atoms = binding_atoms(&scored_row, SPEC_CONDITIONAL_RENDER);
    assert!(scored_atoms.iter().any(|a| a == "id:item.score"), "{scored_atoms:?}");

    // 2. Conditional collection `filter === 'active' ? activeTodos : filter === 'completed' ?
    //    completedTodos : todos`
    let todo_each = root.children().get(1).unwrap();
    assert_eq!(todo_each.repeater().items_state_key().to_str().unwrap(), "todos");
    assert!(!todo_each.repeater().has_filter());
    let todo_row = todo_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&todo_row), vec![Some(("_?_:_".to_string(), 3))]);
    let todo_atoms = binding_atoms(&todo_row, SPEC_CONDITIONAL_RENDER);
    assert!(todo_atoms.iter().any(|a| a == "id:filter"), "{todo_atoms:?}");
    assert!(todo_atoms.iter().any(|a| a == "id:item.completed"), "{todo_atoms:?}");
}

#[test]
fn test_list_filter_edge_cases_and_mismatched_roots() {
    let tsx = r#"
            export default function EdgeCaseFeed() {
                const [todos] = useState([
                    { id: 1, title: 'Alpha', completed: false, score: 20, item: true },
                ]);
                const [showActive] = useState(true);
                const [query] = useState('al');
                const activeTodos = todos.filter((t) => !t.completed);
                const isHigh = (t: { score: number }) => t.score > 10;
                return (
                    <VStack id="root">
                        {(showActive ? activeTodos : todos)
                            .filter((t) => t.title.toLowerCase().includes(query.toLowerCase()))
                            .map((item) => (
                                <Text id="chained_cond_query" key={item.id}>{item.title}</Text>
                            ))}
                        {(showActive ? activeTodos : []).map((item) => (
                            <Text id="empty_alt" key={item.id}>{item.title}</Text>
                        ))}
                        {todos.filter(isHigh).map((item) => (
                            <Text id="named_pred" key={item.id}>{item.title}</Text>
                        ))}
                        {todos
                            .filter((idx, item) => idx.score > item)
                            .map((item, idx) => (
                                <Text id="swapped_params" key={item.id}>{item.title}</Text>
                            ))}
                        {todos
                            .filter(({ item }) => item)
                            .map((item) => (
                                <Text id="destructured_same_name" key={item.id}>{item.title}</Text>
                            ))}
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("edge_feed.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Conditional base + outer `.filter(includes(query))` must preserve BOTH filters via CEL
    //    `_&&_`
    let chained_each = root.children().get(0).unwrap();
    assert!(!chained_each.repeater().has_filter());
    let chained_row = chained_each.children().get(0).unwrap();
    assert_eq!(render_conditions(&chained_row), vec![Some(("_&&_".to_string(), 2))]);
    let chained_atoms = binding_atoms(&chained_row, SPEC_CONDITIONAL_RENDER);
    assert!(chained_atoms.iter().any(|a| a == "id:showActive"), "{chained_atoms:?}");
    assert!(chained_atoms.iter().any(|a| a == "id:item.completed"), "{chained_atoms:?}");
    assert!(chained_atoms.iter().any(|a| a == "id:query"), "{chained_atoms:?}");

    // 2. Empty array `[]` alternate lowers to `false` (not `true`)
    let empty_alt_each = root.children().get(1).unwrap();
    let empty_alt_row = empty_alt_each.children().get(0).unwrap();
    let empty_alt_ast = binding_ast(&empty_alt_row, SPEC_CONDITIONAL_RENDER);
    let empty_alt_arg2 = empty_alt_ast.call_expr().args().get(2).unwrap();
    assert!(empty_alt_arg2.const_expr().has_bool_value());
    assert!(!empty_alt_arg2.const_expr().bool_value());

    // 3. Named predicate function `todos.filter(isHigh)`
    let named_each = root.children().get(2).unwrap();
    let named_row = named_each.children().get(0).unwrap();
    let named_atoms = binding_atoms(&named_row, SPEC_CONDITIONAL_RENDER);
    assert!(named_atoms.iter().any(|a| a == "id:item"), "{named_atoms:?}");
    assert!(named_atoms.iter().any(|a| a == "str:score"), "{named_atoms:?}");

    // 4. Swapped 2-parameter `(idx, item) => idx.score > item` with `.map((item, idx) => ...)`
    let swapped_each = root.children().get(3).unwrap();
    let swapped_row = swapped_each.children().get(0).unwrap();
    let swapped_atoms = binding_atoms(&swapped_row, SPEC_CONDITIONAL_RENDER);
    assert!(swapped_atoms.iter().any(|a| a == "id:item.score"), "{swapped_atoms:?}");
    assert!(swapped_atoms.iter().any(|a| a == "id:idx"), "{swapped_atoms:?}");

    // 5. Destructured `{ item }` parameter with `.map((item) => ...)`
    let destruct_each = root.children().get(4).unwrap();
    let destruct_row = destruct_each.children().get(0).unwrap();
    let destruct_atoms = binding_atoms(&destruct_row, SPEC_CONDITIONAL_RENDER);
    assert!(destruct_atoms.iter().any(|a| a == "id:item.item"), "{destruct_atoms:?}");

    // 6. Mismatched conditional roots must emit AE1044
    let bad_tsx = r#"
            export default function BadConditionalRoots() {
                const [todos] = useState([{ id: 1, title: 'A', completed: false }]);
                const [archived] = useState([{ id: 2, title: 'B', completed: true }]);
                const [showActive] = useState(true);
                const list = showActive ? todos.filter((t) => !t.completed) : archived;
                return (
                    <VStack>
                        {list.map((item) => (
                            <Text key={item.id}>{item.title}</Text>
                        ))}
                    </VStack>
                );
            }
        "#;
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        bad_tsx,
        Path::new("bad_roots.tsx"),
        &mut bad_sink,
        CompilerProfile::Permissive,
    );
    assert!(
        bad_sink
            .diagnostics()
            .iter()
            .any(|d| d.code == DiagnosticCode::ListFilterNotCarried.as_str()),
        "Expected AE1044 for mismatched conditional roots, got: {:?}",
        bad_sink.diagnostics()
    );
}

#[test]
fn test_a_map_callbacks_constants_are_bound_and_its_other_statements_reported() {
    // #13: the first `return` of a render callback used to be taken and
    // the statements before it dropped, so `label` rendered as a read of a
    // state key nobody wrote. The callback's `const`s are bound for its
    // markup now, as a component body's are; any other statement before
    // the `return` is skipped and is AE1076.
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            const label = item.name.toUpperCase();
                            return <Text key={item.id}>{label}</Text>;
                        })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1076"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let text = format!("{:?}", screen.root().children().get(0).unwrap().children().get(0).unwrap());
    assert!(text.contains("toUpperCase"), "{text}");
    assert!(!text.contains("\"label\""), "{text}");

    let early_return = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            if (item.hidden) return null;
                            const label = item.name.toUpperCase();
                            return <Text key={item.id}>{label}</Text>;
                        })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(early_return, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1076"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert!(!format!("{:?}", each.repeater().key()).is_empty());
    let row = each.children().get(0).unwrap();
    let row_debug = format!("{row:?}");
    assert!(is_guarded(&row), "{row_debug}");
    assert!(row_debug.contains("toUpperCase"), "{row_debug}");

    let non_returning = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "Ada", hidden: false }]);
                return (
                    <Box id="root">
                        {items.map((item) => {
                            if (item.hidden) { console.log(item.id); }
                            return <Text key={item.id}>{item.name}</Text>;
                        })}
                        {items.map((item) => { return <Text key={item.id}>{item.name}</Text>; })}
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        non_returning,
        Path::new("list.tsx"),
        &mut sink,
        CompilerProfile::Parity
    )
    .is_err());
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1076").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    assert_eq!(found[0].severity, DiagnosticSeverity::Error);
    assert!(found[0].span.snippet.contains("if (item.hidden)"), "{:?}", found[0].span);
}

#[test]
fn test_a_map_callbacks_parameters_shadow_same_named_outer_bindings() {
    // Round 3 #12: names were resolved from the component's scope and never
    // saw the callback's parameters, so `index` below read the state
    // `index` and `item` the prop `item`. A parameter of the callback is
    // the runtime's per-row value, as in JavaScript: the binding reads the
    // repeater's own identifier, exactly as with no outer binding at all.
    fn row_binding(tsx: &str) -> String {
        let mut sink = DiagnosticSink::new();
        let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
            .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let each = screen.root().children().get(screen.root().children().len() - 1).unwrap();
        format!("{:?}", each.children().get(0).unwrap())
    }
    let plain = row_binding(
        r#"export default function App() {
            const [items] = useState([{ name: "a" }]);
            return <Box id="root">{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</Box>;
        }"#,
    );
    let shadowing_state = row_binding(
        r#"export default function App() {
            const [items] = useState([{ name: "a" }]);
            const [index, setIndex] = useState(7);
            return <Box id="root">{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</Box>;
        }"#,
    );
    assert_eq!(shadowing_state, plain);
    let shadowing_prop = row_binding(
        r#"function List({ item, items }) {
            return <VStack>{items.map((item, index) => <Text id="t">{index}{item.name}</Text>)}</VStack>;
        }
        export default function App() {
            const [items] = useState([{ name: "a" }]);
            return <Box id="root"><List item={{ name: "outer" }} items={items} /></Box>;
        }"#,
    );
    assert!(!shadowing_prop.contains("outer"), "{shadowing_prop}");
}

#[test]
fn test_a_callback_parameter_shadows_a_component_of_its_name() {
    // `({ icon: Icon }) => <Icon />` renders the row's own `icon`, as in
    // React; the top-level `Icon` used to be inlined in its place with
    // nothing said. The compiler cannot inline a value, so it says so.
    let tsx = r#"
            function Icon() { return <Text id="wrong">top-level Icon</Text>; }
            export default function App() {
                const [features] = useState([{ title: "a" }]);
                return (
                    <VStack id="root">
                        {features.map(({ icon: Icon, title }) => <Icon key={title} />)}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("features.tsx"), &mut sink);
    let found: Vec<&AetherDiagnostic> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(found.len(), 1, "{:#?}", sink.diagnostics());
    assert!(found[0].message.contains("`Icon` here is a local"), "{}", found[0].message);
    if let Ok(pb) = result {
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        assert!(!format!("{:?}", screen.root()).contains("top-level Icon"));
    }
}

#[test]
fn test_a_function_expression_map_callback_renders_its_template() {
    // `.map(function (row) { … })` used to be passed over: an empty
    // repeater iterating `item`, with nothing said. Its parameters shadow
    // outer names as an arrow's do.
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ name: "a" }]);
                const row = "outer";
                return (
                    <VStack id="root">
                        {items.map(function (row, i) { return <Text key={row.name} id="cell">{row.name}</Text>; })}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.repeater().item_variable_name().to_str().unwrap(), "row");
    assert_eq!(each.repeater().index_variable_name().to_str().unwrap(), "i");
    assert_eq!(each.children().len(), 1, "{each:?}");
    let cell = format!("{:?}", each.children().get(0).unwrap());
    assert!(cell.contains("cell") && !cell.contains("outer"), "{cell}");
}

#[test]
fn test_a_map_callback_key_becomes_the_repeater_key() {
    // `key={row.id}` on the returned element is the repeater's per-item
    // identity, lowered in the callback's frame: `row` is the row, not the
    // outer constant of the same name. A callback with no key leaves the
    // repeater unkeyed (positional ids).
    let tsx = r#"
            export default function App() {
                const [items] = useState([{ id: "a", name: "A" }]);
                const row = "outer";
                return (
                    <VStack id="root">
                        {items.map((row) => <Text key={row.id} id="cell">{row.name}</Text>)}
                        {items.map((it) => <Text id="other">{it.name}</Text>)}
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("list.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let keyed = screen.root().children().get(0).unwrap();
    assert!(keyed.repeater().has_key(), "{keyed:?}");
    // The key reads the row (`row.id`), never the outer constant.
    let key = format!("{:?}", keyed.repeater().key());
    assert!(key.contains("row") && key.contains("id") && !key.contains("outer"), "{key}");
    let unkeyed = screen.root().children().get(1).unwrap();
    assert!(!unkeyed.repeater().has_key(), "{unkeyed:?}");
}

#[test]
fn test_repeater_unwraps_conditional_and_inline_literal_arrays() {
    let tsx = r#"
            export default function Lists() {
                const [todoList] = useState([]);
                const [filter] = useState('all');
                const todos = (todoList && todoList.length > 0) ? todoList : [{ id: 1, text: 'x', completed: false }];
                const activeTodos = todos.filter(t => !t.completed);
                const filteredTodos = filter === 'active' ? activeTodos : todos;
                return (
                    <VStack id="root">
                        {filteredTodos.map((todo) => (
                            <Text id="todo">{todo.text}</Text>
                        ))}
                        {['item_1', 'item_2'].map((id) => (
                            <Text id={id}>{id}</Text>
                        ))}
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);
    let cond_each = root.children().get(0).unwrap();
    assert_eq!(cond_each.repeater().items_state_key().to_str().unwrap(), "todoList");
    let inline_0 = root.children().get(1).unwrap();
    assert_eq!(inline_0.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_0.id().to_str().unwrap(), "item_1");
    assert_eq!(inline_0.text_value().to_str().unwrap(), "item_1");
    let inline_1 = root.children().get(2).unwrap();
    assert_eq!(inline_1.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(inline_1.id().to_str().unwrap(), "item_2");
    assert_eq!(inline_1.text_value().to_str().unwrap(), "item_2");
}

#[test]
fn test_repeater_callback_destructuring_and_const_preamble() {
    let tsx = r#"
        export default function App() {
            const [users] = useState([
                { id: 'u1', profile: { name: 'Ada' }, role: 'admin' },
            ]);
            return (
                <VStack id="list">
                    {users.map(({ id, profile: { name }, role = 'member' }) => {
                        const badge = `${name} (${role})`;
                        return <Text key={id} id="row">{badge}</Text>;
                    })}
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("repeater_destruct.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let each = screen.root().children().get(0).unwrap();
    assert_eq!(each.r#type(), layout_rust_proto::NodeType::Each);
    assert!(each.repeater().has_key());
    let row = each.children().get(0).unwrap();
    let atoms = binding_atoms(&row, "value");
    assert!(atoms.iter().any(|a| a == "id:_item.profile.name"), "{atoms:?}");
    assert!(atoms.iter().any(|a| a == "id:_item.role"), "{atoms:?}");
}

fn strip_html_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

fn ssr_render_for_repeater_test(
    pb: &[u8],
    state_json: &str,
) -> aether_web_ssr::CanonicalLayoutArtifacts {
    let registry =
        aether_web_ssr::AtomicStyleRegistry::new(aether_web_ssr::CompilationMode::Production)
            .freeze();
    aether_web_ssr::transcode_protobuf_direct_single_pass(
        pb,
        "/repeater_test",
        "/_aether/styles/aether.css",
        "testhash",
        state_json,
        false,
        &registry,
    )
    .expect("SSR transcode failed")
}

#[test]
fn test_repeater_over_derived_prop_in_child_components_updates_with_state() {
    let tsx = r#"
        function Inner({ files }) {
            return (
                <VStack id="inner">
                    {files.map((f, i) => (
                        <Text key={i}>{`V ${f.n}`}</Text>
                    ))}
                </VStack>
            );
        }
        function Outer({ active }) {
            return <Inner files={active.files || []} />;
        }
        const THREADS = [
            { id: 'a', files: [{ n: 'f1' }, { n: 'f2' }] },
            { id: 'b', files: [{ n: 'g1' }] },
        ];
        export default function Page() {
            const [threads] = useState(THREADS);
            const [sel] = useState('a');
            const active = threads.find((t) => t.id === sel) || threads[0];
            return (
                <VStack id="root">
                    <Inner files={active.files} />
                    <Outer active={active} />
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse pb");
    assert_eq!(screen.derived_bindings().len(), 2, "expected 2 derived repeater bindings");
    for db in screen.derived_bindings().iter() {
        let dbg = format!("{:?}", db.expr());
        assert!(
            dbg.contains("threads") && dbg.contains("sel"),
            "derived binding {:?} missing reactive deps: {dbg}",
            db.key()
        );
    }

    let artifacts_a = ssr_render_for_repeater_test(&pb, "{}");
    let html_a = strip_html_comments(&artifacts_a.shell_root_html);
    assert_eq!(
        html_a.matches("<span>V f1</span>").count(),
        2,
        "expected f1 in both children:\n{html_a}"
    );
    assert_eq!(
        html_a.matches("<span>V f2</span>").count(),
        2,
        "expected f2 in both children:\n{html_a}"
    );
    assert!(!html_a.contains("V g1"), "{html_a}");

    let artifacts_b = ssr_render_for_repeater_test(&pb, r#"{"sel":"b"}"#);
    let html_b = strip_html_comments(&artifacts_b.shell_root_html);
    assert_eq!(
        html_b.matches("<span>V g1</span>").count(),
        2,
        "expected g1 after sel=b:\n{html_b}"
    );
    assert!(!html_b.contains("<span>V f1</span>"), "{html_b}");
}

#[test]
fn test_repeater_over_undefined_ternary_derived_const_in_page_and_child() {
    let tsx = r#"
        function ChildFiles({ active }) {
            return (
                <VStack id="child">
                    {(active.files || []).map((f, i) => (
                        <Text key={i}>{`C ${f.n}`}</Text>
                    ))}
                </VStack>
            );
        }
        const THREADS = [{ id: 'a', files: [{ n: 'f1' }, { n: 'f2' }] }];
        export default function Page() {
            const [threads] = useState(THREADS);
            const [sel] = useState('a');
            const active = sel ? threads.find((t) => t.id === sel) : undefined;
            return (
                <VStack id="root">
                    {active ? (
                        <VStack>
                            {(active.files || []).map((f, i) => (
                                <Text key={i}>{`P ${f.n}`}</Text>
                            ))}
                            <ChildFiles active={active} />
                        </VStack>
                    ) : null}
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse pb");
    assert!(
        !format!("{screen:?}").contains("undefined.files"),
        "repeater must never bind to literal undefined.files"
    );
    let artifacts_a = ssr_render_for_repeater_test(&pb, "{}");
    let html_a = strip_html_comments(&artifacts_a.shell_root_html);
    assert!(
        html_a.contains("<span>P f1</span>") && html_a.contains("<span>P f2</span>"),
        "{html_a}"
    );
    assert!(
        html_a.contains("<span>C f1</span>") && html_a.contains("<span>C f2</span>"),
        "{html_a}"
    );

    let artifacts_empty = ssr_render_for_repeater_test(&pb, r#"{"sel":""}"#);
    let html_empty = strip_html_comments(&artifacts_empty.shell_root_html);
    assert!(
        !html_empty.contains("<span>P f1</span>") && !html_empty.contains("<span>C f1</span>"),
        "{html_empty}"
    );
}

#[test]
fn test_nested_repeater_through_child_component_preserves_item_path() {
    let tsx = r#"
        function Blocks({ blocks }) {
            return (
                <VStack>
                    {blocks.map((block, bi) => (
                        <VStack key={bi}>
                            <Text>{`B:${block.kind}`}</Text>
                            {(block.items || []).map((it, ii) => (
                                <Text key={ii}>{`I:${it}`}</Text>
                            ))}
                        </VStack>
                    ))}
                </VStack>
            );
        }
        const THREADS = [{
            id: 'a',
            messages: [
                { id: 'm1', richBlocks: [{ kind: 'list', items: ['x1', 'x2'] }] },
                { id: 'm2', richBlocks: [{ kind: 'quote', items: ['y1'] }] },
            ],
        }];
        export default function Page() {
            const [threads] = useState(THREADS);
            const [sel] = useState('a');
            const active = threads.find((t) => t.id === sel) || threads[0];
            return (
                <VStack id="root">
                    {(active.messages || []).map((msg, i) => (
                        <VStack key={i}>
                            <Text>{`M:${msg.id}`}</Text>
                            <Blocks blocks={msg.richBlocks || []} />
                        </VStack>
                    ))}
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse pb");
    let outer_each = screen.root().children().get(0).unwrap();
    assert_eq!(outer_each.r#type(), layout_rust_proto::NodeType::Each);
    assert!(
        outer_each.repeater().items_state_key().to_str().unwrap().starts_with("__ae_derived_cel_"),
        "outer derived collection should materialize: {:?}",
        outer_each.repeater().items_state_key()
    );
    let outer_row = outer_each.children().get(0).unwrap();
    let blocks_wrap = outer_row.children().get(1).unwrap();
    let mid_each = blocks_wrap.children().get(0).unwrap();
    assert_eq!(mid_each.repeater().items_state_key().to_str().unwrap(), "msg.richBlocks");
    let inner_each = mid_each.children().get(0).unwrap().children().get(1).unwrap();
    assert_eq!(inner_each.repeater().items_state_key().to_str().unwrap(), "block.items");

    let artifacts = ssr_render_for_repeater_test(&pb, "{}");
    let html = strip_html_comments(&artifacts.shell_root_html);
    assert!(html.contains("<span>M:m1</span>") && html.contains("<span>M:m2</span>"), "{html}");
    assert!(html.contains("ae-tpl:msg.richBlocks:"), "{html}");
    assert!(html.contains("ae-tpl:block.items:"), "{html}");
}

#[test]
fn test_repeater_slice_variants_without_filter_in_page_and_child() {
    let tsx = r#"
        function EarlierMessages({ messages }) {
            return (
                <VStack id="earlier">
                    {(messages || []).slice(0, -1).map((m, i) => (
                        <Text key={i}>{`E:${m.id}`}</Text>
                    ))}
                </VStack>
            );
        }
        const MSGS = [{ id: 'm1' }, { id: 'm2' }, { id: 'm3' }];
        const THREADS = [{ id: 'a', messages: [{ id: 'm1' }, { id: 'm2' }, { id: 'm3' }] }];
        export default function Page() {
            const [msgs] = useState(MSGS);
            const [threads] = useState(THREADS);
            const [sel] = useState('a');
            const active = threads.find((t) => t.id === sel) || threads[0];
            return (
                <VStack id="root">
                    {msgs.slice(0, -1).map((m, i) => (<Text key={i}>{`P0:${m.id}`}</Text>))}
                    {msgs.slice(1).map((m, i) => (<Text key={i}>{`P1:${m.id}`}</Text>))}
                    {msgs.slice(0, 2).map((m, i) => (<Text key={i}>{`P2:${m.id}`}</Text>))}
                    <EarlierMessages messages={active.messages} />
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let artifacts = ssr_render_for_repeater_test(&pb, "{}");
    let html = strip_html_comments(&artifacts.shell_root_html);
    // slice(0, -1) -> m1, m2 (not m3)
    assert!(
        html.contains("<span>P0:m1</span>")
            && html.contains("<span>P0:m2</span>")
            && !html.contains("<span>P0:m3</span>"),
        "{html}"
    );
    // slice(1) -> m2, m3 (not m1)
    assert!(
        !html.contains("<span>P1:m1</span>")
            && html.contains("<span>P1:m2</span>")
            && html.contains("<span>P1:m3</span>"),
        "{html}"
    );
    // slice(0, 2) -> m1, m2 (not m3)
    assert!(
        html.contains("<span>P2:m1</span>")
            && html.contains("<span>P2:m2</span>")
            && !html.contains("<span>P2:m3</span>"),
        "{html}"
    );
    // child component over derived prop + slice(0, -1) -> m1, m2 (not m3)
    assert!(
        html.contains("<span>E:m1</span>")
            && html.contains("<span>E:m2</span>")
            && !html.contains("<span>E:m3</span>"),
        "{html}"
    );
}
