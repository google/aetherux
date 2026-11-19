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

//! Native streamed layouts (STATE_SEMANTICS.md §27 rule 6).
//!
//! A native client that sends `Accept: application/x-aether-layout-stream` may get a route's
//! layout as one chunked HTTP response of frames, the way the web gets its page: the shell
//! first, then each held-back `SUSPENSE`'s content. Every frame is a varint length followed
//! by a serialized `LayoutResponse`:
//!
//! - **Frame 0** is the full response with the content of the streamed `SUSPENSE`s removed (their
//!   `FALLBACK`s stay) and their ids in `streamed_suspense_ids`. The client applies it as any
//!   layout; the apply marks those suspenses pending ([`mark_streamed_suspenses`]).
//! - **Each later frame** carries `tree_patches` that insert one suspense's content and that
//!   suspense's id in `settled_suspense_ids`. The client applies it as any tree patch; the apply
//!   settles the suspense ([`settle_streamed_suspenses`]).
//!
//! Frames follow the tree in pre-order, so an outer suspense's content (which holds the inner
//! `SUSPENSE` with only its `FALLBACK`) arrives before the inner one's.
//!
//! The framing lives here so every client reads the stream the same way: the client keeps the
//! bytes it has read and asks [`layout_stream_frame_header`] (Rust callers:
//! [`LayoutStreamDecoder`]) how long the next frame is.

use crate::upb_parser::{
    suspense_seed_ids, suspense_seed_source, SuspenseLoaders, SUSPENSE_LOADERS_KEY,
    SUSPENSE_PENDING_KEY, SUSPENSE_SEED_OWNER_KEY, SUSPENSE_SOURCES_KEY,
};
use crate::{AetherHostState, StateStore};

/// The media type of a streamed layout response, and the `Accept` value that asks for one.
pub const LAYOUT_STREAM_CONTENT_TYPE: &str = "application/x-aether-layout-stream";

/// The largest frame a client accepts. A length above it is malformed, not merely incomplete.
pub const MAX_LAYOUT_STREAM_FRAME_LEN: u64 = 64 * 1024 * 1024;

/// The source id prefix of a streamed suspense's token: `<suspenseId>|stream:<owner>`.
pub const SUSPENSE_STREAM_SOURCE: &str = "stream";

/// What the start of a stream buffer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameScan {
    /// Not yet a whole frame: read more.
    Incomplete,
    /// A whole frame: its payload is `buf[header_len..header_len + payload_len]`.
    Frame { header_len: usize, payload_len: usize },
    /// Not a stream frame (a bad length): stop reading.
    Malformed,
}

/// Whether `buf` begins with a whole frame.
pub fn scan_layout_stream_frame(buf: &[u8]) -> FrameScan {
    match scan_layout_stream_header(buf) {
        FrameScan::Frame { header_len, payload_len } if buf.len() - header_len < payload_len => {
            FrameScan::Incomplete
        }
        scan => scan,
    }
}

/// Reads a frame's length header from the start of `prefix` (at most its first 10 bytes are
/// read): [`FrameScan::Frame`] once the header is whole, whatever of the payload has arrived.
pub fn scan_layout_stream_header(prefix: &[u8]) -> FrameScan {
    let mut len: u64 = 0;
    for (i, &b) in prefix.iter().enumerate().take(10) {
        len |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            if len > MAX_LAYOUT_STREAM_FRAME_LEN {
                return FrameScan::Malformed;
            }
            return FrameScan::Frame { header_len: i + 1, payload_len: len as usize };
        }
    }
    if prefix.len() >= 10 {
        FrameScan::Malformed
    } else {
        FrameScan::Incomplete
    }
}

/// [`scan_layout_stream_header`] as one integer, for the FFI surfaces (the client passes the
/// first bytes it holds, up to 10): `-1` while the header is incomplete, `-2` malformed,
/// otherwise `(header_len << 32) | payload_len`. The frame is whole once the client holds
/// `header_len + payload_len` bytes.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn layout_stream_frame_header(prefix: Vec<u8>) -> i64 {
    layout_stream_frame_header_of(&prefix)
}

/// [`layout_stream_frame_header`] on a borrowed prefix.
pub fn layout_stream_frame_header_of(prefix: &[u8]) -> i64 {
    match scan_layout_stream_header(prefix) {
        FrameScan::Incomplete => -1,
        FrameScan::Malformed => -2,
        FrameScan::Frame { header_len, payload_len } => {
            ((header_len as i64) << 32) | payload_len as i64
        }
    }
}

