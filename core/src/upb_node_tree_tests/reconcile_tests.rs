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

use super::*;
use layout_proto::NodeType;

fn leaf(id: &str) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(NodeType::Text);
    node.set_text_value(id);
    node
}

fn card(id: &str) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(NodeType::Stack);
    node.children_mut().push(leaf(&format!("{id}:title")));
    node.children_mut().push(leaf(&format!("{id}:body")));
    node
}

/// root > list > item0..item{n}, each item a two-leaf card.
fn feed(n: usize) -> UpbNodeTree {
    let mut list = UINode::new();
    list.set_id("list");
    list.set_type(NodeType::Stack);
    for i in 0..n {
        list.children_mut().push(card(&format!("item{i}")));
    }
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(list);
    root.children_mut().push(leaf("footer"));
    let mut screen = UIScreen::new();
    screen.set_screen_id("feed");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

fn children(tree: &UpbNodeTree, handle: NodeHandle) -> Vec<NodeHandle> {
    (0..tree.child_count(handle)).map(|n| tree.child(handle, n)).collect()
}

fn id_of(tree: &UpbNodeTree, handle: NodeHandle) -> String {
    tree.node(handle).map(|n| n.id().to_string()).unwrap_or_default()
}

/// The tree as rendered, as nested ids, walked only through the public
/// accessors a host uses.
fn shape(tree: &UpbNodeTree, handle: NodeHandle) -> String {
    let kids: Vec<String> = children(tree, handle).iter().map(|&c| shape(tree, c)).collect();
    if kids.is_empty() {
        id_of(tree, handle)
    } else {
        format!("{}({})", id_of(tree, handle), kids.join(","))
    }
}

/// Every accessor agrees with a compacted (contiguous, freshly indexed)
/// copy of the same tree.
fn assert_consistent(tree: &UpbNodeTree) {
    let compact = tree.compacted();
    assert_eq!(shape(tree, tree.root()), shape(&compact, compact.root()));
    assert_eq!(
        tree.node_count(),
        compact.node_count() + count_styles(tree) - count_styles(&compact)
    );
    let mut pending = vec![tree.root()];
    while let Some(handle) = pending.pop() {
        for (pos, &child) in children(tree, handle).iter().enumerate() {
            assert_eq!(tree.parent(child), handle);
            assert_eq!(tree.index_in_parent(child), pos as i32);
            assert_eq!(tree.find_by_id(&id_of(tree, child)), child);
            pending.push(child);
        }
    }
    let materialized = tree.materialize_screen();
    let reindexed = UpbNodeTree::from_screen(materialized);
    assert_eq!(shape(tree, tree.root()), shape(&reindexed, reindexed.root()));
}

fn count_styles(_tree: &UpbNodeTree) -> usize {
    0
}

#[test]
fn append_keeps_every_handle_and_leaves_no_tombstones() {
    let tree = feed(20);
    let list = tree.find_by_id("list");
    let before = children(&tree, list);
    let grandchild = tree.find_by_id("item3:title");

    let mut specs: Vec<ChildSpec> = before.iter().map(|&h| ChildSpec::Keep(h)).collect();
    specs.extend((20..25).map(|i| ChildSpec::Insert(card(&format!("item{i}")))));
    let (next, delta) =
        tree.with_edits(vec![TreeEdit::ReconcileChildren { handle: list, children: specs }]);

    assert_eq!(next.generation(), tree.generation());
    assert_eq!(next.revision(), tree.revision() + 1);
    assert_eq!(next.tombstones, 0, "append must not tombstone anything");
    assert!(!next.needs_compaction());
    assert_eq!(delta.changed_handles, vec![list]);
    let after = children(&next, list);
    assert_eq!(after.len(), 25);
    assert_eq!(&after[..20], &before[..], "existing items keep their handles");
    assert_eq!(next.find_by_id("item3:title"), grandchild);
    assert_eq!(next.index_in_parent(after[22]), 22);
    assert_eq!(id_of(&next, next.child(after[24], 1)), "item24:body");
    assert_eq!(next.child(list, 25), INVALID_NODE_HANDLE);
    assert!(next.is_patched());
    assert_consistent(&next);
}

#[test]
fn remove_insert_and_reorder_agree_with_compaction() {
    // Deterministic pseudo-random sequences of edits over several rounds.
    let mut tree = feed(12);
    let list = tree.find_by_id("list");
    let mut seed = 0x9e37_79b9_u64;
    let mut next_id = 12;
    let mut rand = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    for _round in 0..40 {
        let mut current: Vec<ChildSpec> =
            children(&tree, list).into_iter().map(ChildSpec::Keep).collect();
        match rand(4) {
            0 if !current.is_empty() => {
                current.remove(rand(current.len()));
            }
            1 => {
                let at = rand(current.len() + 1);
                current.insert(at, ChildSpec::Insert(card(&format!("item{next_id}"))));
                next_id += 1;
            }
            2 if current.len() > 1 => {
                let a = rand(current.len());
                let b = rand(current.len());
                current.swap(a, b);
            }
            _ => {
                current.reverse();
            }
        }
        let (next, _) =
            tree.with_edits(vec![TreeEdit::ReconcileChildren { handle: list, children: current }]);
        assert_consistent(&next);
        tree = next;
    }
    // A full replace afterwards drops the explicit list cleanly.
    let (replaced, _) = tree.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: list,
        children: vec![card("fresh")],
    }]);
    assert_eq!(shape(&replaced, list), "list(fresh(fresh:title,fresh:body))");
    assert!(replaced.child_lists.is_empty());
    assert_consistent(&replaced);
}

#[test]
fn pure_reorder_is_a_patch_even_without_tombstones() {
    let tree = feed(3);
    let list = tree.find_by_id("list");
    let mut specs: Vec<ChildSpec> =
        children(&tree, list).into_iter().map(ChildSpec::Keep).collect();
    specs.reverse();
    let (next, _) =
        tree.with_edits(vec![TreeEdit::ReconcileChildren { handle: list, children: specs }]);
    assert_eq!(next.tombstones, 0);
    assert!(next.is_patched(), "compaction must still see the reorder");
    assert_eq!(id_of(&next, next.child(list, 0)), "item2");
    assert_eq!(next.index_in_parent(tree.find_by_id("item0")), 2);
    let compact = next.compacted();
    assert!(compact.child_lists.is_empty());
    assert_eq!(id_of(&compact, compact.child(compact.find_by_id("list"), 0)), "item2");
}

#[test]
fn foreign_and_duplicate_keeps_are_ignored() {
    let tree = feed(2);
    let list = tree.find_by_id("list");
    let item0 = tree.find_by_id("item0");
    let footer = tree.find_by_id("footer");
    let (next, _) = tree.with_edits(vec![TreeEdit::ReconcileChildren {
        handle: list,
        children: vec![
            ChildSpec::Keep(item0),
            ChildSpec::Keep(item0),
            ChildSpec::Keep(footer),
            ChildSpec::Keep(INVALID_NODE_HANDLE),
        ],
    }]);
    assert_eq!(children(&next, list), vec![item0]);
    assert!(next.node(tree.find_by_id("item1")).is_none(), "unkept child is tombstoned");
    assert_eq!(next.node(footer).unwrap().id(), "footer", "a foreign keep is untouched");
    assert_consistent(&next);
}
