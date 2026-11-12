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

//! Structural diff of two compiled screens into `TreePatches`.
//!
//! The diff never materializes a tree: it walks the *serialized* screens at
//! the wire level, so each node is visited once and identified by its `id`
//! (field 1), with a hash of every field except `children` (field 3) and the
//! list of its children's ids. Equal shallow hash and equal child ids: the node
//! is unchanged and the walk descends. Otherwise the node is replaced whole
//! (`UpdateNode { replace_children: true }`), parsed straight from its byte
//! range in the new screen. A different root id is a layout swap
//! (`InsertNode` with an empty parent).

use std::collections::HashMap;

use layout_rust_proto::{TreePatches, UINode};
use protobuf::Parse as _;

const UISCREEN_ROOT: u32 = 3;
const UINODE_ID: u32 = 1;
const UINODE_CHILDREN: u32 = 3;

/// One node of a serialized screen.
struct NodeInfo<'b> {
    shallow: u64,
    children: Vec<&'b str>,
}

/// Reads a varint at `*pos`.
fn varint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let byte = *b.get(*pos)?;
        *pos += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// One top-level field: `(field number, field bytes including the tag,
/// payload for length-delimited fields)`.
fn next_field<'b>(b: &'b [u8], pos: &mut usize) -> Option<(u32, &'b [u8], Option<&'b [u8]>)> {
    let start = *pos;
    let tag = varint(b, pos)?;
    let field = (tag >> 3) as u32;
    let payload = match tag & 7 {
        0 => {
            varint(b, pos)?;
            None
        }
        1 => {
            *pos += 8;
            None
        }
        2 => {
            let len = varint(b, pos)? as usize;
            let p = b.get(*pos..*pos + len)?;
            *pos += len;
            Some(p)
        }
        5 => {
            *pos += 4;
            None
        }
        _ => return None,
    };
    if *pos > b.len() {
        return None;
    }
    Some((field, &b[start..*pos], payload))
}

/// The `root` node bytes of a serialized `UIScreen`.
fn root_bytes(screen: &[u8]) -> Option<&[u8]> {
    let mut pos = 0;
    while pos < screen.len() {
        let (field, _, payload) = next_field(screen, &mut pos)?;
        if field == UISCREEN_ROOT {
            return payload;
        }
    }
    None
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

/// `(id, shallow hash, child id + bytes list)` of one node.
fn scan_node(node: &[u8]) -> Option<(&str, u64, Vec<(&str, &[u8])>)> {
    let mut pos = 0;
    let mut id = "";
    let mut h = FNV_OFFSET;
    let mut children = Vec::new();
    while pos < node.len() {
        let (field, raw, payload) = next_field(node, &mut pos)?;
        if field == UINODE_CHILDREN {
            let child = payload?;
            children.push((node_id(child).unwrap_or(""), child));
            continue;
        }
        if field == UINODE_ID {
            id = std::str::from_utf8(payload?).ok()?;
        }
        h = fnv(h, raw);
    }
    Some((id, h, children))
}

fn node_id(node: &[u8]) -> Option<&str> {
    let mut pos = 0;
    while pos < node.len() {
        let (field, _, payload) = next_field(node, &mut pos)?;
        if field == UINODE_ID {
            return std::str::from_utf8(payload?).ok();
        }
    }
    Some("")
}

fn index<'b>(node: &'b [u8], out: &mut HashMap<&'b str, NodeInfo<'b>>) -> Option<()> {
    let (id, shallow, children) = scan_node(node)?;
    let ids: Vec<&str> = children.iter().map(|(cid, _)| *cid).collect();
    out.insert(id, NodeInfo { shallow, children: ids });
    for (_, child) in children {
        index(child, out)?;
    }
    Some(())
}

fn walk(new: &[u8], old: &HashMap<&str, NodeInfo<'_>>, patches: &mut TreePatches) -> Option<()> {
    let (id, shallow, children) = scan_node(new)?;
    let ids: Vec<&str> = children.iter().map(|(cid, _)| *cid).collect();
    match old.get(id) {
        Some(prev) if prev.shallow == shallow && prev.children == ids && !id.is_empty() => {
            for (_, child) in children {
                walk(child, old, patches)?;
            }
        }
        _ => {
            let node = UINode::parse(new).ok()?;
            let mut list = patches.patches_mut();
            let mut patch = list.push_default();
            let mut update = patch.update_mut();
            update.set_node_id(id);
            update.set_node(node);
            update.set_replace_children(true);
        }
    }
    Some(())
}

/// The edits that turn the screen serialized as `old` into the one serialized
/// as `new`. `None` when either is not a decodable screen.
pub fn diff_screens(old: &[u8], new: &[u8]) -> Option<TreePatches> {
    let mut patches = TreePatches::new();
    let new_root = root_bytes(new)?;
    let Some(old_root) = root_bytes(old) else {
        push_swap(&mut patches, new_root)?;
        return Some(patches);
    };
    if node_id(old_root) != node_id(new_root) {
        push_swap(&mut patches, new_root)?;
        return Some(patches);
    }
    let mut old_index = HashMap::with_capacity(64);
    index(old_root, &mut old_index)?;
    walk(new_root, &old_index, &mut patches)?;
    Some(patches)
}

fn push_swap(patches: &mut TreePatches, root: &[u8]) -> Option<()> {
    let node = UINode::parse(root).ok()?;
    let mut list = patches.patches_mut();
    let mut patch = list.push_default();
    let mut insert = patch.insert_mut();
    insert.set_parent_id("");
    insert.set_index(0);
    insert.set_node(node);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Serialize as _;

    fn screen(texts: &[(&str, &str)]) -> Vec<u8> {
        let mut s = UIScreen::new();
        {
            let mut root = s.root_mut();
            root.set_id("root");
            for (id, text) in texts {
                let mut kids = root.children_mut();
                let mut n = kids.push_default();
                n.set_id(*id);
                n.set_type(NodeType::Text);
                n.set_text_value(*text);
            }
        }
        s.serialize().map(|b| b.to_vec()).unwrap()
    }

    #[test]
    fn identical_screens_need_no_patches() {
        let a = screen(&[("a", "x"), ("b", "y")]);
        assert_eq!(diff_screens(&a, &a).unwrap().patches().len(), 0);
    }

    #[test]
    fn a_changed_leaf_is_updated_alone() {
        let a = screen(&[("a", "x"), ("b", "y")]);
        let b = screen(&[("a", "x"), ("b", "z")]);
        let p = diff_screens(&a, &b).unwrap();
        assert_eq!(p.patches().len(), 1);
        let u = p.patches().get(0).unwrap();
        assert_eq!(u.update().node_id().to_str().unwrap(), "b");
        assert_eq!(u.update().node().text_value().to_str().unwrap(), "z");
    }

    #[test]
    fn a_changed_child_list_replaces_the_parent() {
        let a = screen(&[("a", "x")]);
        let b = screen(&[("a", "x"), ("c", "new")]);
        let p = diff_screens(&a, &b).unwrap();
        assert_eq!(p.patches().len(), 1);
        assert_eq!(p.patches().get(0).unwrap().update().node_id().to_str().unwrap(), "root");
    }

    #[test]
    fn an_empty_old_screen_is_a_layout_swap() {
        let b = screen(&[("a", "x")]);
        let p = diff_screens(&[], &b).unwrap();
        assert_eq!(p.patches().get(0).unwrap().insert().parent_id().to_str().unwrap(), "");
    }
}
