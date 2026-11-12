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

//! Repeaters: keyed and unkeyed expansion, windowing, reveal and tree patches.

use super::*;

/// Builds `Each` fixtures: a text node whose value is bound to an
/// expression, and the repeater node itself.
mod repeater_fixtures {
    use super::*;

    pub fn ident(name: &str) -> ProtoExpr {
        let mut expr = ProtoExpr::new();
        let mut ident = ProtoIdent::new();
        ident.set_name(name);
        expr.set_ident_expr(ident);
        expr
    }

    pub fn select(root: &str, field: &str) -> ProtoExpr {
        let mut expr = ProtoExpr::new();
        let mut select = ProtoSelect::new();
        select.set_operand(ident(root));
        select.set_field(field);
        expr.set_select_expr(select);
        expr
    }

    pub fn bound_text(id: &str, value: ProtoExpr) -> layout_rust_proto::UINode {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Text);
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key("value");
        binding.set_ast(value);
        node.state_bindings_mut().push(binding);
        node
    }

    pub fn each(
        id: &str,
        items_key: &str,
        item_var: &str,
        index_var: &str,
        children: Vec<layout_rust_proto::UINode>,
    ) -> layout_rust_proto::UINode {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Each);
        node.repeater_mut().set_items_state_key(items_key);
        node.repeater_mut().set_item_variable_name(item_var);
        node.repeater_mut().set_index_variable_name(index_var);
        node.set_children(children.into_iter());
        node
    }

    pub fn load(
        root: layout_rust_proto::UINode,
        store: &std::sync::Arc<StateStore>,
    ) -> UIViewportState {
        use protobuf::Serialize as _;
        let viewport = UIViewportState::new();
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_root(root);
        crate::upb_parser::apply_serialized_layout(
            &screen.serialize().unwrap(),
            &viewport,
            store.clone(),
            None,
        )
        .unwrap();
        viewport
    }

    /// `(id, text)` of every child of the node `id` names.
    pub fn rows(viewport: &UIViewportState, id: &str) -> Vec<(String, String)> {
        let tree = viewport.render_tree.load_full().unwrap();
        let handle = tree.find_by_id(id);
        (0..tree.child_count(handle))
            .map(|n| tree.node(tree.child(handle, n)).unwrap())
            .map(|node| {
                (
                    node.id().to_str().unwrap().to_string(),
                    node.text_value().to_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    pub fn update(viewport: &UIViewportState, key: &str, value: &str) -> DataUpdateOutcome {
        viewport
            .apply_data_update_outcome(HashMap::from([(key.to_string(), value.to_string())]))
            .unwrap()
    }
}

/// A repeater iterates the JSON list stored under its items key, and a
/// write to that key rebuilds exactly its child run: the run's handle is
/// the whole delta, the instances' registrations are replaced rather
/// than accumulated, and an empty list shows the `Fallback` child.
#[test]
fn test_repeater_expands_the_list_under_its_items_key_and_rebuilds_on_write() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), r#"[{"title":"Alpha"},{"title":"Beta"}]"#.to_string());
    let mut empty = layout_rust_proto::UINode::new();
    empty.set_id("empty");
    empty.set_type(layout_rust_proto::NodeType::Fallback);
    empty.set_text_value("Nothing here");
    let viewport = load(
        each(
            "feed_each",
            "state.feed",
            "item",
            "i",
            vec![bound_text("row", select("item", "title")), bound_text("pos", ident("i")), empty],
        ),
        &store,
    );

    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), "Alpha".to_string()),
            ("feed_each:0:pos".to_string(), "0".to_string()),
            ("feed_each:1:row".to_string(), "Beta".to_string()),
            ("feed_each:1:pos".to_string(), "1".to_string()),
        ]
    );
    assert!(
        viewport.reactive_ast_bindings.lock().unwrap().get("item").is_none(),
        "a loop variable is not a state key"
    );
    let each_handle = viewport.render_tree.load_full().unwrap().find_by_id("feed_each");
    let generation = viewport.render_tree.load_full().unwrap().generation();

    let outcome = update(&viewport, "feed", r#"[{"title":"Gamma"}]"#);
    // Unkeyed: the first instance is rebound in place, the second dropped.
    assert!(changes_within(&viewport, &outcome.delta.changed_handles, each_handle));
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), "Gamma".to_string()),
            ("feed_each:0:pos".to_string(), "0".to_string()),
        ]
    );
    assert!(
        viewport.node_template_styles.lock().unwrap().get("feed_each:1:row").is_none(),
        "a dropped instance leaves no registration behind"
    );
    assert_eq!(viewport.render_tree.load_full().unwrap().generation(), generation);

    update(&viewport, "feed", "[]");
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![("empty".to_string(), "Nothing here".to_string())]
    );
    update(&viewport, "feed", r#"["plain"]"#);
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), String::new()),
            ("feed_each:0:pos".to_string(), "0".to_string()),
        ],
        "a non-object item has no fields; the index still binds"
    );
}

