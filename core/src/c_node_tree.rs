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

//! C ABI tree navigation over the arena-backed render tree.
//!
//! This is the hand-written counterpart to `c_node_accessors`, which is
//! generated from `layout.proto`. It exposes direct `extern "C"`
//! functions callable from Swift via `@_silgen_name` without JNI or
//! UniFFI marshalling overhead.
//!
//! Both halves share the same calling convention: `(viewport_ptr, handle)`,
//! with a generation-tagged handle that fails closed once the tree it was
//! minted from has been replaced.

use crate::upb_node_tree::{AetherPackedTextSpan, UpbNodeTree, INVALID_NODE_HANDLE};
use crate::AetherHostState;

/// Runs `f` against the viewport's current render tree, pinned alive.
///
/// Mirrors `with_node` in the generated accessors: the `Guard` is held for the
/// duration of the call without atomic `Arc` refcount churn so a concurrent
/// layout swap cannot free the arena mid-read.
#[inline]
pub(super) unsafe fn with_tree<R>(
    viewport_ptr: i64,
    f: impl FnOnce(&UpbNodeTree) -> R,
) -> Option<R> {
    if viewport_ptr == 0 {
        return None;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let tree_guard = viewport.render_tree.load();
    let tree = tree_guard.as_ref()?;
    Some(f(tree))
}

std::thread_local! {
    static LAST_SERIALIZED_NODE: std::cell::RefCell<Option<(i64, i64, u64, Vec<u8>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Takes one strong reference on the viewport behind `viewport_ptr` and
/// returns the pointer, or 0 for a null pointer.
///
/// `viewport_ptr` must be the address handed out by
/// `AetherHostState::get_raw_pointer` for an object that lives inside an
/// `Arc`, which every UniFFI-owned viewport does. Swift wraps the pointer in
/// `UpbTreeRef`, whose `deinit` calls `c_upb_viewport_release`, so a raw
/// pointer in circulation always keeps its viewport alive.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_retain(viewport_ptr: i64) -> i64 {
    if viewport_ptr == 0 {
        return 0;
    }
    std::sync::Arc::increment_strong_count(viewport_ptr as *const AetherHostState);
    viewport_ptr
}

/// Drops the strong reference taken by `c_upb_viewport_retain`. Must be
/// called exactly once per successful retain.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_release(viewport_ptr: i64) {
    if viewport_ptr == 0 {
        return;
    }
    std::sync::Arc::decrement_strong_count(viewport_ptr as *const AetherHostState);
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_root(viewport_ptr: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.root()).unwrap_or(INVALID_NODE_HANDLE)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_node_count(viewport_ptr: i64) -> i32 {
    with_tree(viewport_ptr, |t| t.node_count() as i32).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_generation(viewport_ptr: i64) -> i32 {
    with_tree(viewport_ptr, |t| t.generation() as i32).unwrap_or(0)
}

/// Revision of the published tree: 0 for a freshly loaded generation, +1 per
/// applied data update. Handles survive a revision change; they do not
/// survive a generation change.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_revision(viewport_ptr: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.revision() as i64).unwrap_or(0)
}

/// Whether data updates have left enough dead weight in the tree that the
/// host should call `c_upb_tree_compact` at its next idle point.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_needs_compaction(viewport_ptr: i64) -> u8 {
    let needed = with_tree(viewport_ptr, |t| t.needs_compaction()).unwrap_or(false);
    if needed {
        1
    } else {
        0
    }
}

/// Rebuilds the tree into one fresh arena under a **new generation**: every
/// handle becomes stale, exactly as on a layout load. Belongs at idle or at a
/// navigation boundary, never on the update path. Returns 1 if a compaction
/// was published.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_compact(viewport_ptr: i64) -> u8 {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let compacted =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| viewport.compact_tree()))
            .unwrap_or(false);
    if compacted {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_child_count(viewport_ptr: i64, handle: i64) -> i32 {
    with_tree(viewport_ptr, |t| t.child_count(handle) as i32).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_child(viewport_ptr: i64, handle: i64, index: i32) -> i64 {
    if index < 0 {
        return INVALID_NODE_HANDLE;
    }
    with_tree(viewport_ptr, |t| t.child(handle, index as u32)).unwrap_or(INVALID_NODE_HANDLE)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_parent(viewport_ptr: i64, handle: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.parent(handle)).unwrap_or(INVALID_NODE_HANDLE)
}

/// Zero-based index of `handle` within its parent's child run, or `-1`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_index_in_parent(viewport_ptr: i64, handle: i64) -> i32 {
    with_tree(viewport_ptr, |t| t.index_in_parent(handle)).unwrap_or(-1)
}

/// Nearest ancestor of `handle` carrying `RENDER_FLAG_HAS_LOGGING`, or `INVALID_NODE_HANDLE`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_logged_parent(viewport_ptr: i64, handle: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.logged_parent(handle)).unwrap_or(INVALID_NODE_HANDLE)
}

/// Zero-based index of `handle` among direct logged children of its nearest logged ancestor, or
/// `-1`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_logged_sibling_index(viewport_ptr: i64, handle: i64) -> i32 {
    with_tree(viewport_ptr, |t| t.logged_sibling_index(handle)).unwrap_or(-1)
}

/// Whether a handle still resolves against the viewport's current tree.
///
/// This is the check a retained handle fails after a layout reload, and the
/// reason a stale handle reads as defaults rather than as freed memory.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_is_valid(viewport_ptr: i64, handle: i64) -> u8 {
    let valid = with_tree(viewport_ptr, |t| t.node(handle).is_some()).unwrap_or(false);
    if valid {
        1
    } else {
        0
    }
}

