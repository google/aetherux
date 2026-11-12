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
use axum::http::HeaderValue;
use layout_rust_proto::tree_patch::OpOneof;
use protobuf::prelude::*;

fn node(id: &str, ty: NodeType) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(ty);
    n
}

fn with(mut n: UINode, kids: Vec<UINode>) -> UINode {
    for k in kids {
        n.children_mut().push(k);
    }
    n
}

fn fallback() -> UINode {
    with(node("", NodeType::Fallback), vec![node("spinner", NodeType::Box)])
}

fn response_for(root: UINode, marker: bool) -> LayoutResponse {
    let mut screen = UIScreen::new();
    screen.set_root(root);
    let mut tree = screen.serialize().unwrap().to_vec();
    if marker {
        tree.extend_from_slice(&[7u8; 32]);
        tree.extend_from_slice(&DEV_MAGIC);
    }
    let mut response = LayoutResponse::new();
    response.set_lfh("lfh_route");
    response.set_styles_hash("css1");
    response.set_protocol_epoch(2);
    response.set_visual_tree(tree);
    response
}

fn child_ids(node: UINodeView<'_>) -> Vec<String> {
    node.children()
        .iter()
        .map(|c| match c.r#type() {
            NodeType::Fallback => "F".to_string(),
            _ => c.id().to_str().unwrap().to_string(),
        })
        .collect()
}

fn find<'a>(node: UINodeView<'a>, id: &str) -> Option<UINodeView<'a>> {
    if node.id().to_str() == Ok(id) {
        return Some(node);
    }
    node.children().iter().find_map(|c| find(c, id))
}

/// `(parent, index, node id, child ids of the inserted node)` per insert in a content frame.
fn inserts(frame: &LayoutResponse) -> Vec<(String, i32, String, Vec<String>)> {
    frame
        .tree_patches()
        .patches()
        .iter()
        .map(|p| match p.op() {
            OpOneof::Insert(ins) => (
                ins.parent_id().to_str().unwrap().to_string(),
                ins.index(),
                ins.node().id().to_str().unwrap().to_string(),
                child_ids(ins.node()),
            ),
            _ => panic!("only inserts"),
        })
        .collect()
}

#[test]
fn only_a_request_that_accepts_the_stream_gets_one() {
    let mut headers = HeaderMap::new();
    assert!(!wants_layout_stream(&headers));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/x-aether-layout-stream, application/octet-stream"),
    );
    assert!(wants_layout_stream(&headers));
}

#[test]
fn a_layout_with_nothing_to_stream_is_sent_whole() {
    // No FALLBACK, no id, nothing but a FALLBACK, or content the client caches.
    let mut cache_match = node("cm", NodeType::Custom);
    cache_match.set_custom_type("CacheMatch");
    let root = with(
        node("root", NodeType::Stack),
        vec![
            with(node("a", NodeType::Suspense), vec![node("x", NodeType::Text)]),
            with(node("", NodeType::Suspense), vec![fallback(), node("y", NodeType::Text)]),
            with(node("b", NodeType::Suspense), vec![fallback()]),
            with(
                node("c", NodeType::Suspense),
                vec![fallback(), with(node("z", NodeType::Box), vec![cache_match])],
            ),
        ],
    );
    assert!(layout_stream_frames(&response_for(root, false)).is_none());
    assert!(layout_stream_frames(&LayoutResponse::new()).is_none());
}

#[test]
fn the_shell_comes_first_then_each_suspense_in_tree_order() {
    let root = with(
        node("root", NodeType::Stack),
        vec![
            node("title", NodeType::Text),
            with(
                node("s1", NodeType::Suspense),
                vec![fallback(), node("a", NodeType::Text), node("b", NodeType::Text)],
            ),
            with(
                node("s2", NodeType::Suspense),
                vec![
                    node("x", NodeType::Text),
                    fallback(),
                    with(
                        node("s3", NodeType::Suspense),
                        vec![fallback(), node("c", NodeType::Text)],
                    ),
                ],
            ),
        ],
    );
    let frames = layout_stream_frames(&response_for(root, true)).unwrap();
    assert_eq!(frames.len(), 4);

    let shell = LayoutResponse::parse(&frames[0]).unwrap();
    let ids: Vec<&str> =
        shell.streamed_suspense_ids().iter().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(ids, vec!["s1", "s2", "s3"]);
    // The envelope is kept, but not the LFH: a shell is never cached as the route's layout.
    assert!(shell.lfh().is_empty());
    assert_eq!(shell.styles_hash(), "css1");
    // The dev marker stays on the shell.
    let tree = shell.visual_tree();
    assert_eq!(&tree[tree.len() - 4..], &DEV_MAGIC);
    let screen = UIScreen::parse(&tree[..tree.len() - DEV_MARKER_LEN]).unwrap();
    assert_eq!(child_ids(screen.root()), vec!["title", "s1", "s2"]);
    assert_eq!(child_ids(find(screen.root(), "s1").unwrap()), vec!["F"]);
    assert_eq!(child_ids(find(screen.root(), "s2").unwrap()), vec!["F"]);

    let f1 = LayoutResponse::parse(&frames[1]).unwrap();
    assert_eq!(f1.settled_suspense_ids().get(0).unwrap().to_str().unwrap(), "s1");
    assert_eq!(f1.protocol_epoch(), 2);
    assert!(f1.visual_tree().is_empty());
    assert_eq!(
        inserts(&f1),
        vec![
            ("s1".to_string(), 1, "a".to_string(), vec![]),
            ("s1".to_string(), 2, "b".to_string(), vec![]),
        ]
    );
    // s2's content holds s3 with only its FALLBACK; s3's content follows.
    let f2 = LayoutResponse::parse(&frames[2]).unwrap();
    assert_eq!(f2.settled_suspense_ids().get(0).unwrap().to_str().unwrap(), "s2");
    assert_eq!(
        inserts(&f2),
        vec![
            ("s2".to_string(), 0, "x".to_string(), vec![]),
            ("s2".to_string(), 2, "s3".to_string(), vec!["F".to_string()]),
        ]
    );
    let f3 = LayoutResponse::parse(&frames[3]).unwrap();
    assert_eq!(f3.settled_suspense_ids().get(0).unwrap().to_str().unwrap(), "s3");
    assert_eq!(inserts(&f3), vec![("s3".to_string(), 1, "c".to_string(), vec![])]);
}

#[test]
fn frames_are_varint_length_prefixed() {
    let chunks = framed_chunks(vec![vec![1, 2, 3], vec![9; 300]]);
    assert_eq!(chunks[0], vec![3, 1, 2, 3]);
    assert_eq!(&chunks[1][..2], &[0xac, 0x02]);
    assert_eq!(chunks[1].len(), 302);
}