/// A repeater's typed filter narrows the list by the query key -- a
/// write to which rebuilds the run -- with the web renderer's semantics:
/// case-insensitive, substring unless the mode says otherwise, capped by
/// `max_results`, and never narrowing on an empty query.
#[test]
fn test_repeater_filter_narrows_by_query_and_rebuilds_on_query_write() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state(
        "feed".to_string(),
        r#"[{"title":"Alpha"},{"title":"Beta"},{"title":"Alphabet"}]"#.to_string(),
    );
    let mut substring =
        each("by_sub", "feed", "item", "", vec![bound_text("row", select("item", "title"))]);
    substring.repeater_mut().filter_mut().set_query_state_key("state.q");
    substring.repeater_mut().filter_mut().match_fields_mut().push("title");
    let mut prefix =
        each("by_prefix", "feed", "item", "", vec![bound_text("row", select("item", "title"))]);
    prefix.repeater_mut().filter_mut().set_query_state_key("q");
    prefix.repeater_mut().filter_mut().match_fields_mut().push("title");
    prefix.repeater_mut().filter_mut().set_match_mode(layout_rust_proto::MatchMode::Prefix);
    prefix.repeater_mut().filter_mut().set_max_results(1);
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.set_children([substring, prefix].into_iter());
    let viewport = load(root, &store);
    let titles = |id: &str| -> Vec<String> {
        rows(&viewport, id).into_iter().map(|(_, text)| text).collect()
    };

    assert_eq!(titles("by_sub"), vec!["Alpha", "Beta", "Alphabet"], "no query passes everything");
    assert_eq!(titles("by_prefix"), vec!["Alpha"], "max_results caps the kept items");

    let outcome = update(&viewport, "q", " ALPH ");
    let tree = viewport.render_tree.load_full().unwrap();
    // Both repeaters re-evaluate, but only `by_sub`'s kept items change:
    // `by_prefix` still keeps just "Alpha", so it is left untouched.
    let by_sub = tree.find_by_id("by_sub");
    drop(tree);
    assert!(
        changes_within(&viewport, &outcome.delta.changed_handles, by_sub),
        "a query write changes only the repeaters whose kept items changed: {:?}",
        outcome.delta.changed_handles
    );
    assert_eq!(titles("by_sub"), vec!["Alpha", "Alphabet"]);
    assert_eq!(titles("by_prefix"), vec!["Alpha"]);

    update(&viewport, "q", "bet");
    assert_eq!(titles("by_sub"), vec!["Beta", "Alphabet"]);
    assert_eq!(titles("by_prefix"), vec!["Beta"]);
}

/// An unkeyed repeater's identity is position: replacing every item rebinds the existing
/// instances in place (same handles, new text) instead of re-mounting them, and only a
/// longer or shorter list mounts or drops instances at the tail.
#[test]
fn test_unkeyed_repeater_rebinds_instances_in_place_by_position() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state(
        "feed".to_string(),
        r#"[{"title":"A"},{"title":"B"},{"title":"C"}]"#.to_string(),
    );
    let viewport = load(
        each("feed_each", "feed", "item", "", vec![bound_text("row", select("item", "title"))]),
        &store,
    );
    let before = child_handles(&viewport, "feed_each");
    update(&viewport, "feed", r#"[{"title":"X"},{"title":"Y"},{"title":"Z"}]"#);
    assert_eq!(child_handles(&viewport, "feed_each"), before, "rebound in place");
    let texts: Vec<String> = rows(&viewport, "feed_each").into_iter().map(|(_, t)| t).collect();
    assert_eq!(texts, vec!["X", "Y", "Z"]);
    update(&viewport, "feed", r#"[{"title":"P"},{"title":"Q"}]"#);
    let after = child_handles(&viewport, "feed_each");
    assert_eq!(after[..], before[..2], "a shorter list drops only the tail");
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), "P".to_string()),
            ("feed_each:1:row".to_string(), "Q".to_string()),
        ]
    );
    assert!(viewport.node_template_styles.lock().unwrap().get("feed_each:2:row").is_none());
    // Bindings still track the rebound items.
    update(&viewport, "feed", r#"[{"title":"P"},{"title":"R"}]"#);
    assert_eq!(rows(&viewport, "feed_each")[1].1, "R");
}

/// Whether every handle in `changed` is `run` or a node under it, and `run` is among them.
fn changes_within(
    viewport: &UIViewportState,
    changed: &[crate::upb_node_tree::NodeHandle],
    run: crate::upb_node_tree::NodeHandle,
) -> bool {
    let tree = viewport.render_tree.load_full().unwrap();
    changed.contains(&run)
        && changed.iter().all(|&h| {
            let mut cur = h;
            while cur != crate::upb_node_tree::INVALID_NODE_HANDLE {
                if cur == run {
                    return true;
                }
                cur = tree.parent(cur);
            }
            false
        })
}

/// The handles of every child of the node `id` names, in order.
fn child_handles(viewport: &UIViewportState, id: &str) -> Vec<crate::upb_node_tree::NodeHandle> {
    let tree = viewport.render_tree.load_full().unwrap();
    let handle = tree.find_by_id(id);
    (0..tree.child_count(handle)).map(|n| tree.child(handle, n)).collect()
}

/// Paginating a feed appends: the existing instances keep their handles,
/// ids and index bindings, only the new tail is mounted, and a write
/// that leaves the list as it was publishes nothing at all.
#[test]
fn test_repeater_append_keeps_existing_instances_and_unchanged_write_is_a_no_op() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), r#"[{"title":"A"},{"title":"B"}]"#.to_string());
    let viewport = load(
        each(
            "feed_each",
            "feed",
            "item",
            "i",
            vec![bound_text("row", select("item", "title")), bound_text("pos", ident("i"))],
        ),
        &store,
    );
    let each_handle = viewport.render_tree.load_full().unwrap().find_by_id("feed_each");
    let before = child_handles(&viewport, "feed_each");
    assert_eq!(before.len(), 4);

    let outcome = update(&viewport, "feed", r#"[{"title":"A"},{"title":"B"}]"#);
    assert!(outcome.delta.changed_handles.is_empty(), "an unchanged list is not rebuilt");
    assert_eq!(child_handles(&viewport, "feed_each"), before);

    for (page, json) in [
        r#"[{"title":"A"},{"title":"B"},{"title":"C"}]"#,
        r#"[{"title":"A"},{"title":"B"},{"title":"C"},{"title":"D"},{"title":"E"}]"#,
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = update(&viewport, "feed", json);
        assert_eq!(outcome.delta.changed_handles, vec![each_handle], "page {page}");
        let after = child_handles(&viewport, "feed_each");
        assert_eq!(&after[..4], &before[..], "page {page}: existing instances keep handles");
    }
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), "A".to_string()),
            ("feed_each:0:pos".to_string(), "0".to_string()),
            ("feed_each:1:row".to_string(), "B".to_string()),
            ("feed_each:1:pos".to_string(), "1".to_string()),
            ("feed_each:2:row".to_string(), "C".to_string()),
            ("feed_each:2:pos".to_string(), "2".to_string()),
            ("feed_each:3:row".to_string(), "D".to_string()),
            ("feed_each:3:pos".to_string(), "3".to_string()),
            ("feed_each:4:row".to_string(), "E".to_string()),
            ("feed_each:4:pos".to_string(), "4".to_string()),
        ]
    );

    // A change inside the existing prefix falls back to a rebuild and
    // still lands the right rows.
    update(&viewport, "feed", r#"[{"title":"Z"},{"title":"B"}]"#);
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:0:row".to_string(), "Z".to_string()),
            ("feed_each:0:pos".to_string(), "0".to_string()),
            ("feed_each:1:row".to_string(), "B".to_string()),
            ("feed_each:1:pos".to_string(), "1".to_string()),
        ]
    );
}

