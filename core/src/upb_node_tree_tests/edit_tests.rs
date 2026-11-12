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

//! Copy-on-write edits: node and child-run replacement, slot reuse, snapshots and compaction.

use super::*;

/// A shallow copy plus the original's children must serialize identically
/// to the original, so a field added to `UINode` cannot be silently
/// dropped by the copy-on-write path. Map fields are left out of the byte
/// comparison only because upb does not promise a map iteration order.
#[test]
fn copy_node_shallow_round_trips_every_field_but_children() {
    let (mut original, _guard) = styled_node();
    // The variant fields stay linker input, so the copy must carry them.
    original.hover_style_mut().set_text_value("hovered");
    original.set_hidden(true);
    original.set_disabled(true);
    original.set_test_id("t-1");
    original.layout_style_mut().gap_mut().set_dp(12.0);
    original.class_selectors_mut().push("primary");
    original.class_selectors_mut().push("large");
    let mut action = layout_proto::Action::new();
    action.set_trigger("onClick");
    action.set_script_payload("go()");
    original.actions_mut().push(action);

    let copy = copy_node_shallow(original.as_view());
    assert!(copy.children().is_empty(), "a shallow copy must not carry children");
    assert_eq!(copy.text_value(), "idle");
    assert_eq!(copy.hover_style().text_value(), "hovered");
    assert_eq!(copy.class_selectors().len(), 2);
    assert_eq!(copy.actions().len(), 1);

    let mut rebuilt = copy;
    for child in original.children() {
        rebuilt.children_mut().push(child.to_owned());
    }
    assert_eq!(
        rebuilt.serialize().expect("serialize copy"),
        original.serialize().expect("serialize original"),
        "copy_node_shallow dropped or altered a field"
    );

    let mut screen = UIScreen::new();
    screen.set_screen_id("s");
    screen.set_title("T");
    screen.set_root(original.as_view().to_owned());
    let shallow = copy_screen_shallow(screen.as_view());
    assert!(!shallow.has_root(), "a shallow screen copy must not carry the root");
    assert_eq!(shallow.screen_id(), "s");
    assert_eq!(shallow.title(), "T");
}

fn retexted(tree: &UpbNodeTree, handle: NodeHandle, text: &str) -> UINode {
    let mut copy = copy_node_shallow(tree.node(handle).expect("live node"));
    copy.set_text_value(text);
    copy
}

/// G1: a data update replaces one node and nothing else moves. Same
/// generation, same handles, same child run, old snapshot untouched.
#[test]
fn replace_node_keeps_generation_handles_and_neighbours() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let hello = tree.find_by_id("hello");
    let world = tree.find_by_id("world");

    let (next, delta) = tree.with_edits(vec![TreeEdit::ReplaceNode {
        handle: hello,
        node: retexted(&tree, hello, "Hi"),
    }]);

    assert_eq!(next.generation(), tree.generation());
    assert_eq!(next.revision(), tree.revision() + 1);
    assert_eq!(
        delta,
        TreeDelta {
            changed_handles: vec![hello],
            revision: next.revision(),
            changed_phases: vec![crate::token_resolver::STYLE_PHASE_ALL],
        }
    );

    assert_eq!(next.node(hello).unwrap().text_value(), "Hi");
    assert_eq!(tree.node(hello).unwrap().text_value(), "Hello", "old snapshot is immutable");
    assert_eq!(next.node(world).unwrap().text_value(), "World");
    assert_eq!(next.child(stack, 0), hello);
    assert_eq!(next.parent(hello), stack);
    assert_eq!(next.find_by_id("hello"), hello);
    assert_eq!(next.node_count(), tree.node_count());
    assert!(next.is_patched());
    assert!(!tree.is_patched());
}