/// Handle of the node's `hover_style`, or `INVALID_NODE_HANDLE`.
///
/// A style variant is a `UINode` in the same arena, so the returned handle
/// feeds every generated accessor unchanged. It is deliberately not reachable
/// through `c_upb_tree_child`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_hover_style(viewport_ptr: i64, handle: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.hover_style(handle)).unwrap_or(INVALID_NODE_HANDLE)
}

/// Handle of the node's `active_style`, or `INVALID_NODE_HANDLE`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_active_style(viewport_ptr: i64, handle: i64) -> i64 {
    with_tree(viewport_ptr, |t| t.active_style(handle)).unwrap_or(INVALID_NODE_HANDLE)
}

/// `UpbNodeTree::state_style`: the handle whose style is the node's with active mask `mask`
/// (`STYLE_STATE_*`: focus 1, focus-visible 2, hover 4, pressed 8), cumulative; the node itself
/// for a mask it styles no state of; `INVALID_NODE_HANDLE` when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_state_style(viewport_ptr: i64, handle: i64, mask: u32) -> i64 {
    with_tree(viewport_ptr, |t| t.state_style(handle, mask)).unwrap_or(INVALID_NODE_HANDLE)
}

/// `UpbNodeTree::interaction_states`: the `STYLE_STATE_*` bits the node styles, 0 when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_interaction_states(viewport_ptr: i64, handle: i64) -> u32 {
    with_tree(viewport_ptr, |t| t.interaction_states(handle)).unwrap_or(0)
}

/// `UpbNodeTree::style_ref`: writes the node's facet ids `[layout, text, paint]` with active
/// mask `mask` to `out_ids` (three `u32`s; 0 is "no facet", `u32::MAX` a facet the node's style
/// overrides replace, which no cache may key by) and returns 1, or returns 0 and writes nothing
/// when the handle is stale or `out_ids` is null.
///
/// # Safety
/// `viewport_ptr` must be null or a live `AetherHostState`, and `out_ids` null or valid for
/// three `u32` writes.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_style_ref(
    viewport_ptr: i64,
    handle: i64,
    mask: u32,
    out_ids: *mut u32,
) -> u8 {
    if out_ids.is_null() {
        return 0;
    }
    match with_tree(viewport_ptr, |t| t.style_ref(handle, mask)).flatten() {
        Some(ids) => {
            std::ptr::copy_nonoverlapping(ids.as_ptr(), out_ids, 3);
            1
        }
        None => 0,
    }
}

/// `AetherHostState::take_dirty_phases`: writes the `STYLE_PHASE_*` bits (layout 1, text 2,
/// paint 4; unknown handles 7) of each of the `len` handles at `handles` to `out_phases` and
/// forgets them. Returns the number written, 0 for a null pointer (the caller then treats every
/// handle as all-phase).
///
/// # Safety
/// `viewport_ptr` must be null or a live `AetherHostState`; `handles` and `out_phases` null or
/// valid for `len` reads / writes.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_take_dirty_phases(
    viewport_ptr: i64,
    handles: *const i64,
    len: usize,
    out_phases: *mut u8,
) -> usize {
    if viewport_ptr == 0 || handles.is_null() || out_phases.is_null() || len == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let phases = viewport.take_dirty_phases(std::slice::from_raw_parts(handles, len));
    std::ptr::copy_nonoverlapping(phases.as_ptr(), out_phases, phases.len());
    phases.len()
}

/// Precomputed 64-bit `render_flags` bitmask for `handle`, or 0 when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_render_flags(viewport_ptr: i64, handle: i64) -> u64 {
    with_tree(viewport_ptr, |t| t.render_flags(handle)).unwrap_or(0)
}

/// `UpbNodeTree::edge_kinds`: the `DimensionValue` arm (`EDGE_KIND_*`) of each padding edge
/// (bits `0..18`), margin edge (`18..36`) and size constraint (`36..54`) of `handle`, 3 bits per
/// slot. Padding and margin edges are ordered `left, top, right, bottom, start, end`; size slots
/// follow `UpbNodeTree::edge_kinds` (width, height, then min/max constraints). 0 when stale or
/// nothing is set.
///
/// The C twin of Android's `nativeTreeEdgeKinds`: one read tells the host which single accessor
/// each set edge needs, instead of probing `has_dp` / `has_token_key` / `has_percentage` per edge.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_edge_kinds(viewport_ptr: i64, handle: i64) -> u64 {
    with_tree(viewport_ptr, |t| t.edge_kinds(handle)).unwrap_or(0)
}

/// Flat-canvas mode of `handle`'s whole subtree (`UpbNodeTree::subtree_flat_mode`): 0 =
/// `FLAT_PURE`, 1 = `FLAT_HYBRID`, 2 = `FLAT_COMPOSE`. `FLAT_COMPOSE` when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_subtree_flat_mode(viewport_ptr: i64, handle: i64) -> i32 {
    with_tree(viewport_ptr, |t| i32::from(t.subtree_flat_mode(handle)))
        .unwrap_or(i32::from(crate::upb_node_tree::FLAT_COMPOSE))
}

/// `1` when `handle` takes its text color from `ancestor` (`UpbNodeTree::takes_text_color_from`),
/// so `ancestor`'s hover / pressed color reaches it; else `0`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_takes_text_color_from(
    viewport_ptr: i64,
    handle: i64,
    ancestor: i64,
) -> u8 {
    with_tree(viewport_ptr, |t| u8::from(t.takes_text_color_from(handle, ancestor))).unwrap_or(0)
}