/// `count` items `{"t":"<prefix><i>"}` as a JSON list.
fn feed_json(prefix: &str, count: usize) -> String {
    let items: Vec<String> = (0..count).map(|i| format!(r#"{{"t":"{prefix}{i}"}}"#)).collect();
    format!("[{}]", items.join(","))
}

/// Mounts `root` into a fresh viewport whose repeater window is `window`.
fn load_windowed(
    root: layout_rust_proto::UINode,
    store: &std::sync::Arc<StateStore>,
    window: usize,
) -> UIViewportState {
    use protobuf::Serialize as _;
    let viewport = UIViewportState::new();
    viewport.set_repeater_window(window);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        store.clone(),
        None,
    )
    .unwrap();
    viewport
}

/// A node `id` of `node_type` with `children`.
pub(super) fn container(
    id: &str,
    node_type: layout_rust_proto::NodeType,
    children: Vec<layout_rust_proto::UINode>,
) -> layout_rust_proto::UINode {
    let mut node = layout_rust_proto::UINode::new();
    node.set_id(id);
    node.set_type(node_type);
    node.set_children(children.into_iter());
    node
}

/// A repeater under a vertical scroll mounts only its window; the host
/// mounts more on demand, appended after the mounted instances (which
/// keep their handles), and a write past the window keeps the window.
#[test]
fn test_windowed_repeater_mounts_a_prefix_and_materializes_on_demand() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), feed_json("r", 10));
    let row = vec![bound_text("row", select("item", "t"))];
    let feed = each("feed_each", "feed", "item", "", row);
    let root = container("scroll", layout_rust_proto::NodeType::ScrollView, vec![feed]);
    let viewport = load_windowed(root, &store, 3);
    let each_handle = viewport.render_tree.load_full().unwrap().find_by_id("feed_each");
    let texts = |v: &UIViewportState| -> Vec<String> {
        rows(v, "feed_each").into_iter().map(|(_, text)| text).collect()
    };

    assert_eq!(texts(&viewport), vec!["r0", "r1", "r2"], "only the window mounts");
    assert_eq!(viewport.repeater_pending(each_handle), 7);
    let first = child_handles(&viewport, "feed_each");

    assert_eq!(viewport.materialize_repeater(each_handle, 4), vec![each_handle]);
    assert_eq!(texts(&viewport), vec!["r0", "r1", "r2", "r3", "r4", "r5", "r6"]);
    assert_eq!(&child_handles(&viewport, "feed_each")[..3], &first[..], "instances are kept");
    assert_eq!(viewport.repeater_pending(each_handle), 3);

    // Items past the window changing still reports the repeater, so the
    // host re-reads what is pending; the mounted window is untouched.
    let outcome = update(&viewport, "feed", &feed_json("r", 12));
    assert_eq!(outcome.delta.changed_handles, vec![each_handle]);
    assert_eq!(texts(&viewport).len(), 7);
    assert_eq!(viewport.repeater_pending(each_handle), 5);

    // A change inside the window lands, still windowed.
    update(&viewport, "feed", &feed_json("s", 12));
    assert_eq!(texts(&viewport), vec!["s0", "s1", "s2", "s3", "s4", "s5", "s6"]);

    assert!(!viewport.materialize_repeater(each_handle, usize::MAX).is_empty());
    assert_eq!(texts(&viewport).len(), 12, "materializing everything mounts every item");
    assert_eq!(viewport.repeater_pending(each_handle), 0);
    assert!(viewport.materialize_repeater(each_handle, 5).is_empty(), "nothing is pending");
    update(&viewport, "feed", &feed_json("s", 14));
    assert_eq!(texts(&viewport).len(), 14, "a fully mounted repeater stays unbounded");
}

/// A scroll to a row the window left unmounted mounts the list up to that
/// row (plus the lookahead), found from the id alone, and nothing else.
#[test]
fn test_reveal_id_mounts_a_windowed_repeater_up_to_the_named_row() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), feed_json("r", 20));
    let row = vec![bound_text("row", select("item", "t"))];
    let feed = each("feed_each", "feed", "item", "", row);
    let root = container("scroll", layout_rust_proto::NodeType::ScrollView, vec![feed]);
    let viewport = load_windowed(root, &store, 3);
    let each_handle = viewport.render_tree.load_full().unwrap().find_by_id("feed_each");
    let first = child_handles(&viewport, "feed_each");

    assert_eq!(viewport.reveal_id("feed_each:12:row", 2), vec![each_handle]);
    assert_eq!(rows(&viewport, "feed_each").len(), 15, "rows 0..=12 plus the lookahead");
    assert_eq!(&child_handles(&viewport, "feed_each")[..3], &first[..], "instances are kept");
    assert!(viewport.render_tree.load_full().unwrap().find_by_id("feed_each:12:row") >= 0);
    assert_eq!(viewport.repeater_pending(each_handle), 5);

    assert!(viewport.reveal_id("feed_each:12:row", 2).is_empty(), "already mounted");
    assert!(viewport.reveal_id("feed_each:13", 2).is_empty(), "mounted (the lookahead)");
    assert!(viewport.reveal_id("feed_each:99:row", 2).is_empty(), "past the end");
    assert!(viewport.reveal_id("feed_each:x1:row", 2).is_empty(), "not an index");
    assert!(viewport.reveal_id("feed_eachx:17", 2).is_empty(), "another id");
    assert!(viewport.reveal_id("nothing", 2).is_empty());
    assert_eq!(rows(&viewport, "feed_each").len(), 15);

    assert_eq!(viewport.reveal_id("feed_each:19", 0), vec![each_handle]);
    assert_eq!(viewport.repeater_pending(each_handle), 0);
}