/// Appends `payload` to `out` as one frame. The server's encoder writes the same bytes.
pub fn encode_layout_stream_frame(payload: &[u8], out: &mut Vec<u8>) {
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

/// Splits a stream into frames as its bytes arrive, for Rust callers (tests, tools).
#[derive(Debug, Default)]
pub struct LayoutStreamDecoder {
    buf: Vec<u8>,
}

impl LayoutStreamDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `chunk` and returns the frames now complete, in order.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        self.buf.extend_from_slice(chunk);
        let mut frames = Vec::new();
        let mut start = 0;
        loop {
            match scan_layout_stream_frame(&self.buf[start..]) {
                FrameScan::Incomplete => break,
                FrameScan::Malformed => {
                    return Err("malformed layout stream frame length".to_string())
                }
                FrameScan::Frame { header_len, payload_len } => {
                    let from = start + header_len;
                    frames.push(self.buf[from..from + payload_len].to_vec());
                    start = from + payload_len;
                }
            }
        }
        self.buf.drain(..start);
        Ok(frames)
    }

    /// Ends the stream: an error when it stopped inside a frame.
    pub fn finish(self) -> Result<(), String> {
        if self.buf.is_empty() {
            Ok(())
        } else {
            Err(format!("layout stream ended inside a frame ({} bytes left)", self.buf.len()))
        }
    }
}

/// The source id of a streamed suspense's token for `owner`: `stream:<owner>`, or `stream`.
pub fn suspense_stream_source(owner: &str) -> String {
    let seed = suspense_seed_source(owner);
    match seed.split_once(':') {
        Some((_, owner)) => format!("{SUSPENSE_STREAM_SOURCE}:{owner}"),
        None => SUSPENSE_STREAM_SOURCE.to_string(),
    }
}

fn is_stream_source(source: &str) -> bool {
    source == SUSPENSE_STREAM_SOURCE
        || source.strip_prefix(SUSPENSE_STREAM_SOURCE).is_some_and(|rest| rest.starts_with(':'))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.contains('|') && !id.chars().any(char::is_whitespace)
}

fn pending_of(tokens: &[String]) -> String {
    let mut pending: Vec<&str> = Vec::new();
    for t in tokens {
        let id = t.split('|').next().unwrap_or("");
        if !id.is_empty() && !pending.contains(&id) {
            pending.push(id);
        }
    }
    pending.join(" ")
}

