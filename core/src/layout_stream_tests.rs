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
use crate::upb_parser::{apply_serialized_layout, apply_tree_patches};
use crate::{layout_proto, LayoutResponse, UIScreen};
use protobuf::Serialize as _;
use std::sync::Arc;

// --- Framing ---

fn frames_of(payloads: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in payloads {
        encode_layout_stream_frame(p, &mut out);
    }
    out
}

#[test]
fn frames_split_out_however_the_bytes_arrive() {
    let big = vec![7u8; 300];
    let stream = frames_of(&[b"shell", b"", &big]);
    // A 300-byte payload has a two-byte header.
    assert_eq!(&stream[6..9], &[0x00, 0xac, 0x02]);

    // One byte at a time.
    let mut decoder = LayoutStreamDecoder::new();
    let mut frames = Vec::new();
    for b in &stream {
        frames.extend(decoder.push(std::slice::from_ref(b)).unwrap());
    }
    decoder.finish().unwrap();
    assert_eq!(frames, vec![b"shell".to_vec(), Vec::new(), big.clone()]);

    // All at once.
    let mut decoder = LayoutStreamDecoder::new();
    assert_eq!(decoder.push(&stream).unwrap().len(), 3);
    decoder.finish().unwrap();
}

#[test]
fn a_stream_cut_inside_a_frame_is_an_error() {
    let stream = frames_of(&[b"shell", b"content"]);
    let mut decoder = LayoutStreamDecoder::new();
    let frames = decoder.push(&stream[..stream.len() - 2]).unwrap();
    assert_eq!(frames, vec![b"shell".to_vec()]);
    assert!(decoder.finish().is_err());
}

#[test]
fn the_frame_header_is_a_bounded_varint() {
    assert_eq!(scan_layout_stream_header(&[]), FrameScan::Incomplete);
    assert_eq!(scan_layout_stream_header(&[0x80]), FrameScan::Incomplete);
    assert_eq!(
        scan_layout_stream_header(&[0x05]),
        FrameScan::Frame { header_len: 1, payload_len: 5 }
    );
    // The header alone is whole; the frame is not until its payload arrived.
    assert_eq!(scan_layout_stream_frame(&[0x05, 1, 2]), FrameScan::Incomplete);
    assert_eq!(
        scan_layout_stream_frame(&[0x02, 1, 2, 9]),
        FrameScan::Frame { header_len: 1, payload_len: 2 }
    );
    // Over the cap, or no end within 10 bytes.
    let mut huge = Vec::new();
    let mut len = MAX_LAYOUT_STREAM_FRAME_LEN + 1;
    while len >= 0x80 {
        huge.push((len as u8) | 0x80);
        len >>= 7;
    }
    huge.push(len as u8);
    assert_eq!(scan_layout_stream_header(&huge), FrameScan::Malformed);
    assert_eq!(scan_layout_stream_header(&[0xff; 10]), FrameScan::Malformed);
    let mut decoder = LayoutStreamDecoder::new();
    assert!(decoder.push(&huge).is_err());

    // The FFI form.
    assert_eq!(layout_stream_frame_header(vec![0xac, 0x02]), (2 << 32) | 300);
    assert_eq!(layout_stream_frame_header(vec![0xac]), -1);
    assert_eq!(layout_stream_frame_header(vec![0xff; 10]), -2);
}

// --- Streamed suspense tokens ---

#[test]
fn a_layout_marks_its_streamed_suspenses_and_drops_its_previous_ones() {
    let streamed = vec!["s1".to_string(), "s2".to_string(), "bad id".to_string()];
    let (sources, pending) =
        marked_stream_sources("old|stream:7 x|lv:1 other|stream:8", &streamed, "stream:7");
    // Viewport 7's earlier stream token is gone; viewport 8's stays.
    assert_eq!(sources, "x|lv:1 other|stream:8 s1|stream:7 s2|stream:7");
    assert_eq!(pending, "x other s1 s2");
    assert_eq!(suspense_stream_source("7"), "stream:7");
    assert_eq!(suspense_stream_source(""), "stream");
    assert_eq!(suspense_stream_source("a b"), "stream");
}

#[test]
fn settling_reveals_or_seeds_by_what_the_content_holds() {
    let current = "s1|stream:7 s2|stream:7 s3|stream:7 x|lv:1";
    let settled = vec!["s1".to_string(), "s2".to_string()];
    // s2's content holds a lazy view: it is seeded for the same viewport and stays pending.
    let (sources, pending) = settled_stream_sources(current, &settled, &["s2".to_string()]);
    assert_eq!(sources, "s3|stream:7 x|lv:1 s2|seed:7");
    assert_eq!(pending, "s3 x s2");
    // An unowned stream token reseeds unowned.
    let (sources, _) = settled_stream_sources("s1|stream", &settled, &settled);
    assert_eq!(sources, "s1|seed");
}

// --- End to end through the apply paths ---

fn node(id: &str, ty: layout_proto::NodeType) -> crate::ProtoUiNode {
    let mut n = crate::ProtoUiNode::new();
    n.set_id(id);
    n.set_type(ty);
    n
}

fn with_children(mut n: crate::ProtoUiNode, kids: Vec<crate::ProtoUiNode>) -> crate::ProtoUiNode {
    for k in kids {
        n.children_mut().push(k);
    }
    n
}

fn fallback() -> crate::ProtoUiNode {
    node("", layout_proto::NodeType::Fallback)
}

fn lazy(id: &str, url: &str) -> crate::ProtoUiNode {
    let mut n = node(id, layout_proto::NodeType::LazyView);
    n.set_url(url);
    n
}