/// The node whose text-color transition animates `handle`'s color
/// (`UpbNodeTree::text_color_transition_source`, §17.3): `handle`, an ancestor it inherits its
/// color from, or `-1` when none.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_text_color_transition_source(
    viewport_ptr: i64,
    handle: i64,
) -> i64 {
    with_tree(viewport_ptr, |t| t.text_color_transition_source(handle).unwrap_or(-1)).unwrap_or(-1)
}

/// `FLAT_REASON_*` bits of `handle`'s whole subtree (`UpbNodeTree::subtree_flat_reasons`), or 0
/// when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_subtree_flat_reasons(viewport_ptr: i64, handle: i64) -> u32 {
    with_tree(viewport_ptr, |t| t.subtree_flat_reasons(handle)).unwrap_or(0)
}

/// Precomputed low 64-bit word (`typo_lo`) of `handle`'s scalar typography layout, or 0 when stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_typo_lo(viewport_ptr: i64, handle: i64) -> u64 {
    with_tree(viewport_ptr, |t| t.text_typography(handle).0).unwrap_or(0)
}

/// Precomputed high 64-bit word (`typo_hi`) of `handle`'s scalar typography layout, or 0 when
/// stale.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_typo_hi(viewport_ptr: i64, handle: i64) -> u64 {
    with_tree(viewport_ptr, |t| t.text_typography(handle).1).unwrap_or(0)
}

/// Writes both words `(typo_lo, typo_hi)` of `handle`'s precomputed scalar typography layout into
/// `out_lo` and `out_hi` in a single C-ABI call.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_text_typography(
    viewport_ptr: i64,
    handle: i64,
    out_lo: *mut u64,
    out_hi: *mut u64,
) {
    let (lo, hi) = with_tree(viewport_ptr, |t| t.text_typography(handle)).unwrap_or((0, 0));
    if !out_lo.is_null() {
        *out_lo = lo;
    }
    if !out_hi.is_null() {
        *out_hi = hi;
    }
}

/// Resolves an authored node id to a handle without allocating an owned String.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_find_by_id(
    viewport_ptr: i64,
    id_ptr: *const u8,
    id_len: usize,
) -> i64 {
    if id_ptr.is_null() || id_len == 0 {
        return INVALID_NODE_HANDLE;
    }
    let id_bytes = std::slice::from_raw_parts(id_ptr, id_len);
    let Ok(id_str) = std::str::from_utf8(id_bytes) else {
        return INVALID_NODE_HANDLE;
    };
    with_tree(viewport_ptr, |t| t.find_by_id(id_str)).unwrap_or(INVALID_NODE_HANDLE)
}

/// Serializes the `UINode` at `(viewport_ptr, handle)` into `out_buf` (up to `buf_cap` bytes)
/// and returns the total serialized byte length. Passing `out_buf = null` or `buf_cap = 0`
/// queries the required buffer size without copying (and caches the serialized bytes for the
/// follow-up copy call so the node is only serialized once).
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_node_proto_bytes(
    viewport_ptr: i64,
    handle: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let rev = t.revision();
        let cached_len = LAST_SERIALIZED_NODE.with(|cell| {
            let mut slot = cell.borrow_mut();
            if let Some((vp, h, r, ref bytes)) = *slot {
                if vp == viewport_ptr && h == handle && r == rev {
                    let len = bytes.len();
                    if !out_buf.is_null() && buf_cap >= len {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
                        *slot = None;
                    }
                    return Some(len);
                }
            }
            None
        });
        if let Some(len) = cached_len {
            return len;
        }
        if let Some(node) = t.node(handle) {
            if let Ok(bytes) = ::protobuf::Serialize::serialize(&node) {
                let len = bytes.len();
                if !out_buf.is_null() && buf_cap >= len {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
                } else {
                    LAST_SERIALIZED_NODE.with(|cell| {
                        *cell.borrow_mut() = Some((viewport_ptr, handle, rev, bytes));
                    });
                }
                return len;
            }
        }
        0
    })
    .unwrap_or(0)
}

