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

//! Layout fingerprint hashes (LFHs) of compiled screens and their component subtrees.
//!
//! An LFH is a content hash ([`aether_common::lfh`]): two layouts share one only when their
//! bytes are identical, which is what lets clients and servers cache, deduplicate and verify
//! layouts by it.
//!
//! * A page's LFH is the LFH of its serialized `UIScreen` as compiled, before any per-request
//!   state ([`screen_lfh`]).
//! * A component instance's top-level nodes carry the LFH of their own subtree in `UINode.lfh`
//!   ([`subtree_lfh`]). Compilers only mark those nodes (any non-empty `lfh`);
//!   [`assign_subtree_lfhs`] computes every marked node's LFH from the final tree, innermost
//!   first, so an outer subtree's hash covers the hashes of the subtrees inside it.
//!
//! Every producer (the JSX, Kotlin and Markdown compilers' outputs, the server, the bundler)
//! goes through this crate, so the same bytes always get the same LFH.

use aether_wire::Canonical as _;
use layout_rust_proto as proto;
use protobuf::{AsView as _, Parse as _};

/// The LFH of a page: [`aether_common::lfh`] of its serialized `UIScreen`, as compiled and
/// before any per-request state.
#[inline]
pub fn screen_lfh(screen_bytes: &[u8]) -> String {
    aether_common::lfh(screen_bytes)
}

/// The LFH of the subtree rooted at `node`: [`aether_common::lfh`] of the node, with its own
/// `lfh` cleared (a node cannot hash its own hash), as the root of an otherwise empty `UIScreen`
/// in canonical wire form (`aether_wire`: map entries in key order), so equal subtrees hash
/// equally in every process. Nested marked nodes are hashed with their LFHs, so call this on a
/// tree whose inner subtrees already have theirs ([`assign_subtree_lfhs`]).
pub fn subtree_lfh(node: proto::UINodeView<'_>) -> String {
    let mut root = node.to_owned();
    root.set_lfh("");
    let mut wrapper = proto::UIScreen::new();
    wrapper.set_root(root);
    aether_common::lfh(&wrapper.serialize_canonical().unwrap_or_default())
}

/// Replaces the `lfh` of every marked node (a non-empty `lfh`) under `screen`'s root, the root
/// included, with its [`subtree_lfh`], innermost first. Idempotent: running it again on its own
/// output changes nothing.
pub fn assign_subtree_lfhs(screen: &mut proto::UIScreen) {
    if screen.has_root() {
        assign(screen.root_mut());
    }
}

fn assign(mut node: proto::UINodeMut<'_>) {
    for i in 0..node.children().len() {
        if let Some(child) = node.children_mut().get_mut(i) {
            assign(child);
        }
    }
    if !node.lfh().is_empty() {
        let lfh = subtree_lfh(node.as_view());
        node.set_lfh(lfh);
    }
}

/// [`assign_subtree_lfhs`] on a serialized `UIScreen`: the screen with its subtree LFHs in
/// canonical wire form, or `None` when `screen_bytes` does not parse.
pub fn assign_subtree_lfhs_in_bytes(screen_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut screen = proto::UIScreen::parse(screen_bytes).ok()?;
    assign_subtree_lfhs(&mut screen);
    screen.serialize_canonical().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, lfh: &str, children: Vec<proto::UINode>) -> proto::UINode {
        let mut n = proto::UINode::new();
        n.set_id(id);
        n.set_lfh(lfh);
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    fn screen(route: &str, root: proto::UINode) -> proto::UIScreen {
        let mut s = proto::UIScreen::new();
        s.set_screen_id(route);
        s.set_root(root);
        s
    }

    fn link(id: &str, target: &str) -> proto::UINode {
        let mut n = node(id, "", vec![]);
        n.set_url(target);
        n
    }

    #[test]
    fn marked_subtrees_get_content_lfhs_and_unmarked_nodes_stay_unmarked() {
        let mut s = screen(
            "/jsx/a",
            node("root", "", vec![node("card", "mark", vec![link("l", "/jsx/b")]), node("x", "", vec![])]),
        );
        assign_subtree_lfhs(&mut s);
        let card = s.root().children().get(0).unwrap();
        assert!(card.lfh().to_str().unwrap().starts_with("lfh_"));
        assert_eq!(card.lfh().to_str().unwrap(), subtree_lfh(card));
        assert!(s.root().lfh().is_empty());
        assert!(s.root().children().get(1).unwrap().lfh().is_empty());
    }

    #[test]
    fn subtrees_that_differ_get_different_lfhs_and_equal_ones_share_one() {
        let header = |target: &str| node("hdr", "mark", vec![link("next", target)]);
        let mut a = screen("/jsx/04", node("root", "", vec![header("/jsx/05")]));
        let mut b = screen("/compose/04", node("root", "", vec![header("/compose/05")]));
        let mut c = screen("/jsx/06", node("root", "", vec![header("/jsx/05")]));
        for s in [&mut a, &mut b, &mut c] {
            assign_subtree_lfhs(s);
        }
        let lfh = |s: &proto::UIScreen| s.root().children().get(0).unwrap().lfh().to_string();
        assert_ne!(lfh(&a), lfh(&b), "different links are different subtrees");
        assert_eq!(lfh(&a), lfh(&c), "an identical subtree on another page shares its LFH");
        let bytes = |s: &proto::UIScreen| s.serialize_canonical().unwrap();
        assert_ne!(screen_lfh(&bytes(&a)), screen_lfh(&bytes(&b)));
    }

    #[test]
    fn an_outer_subtree_hash_covers_the_inner_one_and_assignment_is_idempotent() {
        let build = |text: &str| {
            let mut leaf = node("t", "", vec![]);
            leaf.set_text_value(text);
            screen("/r", node("outer", "mark", vec![node("inner", "mark", vec![leaf])]))
        };
        let mut one = build("one");
        let mut two = build("two");
        assign_subtree_lfhs(&mut one);
        assign_subtree_lfhs(&mut two);
        assert_ne!(one.root().lfh().to_string(), two.root().lfh().to_string());
        let once = one.serialize_canonical().unwrap();
        assert_eq!(assign_subtree_lfhs_in_bytes(&once).unwrap(), once);
    }
}