/// Replacing a container must not touch its children: the slot table, not
/// the proto's `children` field, is the navigation structure.
#[test]
fn replace_node_on_a_container_keeps_its_child_run() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let hello = tree.child(stack, 0);

    let mut copy = copy_node_shallow(tree.node(stack).unwrap());
    copy.set_test_id("stack-v2");
    assert!(copy.children().is_empty());
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode { handle: stack, node: copy }]);

    assert_eq!(next.node(stack).unwrap().test_id(), "stack-v2");
    assert_eq!(next.child_count(stack), 2);
    assert_eq!(next.child(stack, 0), hello);
    assert_eq!(next.node(hello).unwrap().text_value(), "Hello");
    assert_eq!(next.node(next.child(stack, 1)).unwrap().text_value(), "World");
}

/// A rebuilt repeater: the old run fails closed, the new run is a fresh
/// contiguous block, the parent handle is unchanged, ids resolve to the new
/// nodes.
#[test]
fn replace_children_appends_a_contiguous_run_and_tombstones_the_old_one() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let hello = tree.find_by_id("hello");
    let world = tree.find_by_id("world");
    let footer = tree.find_by_id("footer");

    let children = vec![leaf("i0", "Zero"), leaf("i1", "One"), leaf("i2", "Two")];
    let (next, delta) =
        tree.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children }]);

    assert_eq!(delta.changed_handles, vec![stack]);
    assert_eq!(next.generation(), tree.generation());
    assert_eq!(next.child_count(stack), 3);
    let i0 = next.child(stack, 0);
    // The two retired leaves' slots host the first two new leaves; the third is appended.
    assert_eq!(next.child(stack, 0) & SLOT_INDEX_MASK as i64, hello & SLOT_INDEX_MASK as i64);
    assert_eq!(next.child(stack, 1) & SLOT_INDEX_MASK as i64, world & SLOT_INDEX_MASK as i64);
    assert_ne!(next.child(stack, 0), hello, "a recycled slot issues a new handle");
    assert_eq!(next.node(i0).unwrap().text_value(), "Zero");
    assert_eq!(next.node(next.child(stack, 2)).unwrap().text_value(), "Two");
    assert_eq!(next.parent(i0), stack);
    assert_eq!(next.find_by_id("i1"), next.child(stack, 1));

    // The old run is gone from the derived tree but intact in the old one.
    assert!(next.node(hello).is_none());
    assert!(next.node(world).is_none());
    assert_eq!(next.find_by_id("hello"), INVALID_NODE_HANDLE);
    assert_eq!(next.parent(hello), INVALID_NODE_HANDLE);
    assert_eq!(tree.node(hello).unwrap().text_value(), "Hello");
    assert_eq!(tree.child_count(stack), 2);

    // Unrelated nodes keep their handles.
    assert_eq!(next.node(footer).unwrap().text_value(), "Footer");
    assert_eq!(next.node_count(), tree.node_count() - 2 + 3);

    // Emptying a run is a valid edit too.
    let (empty, _) =
        next.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: vec![] }]);
    assert_eq!(empty.child_count(stack), 0);
    assert_eq!(empty.child(stack, 0), INVALID_NODE_HANDLE);
    assert!(empty.node(i0).is_none());
}

/// A box with two text children, for the recycling tests.
pub(super) fn row(prefix: &str) -> UINode {
    let mut row = UINode::new();
    row.set_id(format!("{prefix}_row"));
    row.set_type(NodeType::Box);
    row.children_mut().push(leaf(&format!("{prefix}_id"), prefix));
    row.children_mut().push(leaf(&format!("{prefix}_label"), &format!("label {prefix}")));
    row
}

/// Every live node of `a` and `b`, walked in parallel from the root, carries the same id,
/// text, render flags, typography and flat classification.
fn assert_same_index(a: &UpbNodeTree, b: &UpbNodeTree) {
    let mut pending = vec![(a.root(), b.root())];
    while let Some((ha, hb)) = pending.pop() {
        let (na, nb) = (a.node(ha).unwrap(), b.node(hb).unwrap());
        assert_eq!(na.id(), nb.id());
        assert_eq!(na.text_value(), nb.text_value());
        assert_eq!(a.render_flags(ha), b.render_flags(hb), "{:?}", na.id());
        assert_eq!(a.text_typography(ha), b.text_typography(hb));
        assert_eq!(a.subtree_flat_mode(ha), b.subtree_flat_mode(hb));
        assert_eq!(a.child_count(ha), b.child_count(hb));
        for n in 0..a.child_count(ha) {
            assert_eq!(a.parent(a.child(ha, n)), ha);
            pending.push((a.child(ha, n), b.child(hb, n)));
        }
    }
}