/// A keyed repeater's rows are named by key; the key of each pending item
/// is evaluated to find the row.
#[test]
fn test_reveal_id_finds_a_keyed_row_by_its_key() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    let items: Vec<String> = (0..10).map(|i| format!(r#"{{"id":"item{i}","t":"T{i}"}}"#)).collect();
    store.set_state("feed".to_string(), format!("[{}]", items.join(",")));
    let mut feed =
        each("feed_each", "feed", "item", "", vec![bound_text("row", select("item", "t"))]);
    feed.repeater_mut().set_key(select("item", "id"));
    let root = container("scroll", layout_rust_proto::NodeType::ScrollView, vec![feed]);
    let viewport = load_windowed(root, &store, 2);
    assert_eq!(rows(&viewport, "feed_each").len(), 2);

    // `kitem1` is a prefix of nothing pending but must not match `kitem10`-style keys.
    assert!(viewport.reveal_id("feed_each:kitem:row", 0).is_empty(), "no such key");
    assert!(!viewport.reveal_id("feed_each:kitem6:row", 0).is_empty());
    assert_eq!(
        rows(&viewport, "feed_each").last().map(|(id, _)| id.clone()),
        Some("feed_each:kitem6:row".to_string())
    );
    assert_eq!(rows(&viewport, "feed_each").len(), 7);
}

/// A node of a nested repeater inside a row past the window names the
/// outer row; mounting it mounts the inner repeater's rows with it.
#[test]
fn test_reveal_id_mounts_the_row_holding_a_nested_repeater_node() {
    use layout_rust_proto::NodeType;
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), feed_json("r", 20));
    store.set_state("tags".to_string(), feed_json("g", 3));
    let label = bound_text("label", select("tag", "t"));
    let tags = each("tags_each", "tags", "tag", "", vec![label]);
    let card = container("card", NodeType::Stack, vec![tags]);
    let feed = each("feed_each", "feed", "item", "", vec![card]);
    let root = container("scroll", NodeType::ScrollView, vec![feed]);
    let viewport = load_windowed(root, &store, 3);
    let target = "feed_each:12:tags_each:1:label";
    let find = |id: &str| viewport.render_tree.load_full().unwrap().find_by_id(id);
    assert!(find(target) < 0);

    assert!(!viewport.reveal_id(target, 0).is_empty());
    assert_eq!(rows(&viewport, "feed_each").len(), 13);
    assert!(find(target) >= 0, "the inner row is mounted with its outer row");
    assert_eq!(rows(&viewport, "feed_each:12:tags_each").len(), 3);
}

/// Only a repeater the Android lazy scroll can turn into lazy items is
/// windowed: a child of a vertical scroll, or of its sole STACK child.
#[test]
fn test_repeater_window_applies_only_under_a_vertical_scroll() {
    use layout_rust_proto::NodeType;
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("feed".to_string(), feed_json("r", 10));
    let feed =
        || each("feed_each", "feed", "item", "", vec![bound_text("row", select("item", "t"))]);
    let mounted = |root: layout_rust_proto::UINode, window: usize| -> usize {
        rows(&load_windowed(root, &store, window), "feed_each").len()
    };

    let scroll = || container("scroll", NodeType::ScrollView, vec![feed()]);
    assert_eq!(mounted(scroll(), 4), 4, "a scroll child");
    assert_eq!(mounted(scroll(), 0), 10, "window 0 mounts everything");
    let wrapper = || container("w", NodeType::Stack, vec![feed()]);
    let wrapped = container("scroll", NodeType::ScrollView, vec![wrapper()]);
    assert_eq!(mounted(wrapped, 4), 4, "a child of the scroll's sole STACK");
    // The direction reaches the core only through a linked style.
    let linked = crate::test_link::lock();
    let mut horizontal = scroll();
    horizontal.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    let horizontal = linked.root(horizontal).root().to_owned();
    assert_eq!(mounted(horizontal, 4), 10, "a horizontal scroll");
    assert_eq!(mounted(container("s", NodeType::Stack, vec![feed()]), 4), 10, "no scroll");
    let boxed = container("b", NodeType::Box, vec![feed()]);
    let deep = container(
        "scroll",
        NodeType::ScrollView,
        vec![container("w", NodeType::Stack, vec![boxed])],
    );
    assert_eq!(mounted(deep, 4), 10, "deeper than the sole wrapper");
    let not_sole = container(
        "scroll",
        NodeType::ScrollView,
        vec![wrapper(), container("x", NodeType::Box, vec![])],
    );
    assert_eq!(mounted(not_sole, 4), 10, "a STACK that is not the scroll's only child");
}