/// Serializes `state_bindings[i0].ast` into `out_buf` and returns its byte length.
///
/// `google.api.expr.v1alpha1.Expr` is recursive, so the generated accessors
/// cannot flatten it into scalar getters. Handing the subtree over as bytes
/// keeps the caller off the escape hatch in `c_upb_tree_node_proto_bytes`: it
/// no longer has to parse an entire `UINode` just to reach one AST, and the
/// bytes are already in the shape the CEL evaluator wants.
///
/// Passing `out_buf = null` or `buf_cap = 0` queries the required size without
/// copying. Returns 0 when the index is out of range or `ast` is unset.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_state_binding_ast_bytes(
    viewport_ptr: i64,
    handle: i64,
    i0: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let Ok(u0) = usize::try_from(i0) else {
            return 0;
        };
        let Some(node) = t.node(handle) else {
            return 0;
        };
        let Some(binding) = node.state_bindings().get(u0) else {
            return 0;
        };
        if !binding.has_ast() {
            return 0;
        }
        let Ok(bytes) = ::protobuf::Serialize::serialize(&binding.ast()) else {
            return 0;
        };
        let len = bytes.len();
        if !out_buf.is_null() && buf_cap >= len {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// Serializes `actions[i0]` into `out_buf` and returns its byte length.
///
/// The typed accessors already expose an action's `trigger` and
/// `script_payload` as scalars; the `commands` list is the recursive part
/// (`DelayedCommandParams.command`, `ParallelCommandParams.commands`) they
/// cannot flatten. Handing one `Action` over as bytes lets the renderer decode
/// just the handler it is about to dispatch instead of the whole `UINode`.
///
/// Passing `out_buf = null` or `buf_cap = 0` queries the required size without
/// copying. Returns 0 when the index is out of range.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_action_bytes(
    viewport_ptr: i64,
    handle: i64,
    i0: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let Ok(u0) = usize::try_from(i0) else {
            return 0;
        };
        let Some(node) = t.node(handle) else {
            return 0;
        };
        let Some(action) = node.actions().get(u0) else {
            return 0;
        };
        let Ok(bytes) = ::protobuf::Serialize::serialize(&action) else {
            return 0;
        };
        let len = bytes.len();
        if !out_buf.is_null() && buf_cap >= len {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// [`c_upb_tree_action_bytes`] for `actions[i1]` of one styled run: `run_ref` is a packed span's
/// `run_ref` (a `styled_runs` index, or `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i` for
/// `truncation_indicator.styled_runs[i]`). Returns 0 when out of range.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_run_action_bytes(
    viewport_ptr: i64,
    handle: i64,
    run_ref: u32,
    i1: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let Ok(u1) = usize::try_from(i1) else {
            return 0;
        };
        let Some(node) = t.node(handle) else {
            return 0;
        };
        let indicator = run_ref & crate::upb_node_tree::PACKED_TEXT_SPAN_RUN_REF_INDICATOR != 0;
        let index = (run_ref & !crate::upb_node_tree::PACKED_TEXT_SPAN_RUN_REF_INDICATOR) as usize;
        let maybe_action = if indicator {
            node.truncation_indicator().styled_runs().get(index).and_then(|r| r.actions().get(u1))
        } else if !node.styled_runs().is_empty() {
            node.styled_runs().get(index).and_then(|r| r.actions().get(u1))
        } else {
            t.node_at_slot(index).and_then(|n| n.actions().get(u1))
        };
        let Some(action) = maybe_action else {
            return 0;
        };
        let Ok(bytes) = ::protobuf::Serialize::serialize(&action) else {
            return 0;
        };
        let len = bytes.len();
        if !out_buf.is_null() && buf_cap >= len {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// Copies packed character-range styled text spans for `handle` into `out_buf` (up to `buf_cap`
/// spans) and returns the total span count. Passing `out_buf = null` or `buf_cap = 0` queries
/// the required span count without copying.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_text_spans(
    viewport_ptr: i64,
    handle: i64,
    out_buf: *mut AetherPackedTextSpan,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let spans = t.text_spans(handle);
        let len = spans.len();
        if !out_buf.is_null() && buf_cap >= len && len > 0 {
            std::ptr::copy_nonoverlapping(spans.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// Copies the packed spans of `handle`'s `truncation_indicator.styled_runs`
/// (`UpbNodeTree::indicator_text_spans`) into `out_buf` (up to `buf_cap` spans) and returns the
/// total span count. Passing `out_buf = null` or `buf_cap = 0` queries the count without copying.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_indicator_text_spans(
    viewport_ptr: i64,
    handle: i64,
    out_buf: *mut AetherPackedTextSpan,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let spans = t.indicator_text_spans(handle);
        let len = spans.len();
        if !out_buf.is_null() && buf_cap >= len && len > 0 {
            std::ptr::copy_nonoverlapping(spans.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// The `styled_runs` index of the run with `actions` under `(x_px, y_px)` (relative to the
/// text's top-left) in `handle`'s cached FastText layout, or `-1`
/// (`crate::fast_text::fast_text_hit_test`).
#[no_mangle]
pub unsafe extern "C" fn c_fast_text_hit_test(
    viewport_ptr: i64,
    handle: i64,
    x_px: f32,
    y_px: f32,
) -> i64 {
    let run = std::panic::AssertUnwindSafe(|| {
        with_tree(viewport_ptr, |t| {
            crate::fast_text::fast_text_hit_test(viewport_ptr, t, handle, x_px, y_px)
        })
        .unwrap_or(-1)
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

/// Copies the runtime-coalesced text string for `handle` into `out_buf` (up to `buf_cap` UTF-8
/// bytes) and returns the byte length, or `0` if `handle` does not have coalesced child text.
/// Passing `out_buf = null` or `buf_cap = 0` queries the required byte length without copying.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_coalesced_text(
    viewport_ptr: i64,
    handle: i64,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    with_tree(viewport_ptr, |t| {
        let Some(text) = t.coalesced_text(handle) else {
            return 0;
        };
        let bytes = text.as_bytes();
        let len = bytes.len();
        if !out_buf.is_null() && buf_cap >= len && len > 0 {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
        }
        len
    })
    .unwrap_or(0)
}

/// Returns `1` if the viewport's script module is non-empty and its top-level
/// execution reads/writes state or emits plugin calls, or `0` when state
/// derivation can be safely skipped after state mutations.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_has_state_derivation(viewport_ptr: i64) -> u8 {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    u8::from(viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed))
}

thread_local! {
    /// The full changed-handle list of the last
    /// [`c_upb_viewport_apply_changed_key`] call on this thread whose result
    /// did not fit the caller's buffer; drained by
    /// [`c_upb_viewport_take_changed_handles`].
    static LAST_CHANGED_HANDLES: std::cell::RefCell<Vec<i64>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Reconciles the rendered tree with a single state key that already changed in
/// the store, without allocating `Vec<String>` or `Vec<PropertyPatch>` across
/// UniFFI, and reports the handles of the nodes a renderer has to invalidate.
///
/// Writes up to `buf_cap` changed handles into `out_buf` and returns the total
/// count. When the total exceeds `buf_cap`, the full list is kept for this
/// thread and the caller retrieves it with
/// [`c_upb_viewport_take_changed_handles`]. Returns `-1` when the call was not
/// handled (null viewport or key, invalid UTF-8, or no state store attached),
/// so the host can fall back to the UniFFI path.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_apply_changed_key(
    viewport_ptr: i64,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut i64,
    buf_cap: usize,
) -> i64 {
    LAST_CHANGED_HANDLES.with(|stash| stash.borrow_mut().clear());
    if viewport_ptr == 0 || key_ptr.is_null() || key_len == 0 {
        return -1;
    }
    let key_bytes = std::slice::from_raw_parts(key_ptr, key_len);
    let Ok(key_str) = std::str::from_utf8(key_bytes) else {
        return -1;
    };
    let viewport = &*(viewport_ptr as *const AetherHostState);
    // A panic must not unwind across `extern "C"` (that aborts); decline so the host falls back.
    let Some(handles) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        viewport.apply_changed_key_fast(key_str)
    }))
    .ok()
    .flatten() else {
        return -1;
    };
    write_changed_handles(handles, out_buf, buf_cap)
}

/// Copies up to `buf_cap` handles of the changed-handle list stashed by the
/// last overflowing [`c_upb_viewport_apply_changed_key`] call on this thread
/// into `out_buf`, clears the stash, and returns how many were copied.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_take_changed_handles(
    out_buf: *mut i64,
    buf_cap: usize,
) -> usize {
    let handles = LAST_CHANGED_HANDLES.with(|stash| std::mem::take(&mut *stash.borrow_mut()));
    if out_buf.is_null() {
        return 0;
    }
    let n = handles.len().min(buf_cap);
    if n > 0 {
        std::ptr::copy_nonoverlapping(handles.as_ptr(), out_buf, n);
    }
    n
}

/// Sets how many items a repeater under a lazy vertical scroll mounts at first
/// ([`AetherHostState::set_repeater_window`]); 0, or a negative value, mounts
/// every item. Read when a repeater mounts, so call it before applying a
/// layout or a tree patch.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_set_repeater_window(viewport_ptr: i64, window: i64) {
    if viewport_ptr == 0 {
        return;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    viewport.set_repeater_window(usize::try_from(window).unwrap_or(0));
}

/// How many items of the repeater at `node_handle` its window leaves
/// unmounted ([`AetherHostState::repeater_pending`]); 0 for any other node or
/// a null viewport.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_repeater_pending(
    viewport_ptr: i64,
    node_handle: i64,
) -> i64 {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    i64::try_from(viewport.repeater_pending(node_handle)).unwrap_or(i64::MAX)
}

/// The shared lazy-scroll plan of `scroll_view`
/// ([`crate::lazy_scroll_host::plan_lazy_scroll_packed`] documents the
/// layout). Writes up to `buf_cap` longs into `out_buf` and returns the full
/// packed length, so a caller whose buffer was short retries with that size;
/// returns 0 for a null viewport.
///
/// # Safety
/// `viewport_ptr` must be null or a live `AetherHostState`, and `out_buf`
/// must be null or hold `buf_cap` writable `i64`s.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_tree_plan_lazy_scroll(
    viewport_ptr: i64,
    scroll_view: i64,
    is_virtualized: u8,
    host_overrides: u32,
    viewport_width_dp: f32,
    viewport_height_dp: f32,
    out_buf: *mut i64,
    buf_cap: usize,
) -> usize {
    let Some(packed) = with_tree(viewport_ptr, |t| {
        crate::lazy_scroll_host::plan_lazy_scroll_packed(
            t,
            scroll_view,
            is_virtualized != 0,
            host_overrides,
            viewport_width_dp,
            viewport_height_dp,
        )
    }) else {
        return 0;
    };
    if !out_buf.is_null() {
        let n = packed.len().min(buf_cap);
        if n > 0 {
            std::ptr::copy_nonoverlapping(packed.as_ptr(), out_buf, n);
        }
    }
    packed.len()
}

/// Widens the window of the repeater at `node_handle` by `more` items (a
/// negative `more`: every remaining item) and mounts them
/// ([`AetherHostState::materialize_repeater`]). Mounted instances keep their
/// handles.
///
/// Same buffer contract as [`c_upb_viewport_apply_changed_key`]: writes up to
/// `buf_cap` changed handles into `out_buf` and returns the total; when the
/// total exceeds `buf_cap` the full list is kept for
/// [`c_upb_viewport_take_changed_handles`]. Returns 0 when nothing was pending
/// and `-1` for a null viewport.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_materialize_repeater(
    viewport_ptr: i64,
    node_handle: i64,
    more: i64,
    out_buf: *mut i64,
    buf_cap: usize,
) -> i64 {
    LAST_CHANGED_HANDLES.with(|stash| stash.borrow_mut().clear());
    if viewport_ptr == 0 {
        return -1;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let handles =
        viewport.materialize_repeater(node_handle, usize::try_from(more).unwrap_or(usize::MAX));
    let len = handles.len();
    if !out_buf.is_null() {
        let n = len.min(buf_cap);
        if n > 0 {
            std::ptr::copy_nonoverlapping(handles.as_ptr(), out_buf, n);
        }
    }
    if len > buf_cap {
        LAST_CHANGED_HANDLES.with(|stash| *stash.borrow_mut() = handles);
    }
    len as i64
}

/// Mounts windowed-repeater rows until `target` (a UTF-8 node id) exists, plus `lookahead` more
/// rows, so a scroll-to-id can reach a row past the mounted window. Returns the changed handles
/// with the same buffer/overflow contract as `c_upb_viewport_materialize_repeater`; 0 when the
/// id is already mounted or names no repeater row, -1 for a null viewport.
///
/// # Safety
/// `viewport_ptr` must be a live `AetherHostState`, `target_ptr` must point to `target_len`
/// readable bytes, and `out_buf` must be null or hold `buf_cap` writable `i64`s.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_reveal_id(
    viewport_ptr: i64,
    target_ptr: *const u8,
    target_len: usize,
    lookahead: i64,
    out_buf: *mut i64,
    buf_cap: usize,
) -> i64 {
    LAST_CHANGED_HANDLES.with(|stash| stash.borrow_mut().clear());
    if viewport_ptr == 0 {
        return -1;
    }
    if target_ptr.is_null() || target_len == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let bytes = std::slice::from_raw_parts(target_ptr, target_len);
    let Ok(target) = std::str::from_utf8(bytes) else {
        return 0;
    };
    let handles = viewport.reveal_id(target, usize::try_from(lookahead).unwrap_or(0));
    let len = handles.len();
    if !out_buf.is_null() {
        let n = len.min(buf_cap);
        if n > 0 {
            std::ptr::copy_nonoverlapping(handles.as_ptr(), out_buf, n);
        }
    }
    if len > buf_cap {
        LAST_CHANGED_HANDLES.with(|stash| *stash.borrow_mut() = handles);
    }
    len as i64
}

thread_local! {
    static LAST_DISPLAY_LIST: std::cell::RefCell<Vec<u8>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Queries `(is_animated, target_fps)` for an `<svg>` node at `(viewport_ptr, handle)`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_svg_animation_info(
    viewport_ptr: i64,
    handle: i64,
    out_is_animated: *mut u8,
    out_target_fps: *mut i32,
) {
    let (anim, fps) = if viewport_ptr != 0 {
        let viewport = &*(viewport_ptr as *const AetherHostState);
        viewport.svg_animation_info(handle)
    } else {
        (false, 0)
    };
    if !out_is_animated.is_null() {
        *out_is_animated = u8::from(anim);
    }
    if !out_target_fps.is_null() {
        *out_target_fps = fps;
    }
}

/// Evaluates an `<svg>` node at `(viewport_ptr, handle)` into an `AE2D` display list and copies
/// up to `buf_cap` bytes into `out_buf`, returning the full display list byte length.
/// If `out_buf` is null or `buf_cap < len`, the display list is stashed for
/// [`c_upb_take_stashed_display_list`].
#[no_mangle]
pub unsafe extern "C" fn c_upb_eval_svg_display_list(
    viewport_ptr: i64,
    handle: i64,
    target_width: f32,
    target_height: f32,
    t_sec: f64,
    dt_sec: f64,
    pointer_x: f64,
    pointer_y: f64,
    pointer_down: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    // Bit 0: pointer_down; bit 1: untrusted route (`0` = trusted, preserving ABI for existing
    // callers).
    let down = (pointer_down & 1) != 0;
    let is_trusted = (pointer_down & 2) == 0;
    let bytes = viewport.eval_svg_display_list_with_trust(
        handle,
        target_width,
        target_height,
        t_sec,
        dt_sec,
        pointer_x,
        pointer_y,
        down,
        is_trusted,
    );
    let len = bytes.len();
    if !out_buf.is_null() && buf_cap >= len && len > 0 {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
    } else if len > 0 {
        LAST_DISPLAY_LIST.with(|stash| *stash.borrow_mut() = bytes);
    }
    len
}

/// Queries `(width, height, animate, target_fps)` for a `<canvas>` node at `(viewport_ptr,
/// handle)`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_canvas_2d_info(
    viewport_ptr: i64,
    handle: i64,
    out_width: *mut f32,
    out_height: *mut f32,
    out_animate: *mut u8,
    out_target_fps: *mut i32,
) {
    let (w, h, anim, fps) = if viewport_ptr != 0 {
        let viewport = &*(viewport_ptr as *const AetherHostState);
        viewport.canvas_2d_info(handle)
    } else {
        (300.0, 150.0, false, 0)
    };
    if !out_width.is_null() {
        *out_width = w;
    }
    if !out_height.is_null() {
        *out_height = h;
    }
    if !out_animate.is_null() {
        *out_animate = u8::from(anim);
    }
    if !out_target_fps.is_null() {
        *out_target_fps = fps;
    }
}

/// Evaluates a `<canvas>` node at `(viewport_ptr, handle)` into an `AE2D` display list and copies
/// up to `buf_cap` bytes into `out_buf`, returning the full display list byte length.
#[no_mangle]
pub unsafe extern "C" fn c_upb_eval_canvas_display_list(
    viewport_ptr: i64,
    handle: i64,
    width: f64,
    height: f64,
    dpr: f64,
    t_sec: f64,
    dt_sec: f64,
    pointer_x: f64,
    pointer_y: f64,
    pointer_down: u8,
    is_trusted: u8,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let bytes = viewport.eval_canvas_display_list(
        handle,
        width,
        height,
        dpr,
        t_sec,
        dt_sec,
        pointer_x,
        pointer_y,
        pointer_down != 0,
        is_trusted != 0,
    );
    let len = bytes.len();
    if !out_buf.is_null() && buf_cap >= len && len > 0 {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
    } else if len > 0 {
        LAST_DISPLAY_LIST.with(|stash| *stash.borrow_mut() = bytes);
    }
    len
}

/// Copies the stashed `AE2D` display list from the last `c_upb_eval_*_display_list` call on this
/// thread into `out_buf` (up to `buf_cap` bytes) and clears the stash.
#[no_mangle]
pub unsafe extern "C" fn c_upb_take_stashed_display_list(
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    let bytes = LAST_DISPLAY_LIST.with(|stash| std::mem::take(&mut *stash.borrow_mut()));
    if out_buf.is_null() {
        return 0;
    }
    let n = bytes.len().min(buf_cap);
    if n > 0 {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    n
}

/// Increments (`animating != 0`) or decrements (`animating == 0`) the active animating canvas
/// counter so periodic Boa GC sweeps are deferred while a 120Hz canvas loop is active.
#[no_mangle]
pub extern "C" fn c_upb_set_canvas_animating(animating: u8) {
    crate::BoaRuntime::set_canvas_animating(animating != 0);
}

/// C callback signature for platform `measureText`:
/// `(text_ptr, text_len, size_px, weight, italic, family_ptr, family_len, out_3_f32s) -> 1 on
/// success, 0 on failure`.
pub type CMeasureTextCallback =
    unsafe extern "C" fn(*const u8, usize, f32, u16, u8, *const u8, usize, *mut f32) -> u8;

/// Registers a platform-native `measureText` callback (e.g., CoreText on iOS/macOS) with the
/// Rust LRU text-metrics cache.
#[no_mangle]
pub extern "C" fn c_upb_register_measure_text_callback(cb: Option<CMeasureTextCallback>) {
    let Some(func) = cb else {
        crate::text_metrics::register_platform_measure_text(None);
        return;
    };
    crate::text_metrics::register_platform_measure_text(Some(Box::new(
        move |text: &str, family: &str, size_px: f32, weight: u16| {
            let mut out = [0.0f32; 3];
            let family_bytes = family.as_bytes();
            let ok = unsafe {
                func(
                    text.as_ptr(),
                    text.len(),
                    size_px,
                    weight,
                    0,
                    family_bytes.as_ptr(),
                    family_bytes.len(),
                    out.as_mut_ptr(),
                )
            };
            if ok != 0 {
                Some(crate::text_metrics::TextMetrics {
                    width: out[0],
                    ascent: out[1],
                    descent: out[2],
                })
            } else {
                None
            }
        },
    )));
}

/// Forwards to `aether_core_trim_memory`: 1 = light, 2 = moderate / backgrounded, 3 = critical.
/// Declared here so the Swift binding is covered by the hand-written symbol-parity check.
#[no_mangle]
pub extern "C" fn c_upb_trim_memory(level: u32) {
    crate::aether_core_trim_memory(level);
}

/// Lifetime count of `aether_core_trim_memory` calls (any level), for host diagnostics and tests.
#[no_mangle]
pub extern "C" fn c_upb_trim_events_total() -> u64 {
    crate::collect_memory_stats().trim_events_total
}

/// Copies `handles` into `out_buf` (up to `buf_cap`) and returns the total, stashing the full
/// list for [`c_upb_viewport_take_changed_handles`] when it does not fit: the buffer contract of
/// [`c_upb_viewport_apply_changed_key`].
unsafe fn write_changed_handles(handles: Vec<i64>, out_buf: *mut i64, buf_cap: usize) -> i64 {
    // Without a buffer nothing fits: the whole list goes to the stash.
    let cap = if out_buf.is_null() { 0 } else { buf_cap };
    let len = handles.len();
    let n = len.min(cap);
    if n > 0 {
        std::ptr::copy_nonoverlapping(handles.as_ptr(), out_buf, n);
    }
    if len > cap {
        LAST_CHANGED_HANDLES.with(|stash| *stash.borrow_mut() = handles);
    }
    i64::try_from(len).unwrap_or(i64::MAX)
}

/// [`c_upb_viewport_apply_changed_key`] for several keys at once, reconciled in one pass
/// ([`AetherHostState::apply_changed_keys_fast`], Android's `nativeApplyChangedKeys`): the
/// keys arrive as one UTF-8 buffer, separated by NUL bytes (empty segments are skipped). Same
/// buffer and error contract as the single-key call for any number of keys: `-1` only when the
/// call was not handled (null viewport or keys, invalid UTF-8, no key, no state store attached,
/// or a panic), so the host can fall back to the UniFFI path. A reconcile error reports no
/// handles rather than `-1`, so the host never runs the reconcile a second time.
///
/// # Safety
/// `viewport_ptr` must be null or a live `AetherHostState`, `keys_ptr` must point to `keys_len`
/// readable bytes, and `out_buf` must be null or hold `buf_cap` writable `i64`s.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_apply_changed_keys(
    viewport_ptr: i64,
    keys_ptr: *const u8,
    keys_len: usize,
    out_buf: *mut i64,
    buf_cap: usize,
) -> i64 {
    LAST_CHANGED_HANDLES.with(|stash| stash.borrow_mut().clear());
    if viewport_ptr == 0 || keys_ptr.is_null() || keys_len == 0 {
        return -1;
    }
    let bytes = std::slice::from_raw_parts(keys_ptr, keys_len);
    let Ok(joined) = std::str::from_utf8(bytes) else {
        return -1;
    };
    let keys: Vec<String> =
        joined.split('\0').filter(|key| !key.is_empty()).map(str::to_owned).collect();
    if keys.is_empty() {
        return -1;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    // A panic must not unwind across `extern "C"` (that aborts); decline so the host falls back.
    let Some(handles) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        viewport.apply_changed_keys_fast(keys)
    }))
    .ok()
    .flatten() else {
        return -1;
    };
    write_changed_handles(handles, out_buf, buf_cap)
}