/// Frame 0: `s_text` and `s_lazy` with only their FALLBACKs, both streamed.
fn shell_frame() -> Vec<u8> {
    let root = with_children(
        node("root", layout_proto::NodeType::Stack),
        vec![
            with_children(node("s_text", layout_proto::NodeType::Suspense), vec![fallback()]),
            with_children(node("s_lazy", layout_proto::NodeType::Suspense), vec![fallback()]),
        ],
    );
    let mut screen = UIScreen::new();
    screen.set_root(root);
    let mut response = LayoutResponse::new();
    response.set_visual_tree(screen.serialize().unwrap());
    response.streamed_suspense_ids_mut().push("s_text");
    response.streamed_suspense_ids_mut().push("s_lazy");
    response.serialize().unwrap().to_vec()
}

/// A later frame inserting `content` under `suspense_id` after its FALLBACK.
fn content_frame(suspense_id: &str, content: crate::ProtoUiNode) -> Vec<u8> {
    let mut insert = layout_proto::InsertNode::new();
    insert.set_parent_id(suspense_id);
    insert.set_index(1);
    insert.set_node(content);
    let mut patch = layout_proto::TreePatch::new();
    patch.set_insert(insert);
    let mut patches = layout_proto::TreePatches::new();
    patches.patches_mut().push(patch);
    let mut response = LayoutResponse::new();
    response.set_tree_patches(patches);
    response.settled_suspense_ids_mut().push(suspense_id);
    response.serialize().unwrap().to_vec()
}

fn sources(store: &StateStore) -> String {
    store.get_state(SUSPENSE_SOURCES_KEY.to_string()).unwrap_or_default()
}

fn pending(store: &StateStore) -> String {
    store.get_state(SUSPENSE_PENDING_KEY.to_string()).unwrap_or_default()
}

#[test]
fn a_streamed_layout_is_pending_until_each_frame_delivers_its_content() {
    let viewport = AetherHostState::new();
    let store = Arc::new(StateStore::new());
    store.set_state(SUSPENSE_LOADERS_KEY.to_string(), "lazy_view".to_string());
    store.set_state(SUSPENSE_SEED_OWNER_KEY.to_string(), "3".to_string());

    // The whole response, framed, read in two chunks.
    let stream = frames_of(&[
        &shell_frame(),
        &content_frame("s_text", node("t", layout_proto::NodeType::Text)),
        &content_frame("s_lazy", lazy("lv", "/feed")),
    ]);
    let mut decoder = LayoutStreamDecoder::new();
    let mut frames = decoder.push(&stream[..7]).unwrap();
    frames.extend(decoder.push(&stream[7..]).unwrap());
    decoder.finish().unwrap();
    assert_eq!(frames.len(), 3);

    apply_serialized_layout(&frames[0], &viewport, store.clone(), None).unwrap();
    assert_eq!(sources(&store), "s_text|stream:3 s_lazy|stream:3");
    assert_eq!(pending(&store), "s_text s_lazy");

    // Text content: the suspense reveals.
    apply_tree_patches(&frames[1], &viewport).unwrap();
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.child_count(tree.find_by_id("s_text")), 2);
    assert_eq!(sources(&store), "s_lazy|stream:3");
    assert_eq!(pending(&store), "s_lazy");

    // Content holding a lazy view: seeded for viewport 3, pending until the view loads.
    apply_tree_patches(&frames[2], &viewport).unwrap();
    assert_eq!(sources(&store), "s_lazy|seed:3");
    assert_eq!(pending(&store), "s_lazy");

    // The shell applied again without its stream (a back stack) applies the whole layout the
    // stream delivered: no suspense waits for frames that will not come, and the stream tokens
    // this viewport left behind go.
    store.set_state(SUSPENSE_SOURCES_KEY.to_string(), "gone|stream:3".to_string());
    apply_serialized_layout(&frames[0], &viewport, store.clone(), None).unwrap();
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.child_count(tree.find_by_id("s_text")), 2);
    assert_eq!(tree.child_count(tree.find_by_id("s_lazy")), 2);
    assert_eq!(sources(&store), "s_lazy|seed:3");
}

#[test]
fn a_shell_whose_stream_stopped_stays_on_its_fallbacks() {
    let viewport = AetherHostState::new();
    let store = Arc::new(StateStore::new());
    store.set_state(SUSPENSE_SEED_OWNER_KEY.to_string(), "9".to_string());
    // A shell of its own (another id set), so no other test's assembly completes it.
    let shell = {
        let root = with_children(
            node("root9", layout_proto::NodeType::Stack),
            vec![with_children(node("s9", layout_proto::NodeType::Suspense), vec![fallback()])],
        );
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let mut response = LayoutResponse::new();
        response.set_visual_tree(screen.serialize().unwrap());
        response.streamed_suspense_ids_mut().push("s9");
        response.serialize().unwrap().to_vec()
    };
    apply_serialized_layout(&shell, &viewport, store.clone(), None).unwrap();
    apply_serialized_layout(&shell, &viewport, store.clone(), None).unwrap();
    assert_eq!(sources(&store), "s9|stream:9");
    assert_eq!(pending(&store), "s9");
}

#[test]
fn a_layout_that_is_not_streamed_marks_nothing() {
    let viewport = AetherHostState::new();
    let store = Arc::new(StateStore::new());
    let mut screen = UIScreen::new();
    screen.set_root(with_children(
        node("root", layout_proto::NodeType::Stack),
        vec![with_children(node("s", layout_proto::NodeType::Suspense), vec![fallback()])],
    ));
    apply_serialized_layout(&screen.serialize().unwrap(), &viewport, store.clone(), None).unwrap();
    assert_eq!(store.get_state(SUSPENSE_SOURCES_KEY.to_string()), None);
    assert_eq!(store.get_state(SUSPENSE_PENDING_KEY.to_string()), None);
}