/// A keyed repeater names its instances by key, so a reorder or removal
/// keeps the surviving instances' handles and forgets only the removed
/// ones; a changed item under the same key is remounted.
#[test]
fn test_keyed_repeater_reorders_and_removes_by_key() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state(
        "feed".to_string(),
        r#"[{"id":"a","t":"A"},{"id":"b","t":"B"},{"id":"c","t":"C"}]"#.to_string(),
    );
    let mut feed =
        each("feed_each", "feed", "item", "", vec![bound_text("row", select("item", "t"))]);
    feed.repeater_mut().set_key(select("item", "id"));
    let viewport = load(feed, &store);
    let ids = |v: &UIViewportState| -> Vec<String> {
        rows(v, "feed_each").into_iter().map(|(id, _)| id).collect()
    };
    assert_eq!(ids(&viewport), vec!["feed_each:ka:row", "feed_each:kb:row", "feed_each:kc:row"]);
    let before = child_handles(&viewport, "feed_each");

    update(&viewport, "feed", r#"[{"id":"c","t":"C"},{"id":"a","t":"A"}]"#);
    assert_eq!(ids(&viewport), vec!["feed_each:kc:row", "feed_each:ka:row"]);
    assert_eq!(child_handles(&viewport, "feed_each"), vec![before[2], before[0]]);
    assert!(
        viewport.node_template_styles.lock().unwrap().get("feed_each:kb:row").is_none(),
        "a removed keyed instance leaves no registration behind"
    );

    update(&viewport, "feed", r#"[{"id":"c","t":"C2"},{"id":"a","t":"A"}]"#);
    assert_eq!(
        rows(&viewport, "feed_each"),
        vec![
            ("feed_each:kc:row".to_string(), "C2".to_string()),
            ("feed_each:ka:row".to_string(), "A".to_string()),
        ]
    );
    assert_eq!(child_handles(&viewport, "feed_each")[1], before[0], "unchanged item is kept");

    // Duplicate keys fall back to index ids.
    update(&viewport, "feed", r#"[{"id":"x","t":"1"},{"id":"x","t":"2"}]"#);
    assert_eq!(ids(&viewport), vec!["feed_each:0:row", "feed_each:1:row"]);
}

/// A repeater nested in another's template keeps the outer loop scope
/// when only its own items key is written.
#[test]
fn test_nested_repeater_rebuilds_in_its_outer_scope() {
    use repeater_fixtures::*;
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("groups".to_string(), r#"[{"name":"G1"}]"#.to_string());
    store.set_state("members".to_string(), r#"["a","b"]"#.to_string());
    let inner = each(
        "inner",
        "members",
        "m",
        "",
        vec![bound_text("group", select("g", "name")), bound_text("member", ident("m"))],
    );
    let viewport = load(each("outer", "groups", "g", "", vec![inner]), &store);
    let inner_id = "outer:0:inner";
    assert_eq!(
        rows(&viewport, inner_id),
        vec![
            ("outer:0:inner:0:group".to_string(), "G1".to_string()),
            ("outer:0:inner:0:member".to_string(), "a".to_string()),
            ("outer:0:inner:1:group".to_string(), "G1".to_string()),
            ("outer:0:inner:1:member".to_string(), "b".to_string()),
        ]
    );

    let inner_handle = viewport.render_tree.load_full().unwrap().find_by_id(inner_id);
    let outcome = update(&viewport, "members", r#"["c"]"#);
    // Unkeyed: the first member is rebound in place, the second dropped.
    assert!(
        changes_within(&viewport, &outcome.delta.changed_handles, inner_handle),
        "only the inner run changes: {:?}",
        outcome.delta.changed_handles
    );
    assert_eq!(
        rows(&viewport, inner_id),
        vec![
            ("outer:0:inner:0:group".to_string(), "G1".to_string()),
            ("outer:0:inner:0:member".to_string(), "c".to_string()),
        ]
    );
}

/// Tree patches are structural edits on the copy-on-write path: inserts
/// and removes re-issue only the parent's child run, updates only the node,
/// the generation never changes, and registrations follow the nodes.
#[test]
fn test_tree_patches_edit_in_place_and_track_registrations() {
    use protobuf::Serialize as _;
    let viewport = std::sync::Arc::new(UIViewportState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("label".to_string(), "from state".to_string());
    viewport.set_state_store(state_store.clone());

    let text = |id: &str, value: &str| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Text);
        node.set_text_value(value);
        node.class_selectors_mut().push("cls");
        node
    };
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(text("a", "A"));
    root.children_mut().push(text("c", "C"));
    let apply = |patches: crate::ProtoTreePatches| {
        viewport.apply_tree_patches(patches.serialize().unwrap()).unwrap()
    };

    let mut patches = crate::ProtoTreePatches::new();
    let mut insert_root = crate::ProtoTreePatch::new();
    insert_root.insert_mut().set_node(root);
    patches.patches_mut().push(insert_root);
    assert!(apply(patches).is_empty(), "a root insert is a generation change, not a delta");
    let tree = viewport.render_tree.load_full().unwrap();
    let generation = tree.generation();
    let root_handle = tree.root();
    let a_handle = tree.find_by_id("a");
    let c_handle = tree.find_by_id("c");
    drop(tree);

    // Insert `b` between `a` and `c`, binding its text to `label`.
    let mut b = text("b", "B");
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("label");
    binding.ast_mut().set_ident_expr(ident);
    b.state_bindings_mut().push(binding);
    let mut patches = crate::ProtoTreePatches::new();
    let mut insert = crate::ProtoTreePatch::new();
    insert.insert_mut().set_parent_id("root");
    insert.insert_mut().set_index(1);
    insert.insert_mut().set_node(b);
    patches.patches_mut().push(insert);
    assert_eq!(apply(patches), vec![root_handle], "an insert reconciles the parent's run");

    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.generation(), generation);
    assert_eq!(tree.child_count(root_handle), 3);
    let ids: Vec<String> = (0..3)
        .map(|n| tree.node(tree.child(root_handle, n)).unwrap().id().to_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["a", "b", "c"]);
    assert_eq!(
        tree.find_by_id("a"),
        a_handle,
        "siblings in the reconciled run preserve their handles"
    );
    assert_eq!(
        tree.find_by_id("c"),
        c_handle,
        "siblings after the insertion point also preserve their handles"
    );
    let b_handle = tree.find_by_id("b");
    assert_eq!(tree.node(b_handle).unwrap().text_value().to_str().unwrap(), "from state");
    assert!(viewport.reactive_ast_bindings.lock().unwrap().contains_key("label"));
    drop(tree);

    // Update `c` in place: only its handle is reported and it keeps resolving.
    let mut patches = crate::ProtoTreePatches::new();
    let mut update = crate::ProtoTreePatch::new();
    update.update_mut().set_node_id("c");
    update.update_mut().set_node(text("c", "C2"));
    patches.patches_mut().push(update);
    assert_eq!(apply(patches), vec![c_handle]);
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.node(c_handle).unwrap().text_value().to_str().unwrap(), "C2");
    assert_eq!(tree.find_by_id("b"), b_handle);
    drop(tree);

    // Remove `b`: its binding goes with it and the remaining siblings keep their handles.
    let mut patches = crate::ProtoTreePatches::new();
    let mut remove = crate::ProtoTreePatch::new();
    remove.remove_mut().set_node_id("b");
    patches.patches_mut().push(remove);
    assert_eq!(apply(patches), vec![root_handle]);
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.generation(), generation);
    assert_eq!(tree.child_count(root_handle), 2);
    assert_eq!(tree.find_by_id("a"), a_handle);
    assert_eq!(tree.find_by_id("c"), c_handle);
    assert_eq!(tree.find_by_id("b"), crate::upb_node_tree::INVALID_NODE_HANDLE);
    assert!(!viewport.reactive_ast_bindings.lock().unwrap().contains_key("label"));
    assert!(viewport.node_template_styles.lock().unwrap().contains_key("a"));
    assert!(!viewport.node_template_styles.lock().unwrap().contains_key("b"));
    drop(tree);

    // Removing the root empties the viewport.
    let mut patches = crate::ProtoTreePatches::new();
    let mut remove = crate::ProtoTreePatch::new();
    remove.remove_mut().set_node_id("root");
    patches.patches_mut().push(remove);
    assert!(apply(patches).is_empty());
    assert!(viewport.render_tree.load().is_none());
    assert!(viewport.get_root_node_id().is_none());
    assert!(viewport.node_template_styles.lock().unwrap().is_empty());
}

#[test]
fn test_subtree_append_and_suspense_replace_via_layout_and_action_envelopes() {
    use protobuf::Serialize as _;
    let viewport = std::sync::Arc::new(UIViewportState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("skeleton_msg".to_string(), "Loading...".to_string());
    state_store.set_state("header_title".to_string(), "Feed v1".to_string());
    viewport.set_state_store(state_store.clone());

    let bound_text = |id: &str, initial: &str, state_key: &str| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Text);
        node.set_text_value(initial);
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key("value");
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name(state_key);
        binding.ast_mut().set_ident_expr(ident);
        node.state_bindings_mut().push(binding);
        node
    };

    // Initial screen:
    // #root (Stack)
    //   ├── #header (Text bound to `header_title`)
    //   ├── #suspense-slot (Box)
    //   │     └── #skeleton-text (Text bound to `skeleton_msg`)
    //   └── #feed (Stack)
    //         └── #card-1 (Box -> #card-1-title Text)
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(bound_text("header", "", "header_title"));

    let mut suspense_slot = layout_rust_proto::UINode::new();
    suspense_slot.set_id("suspense-slot");
    suspense_slot.set_type(layout_rust_proto::NodeType::Box);
    suspense_slot.children_mut().push(bound_text("skeleton-text", "", "skeleton_msg"));
    root.children_mut().push(suspense_slot);

    let mut feed = layout_rust_proto::UINode::new();
    feed.set_id("feed");
    feed.set_type(layout_rust_proto::NodeType::Stack);
    let mut card1 = layout_rust_proto::UINode::new();
    card1.set_id("card-1");
    card1.set_type(layout_rust_proto::NodeType::Box);
    let mut card1_title = layout_rust_proto::UINode::new();
    card1_title.set_id("card-1-title");
    card1_title.set_type(layout_rust_proto::NodeType::Text);
    card1_title.set_text_value("First Card");
    card1.children_mut().push(card1_title);
    feed.children_mut().push(card1);
    root.children_mut().push(feed);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    let tree = viewport.render_tree.load_full().unwrap();
    let header_handle = tree.find_by_id("header");
    let suspense_handle = tree.find_by_id("suspense-slot");
    let skeleton_handle = tree.find_by_id("skeleton-text");
    let feed_handle = tree.find_by_id("feed");
    let card1_handle = tree.find_by_id("card-1");
    let card1_title_handle = tree.find_by_id("card-1-title");
    assert_eq!(tree.node(header_handle).unwrap().text_value().to_str().unwrap(), "Feed v1");
    assert_eq!(tree.node(skeleton_handle).unwrap().text_value().to_str().unwrap(), "Loading...");
    drop(tree);

    // 1. Streamed `LayoutResponse` envelope carrying:
    //    - `state_delta`: updates `header_title = "Feed v2"` and `resolved_msg = " Flight Ready "`
    //    - `tree_patches`: a) `UpdateNode(replace_children = true)` on `#suspense-slot` replacing
    //      `#skeleton-text` with `#resolved-card` -> `#resolved-text` (bound to `resolved_msg`). b)
    //      `InsertNode(parent_id = "feed", index = -1)` appending `#card-2` -> `#card-2-title`.
    let mut envelope = layout_rust_proto::LayoutResponse::new();
    {
        let mut op1 = layout_rust_proto::StatePatchOperation::new();
        op1.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
        op1.set_state_path("header_title");
        op1.value_mut().set_string_value("Feed v2");
        envelope.state_delta_mut().operations_mut().push(op1);

        let mut op2 = layout_rust_proto::StatePatchOperation::new();
        op2.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
        op2.set_state_path("resolved_msg");
        op2.value_mut().set_string_value("Flight Ready");
        envelope.state_delta_mut().operations_mut().push(op2);
    }
    {
        // Omit `id` on `resolved_box` to verify `UpdateNode` preserves `update.node_id`.
        let mut resolved_box = layout_rust_proto::UINode::new();
        resolved_box.set_type(layout_rust_proto::NodeType::Box);
        let mut resolved_inner = layout_rust_proto::UINode::new();
        resolved_inner.set_id("resolved-card");
        resolved_inner.set_type(layout_rust_proto::NodeType::Box);
        resolved_inner.children_mut().push(bound_text("resolved-text", "", "resolved_msg"));
        resolved_box.children_mut().push(resolved_inner);

        let mut patch_replace = layout_rust_proto::TreePatch::new();
        patch_replace.update_mut().set_node_id("suspense-slot");
        patch_replace.update_mut().set_replace_children(true);
        patch_replace.update_mut().set_node(resolved_box);
        envelope.tree_patches_mut().patches_mut().push(patch_replace);

        let mut card2 = layout_rust_proto::UINode::new();
        card2.set_id("card-2");
        card2.set_type(layout_rust_proto::NodeType::Box);
        let mut card2_title = layout_rust_proto::UINode::new();
        card2_title.set_id("card-2-title");
        card2_title.set_type(layout_rust_proto::NodeType::Text);
        card2_title.set_text_value("Second Card");
        card2.children_mut().push(card2_title);

        let mut patch_append = layout_rust_proto::TreePatch::new();
        patch_append.insert_mut().set_parent_id("feed");
        patch_append.insert_mut().set_index(-1);
        patch_append.insert_mut().set_node(card2);
        envelope.tree_patches_mut().patches_mut().push(patch_append);
    }

    let changed = viewport
        .apply_tree_patches(envelope.serialize().unwrap())
        .expect("LayoutResponse envelope with tree_patches should apply");
    assert!(changed.contains(&header_handle), "header updated via state_delta");
    assert!(changed.contains(&suspense_handle), "suspense slot replaced in place");
    assert!(changed.contains(&feed_handle), "feed child list reconciled");
    assert!(!changed.contains(&card1_handle), "untouched sibling card-1 not in changed handles");

    let tree = viewport.render_tree.load_full().unwrap();
    // Existing handles are preserved!
    assert_eq!(tree.find_by_id("suspense-slot"), suspense_handle);
    assert_eq!(tree.find_by_id("feed"), feed_handle);
    assert_eq!(tree.find_by_id("card-1"), card1_handle);
    assert_eq!(tree.find_by_id("card-1-title"), card1_title_handle);
    // Old skeleton is gone and its reactive binding forgotten.
    assert_eq!(tree.find_by_id("skeleton-text"), crate::upb_node_tree::INVALID_NODE_HANDLE);
    assert!(!viewport.reactive_ast_bindings.lock().unwrap().contains_key("skeleton_msg"));
    // New resolved subtree is mounted with its reactive binding evaluated.
    let resolved_text_handle = tree.find_by_id("resolved-text");
    assert_ne!(resolved_text_handle, crate::upb_node_tree::INVALID_NODE_HANDLE);
    assert_eq!(
        tree.node(resolved_text_handle).unwrap().text_value().to_str().unwrap(),
        "Flight Ready"
    );
    // Appended card-2 is mounted after card-1.
    assert_eq!(tree.child_count(feed_handle), 2);
    let card2_handle = tree.find_by_id("card-2");
    assert_eq!(tree.child(feed_handle, 0), card1_handle);
    assert_eq!(tree.child(feed_handle, 1), card2_handle);
    drop(tree);

    // 2. gRPC `ActionResponse` carrying `state_delta` + `tree_patches` (appending `#card-3`).
    let mut action_resp = layout_rust_proto::ActionResponse::new();
    {
        let mut op = layout_rust_proto::StatePatchOperation::new();
        op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
        op.set_state_path("resolved_msg");
        op.value_mut().set_string_value("Boarding Now");
        action_resp.state_delta_mut().operations_mut().push(op);

        let mut card3 = layout_rust_proto::UINode::new();
        card3.set_id("card-3");
        card3.set_type(layout_rust_proto::NodeType::Box);
        let mut patch_append3 = layout_rust_proto::TreePatch::new();
        patch_append3.insert_mut().set_parent_id("feed");
        patch_append3.insert_mut().set_index(-1);
        patch_append3.insert_mut().set_node(card3);
        action_resp.tree_patches_mut().patches_mut().push(patch_append3);
    }
    let outcome = state_store
        .apply_action_response(action_resp.serialize().unwrap(), None, None, true)
        .unwrap();
    assert_eq!(outcome.grpc_status, 0);
    assert!(
        !viewport.can_apply_keys_inline(&[
            "resolved_msg".to_string(),
            "_aether_tree_patches".to_string(),
        ]),
        "structural tree patches must never be applied inline on the UI thread"
    );
    let action_changed = viewport
        .apply_changed_keys_handles(vec![
            "resolved_msg".to_string(),
            "_aether_tree_patches".to_string(),
        ])
        .unwrap();
    assert!(action_changed.contains(&resolved_text_handle));
    assert!(action_changed.contains(&feed_handle));
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(
        tree.node(resolved_text_handle).unwrap().text_value().to_str().unwrap(),
        "Boarding Now"
    );
    assert_eq!(tree.child_count(feed_handle), 3);
    assert_eq!(tree.child(feed_handle, 0), card1_handle);
    assert_eq!(tree.child(feed_handle, 1), card2_handle);
    assert_ne!(tree.find_by_id("card-3"), crate::upb_node_tree::INVALID_NODE_HANDLE);
    drop(tree);

    // 3. Retrying an `InsertNode` with the same `node.id` (`#card-3`) under `#feed` is idempotent.
    let mut retry_patches = layout_rust_proto::TreePatches::new();
    let mut card3_retry = layout_rust_proto::UINode::new();
    card3_retry.set_id("card-3");
    card3_retry.set_type(layout_rust_proto::NodeType::Box);
    let mut patch_retry = layout_rust_proto::TreePatch::new();
    patch_retry.insert_mut().set_parent_id("feed");
    patch_retry.insert_mut().set_index(-1);
    patch_retry.insert_mut().set_node(card3_retry);
    retry_patches.patches_mut().push(patch_retry);
    viewport.apply_tree_patches(retry_patches.serialize().unwrap()).unwrap();
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(
        tree.child_count(feed_handle),
        3,
        "duplicate InsertNode id does not duplicate child"
    );
}

