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

//! Arena indexing, the C ABI accessors, style variants and the memory footprint.

use super::*;

#[test]
fn indexes_every_node_breadth_first() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    // root, stack, footer, hello, world
    assert_eq!(tree.node_count(), 5);

    let root = tree.root();
    assert_eq!(tree.child_count(root), 2);

    // Siblings are contiguous, so the two children of root are adjacent.
    let stack = tree.child(root, 0);
    let footer = tree.child(root, 1);
    assert_eq!(footer, stack + 1);

    assert_eq!(tree.node(stack).unwrap().id(), "stack");
    assert_eq!(tree.node(footer).unwrap().id(), "footer");
    assert_eq!(tree.child_count(stack), 2);
    assert_eq!(tree.node(tree.child(stack, 0)).unwrap().text_value(), "Hello");
    assert_eq!(tree.node(tree.child(stack, 1)).unwrap().text_value(), "World");
}

#[test]
fn reads_are_zero_copy_into_the_arena() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let handle = tree.find_by_id("hello");

    // Two independent reads of the same field must alias the very same
    // arena bytes; any copy out of the arena would break this.
    let first = tree.node(handle).unwrap().text_value().as_bytes().as_ptr();
    let second = tree.node(handle).unwrap().text_value().as_bytes().as_ptr();
    assert_eq!(first, second);
}

#[test]
fn resolves_nodes_by_authored_id() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    assert_eq!(tree.node(tree.find_by_id("world")).unwrap().text_value(), "World");
    assert_eq!(tree.find_by_id("does_not_exist"), INVALID_NODE_HANDLE);
}

#[test]
fn parent_links_round_trip() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let root = tree.root();
    let stack = tree.child(root, 0);
    let hello = tree.child(stack, 0);

    assert_eq!(tree.parent(hello), stack);
    assert_eq!(tree.parent(stack), root);
    assert_eq!(tree.parent(root), INVALID_NODE_HANDLE);
}

#[test]
fn stale_handles_from_a_freed_arena_fail_closed() {
    let stale = {
        let old = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
        old.find_by_id("hello")
    }; // `old` is dropped here, freeing its arena.

    let fresh = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    // The generation tag makes the dangling handle detectable instead of
    // dereferencing freed arena memory.
    assert!(fresh.node(stale).is_none());
    assert_eq!(fresh.child_count(stale), 0);
    assert_eq!(fresh.child(stale, 0), INVALID_NODE_HANDLE);
    assert_eq!(fresh.parent(stale), INVALID_NODE_HANDLE);
}

#[test]
fn rejects_out_of_range_and_negative_handles() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    assert!(tree.node(INVALID_NODE_HANDLE).is_none());

    let out_of_range = ((tree.generation() as i64) << 32) | 9999;
    assert!(tree.node(out_of_range).is_none());
}

#[test]
fn unwraps_a_layout_response_envelope() {
    let mut response = layout_proto::LayoutResponse::new();
    response.set_lfh("abc123");
    response.set_visual_tree(sample_screen_bytes());
    let bytes = response.serialize().expect("serialize LayoutResponse");

    let tree = UpbNodeTree::parse(&bytes).expect("parse envelope");
    assert_eq!(tree.screen().title(), "Test Screen");
    assert_eq!(tree.node_count(), 5);
}

#[test]
fn tolerates_the_trailing_dev_marker() {
    let mut bytes = sample_screen_bytes();
    bytes.extend_from_slice(&[b'a'; 32]);
    bytes.extend_from_slice(&DEV_MAGIC_MARKER);

    let tree = UpbNodeTree::parse(&bytes).expect("parse with dev marker");
    assert_eq!(tree.node_count(), 5);
}