/// Replacing a run of same-shaped subtrees (a repeater re-keying every item) reuses the
/// retired subtrees' slots: the table stops growing, the new run stays contiguous, handles
/// to the retired nodes fail closed, and the result indexes like a fresh tree.
#[test]
fn replacing_a_run_reuses_the_retired_slots_of_the_same_shape() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let run = |p: &str| (0..40).map(|i| row(&format!("{p}{i}"))).collect::<Vec<_>>();
    let (mut cur, _) =
        tree.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: run("a") }]);
    let len = cur.slots.len();
    for (round, p) in ["b", "c", "d", "e"].into_iter().enumerate() {
        let old = cur.child(stack, 7);
        let old_label = cur.child(old, 1);
        let (next, _) =
            cur.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: run(p) }]);
        assert_eq!(next.slots.len(), len, "round {round}: the table does not grow");
        assert!(next.node(old).is_none(), "a retired row's handle fails closed");
        assert!(next.node(old_label).is_none(), "and so do its descendants'");
        assert_eq!(next.child_count(stack), 40);
        assert_eq!(next.child(stack, 39) - next.child(stack, 0), 39, "contiguous run");
        for i in 0..40u32 {
            let r = next.child(stack, i);
            assert_eq!(next.find_by_id(&format!("{p}{i}_row")), r);
            assert_eq!(next.parent(r), stack);
            assert_eq!(next.node(next.child(r, 0)).unwrap().text_value(), &*format!("{p}{i}"));
            assert_eq!(next.find_by_id(&format!("{p}{i}_label")), next.child(r, 1));
        }
        assert_eq!(next.find_by_id("a7_row"), INVALID_NODE_HANDLE);
        assert_same_index(&next, &UpbNodeTree::from_screen(next.materialize_screen()));
        cur = next;
    }
}

/// A keyed reconcile that removes some items and inserts others mounts the inserted ones in
/// the removed ones' slots, matching each by shape.
#[test]
fn reconcile_children_recycles_removed_items_for_inserted_ones_of_the_same_shape() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let (cur, _) = tree.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: stack,
        children: (0..6).map(|i| row(&format!("r{i}"))).collect(),
    }]);
    let kids: Vec<NodeHandle> = (0..6).map(|n| cur.child(stack, n)).collect();
    let len = cur.slots.len();
    // Keep r0, r2, r4; insert two rows and a lone leaf (another shape).
    let specs = vec![
        ChildSpec::Keep(kids[0]),
        ChildSpec::Insert(row("n0")),
        ChildSpec::Keep(kids[2]),
        ChildSpec::Insert(row("n1")),
        ChildSpec::Keep(kids[4]),
        ChildSpec::Insert(leaf("odd", "odd")),
    ];
    let (next, _) =
        cur.with_edits(vec![TreeEdit::ReconcileChildren { handle: stack, children: specs }]);
    // The leaf takes the slot of a leaf the first edit retired, so nothing is appended.
    assert_eq!(next.slots.len(), len);
    for k in [1, 3, 5] {
        assert!(next.node(kids[k]).is_none());
    }
    for k in [0, 2, 4] {
        assert_eq!(next.child(stack, k as u32), kids[k], "kept rows keep their handles");
    }
    assert_eq!(next.node(next.child(next.child(stack, 1), 0)).unwrap().text_value(), "n0");
    assert_eq!(next.node(next.child(stack, 5)).unwrap().text_value(), "odd");
    assert_same_index(&next, &UpbNodeTree::from_screen(next.materialize_screen()));
}