#[test]
fn test_json_server_action_and_sse_push_tree_patches_proto() {
    use protobuf::Serialize as _;
    let viewport = std::sync::Arc::new(UIViewportState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    viewport.set_state_store(state_store.clone());

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    let mut item1 = layout_rust_proto::UINode::new();
    item1.set_id("item-1");
    item1.set_type(layout_rust_proto::NodeType::Text);
    item1.set_text_value("First");
    root.children_mut().push(item1);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    // 1. JSON server-action response with top-level `tree_patches_proto` + `state_delta` +
    //    `result`.
    let mut patches1 = layout_rust_proto::TreePatches::new();
    let mut item2 = layout_rust_proto::UINode::new();
    item2.set_id("item-2");
    item2.set_type(layout_rust_proto::NodeType::Text);
    item2.set_text_value("Second");
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("item2_label");
    binding.ast_mut().set_ident_expr(ident);
    item2.state_bindings_mut().push(binding);
    let mut ins2 = layout_rust_proto::TreePatch::new();
    ins2.insert_mut().set_parent_id("root");
    ins2.insert_mut().set_index(-1);
    ins2.insert_mut().set_node(item2);
    patches1.patches_mut().push(ins2);
    let b64_1 = crate::entity_arena::base64_encode(&patches1.serialize().unwrap());

    let json_body_1 = serde_json::json!({
        "state_delta": { "item2_label": "From JSON Action" },
        "tree_patches_proto": b64_1,
        "result": "ok-1"
    })
    .to_string();

    let outcome1 = state_store
        .apply_server_action_response(
            Some("application/json".to_string()),
            json_body_1.into_bytes(),
            Some("last_result".to_string()),
            None,
            true,
        )
        .unwrap();
    assert_eq!(outcome1.applied_keys, 3);
    assert_eq!(state_store.get_state("last_result".to_string()).as_deref(), Some("ok-1"));
    assert_eq!(
        state_store.get_state("item2_label".to_string()).as_deref(),
        Some("From JSON Action")
    );
    assert!(
        state_store.get_state("tree_patches_proto".to_string()).is_none(),
        "envelope key must not be merged into StateStore"
    );

    let changed1: Vec<String> =
        state_store.poll_state_changes().into_iter().map(|c| c.key).collect();
    assert!(changed1.contains(&"_aether_tree_patches".to_string()));
    viewport.apply_changed_keys_handles(changed1).unwrap();

    let tree = viewport.render_tree.load_full().unwrap();
    let item2_handle = tree.find_by_id("item-2");
    assert_ne!(item2_handle, crate::upb_node_tree::INVALID_NODE_HANDLE);
    assert_eq!(tree.node(item2_handle).unwrap().text_value().to_str().unwrap(), "From JSON Action");
    drop(tree);

    // 2. JSON server-action response with ONLY nested `tree_patches.tree_patches_proto` (no
    //    `state_delta`).
    let mut patches2 = layout_rust_proto::TreePatches::new();
    let mut item3 = layout_rust_proto::UINode::new();
    item3.set_id("item-3");
    item3.set_type(layout_rust_proto::NodeType::Text);
    item3.set_text_value("Third");
    let mut ins3 = layout_rust_proto::TreePatch::new();
    ins3.insert_mut().set_parent_id("root");
    ins3.insert_mut().set_index(-1);
    ins3.insert_mut().set_node(item3);
    patches2.patches_mut().push(ins3);
    let b64_2 = crate::entity_arena::base64_encode(&patches2.serialize().unwrap());

    let json_body_2 = serde_json::json!({
        "tree_patches": {
            "patches": [{ "op": "insert", "target_id": "root", "index": -1, "html": "<span>Third</span>" }],
            "tree_patches_proto": b64_2
        }
    })
    .to_string();

    let outcome2 = state_store
        .apply_server_action_response(
            Some("application/json".to_string()),
            json_body_2.into_bytes(),
            None,
            None,
            true,
        )
        .unwrap();
    assert_eq!(outcome2.applied_keys, 1);
    assert!(
        state_store.get_state("tree_patches".to_string()).is_none(),
        "tree_patches envelope object must not be merged as flat state"
    );
    let changed2: Vec<String> =
        state_store.poll_state_changes().into_iter().map(|c| c.key).collect();
    viewport.apply_changed_keys_handles(changed2).unwrap();
    let tree = viewport.render_tree.load_full().unwrap();
    assert_ne!(tree.find_by_id("item-3"), crate::upb_node_tree::INVALID_NODE_HANDLE);
    drop(tree);

    // 3. SSE push message via `apply_push_message_json` updating `#item-3` and gated state.
    let mut patches3 = layout_rust_proto::TreePatches::new();
    let mut item3_updated = layout_rust_proto::UINode::new();
    item3_updated.set_id("item-3");
    item3_updated.set_type(layout_rust_proto::NodeType::Text);
    item3_updated.set_text_value("Third Updated via SSE");
    let mut upd3 = layout_rust_proto::TreePatch::new();
    upd3.update_mut().set_node_id("item-3");
    upd3.update_mut().set_node(item3_updated);
    patches3.patches_mut().push(upd3);
    let b64_3 = crate::entity_arena::base64_encode(&patches3.serialize().unwrap());

    let push_json = serde_json::json!({
        "event": "tree_patches",
        "channel": "live",
        "dynamic_state": {
            "host_key": "blocked_on_untrusted",
            "sandbox.live_note": "allowed_on_untrusted"
        },
        "tree_patches_proto": b64_3
    })
    .to_string();

    let push_applied = state_store.apply_push_message_json(push_json, false).unwrap();
    assert_eq!(push_applied, 2, "1 sandbox state key + 1 tree patch");
    assert!(state_store.get_state("host_key".to_string()).is_none());
    assert_eq!(
        state_store.get_state("sandbox.live_note".to_string()).as_deref(),
        Some("allowed_on_untrusted")
    );

    let changed3: Vec<String> =
        state_store.poll_state_changes().into_iter().map(|c| c.key).collect();
    viewport.apply_changed_keys_handles(changed3).unwrap();
    let tree = viewport.render_tree.load_full().unwrap();
    let item3_handle = tree.find_by_id("item-3");
    assert_eq!(
        tree.node(item3_handle).unwrap().text_value().to_str().unwrap(),
        "Third Updated via SSE"
    );
}