/// Applies serialized `TreePatches` (or a `LayoutResponse` envelope carrying `tree_patches`) to
/// `viewport_ptr` (`AetherHostState::apply_tree_patches`) and writes the changed node handles to
/// `out_buf` (see `write_changed_handles`). Returns `-1` on error or invalid arguments.
///
/// # Safety
/// `viewport_ptr` must be null or a live `AetherHostState`, `patches_ptr` must point to
/// `patches_len` readable bytes, and `out_buf` must be null or hold `buf_cap` writable `i64`s.
#[no_mangle]
pub unsafe extern "C" fn c_upb_viewport_apply_tree_patches(
    viewport_ptr: i64,
    patches_ptr: *const u8,
    patches_len: usize,
    out_buf: *mut i64,
    buf_cap: usize,
) -> i64 {
    LAST_CHANGED_HANDLES.with(|stash| stash.borrow_mut().clear());
    if viewport_ptr == 0 || patches_ptr.is_null() || patches_len == 0 {
        return -1;
    }
    let bytes = std::slice::from_raw_parts(patches_ptr, patches_len);
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let Some(handles) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::upb_parser::apply_tree_patches(bytes, viewport).map(|d| d.changed_handles).ok()
    }))
    .ok()
    .flatten() else {
        return -1;
    };
    write_changed_handles(handles, out_buf, buf_cap)
}