/// The source tokens and pending ids after a layout apply by `source`'s viewport: its earlier
/// stream tokens dropped (that layout is gone) and one `<id>|<source>` token added per id in
/// `streamed`. Pure, for tests.
pub fn marked_stream_sources(current: &str, streamed: &[String], source: &str) -> (String, String) {
    let mut tokens: Vec<String> = current
        .split_whitespace()
        .filter(|t| t.split_once('|').is_none_or(|(_, s)| s != source))
        .map(str::to_string)
        .collect();
    for id in streamed.iter().filter(|id| valid_id(id)) {
        let token = format!("{id}|{source}");
        if !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    let pending = pending_of(&tokens);
    (tokens.join(" "), pending)
}

/// The source tokens and pending ids once the content of each suspense in `settled` arrived:
/// its stream token dropped and, for a suspense in `seeds` (its new content holds a source the
/// host loads), a seed token of the stream token's owner put in its place, so the suspense
/// stays pending until that source loads (§27 rule 5). Pure, for tests.
pub fn settled_stream_sources(
    current: &str,
    settled: &[String],
    seeds: &[String],
) -> (String, String) {
    let mut tokens: Vec<String> = Vec::new();
    let mut reseed: Vec<String> = Vec::new();
    for t in current.split_whitespace() {
        let (id, source) = t.split_once('|').unwrap_or((t, ""));
        if is_stream_source(source) && settled.iter().any(|s| s == id) {
            if seeds.iter().any(|s| s == id) {
                let owner = source.split_once(':').map_or("", |(_, owner)| owner);
                reseed.push(format!("{id}|{}", suspense_seed_source(owner)));
            }
            continue;
        }
        tokens.push(t.to_string());
    }
    for token in reseed {
        if !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    let pending = pending_of(&tokens);
    (tokens.join(" "), pending)
}

fn write_tokens(state_store: &StateStore, current: &str, sources: String, pending: String) {
    if sources != current {
        state_store.set_state(SUSPENSE_SOURCES_KEY.to_string(), sources);
    }
    let current_pending =
        state_store.get_state(SUSPENSE_PENDING_KEY.to_string()).unwrap_or_default();
    if pending != current_pending {
        state_store.set_state(SUSPENSE_PENDING_KEY.to_string(), pending);
    }
}

/// Run at every layout apply, after its seeds: drops the stream tokens of the viewport's
/// previous layout and marks pending the suspenses this layout's frame 0 streams (`streamed`,
/// its `streamed_suspense_ids`), tagged like seeds with [`SUSPENSE_SEED_OWNER_KEY`].
pub fn mark_streamed_suspenses(state_store: &StateStore, streamed: &[String]) {
    let current = state_store.get_state(SUSPENSE_SOURCES_KEY.to_string()).unwrap_or_default();
    if streamed.is_empty() && !current.contains(SUSPENSE_STREAM_SOURCE) {
        return;
    }
    let source = suspense_stream_source(
        &state_store.get_state(SUSPENSE_SEED_OWNER_KEY.to_string()).unwrap_or_default(),
    );
    let (sources, pending) = marked_stream_sources(&current, streamed, &source);
    write_tokens(state_store, &current, sources, pending);
}

/// Run once a frame's `tree_patches` applied: settles the suspenses whose content it delivered
/// (`settled`, its `settled_suspense_ids`). One whose new content holds a source the host loads
/// ([`SUSPENSE_LOADERS_KEY`]) is seeded rather than revealed, as at a layout apply.
pub fn settle_streamed_suspenses(
    viewport_state: &AetherHostState,
    state_store: &StateStore,
    settled: &[String],
) {
    if settled.is_empty() {
        return;
    }
    let current = state_store.get_state(SUSPENSE_SOURCES_KEY.to_string()).unwrap_or_default();
    let loaders = SuspenseLoaders::parse(
        &state_store.get_state(SUSPENSE_LOADERS_KEY.to_string()).unwrap_or_default(),
    );
    let seeds: Vec<String> = viewport_state
        .render_tree
        .load_full()
        .map(|tree| suspense_seed_ids(&tree, loaders))
        .unwrap_or_default()
        .into_iter()
        .filter(|id| settled.contains(id))
        .collect();
    let (sources, pending) = settled_stream_sources(&current, settled, &seeds);
    write_tokens(state_store, &current, sources, pending);
}

#[cfg(test)]
#[path = "layout_stream_tests.rs"]
mod tests;

// --- Assembly: the whole layout a stream amounts to ---
//
// A client keeps the bytes it applied for a route (its back stack, a route cache) and applies them
// again later, without the rest of the stream: a shell alone would then show its streamed
// suspenses' FALLBACKs forever. So the core assembles, per streamed shell it applied, the whole
// layout the stream delivers, from the same frames it applies; once every streamed suspense has
// arrived, applying the shell's bytes again applies that layout instead.

/// Assemblies kept (the most recently applied shells).
const MAX_ASSEMBLIES: usize = 16;

struct Assembly {
    /// `(hash, len)` of the shell's bytes, as applied.
    key: (u64, usize),
    /// The shell's `LayoutResponse`, `visual_tree` cleared.
    envelope: crate::LayoutResponse,
    /// The shell's screen, gaining each suspense's content as its frame applies.
    screen: crate::UIScreen,
    /// The JIT development marker the shell's `visual_tree` carried, if any.
    marker: Vec<u8>,
    /// The streamed suspenses not yet delivered.
    pending: Vec<String>,
    /// The viewports (by address) that applied the shell and receive its frames.
    viewports: Vec<usize>,
    /// The whole layout, once `pending` is empty.
    whole: Option<Vec<u8>>,
}

static ASSEMBLIES: std::sync::Mutex<Vec<Assembly>> = std::sync::Mutex::new(Vec::new());

fn viewport_key(viewport_state: &AetherHostState) -> usize {
    viewport_state as *const AetherHostState as usize
}

fn shell_key(bytes: &[u8]) -> (u64, usize) {
    (crate::upb_parser::hash_payload_bytes(bytes), bytes.len())
}

/// The whole layout a completed stream amounts to, when `bytes` is the shell of one: what a
/// layout apply applies in place of a shell applied again without its stream.
pub(crate) fn assembled_layout(bytes: &[u8]) -> Option<Vec<u8>> {
    let assemblies = ASSEMBLIES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if assemblies.is_empty() {
        return None;
    }
    let key = shell_key(bytes);
    assemblies.iter().find(|a| a.key == key).and_then(|a| a.whole.clone())
}

/// Run when `viewport_state` applied the shell `bytes` whose frame 0 streams `streamed`: starts
/// (or rejoins) its assembly, and forgets the viewport's part in any other.
pub(crate) fn begin_assembly(viewport_state: &AetherHostState, bytes: &[u8], streamed: &[String]) {
    use protobuf::Parse as _;
    let vp = viewport_key(viewport_state);
    let mut assemblies = ASSEMBLIES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for a in assemblies.iter_mut() {
        a.viewports.retain(|&v| v != vp);
    }
    if streamed.is_empty() {
        return;
    }
    let key = shell_key(bytes);
    if let Some(a) = assemblies.iter_mut().find(|a| a.key == key && a.whole.is_none()) {
        a.viewports.push(vp);
        return;
    }
    let (stripped, _) = crate::upb_node_tree::split_dev_marker(bytes);
    let Ok(mut envelope) = crate::LayoutResponse::parse(stripped) else { return };
    let tree = envelope.visual_tree().to_vec();
    let (screen_bytes, marker) = crate::upb_node_tree::split_dev_marker(&tree);
    let marker = if marker.is_some() { tree[screen_bytes.len()..].to_vec() } else { Vec::new() };
    let Ok(screen) = crate::UIScreen::parse(screen_bytes) else { return };
    envelope.set_visual_tree(Vec::<u8>::new());
    envelope.streamed_suspense_ids_mut().clear();
    assemblies.retain(|a| a.key != key);
    if assemblies.len() >= MAX_ASSEMBLIES {
        assemblies.remove(0);
    }
    assemblies.push(Assembly {
        key,
        envelope,
        screen,
        marker,
        pending: streamed.to_vec(),
        viewports: vec![vp],
        whole: None,
    });
}

/// Inserts `node` under the node `parent_id` of `root`'s tree at `index` (past the end appends).
fn insert_into(
    root: crate::layout_proto::UINodeMut<'_>,
    parent_id: &str,
    index: i32,
    node: &crate::ProtoUiNode,
) -> bool {
    use protobuf::{AsMut as _, AsView as _};
    let mut root = root;
    if root.id().to_str() == Ok(parent_id) {
        let mut kids: Vec<crate::ProtoUiNode> =
            root.children().iter().map(|c| c.to_owned()).collect();
        let at = usize::try_from(index).map_or(kids.len(), |i| i.min(kids.len()));
        kids.insert(at, node.clone());
        root.children_mut().clear();
        for k in kids {
            root.children_mut().push(k);
        }
        return true;
    }
    for i in 0..root.as_view().children().len() {
        if let Some(child) = root.children_mut().get_mut(i) {
            if insert_into(child, parent_id, index, node) {
                return true;
            }
        }
    }
    false
}

/// Run when a frame (`bytes`, as received) applied to `viewport_state`: adds the content it
/// delivers to the viewport's assembly, which completes with its last streamed suspense.
pub(crate) fn extend_assembly(viewport_state: &AetherHostState, bytes: &[u8], settled: &[String]) {
    use crate::layout_proto::tree_patch::OpOneof;
    use protobuf::{Parse as _, Serialize as _};
    if settled.is_empty() {
        return;
    }
    let vp = viewport_key(viewport_state);
    let mut assemblies = ASSEMBLIES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(a) = assemblies.iter_mut().find(|a| a.whole.is_none() && a.viewports.contains(&vp))
    else {
        return;
    };
    let Ok(frame) = crate::LayoutResponse::parse(bytes) else { return };
    for patch in frame.tree_patches().patches() {
        if let OpOneof::Insert(insert) = patch.op() {
            let parent = insert.parent_id().to_str().unwrap_or_default();
            insert_into(a.screen.root_mut(), parent, insert.index(), &insert.node().to_owned());
        }
    }
    a.pending.retain(|id| !settled.contains(id));
    if a.pending.is_empty() {
        let Ok(screen) = a.screen.serialize() else { return };
        let mut tree = screen.to_vec();
        tree.extend_from_slice(&a.marker);
        let mut whole = a.envelope.clone();
        whole.set_visual_tree(tree);
        a.whole = whole.serialize().ok().map(|b| b.to_vec());
    }
}