/// Appended children are indexed exactly as a full reindex would index
/// them: grandchildren, style variants and the id index all work.
#[test]
fn replace_children_indexes_nested_subtrees_and_styles() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");

    let (mut item, _guard) = styled_node(); // btn with kid_a, kid_b, hover, pressed
    item.set_id("item");
    let (next, _) =
        tree.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: vec![item] }]);

    let item = next.find_by_id("item");
    assert_ne!(item, INVALID_NODE_HANDLE);
    assert_eq!(next.child_count(item), 2, "styles must not count as children");
    assert_eq!(next.node(next.child(item, 0)).unwrap().id(), "kid_a");
    assert_eq!(next.find_by_id("kid_b"), next.child(item, 1));
    assert_eq!(next.parent(next.child(item, 1)), item);

    let hover = next.hover_style(item);
    assert_ne!(hover, INVALID_NODE_HANDLE);
    assert_eq!(bg_of(&next, hover), 0xFF220000);
    assert_eq!(bg_of(&next, next.active_style(item)), 0xFF330000);
    // The variants carry the owner's id but must stay out of the id index.
    assert_eq!(next.find_by_id("btn"), INVALID_NODE_HANDLE);
}

/// Re-patching a node whose children live in an earlier overlay must keep
/// that overlay alive: the children still point into it. Only an arena
/// nothing points into any more is recycled.
#[test]
fn repeated_edits_keep_descendant_arenas_alive_and_recycle_dead_ones() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");

    let mut item = UINode::new();
    item.set_id("item");
    item.set_type(NodeType::Box);
    item.children_mut().push(leaf("grandchild", "deep"));
    let (t1, _) =
        tree.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: vec![item] }]);
    assert_eq!(t1.live_overlays, 1);
    let item = t1.find_by_id("item");
    let grandchild = t1.child(item, 0);

    let (t2, _) = t1
        .with_edits(vec![TreeEdit::ReplaceNode { handle: item, node: retexted(&t1, item, "v2") }]);
    // The item moved to a new arena; its child still lives in the first.
    assert_eq!(t2.live_overlays, 2);
    assert_eq!(t2.node(item).unwrap().text_value(), "v2");
    assert_eq!(t2.node(grandchild).unwrap().text_value(), "deep");

    let (t3, _) = t2
        .with_edits(vec![TreeEdit::ReplaceNode { handle: item, node: retexted(&t2, item, "v3") }]);
    // The v2 arena had nothing left pointing into it and was recycled.
    assert_eq!(t3.live_overlays, 2);
    assert_eq!(t3.free_overlays.len(), 1);
    assert_eq!(t3.node(item).unwrap().text_value(), "v3");
    assert_eq!(t3.node(grandchild).unwrap().text_value(), "deep");
    drop(tree);
    drop(t1);
    drop(t2);
    assert_eq!(t3.node(grandchild).unwrap().text_value(), "deep");

    // Replacing the run releases every arena it used.
    let (t4, _) = t3.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: stack,
        children: vec![leaf("solo", "S")],
    }]);
    assert_eq!(t4.live_overlays, 1);
    assert!(t4.node(grandchild).is_none());
}

/// The delta is what the host invalidates its UI from, so it must name
/// only handles that resolve in the derived tree -- even when one edit
/// tombstones another's target -- and must ignore stale handles.
#[test]
fn delta_reports_only_live_handles_and_skips_stale_edits() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let hello = tree.find_by_id("hello");

    let (next, delta) = tree.with_edits(vec![
        TreeEdit::ReplaceNode { handle: hello, node: retexted(&tree, hello, "Hi") },
        TreeEdit::ReplaceChildren { handle: stack, children: vec![leaf("n", "N")] },
    ]);
    assert_eq!(delta.changed_handles, vec![stack]);
    assert!(next.node(hello).is_none());

    let other = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let foreign = other.find_by_id("hello");
    let (unchanged, delta) = tree.with_edits(vec![TreeEdit::ReplaceNode {
        handle: foreign,
        node: retexted(&other, foreign, "nope"),
    }]);
    assert!(delta.changed_handles.is_empty());
    assert_eq!(unchanged.revision(), tree.revision() + 1);
    assert_eq!(unchanged.node(hello).unwrap().text_value(), "Hello");
    assert!(!unchanged.is_patched());
}