/// Turns the template archetype cache on (`enabled != 0`, the default) or off
/// ([`crate::upb_parser::set_template_archetypes_enabled`]); Android's
/// `nativeSetTemplateArchetypesEnabled`. Read when a layout is parsed, so it applies to the next
/// one. Like Android it only flips the switch: the cached archetypes stay, so an off/on A/B does
/// not start the "on" arm cold. Use [`c_upb_clear_template_archetype_cache`] to drop them.
#[no_mangle]
pub extern "C" fn c_upb_set_template_archetypes_enabled(enabled: u8) {
    crate::upb_parser::set_template_archetypes_enabled(enabled != 0);
}

/// `1` while the template archetype cache is on, else `0`.
#[no_mangle]
pub extern "C" fn c_upb_template_archetypes_enabled() -> u8 {
    u8::from(crate::upb_parser::template_archetypes_enabled())
}

/// Drops every cached template archetype ([`crate::upb_parser::clear_template_archetype_cache`]);
/// Android's `nativeClearTemplateArchetypeCache`.
#[no_mangle]
pub extern "C" fn c_upb_clear_template_archetype_cache() {
    crate::upb_parser::clear_template_archetype_cache();
}

/// The structural fingerprint and node count of each of `count` item subtrees
/// ([`UpbNodeTree::item_topology`]; Android's `nativeTreeItemTopologies`), for a lazy list's
/// prefetch weight. Writes `out_hashes[i]` / `out_counts[i]` (either may be null) and returns
/// `count`, or 0 for a null viewport or handle list.
///
/// # Safety
/// `handles` must point to `count` readable `i64`s, and each non-null output to `count`
/// writable elements.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_item_topologies(
    viewport_ptr: i64,
    handles: *const i64,
    count: usize,
    out_hashes: *mut u64,
    out_counts: *mut u32,
) -> usize {
    if handles.is_null() || count == 0 {
        return 0;
    }
    let handles = std::slice::from_raw_parts(handles, count);
    with_tree(viewport_ptr, |t| {
        for (i, &handle) in handles.iter().enumerate() {
            let (hash, nodes) = t.item_topology(handle);
            if !out_hashes.is_null() {
                *out_hashes.add(i) = hash;
            }
            if !out_counts.is_null() {
                *out_counts.add(i) = nodes;
            }
        }
        count
    })
    .unwrap_or(0)
}