#[test]
fn splices_a_sub_layout_without_copying_it() {
    let mut tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let before = tree.node_count();

    let mut sub_root = UINode::new();
    sub_root.set_id("sub_root");
    sub_root.set_type(NodeType::Box);
    sub_root.children_mut().push(leaf("sub_child", "Spliced"));
    let mut sub_screen = UIScreen::new();
    sub_screen.set_root(sub_root);
    let sub_bytes = sub_screen.serialize().expect("serialize sub screen");

    let root = tree.root();
    let spliced = tree.attach_sub_layout(root, &sub_bytes).expect("splice");

    assert_eq!(tree.node_count(), before + 2);
    assert_eq!(tree.node(spliced).unwrap().id(), "sub_root");
    assert_eq!(tree.node(tree.child(spliced, 0)).unwrap().text_value(), "Spliced");
    assert_eq!(tree.find_by_id("sub_child"), tree.child(spliced, 0));

    // The spliced root must be reachable by ordinary traversal from its
    // placeholder, not just by the handle returned from the attach call.
    let root = tree.root();
    let last = tree.child(root, tree.child_count(root) - 1);
    assert_eq!(last, spliced);
    assert_eq!(tree.parent(spliced), root);
}

#[test]
fn attaching_a_sub_layout_invalidates_earlier_handles() {
    let mut tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let stale = tree.find_by_id("hello");

    let mut sub_screen = UIScreen::new();
    sub_screen.set_root(leaf("sub_root", "Spliced"));
    let sub_bytes = sub_screen.serialize().expect("serialize sub screen");

    tree.attach_sub_layout(tree.root(), &sub_bytes).expect("splice");

    // Reshaping the tree re-stamps the generation, so a handle captured
    // before the splice fails closed rather than resolving to whatever node
    // now occupies that slot.
    assert!(tree.node(stale).is_none());
    assert_ne!(tree.find_by_id("hello"), stale);
}