/// A derived tree shares its parent's arenas by `Arc`, so it must remain
/// fully readable after the parent -- the only other owner -- is dropped.
#[test]
fn derived_tree_outlives_the_tree_it_was_derived_from() {
    let (next, hello, footer) = {
        let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
        let hello = tree.find_by_id("hello");
        let footer = tree.find_by_id("footer");
        let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode {
            handle: hello,
            node: retexted(&tree, hello, "Hi"),
        }]);
        (next, hello, footer)
    };
    assert_eq!(next.node(hello).unwrap().text_value(), "Hi");
    assert_eq!(next.node(footer).unwrap().text_value(), "Footer");
    assert_eq!(next.screen().title(), "Test Screen");
}

/// Materialization folds every edit into one owned screen, and compaction
/// rebuilds from it under a new generation with no dead weight left.
#[test]
fn materialize_and_compaction_reflect_every_edit() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let footer = tree.find_by_id("footer");
    let (next, _) = tree.with_edits(vec![
        TreeEdit::ReplaceChildren {
            handle: stack,
            children: vec![leaf("a", "A"), leaf("b", "B"), leaf("c", "C")],
        },
        TreeEdit::ReplaceNode { handle: footer, node: retexted(&tree, footer, "Bottom") },
    ]);

    let screen = next.clone_screen();
    assert_eq!(screen.title(), "Test Screen");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    let stack_node = root.children().get(0).unwrap();
    let texts: Vec<String> =
        stack_node.children().iter().map(|c| c.text_value().to_string()).collect();
    assert_eq!(texts, vec!["A", "B", "C"]);
    assert_eq!(root.children().get(1).unwrap().text_value(), "Bottom");

    let reparsed = UpbNodeTree::parse(&next.serialize_screen()).expect("reparse");
    assert_eq!(reparsed.node_count(), 6);

    assert!(!next.needs_compaction());
    let compact = next.compacted();
    assert_ne!(compact.generation(), next.generation(), "compaction is a layout swap");
    assert_eq!(compact.revision(), next.revision() + 1);
    assert!(!compact.is_patched());
    assert_eq!(compact.node_count(), 6);
    assert_eq!(compact.tombstones, 0);
    assert_eq!(compact.live_overlays, 0);
    assert_eq!(compact.node(compact.find_by_id("b")).unwrap().text_value(), "B");
    assert_eq!(compact.node(compact.find_by_id("footer")).unwrap().text_value(), "Bottom");
    assert!(compact.node(footer).is_none(), "old-generation handles fail closed");
}

/// A set's synthetic variants are leaves, so replacing a styled node with
/// the same set reuses their slots in place: the hover handle survives and
/// the table does not grow. Dropping to a stateless set tombstones them.
#[test]
fn replacing_a_styled_node_reuses_or_tombstones_its_style_slots() {
    let (node, _guard) = styled_node();
    let tree = screen_with(node);
    let root = tree.root();
    let hover = tree.hover_style(root);
    let active = tree.active_style(root);
    let kid_a = tree.child(root, 0);

    let mut copy = copy_node_shallow(tree.node(root).unwrap());
    copy.set_text_value("idle-v2");
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode { handle: root, node: copy }]);
    assert_eq!(next.hover_style(root), hover, "leaf variant slot is reused in place");
    assert_eq!(next.active_style(root), active);
    assert_eq!(bg_of(&next, hover), 0xFF220000);
    assert_eq!(next.node(kid_a).unwrap().id(), "kid_a");
    assert_eq!(next.node_count(), tree.node_count());
    assert_eq!(next.slots.len(), tree.slots.len(), "no slots appended");

    let mut plain = copy_node_shallow(next.node(root).unwrap());
    plain.set_style(1);
    let (bare, _) = next.with_edits(vec![TreeEdit::ReplaceNode { handle: root, node: plain }]);
    assert_eq!(bare.hover_style(root), INVALID_NODE_HANDLE);
    assert_eq!(bare.active_style(root), INVALID_NODE_HANDLE);
    assert!(bare.node(hover).is_none());
    assert!(bare.node(active).is_none());
    assert_eq!(bg_of(&bare, root), 0xFF110000);
}