/// Stamp of the copy-on-write overlay currently backing `handle`
/// ([`UpbNodeTree::node_edit_stamp`]): changes whenever an update re-merges the node in place
/// (same handle, new content), `0` while it is unpatched or for an invalid handle. A host memo
/// keyed by handle adds it to its key to stay correct across in-place edits.
#[no_mangle]
pub unsafe extern "C" fn c_upb_tree_node_edit_stamp(viewport_ptr: i64, handle: i64) -> u64 {
    with_tree(viewport_ptr, |t| t.node_edit_stamp(handle)).unwrap_or(0)
}

/// `1` while the process-wide color scheme is dark
/// ([`crate::token_resolver::color_scheme_is_dark`]), else `0`.
#[no_mangle]
pub extern "C" fn c_upb_color_scheme_is_dark() -> u8 {
    u8::from(crate::token_resolver::color_scheme_is_dark())
}

/// `1` while process-wide high contrast is on ([`crate::token_resolver::high_contrast_is_on`],
/// `AetherHostState::apply_contrast`), else `0`.
#[no_mangle]
pub extern "C" fn c_upb_high_contrast_is_on() -> u8 {
    u8::from(crate::token_resolver::high_contrast_is_on())
}

#[path = "c_fast_text_and_scene.rs"]
mod c_fast_text_and_scene;
#[cfg(test)]
#[path = "c_node_tree_tests.rs"]
mod tests;

pub use c_fast_text_and_scene::*;