#[test]
#[cfg(not(jni))] // Uses the C ABI modules, which `--cfg=jni` leaves out.
fn c_abi_tree_and_node_accessors_work() {
    let linked = crate::test_link::lock();
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.layout_style_mut().gap_mut().set_dp(60.0);

    let mut num_lit = layout_proto::LiteralValue::new();
    num_lit.set_double_value(42.0);
    root.component_props_mut().insert("count", num_lit);

    let mut str_lit = layout_proto::LiteralValue::new();
    str_lit.set_string_value("badge");
    root.component_props_mut().insert("variant", str_lit);

    root.children_mut().push(leaf("hello", "Hello C ABI"));

    let mut screen = UIScreen::new();
    screen.set_screen_id("c_abi_test");
    screen.set_root(root);
    let bytes = screen.serialize().expect("serialize UIScreen");

    let tree = UpbNodeTree::parse(&linked.bytes(&bytes)).expect("parse tree");
    let vp = crate::UIViewportState::new();
    vp.render_tree.store(Some(std::sync::Arc::new(tree)));
    let vp_ptr = &vp as *const crate::UIViewportState as i64;

    unsafe {
        let root_handle = crate::c_node_tree::c_upb_tree_root(vp_ptr);
        assert_ne!(root_handle, INVALID_NODE_HANDLE);
        assert_eq!(crate::c_node_tree::c_upb_tree_child_count(vp_ptr, root_handle), 1);

        let child_handle = crate::c_node_tree::c_upb_tree_child(vp_ptr, root_handle, 0);
        assert_eq!(crate::c_node_tree::c_upb_tree_parent(vp_ptr, child_handle), root_handle);

        let id_query = b"hello";
        let found =
            crate::c_node_tree::c_upb_tree_find_by_id(vp_ptr, id_query.as_ptr(), id_query.len());
        assert_eq!(found, child_handle);

        let mut buf = [0u8; 256];
        let len = crate::c_node_accessors::c_node_text_value(
            vp_ptr,
            child_handle,
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert!(len > 0);
        assert_eq!(std::str::from_utf8(&buf[..len]).unwrap(), "Hello C ABI");

        assert_eq!(
            crate::c_node_accessors::c_node_type(vp_ptr, root_handle),
            i32::from(NodeType::Box)
        );
        // Two submessage hops, which is what exercises the generated
        // has_X() guard chain rather than a plain top-level field read.
        assert!(
            (crate::c_node_accessors::c_node_layout_style__gap__dp(vp_ptr, root_handle) - 60.0)
                .abs()
                < 1e-5
        );

        let key_variant = b"variant";
        let var_len = crate::c_node_accessors::c_node_component_props(
            vp_ptr,
            root_handle,
            key_variant.as_ptr(),
            key_variant.len(),
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert!(var_len > 0);
        assert_eq!(std::str::from_utf8(&buf[..var_len]).unwrap(), "badge");

        let key_count = b"count";
        let cnt_len = crate::c_node_accessors::c_node_component_props(
            vp_ptr,
            root_handle,
            key_count.as_ptr(),
            key_count.len(),
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert!(cnt_len > 0);
        assert_eq!(std::str::from_utf8(&buf[..cnt_len]).unwrap(), "42");
    }
}

/// Index-parameterized accessors over repeated fields (Tier 1).
///
/// Covers both arities the proto actually produces: `actions[i]` and
/// `actions[i].commands[j]`. The nested case is the one worth having a
/// test for, because it is the only place two independent `.get()` calls
/// are chained, and because `Action` is also the name of a nested enum in
/// two other messages -- if type resolution regresses to picking the enum,
/// every accessor below disappears and this stops compiling.
#[test]
#[cfg(not(jni))] // Uses the C ABI modules, which `--cfg=jni` leaves out.
fn c_abi_indexed_repeated_accessors_work() {
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    // Two actions, so an index actually discriminates.
    let mut tap = layout_proto::Action::new();
    tap.set_trigger("onTap");
    let mut set_state = layout_proto::Command::new();
    set_state.set_type(layout_proto::CommandType::SetState);
    set_state.set_state_params_mut().set_key("counter");
    let mut navigate = layout_proto::Command::new();
    navigate.set_type(layout_proto::CommandType::Navigate);
    navigate.navigate_params_mut().set_screen_id("details");
    tap.commands_mut().push(set_state);
    tap.commands_mut().push(navigate);

    let mut change = layout_proto::Action::new();
    change.set_trigger("onChange");

    root.actions_mut().push(tap);
    root.actions_mut().push(change);

    // A repeated string, where the leaf element itself is the value.
    root.class_selectors_mut().push("primary");
    root.class_selectors_mut().push("wide");

    let mut screen = UIScreen::new();
    screen.set_screen_id("indexed_test");
    screen.set_root(root);
    let bytes = screen.serialize().expect("serialize UIScreen");

    let tree = UpbNodeTree::parse(&bytes).expect("parse tree");
    let vp = crate::UIViewportState::new();
    vp.render_tree.store(Some(std::sync::Arc::new(tree)));
    let vp_ptr = &vp as *const crate::UIViewportState as i64;

    unsafe {
        use crate::c_node_accessors as acc;
        let root_handle = crate::c_node_tree::c_upb_tree_root(vp_ptr);

        let mut buf = [0u8; 256];
        let read_len = |buf: &[u8], len: usize| -> String {
            std::str::from_utf8(&buf[..len]).unwrap().to_string()
        };

        // Counts are the loop bounds the iteration helpers use.
        assert_eq!(acc::c_node_actions_count(vp_ptr, root_handle), 2);
        assert_eq!(acc::c_node_actions__commands_count(vp_ptr, root_handle, 0), 2);
        assert_eq!(acc::c_node_actions__commands_count(vp_ptr, root_handle, 1), 0);

        // Arity 1: the index selects which action.
        let len = acc::c_node_actions__trigger(vp_ptr, root_handle, 0, buf.as_mut_ptr(), buf.len());
        assert_eq!(read_len(&buf, len), "onTap");
        let len = acc::c_node_actions__trigger(vp_ptr, root_handle, 1, buf.as_mut_ptr(), buf.len());
        assert_eq!(read_len(&buf, len), "onChange");

        // Arity 2: independent indices into action and command.
        assert_eq!(
            acc::c_node_actions__commands__type(vp_ptr, root_handle, 0, 0),
            i32::from(layout_proto::CommandType::SetState)
        );
        let len = acc::c_node_actions__commands__set_state_params__key(
            vp_ptr,
            root_handle,
            0,
            0,
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert_eq!(read_len(&buf, len), "counter");
        let len = acc::c_node_actions__commands__navigate_params__screen_id(
            vp_ptr,
            root_handle,
            0,
            1,
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert_eq!(read_len(&buf, len), "details");

        // A repeated string leaf: the element is the value, not a submessage.
        assert_eq!(acc::c_node_class_selectors_count(vp_ptr, root_handle), 2);
        let len = acc::c_node_class_selectors(vp_ptr, root_handle, 1, buf.as_mut_ptr(), buf.len());
        assert_eq!(read_len(&buf, len), "wide");

        // Fail closed, exactly like a stale handle: an out-of-range index
        // yields the field default rather than reading past the arena.
        let len =
            acc::c_node_actions__trigger(vp_ptr, root_handle, 99, buf.as_mut_ptr(), buf.len());
        assert_eq!(len, 0);
        assert_eq!(acc::c_node_actions__commands__type(vp_ptr, root_handle, 0, 99), 0);

        // Negative indices are rejected before the usize cast, so they can
        // never widen into a huge in-range-looking offset.
        let len =
            acc::c_node_actions__trigger(vp_ptr, root_handle, -1, buf.as_mut_ptr(), buf.len());
        assert_eq!(len, 0);
        assert_eq!(acc::c_node_actions__commands__type(vp_ptr, root_handle, -1, 0), 0);
        assert_eq!(acc::c_node_actions__commands__type(vp_ptr, root_handle, 0, -1), 0);
    }
}

/// `from_screen` must index children of an in-memory assembled tree.
///
/// This is the exact shape `upb_parser::apply_serialized_layout` produces:
/// children are built as separate owned messages, attached with
/// `set_children`, and the root is moved into a fresh `UIScreen` with
/// `set_root` -- with no serialize/parse round trip to flatten everything
/// into a single arena first.
///
/// Every other tree test round-trips through `serialize()` + `parse()`,
/// which would mask a cross-arena ownership bug because parsing
/// necessarily materialises the whole message into one arena.
#[test]
fn from_screen_indexes_children_of_in_memory_tree() {
    let mut root = UINode::new();
    root.set_id("in_memory_root");
    root.set_type(NodeType::Stack);

    let children = vec![leaf("child_a", "A"), leaf("child_b", "B")];
    root.set_children(children.into_iter());

    let mut screen = UIScreen::new();
    screen.set_screen_id("in_memory");
    screen.set_root(root);

    let tree = UpbNodeTree::from_screen(screen);
    let root_handle = tree.root();

    assert_ne!(root_handle, INVALID_NODE_HANDLE, "root should resolve");
    assert_eq!(
        tree.child_count(root_handle),
        2,
        "from_screen must index children attached in memory; node_count={}",
        tree.node_count()
    );
    assert_ne!(tree.find_by_id("child_a"), INVALID_NODE_HANDLE);
    assert_ne!(tree.find_by_id("child_b"), INVALID_NODE_HANDLE);
}

/// The real parse path must publish a tree with the layout's children.
///
/// `from_screen_indexes_children_of_in_memory_tree` proves the indexer
/// handles an in-memory tree, and the C ABI test proves accessors read it.
/// This closes the gap between them by running the actual
/// `apply_serialized_layout` over the checked-in fixture, which is what
/// both client slices exercise.
#[test]
fn real_layout_publishes_tree_with_children() {
    let bytes = include_bytes!("../../test/search_dashboard.pb");

    // Baseline: the fixture as authored, with no expansion pass.
    let raw = UpbNodeTree::parse(bytes).expect("fixture should parse");
    let raw_children = raw.child_count(raw.root());

    let vp = crate::UIViewportState::new();
    let store = std::sync::Arc::new(crate::StateStore::new());
    crate::upb_parser::apply_serialized_layout(bytes, &vp, store, None)
        .expect("layout should parse");

    let tree = vp.render_tree.load_full().expect("render_tree should be published");
    let root = tree.root();
    assert_ne!(root, INVALID_NODE_HANDLE, "root should resolve");

    assert!(
        tree.child_count(root) > 0,
        "expansion lost the root's children: raw={} children (raw node_count={}), \
             expanded={} children (expanded node_count={})",
        raw_children,
        raw.node_count(),
        tree.child_count(root),
        tree.node_count()
    );
}

/// Mirrors the exact mutation sequence `apply_rust_node_recursive` uses.
///
/// It clears `children`, serializes the node, and only then attaches the
/// resolved children.
/// `from_screen_indexes_children_of_in_memory_tree` omits that middle step,
/// so it would not catch a bug where the intervening `serialize()` or the
/// double `set_children` is what drops the children.
#[test]
fn set_children_survives_clear_then_serialize() {
    let mut root = UINode::new();
    root.set_id("seq_root");
    root.set_type(NodeType::Stack);

    // 1. Clear, exactly as the parser does before serializing.
    root.set_children(Vec::<UINode>::new().into_iter());
    // 2. Serialize the child-less node.
    let _bytes = root.serialize().expect("serialize child-less node");
    // 3. Attach the resolved children.
    root.set_children(vec![leaf("seq_a", "A"), leaf("seq_b", "B")].into_iter());

    let mut screen = UIScreen::new();
    screen.set_screen_id("seq");
    screen.set_root(root);

    let tree = UpbNodeTree::from_screen(screen);
    assert_eq!(
        tree.child_count(tree.root()),
        2,
        "children set after a clear+serialize were lost; node_count={}",
        tree.node_count()
    );
}

/// The checked-in fixture must match what the current schema encodes.
///
/// Guards the failure that produced this test: the fixture was encoded when
/// `UINode.children` was field 30, and after the renumbering to field 3 its
/// only child decoded as an unknown field and vanished. Nothing caught it,
/// because a childless root still parses, still resolves, and still reports
/// the right id -- the layout simply rendered nothing.
///
/// Re-encoding the fixture's intended content here and comparing bytes
/// means any future field renumbering fails loudly and locally, with the
/// regenerated bytes printed ready to paste.
#[test]
fn checked_in_fixture_matches_current_schema() {
    let mut title = UINode::new();
    title.set_id("mvp_header_title");
    title.set_type(NodeType::Text);
    title.set_text_value("Search Dashboard");

    let mut header = UINode::new();
    header.set_id("mvp_header_box");
    header.set_type(NodeType::Box);
    header.set_children(vec![title].into_iter());

    let mut root = UINode::new();
    root.set_id("dashboard_root");
    root.set_type(NodeType::Stack);
    root.set_children(vec![header].into_iter());

    let mut screen = UIScreen::new();
    screen.set_screen_id("search_dashboard");
    screen.set_title("Search Dashboard");
    screen.set_root(root);

    let expected = screen.serialize().expect("serialize fixture");
    let actual = include_bytes!("../../test/search_dashboard.pb");

    if actual.as_slice() != expected.as_slice() {
        let hex: String = expected.iter().map(|b| format!("\\x{:02x}", b)).collect();
        panic!(
            "test/search_dashboard.pb is stale ({} bytes on disk, {} expected). \
                 Regenerate it with these bytes:\n{}",
            actual.len(),
            expected.len(),
            hex
        );
    }
}

/// Builds a node whose linked set (5 in [`load_phase_table`]) styles hover
/// and pressed, so it gets synthetic variant slots, plus a couple of real
/// children. Callers hold the returned guard while the table is in use.
pub(super) fn styled_node() -> (UINode, std::sync::MutexGuard<'static, ()>) {
    let guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_phase_table();
    let mut node = UINode::new();
    node.set_id("btn");
    node.set_type(NodeType::Button);
    node.set_text_value("idle");
    node.set_children(vec![leaf("kid_a", "A"), leaf("kid_b", "B")].into_iter());
    node.set_style(5);
    (node, guard)
}

pub(super) fn bg_of(tree: &UpbNodeTree, handle: NodeHandle) -> u32 {
    tree.style(handle).unwrap().background_color().argb()
}

pub(super) fn screen_with(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_screen_id("styles");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

/// Style variants must not disturb child indexing.
///
/// This is the invariant the whole design rests on: children are addressed
/// as `child_start + n`, so anything else appended to the slot array has to
/// land after the child run and stay out of `child_count`. If that breaks,
/// traversal silently starts yielding hover states as if they were
/// children.
#[test]
fn style_variants_do_not_disturb_sibling_contiguity() {
    let (node, _guard) = styled_node();
    let tree = screen_with(node);
    let root = tree.root();

    assert_eq!(tree.child_count(root), 2, "styles must not count as children");

    let a = tree.child(root, 0);
    let b = tree.child(root, 1);
    assert_eq!(tree.node(a).unwrap().id(), "kid_a");
    assert_eq!(tree.node(b).unwrap().id(), "kid_b");

    // Past the end is still invalid even though style slots sit right there
    // in the array immediately after the children.
    assert_eq!(tree.child(root, 2), INVALID_NODE_HANDLE);
    assert_eq!(tree.child(root, 3), INVALID_NODE_HANDLE);
}

/// The payoff: every generated accessor works on a style handle unchanged.
#[test]
fn style_handles_support_ordinary_field_reads() {
    let (node, _guard) = styled_node();
    let tree = screen_with(node);
    let root = tree.root();

    let hover = tree.hover_style(root);
    let active = tree.active_style(root);
    assert_ne!(hover, INVALID_NODE_HANDLE);
    assert_ne!(active, INVALID_NODE_HANDLE);
    assert_ne!(hover, active);

    assert_eq!(bg_of(&tree, root), 0xFF110000);
    assert_eq!(bg_of(&tree, hover), 0xFF220000);
    assert_eq!(bg_of(&tree, active), 0xFF330000);

    // A style variant knows its owner, even though it is not a child of it.
    assert_eq!(tree.parent(hover), root);
    assert_eq!(tree.parent(active), root);
}

/// A node without styles reports invalid handles rather than defaults.
#[test]
fn absent_style_variants_fail_closed() {
    let tree = screen_with(leaf("plain", "hi"));
    let root = tree.root();

    assert_eq!(tree.hover_style(root), INVALID_NODE_HANDLE);
    assert_eq!(tree.active_style(root), INVALID_NODE_HANDLE);
    assert!(tree.node(tree.hover_style(root)).is_none());

    // Stale and invalid inputs stay closed too.
    assert_eq!(tree.hover_style(INVALID_NODE_HANDLE), INVALID_NODE_HANDLE);
}

/// Style variants stay out of the id index.
///
/// They routinely carry the same authored id as the node they style, so
/// indexing them would let `find_by_id` resolve to a hover state.
#[test]
fn style_variants_are_not_reachable_by_id() {
    let (node, _guard) = styled_node();
    let tree = screen_with(node);
    let found = tree.find_by_id("btn");

    assert_eq!(found, tree.root(), "find_by_id must resolve the base node");
    assert_eq!(tree.node(found).unwrap().text_value(), "idle");
}

/// The gauge arithmetic, exercised on a local counter so the assertions are
/// deterministic regardless of what other tests in this binary are doing to
/// the process-wide one.
#[test]
fn gauge_delta_adds_subtracts_and_saturates() {
    let counter = AtomicU64::new(0);

    apply_gauge_delta(&counter, 0, 400);
    assert_eq!(counter.load(Ordering::Relaxed), 400, "growth adds the delta");

    apply_gauge_delta(&counter, 400, 100);
    assert_eq!(counter.load(Ordering::Relaxed), 100, "shrink subtracts the delta");

    apply_gauge_delta(&counter, 100, 0);
    assert_eq!(counter.load(Ordering::Relaxed), 0, "teardown removes the rest");

    // A decrement larger than the live total must clamp rather than wrap to
    // u64::MAX and report an exabyte of resident layout memory.
    apply_gauge_delta(&counter, 999, 0);
    assert_eq!(counter.load(Ordering::Relaxed), 0, "underflow saturates");
}

/// A live tree contributes its footprint to the process gauge, and drops it
/// again at teardown.
///
/// Only a lower bound is asserted while the tree is alive: the gauge is
/// process-wide and other tests in this binary build trees concurrently, so
/// an equality check would be flaky. The bound is still sound because every
/// contribution is non-negative.
#[test]
fn live_tree_is_reflected_in_active_bytes() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let estimate = tree.estimated_bytes() as u64;
    assert!(estimate > 0, "a parsed tree must estimate a non-zero footprint");
    assert_eq!(tree.accounted_bytes, estimate, "the tree must publish exactly what it estimates");
    assert!(
        ACTIVE_UPB_TREE_BYTES.load(Ordering::Relaxed) >= estimate,
        "a live tree must be included in the process gauge"
    );

    // Re-accounting is idempotent: republishing the same footprint must not
    // double-count it.
    let before = ACTIVE_UPB_TREE_BYTES.load(Ordering::Relaxed);
    let mut tree = tree;
    tree.reaccount_active_bytes();
    assert_eq!(
        tree.accounted_bytes, estimate,
        "an unchanged tree must republish the same footprint"
    );
    assert_eq!(
        ACTIVE_UPB_TREE_BYTES.load(Ordering::Relaxed),
        before,
        "republishing an unchanged footprint must be a no-op"
    );
}

/// A sub-layout payload large enough that its own size dwarfs the index
/// growth caused by splicing it, so a test can tell "the spliced arena was
/// counted" apart from "the slot vector got longer".
fn bulky_sub_layout_bytes(prefix: &str) -> Vec<u8> {
    let root_id = format!("{prefix}_sub_root");
    let mut sub_root = UINode::new();
    sub_root.set_id(root_id.as_str());
    sub_root.set_type(NodeType::Box);
    let text = "x".repeat(256);
    for index in 0..64 {
        let child_id = format!("{prefix}_{index}");
        sub_root.children_mut().push(leaf(child_id.as_str(), text.as_str()));
    }
    let mut sub_screen = UIScreen::new();
    sub_screen.set_root(sub_root);
    sub_screen.serialize().expect("serialize sub screen")
}

/// A spliced sub-layout is not copied into the root arena -- it keeps its
/// own arena alive for as long as the tree that spliced it -- so the
/// footprint estimate, and therefore `active_upb_tree_bytes`, has to
/// include it.
///
/// Asserted as a lower bound of the raw wire size rather than an exact
/// figure, so the test states the property (the payload is accounted at
/// all) instead of restating the arena fudge factor. Before sub-layouts
/// were tracked the only growth here came from the index vectors, which is
/// an order of magnitude below the payload.
#[test]
fn spliced_sub_layouts_are_counted_in_the_footprint() {
    let mut tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let before = tree.estimated_bytes();
    assert_eq!(tree.accounted_bytes, before as u64, "baseline must be published");

    let first = bulky_sub_layout_bytes("first");
    tree.attach_sub_layout(tree.root(), &first).expect("splice");
    let after_one = tree.estimated_bytes();
    assert!(
        after_one - before >= first.len(),
        "a {}-byte sub-layout grew the estimate by only {} bytes",
        first.len(),
        after_one - before
    );
    assert_eq!(
        tree.accounted_bytes, after_one as u64,
        "attaching a sub-layout must republish the footprint"
    );

    // A second splice accumulates rather than replacing the first: both
    // arenas are resident, and both are ours to report.
    let second = bulky_sub_layout_bytes("second");
    tree.attach_sub_layout(tree.find_by_id("hello"), &second).expect("splice");
    let after_two = tree.estimated_bytes();
    assert!(
        after_two - after_one >= second.len(),
        "a second {}-byte sub-layout grew the estimate by only {} bytes",
        second.len(),
        after_two - after_one
    );
    assert_eq!(tree.accounted_bytes, after_two as u64);

    // Only a lower bound on the process-wide gauge: other tests in this
    // binary build trees concurrently. It is still sound, because every
    // contribution is non-negative.
    assert!(
        ACTIVE_UPB_TREE_BYTES.load(Ordering::Relaxed) >= tree.accounted_bytes,
        "the spliced footprint must be live in the process gauge"
    );
}

/// A sub-layout whose payload is large but whose *node count* is tiny: two
/// nodes carrying 64 KiB of text.
///
/// The shape is what makes the tests below discriminating. A per-node
/// estimate values this screen at a few hundred bytes and a payload-
/// proportional one at ~96 KiB, so the two cannot be mistaken for each
/// other the way they can on a screen whose size happens to track its node
/// count.
fn payload_heavy_sub_layout_bytes(prefix: &str) -> Vec<u8> {
    let mut sub_root = UINode::new();
    sub_root.set_id(format!("{prefix}_sub_root").as_str());
    sub_root.set_type(NodeType::Box);
    sub_root
        .children_mut()
        .push(leaf(format!("{prefix}_blob").as_str(), "x".repeat(64 * 1024).as_str()));
    let mut sub_screen = UIScreen::new();
    sub_screen.set_root(sub_root);
    sub_screen.serialize().expect("serialize sub screen")
}

/// A placeholder-bearing screen assembled in memory, i.e. built through
/// `from_screen` and therefore with no recorded root wire size.
fn in_memory_tree_with_placeholder() -> UpbNodeTree {
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(leaf("slot", "placeholder"));
    screen_with(root)
}

/// A tree assembled in memory takes the node-count branch of
/// `estimated_bytes`, and that branch must still account for spliced
/// arenas from their wire sizes.
///
/// `from_screen` is how `upb_parser` builds every render tree, so this is
/// the branch production actually runs, and `pre_derived_cache` spends the
/// result as an eviction budget. A flat per-node charge cannot stand in for
/// a spliced arena: the two measure different things, and the substitution
/// is off by whatever payload the spliced nodes carry.
#[test]
fn in_memory_tree_counts_spliced_arena_bytes() {
    let mut tree = in_memory_tree_with_placeholder();
    let before = tree.estimated_bytes();
    let nodes_before = tree.node_count();

    let sub = payload_heavy_sub_layout_bytes("solo");
    tree.attach_sub_layout(tree.find_by_id("slot"), &sub).expect("splice");

    // The walk gained exactly two slots while the resident arena gained
    // 64 KiB, which is the gap the estimate has to survive.
    assert_eq!(tree.node_count(), nodes_before + 2, "the splice adds two nodes");
    let after = tree.estimated_bytes();
    assert!(
        after - before >= sub.len(),
        "a {}-byte sub-layout grew the in-memory estimate by only {} bytes",
        sub.len(),
        after - before
    );
    assert_eq!(tree.accounted_bytes, after as u64, "attaching must republish the footprint");
}

/// Re-attaching to the same placeholder orphans the previous screen without
/// freeing it, and the estimate has to keep reporting it.
///
/// `attach_sub_layout` rebinds the `sub_layouts` entry but only ever
/// *appends* to `aux_screens`, so the earlier screen's arena stays resident
/// while `reindex` can no longer reach a single one of its nodes. This is
/// the case that rules out deriving the sub-layout term from the walk: here
/// the node count is flat across a 64 KiB allocation.
#[test]
fn rebound_placeholder_still_accounts_the_orphaned_arena() {
    let mut tree = in_memory_tree_with_placeholder();

    let first = payload_heavy_sub_layout_bytes("first");
    tree.attach_sub_layout(tree.find_by_id("slot"), &first).expect("first splice");
    let after_one = tree.estimated_bytes();
    let nodes_after_one = tree.node_count();

    let second = payload_heavy_sub_layout_bytes("second");
    tree.attach_sub_layout(tree.find_by_id("slot"), &second).expect("second splice");

    assert_eq!(
        tree.node_count(),
        nodes_after_one,
        "the orphaned subtree leaves the index, so the node count cannot move"
    );
    let after_two = tree.estimated_bytes();
    assert!(
        after_two - after_one >= second.len(),
        "a {}-byte re-attach grew the estimate by only {} bytes",
        second.len(),
        after_two - after_one
    );
}

// ----- Copy-on-write edits -------------------------------------------