/// Splicing reindexes the base screen, which a patched tree cannot do
/// truthfully; it must refuse rather than silently drop the edits.
#[test]
fn attach_sub_layout_refuses_a_patched_tree() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let hello = tree.find_by_id("hello");
    let (mut next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode {
        handle: hello,
        node: retexted(&tree, hello, "Hi"),
    }]);
    let mut sub_screen = UIScreen::new();
    sub_screen.set_root(leaf("sub_root", "S"));
    let sub_bytes = sub_screen.serialize().expect("serialize");
    assert!(next.attach_sub_layout(next.root(), &sub_bytes).is_err());

    let mut compact = next.compacted();
    compact.attach_sub_layout(compact.root(), &sub_bytes).expect("splice after compaction");
    assert_eq!(compact.node(compact.find_by_id("hello")).unwrap().text_value(), "Hi");
    assert_eq!(compact.node(compact.find_by_id("sub_root")).unwrap().text_value(), "S");
}

/// The compaction budget is relative to the live tree, so steady per-node
/// updates never trip it while run churn eventually does.
#[test]
fn compaction_budget_trips_on_churn_not_on_steady_updates() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stack = tree.find_by_id("stack");
    let hello = tree.find_by_id("hello");

    let mut current = tree;
    for i in 0..1_000 {
        let (next, delta) = current.with_edits(vec![TreeEdit::ReplaceNode {
            handle: hello,
            node: retexted(&current, hello, &i.to_string()),
        }]);
        assert_eq!(delta.changed_handles, vec![hello]);
        current = next;
    }
    assert_eq!(current.node(hello).unwrap().text_value(), "999");
    assert_eq!(current.revision(), 1_000);
    assert_eq!(current.live_overlays, 1, "each re-patch frees the previous arena");
    assert!(!current.needs_compaction());

    // Churn of same-shaped runs reuses the retired slots, so it never trips the budget.
    for i in 0..200 {
        let children = vec![leaf("x", &i.to_string()), leaf("y", "Y")];
        current = current.with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children }]).0;
    }
    assert!(!current.needs_compaction(), "recycled runs leave no tombstones behind");
    assert_eq!(current.node(current.find_by_id("x")).unwrap().text_value(), "199");
    // Runs of ever-new shapes cannot be recycled: their tombstones trip it.
    for i in 0..200 {
        let mut x = leaf("x", &i.to_string());
        x.set_type(NodeType::Box);
        for c in 0..=i {
            x.children_mut().push(leaf(&format!("x{c}"), "c"));
        }
        current = current
            .with_edits(vec![TreeEdit::ReplaceChildren { handle: stack, children: vec![x] }])
            .0;
    }
    assert!(current.needs_compaction(), "thousands of tombstones over a small tree");
    assert_eq!(current.node(current.find_by_id("x")).unwrap().text_value(), "199");
    let compact = current.compacted();
    assert!(!compact.needs_compaction());
    assert_eq!(compact.node_count(), current.node_count());
}

/// Publishing derived trees while another thread reads through the
/// previous `Arc` must never observe a torn or freed node.
#[test]
fn readers_on_an_old_snapshot_are_undisturbed_by_publishing() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let hello = tree.find_by_id("hello");
    let published: Arc<arc_swap::ArcSwap<UpbNodeTree>> =
        Arc::new(arc_swap::ArcSwap::from_pointee(tree));

    let reader = {
        let published = Arc::clone(&published);
        std::thread::spawn(move || {
            let mut reads = 0usize;
            for _ in 0..20_000 {
                let snapshot = published.load_full();
                let text = snapshot.node(hello).unwrap().text_value().to_string();
                assert!(text == "Hello" || text.parse::<u32>().is_ok(), "torn read: {text}");
                reads += 1;
            }
            reads
        })
    };

    for i in 0..2_000u32 {
        let current = published.load_full();
        let (next, _) = current.with_edits(vec![TreeEdit::ReplaceNode {
            handle: hello,
            node: retexted(&current, hello, &i.to_string()),
        }]);
        published.store(Arc::new(next));
    }
    assert_eq!(reader.join().expect("reader thread"), 20_000);
    assert_eq!(published.load().node(hello).unwrap().text_value(), "1999");
}
