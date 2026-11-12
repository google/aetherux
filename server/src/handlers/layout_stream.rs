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

//! Native streamed layouts (STATE_SEMANTICS.md §27 rule 6): the server half.
//!
//! A native client that sends `Accept: application/x-aether-layout-stream` gets a route whose
//! layout holds a streamable `SUSPENSE` as one chunked response of frames, as the web gets its
//! page: the shell, then each held-back suspense's content, in tree order. Every frame is a
//! varint length and a serialized `LayoutResponse` (`core/src/layout_stream.rs` reads them):
//!
//! - frame 0: the response with each streamed suspense's content removed (its `FALLBACK` kept) and
//!   the suspense ids in `streamed_suspense_ids`;
//! - one frame per suspense: `tree_patches` that insert its content back at the original child
//!   indices, and its id in `settled_suspense_ids`.
//!
//! A suspense streams when it has an id, a `FALLBACK` and other children, and none of those
//! hold a subtree the client is told it already caches (a `CacheMatch` stub, which only frame
//! 0's splice resolves). Frame 0 carries no `lfh`, so the client never caches a shell as the
//! route's layout.

use axum::http::{header::ACCEPT, HeaderMap};
use layout_rust_proto::{LayoutResponse, NodeType, UINode, UINodeMut, UINodeView, UIScreen};
use protobuf::prelude::*;

/// The media type of a streamed layout response, and the `Accept` value that asks for one.
pub const LAYOUT_STREAM_CONTENT_TYPE: &str = "application/x-aether-layout-stream";

/// The trailing JIT development marker (32-byte build id + 4-byte magic) `visual_tree` may
/// carry; kept on frame 0's shell.
const DEV_MARKER_LEN: usize = 36;
const DEV_MAGIC: [u8; 4] = [0xAE, 0x0B, 0x1D, 0x1D];

/// Whether a protobuf layout request accepts a streamed response.
pub fn wants_layout_stream(headers: &HeaderMap) -> bool {
    headers
        .get(ACCEPT)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|accept| accept.contains(LAYOUT_STREAM_CONTENT_TYPE))
}

/// Appends `payload` to `out` as one frame: its length as a varint, then the bytes.
pub fn encode_frame(payload: &[u8], out: &mut Vec<u8>) {
    let mut len = payload.len() as u64;
    loop {
        let byte = (len & 0x7f) as u8;
        len >>= 7;
        if len == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(payload);
}

/// One held-back suspense: its id and its content children with their original indices.
struct StreamedSuspense {
    id: String,
    content: Vec<(i32, UINode)>,
}

fn holds_cache_match(node: UINodeView<'_>) -> bool {
    crate::jit::is_cache_match_stub(node) || node.children().iter().any(holds_cache_match)
}

fn is_streamable(node: UINodeView<'_>) -> bool {
    if node.r#type() != NodeType::Suspense || node.id().is_empty() {
        return false;
    }
    let mut has_fallback = false;
    let mut has_content = false;
    for child in node.children().iter() {
        if child.r#type() == NodeType::Fallback {
            has_fallback = true;
        } else if holds_cache_match(child) {
            return false;
        } else {
            has_content = true;
        }
    }
    has_fallback && has_content
}

/// Removes the content of every streamable suspense under `node`, in pre-order, into `out`.
fn hold_back(mut node: UINodeMut<'_>, out: &mut Vec<StreamedSuspense>) {
    if is_streamable(node.as_view()) {
        let id = node.id().to_str().unwrap_or("").to_string();
        let mut kept: Vec<UINode> = Vec::new();
        let mut content: Vec<(i32, UINode)> = Vec::new();
        for (i, child) in node.children().iter().enumerate() {
            if child.r#type() == NodeType::Fallback {
                kept.push(child.to_owned());
            } else {
                content.push((i as i32, child.to_owned()));
            }
        }
        node.children_mut().clear();
        for child in kept {
            node.children_mut().push(child);
        }
        let slot = out.len();
        out.push(StreamedSuspense { id, content: Vec::new() });
        // A FALLBACK shows in the shell: what it holds streams too.
        for i in 0..node.children().len() {
            if let Some(child) = node.children_mut().get_mut(i) {
                hold_back(child, out);
            }
        }
        // Nested suspenses come after the content that holds them.
        for (index, mut child) in content {
            hold_back(child.as_mut(), out);
            out[slot].content.push((index, child));
        }
        return;
    }
    for i in 0..node.children().len() {
        if let Some(child) = node.children_mut().get_mut(i) {
            hold_back(child, out);
        }
    }
}

/// The frames of `response` as a streamed layout, or `None` when nothing in it streams (the
/// caller then sends the response whole).
pub fn layout_stream_frames(response: &LayoutResponse) -> Option<Vec<Vec<u8>>> {
    let visual_tree = response.visual_tree();
    if visual_tree.is_empty() {
        return None;
    }
    let (screen_bytes, marker) = if visual_tree.len() >= DEV_MARKER_LEN
        && visual_tree[visual_tree.len() - DEV_MAGIC.len()..] == DEV_MAGIC
    {
        visual_tree.split_at(visual_tree.len() - DEV_MARKER_LEN)
    } else {
        (visual_tree, &[][..])
    };
    let mut screen = UIScreen::parse(screen_bytes).ok()?;
    if !screen.has_root() {
        return None;
    }
    let mut streamed = Vec::new();
    hold_back(screen.root_mut(), &mut streamed);
    if streamed.is_empty() {
        return None;
    }

    let mut frames = Vec::with_capacity(streamed.len() + 1);
    let mut shell = response.clone();
    let mut shell_tree = screen.serialize().ok()?.to_vec();
    shell_tree.extend_from_slice(marker);
    shell.set_visual_tree(shell_tree);
    shell.set_lfh(String::new());
    for s in &streamed {
        shell.streamed_suspense_ids_mut().push(s.id.as_str());
    }
    frames.push(shell.serialize().ok()?.to_vec());

    for s in streamed {
        let mut patches = layout_rust_proto::TreePatches::new();
        for (index, node) in s.content {
            let mut insert = layout_rust_proto::InsertNode::new();
            insert.set_parent_id(s.id.as_str());
            insert.set_index(index);
            insert.set_node(node);
            let mut patch = layout_rust_proto::TreePatch::new();
            patch.set_insert(insert);
            patches.patches_mut().push(patch);
        }
        let mut frame = LayoutResponse::new();
        frame.set_protocol_epoch(response.protocol_epoch());
        frame.set_tree_patches(patches);
        // The content's style ids index the screen's route table, which the core remaps
        // per frame (once per table hash).
        if screen.has_route_styles() {
            frame.set_route_styles(screen.route_styles().to_owned());
        }
        frame.settled_suspense_ids_mut().push(s.id.as_str());
        frames.push(frame.serialize().ok()?.to_vec());
    }
    Some(frames)
}

/// `frames`, each framed ([`encode_frame`]), as the chunks of the response body.
pub fn framed_chunks(frames: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    frames
        .into_iter()
        .map(|payload| {
            let mut chunk = Vec::with_capacity(payload.len() + 5);
            encode_frame(&payload, &mut chunk);
            chunk
        })
        .collect()
}

#[cfg(test)]
#[path = "layout_stream_tests.rs"]
mod tests;
