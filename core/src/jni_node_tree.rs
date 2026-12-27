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

//! Tree navigation over the arena-backed render tree.
//!
//! This is the hand-written counterpart to `jni_node_accessors`, which is
//! generated from `layout.proto`. The split is deliberate: field reads are
//! mechanical and follow the proto, while navigation is an API of
//! [`UpbNodeTree`] itself and has no proto field to be generated from.
//!
//! Both halves share the same calling convention: `(viewportHandle,
//! nodeHandle)`. *Both* longs are generation-tagged handles into side tables:
//! the node handle fails closed once the tree it was minted from has been
//! replaced, and the viewport handle fails closed once the viewport has been
//! closed.
//!
//! The viewport used to arrive as a raw address that was dereferenced before
//! the node generation was ever consulted, so the careful fail-closed
//! behaviour of the node handle was defeated by the pointer it was checked
//! against. `UpbNode.resolveVp()` falls back to a process-global "last active
//! viewport" value, and nothing cleared it on close, so an ordinary
//! recomposition after close was a use-after-free.

#![allow(non_snake_case)]

use crate::upb_node_tree::{
    AetherPackedTextSpan, UpbNodeTree, INVALID_NODE_HANDLE, PACKED_TEXT_SPAN_WORDS,
};
use jni::sys::{jboolean, jbyteArray, jint, jlong};
use jni::JNIEnv;

/// Runs `f` against the viewport's current render tree, pinned alive.
///
/// Mirrors `with_node` in the generated accessors. `with_viewport` resolves the
/// handle against the viewport table -- checking the generation tag, so a
/// handle from a closed viewport resolves to `None` rather than to whatever now
/// occupies that address -- and holds the `Arc` for the duration of the call so
/// a concurrent layout swap cannot free the arena mid-read.
#[inline]
pub(super) fn with_tree<R>(viewport_handle: jlong, f: impl FnOnce(&UpbNodeTree) -> R) -> Option<R> {
    crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
        let tree_guard = viewport.render_tree.load();
        tree_guard.as_ref().map(|tree| f(tree))
    })
    .flatten()
}

/// Emits a navigation native under both JNI calling conventions.
///
/// `@CriticalNative` is an ART-only optimisation: ART drops the leading
/// `JNIEnv*` and `jclass` and passes the remaining primitives in registers.
/// Every other JVM -- including the host HotSpot that Robolectric runs on --
/// ignores the annotation and calls with the standard convention, which would
/// land `JNIEnv*` in the `viewport_handle` slot and shift every argument by
/// two.
///
/// Selecting the signature on `target_os` keeps the fast path on device while
/// staying callable from host tests. Mirrors `critical_fn!` in `jni_bridge.rs`
/// and `critical_accessor!` in the generated accessors, including routing the
/// result through `jni_bridge::CriticalReturn` so a `jint` reaches ART
/// zero-extended to the full register.
macro_rules! critical_nav {
    ($(#[$meta:meta])* fn $name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty $body:block) => {
        $(#[$meta])*
        #[no_mangle]
        #[cfg(target_os = "android")]
        pub unsafe extern "system" fn $name(
            $($arg : $ty),*
        ) -> <$ret as crate::jni_bridge::CriticalReturn>::Abi {
            #[inline(always)]
            #[allow(unused_unsafe)]
            unsafe fn body( $($arg : $ty),* ) -> $ret $body
            crate::jni_bridge::CriticalReturn::into_abi(body( $($arg),* ))
        }

        $(#[$meta])*
        #[no_mangle]
        #[cfg(not(target_os = "android"))]
        pub unsafe extern "system" fn $name(
            _env: jni::JNIEnv,
            _class: jni::objects::JClass,
            $($arg : $ty),*
        ) -> $ret $body
    };
}

critical_nav!(
    fn upb_tree_root(viewport_handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.root()).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    fn upb_tree_node_count(viewport_handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.node_count() as jint).unwrap_or(0)
    }
);

critical_nav!(
    fn upb_tree_generation(viewport_handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.generation() as jint).unwrap_or(0)
    }
);

critical_nav!(
    fn upb_tree_child_count(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.child_count(handle) as jint).unwrap_or(0)
    }
);

critical_nav!(
    fn upb_tree_child(viewport_handle: jlong, handle: jlong, index: jint) -> jlong {
        if index < 0 {
            return INVALID_NODE_HANDLE;
        }
        with_tree(viewport_handle, |t| t.child(handle, index as u32)).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    fn upb_tree_parent(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.parent(handle)).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    /// Zero-based index of `handle` within its parent's child run, or `-1`.
    fn upb_tree_index_in_parent(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.index_in_parent(handle) as jint).unwrap_or(-1)
    }
);

critical_nav!(
    /// Nearest ancestor of `handle` carrying `RENDER_FLAG_HAS_LOGGING`, or `INVALID_NODE_HANDLE`.
    fn upb_tree_logged_parent(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.logged_parent(handle)).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    /// Zero-based index of `handle` among direct logged children of its nearest logged ancestor, or
    /// `-1`.
    fn upb_tree_logged_sibling_index(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.logged_sibling_index(handle) as jint).unwrap_or(-1)
    }
);

critical_nav!(
    /// Whether a handle still resolves against the viewport's current tree.
    ///
    /// This is the check a retained handle fails after a layout reload, and the
    /// reason a stale handle reads as defaults rather than as freed memory.
    fn upb_tree_is_valid(viewport_handle: jlong, handle: jlong) -> jboolean {
        let valid = with_tree(viewport_handle, |t| t.node(handle).is_some()).unwrap_or(false);
        if valid {
            1
        } else {
            0
        }
    }
);

critical_nav!(
    /// Handle of the node's `hover_style`, or `INVALID_NODE_HANDLE`.
    ///
    /// A style variant is a `UINode` in the same arena, so the returned handle
    /// feeds every generated accessor unchanged. It is deliberately not
    /// reachable through `child()`.
    fn upb_tree_hover_style(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.hover_style(handle)).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    /// Handle of the node's `active_style`, or `INVALID_NODE_HANDLE`.
    fn upb_tree_active_style(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.active_style(handle)).unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    /// `UpbNodeTree::state_style`: the handle whose style is the node's with active mask `mask`
    /// (`STYLE_STATE_*` bits: focus 1, focus-visible 2, hover 4, pressed 8), cumulative; the
    /// node itself for a mask it styles no state of; `INVALID_NODE_HANDLE` when stale.
    fn upb_tree_state_style(viewport_handle: jlong, handle: jlong, mask: jint) -> jlong {
        with_tree(viewport_handle, |t| t.state_style(handle, mask as u32))
            .unwrap_or(INVALID_NODE_HANDLE)
    }
);

critical_nav!(
    /// `UpbNodeTree::interaction_states`: the `STYLE_STATE_*` bits the node styles (0 when
    /// stale), i.e. the interaction states a host has to track for it.
    fn upb_tree_interaction_states(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.interaction_states(handle) as jint).unwrap_or(0)
    }
);

critical_nav!(
    /// One facet id of `UpbNodeTree::style_ref`: `facet` 0 = layout, 1 = text, 2 = paint, with
    /// active mask `mask`. 0 is "no facet"; -1 when the node's own `layout_style` replaces that
    /// facet (a style override or a resolved direction touching it: no facet id names it),
    /// `facet` is out of range, or the handle is stale.
    fn upb_tree_style_ref(viewport_handle: jlong, handle: jlong, mask: jint, facet: jint) -> jint {
        if !(0..3).contains(&facet) {
            return -1;
        }
        with_tree(viewport_handle, |t| t.style_ref(handle, mask as u32))
            .flatten()
            .map_or(-1, |ids| ids[facet as usize] as jint)
    }
);

critical_nav!(
    /// Precomputed 64-bit `RENDER_FLAG_*` / `STYLE_MASK_*` bitmask for `handle`,
    /// read in a single `@CriticalNative` call from `NodeSlot.render_flags`
    /// without traversing UPB submessages on the UI thread.
    fn upb_tree_render_flags(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.render_flags(handle) as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// `UpbNodeTree::subtree_flat_mode`: `FLAT_PURE` (0), `FLAT_HYBRID` (1), or `FLAT_COMPOSE`
    /// (2) for `handle`'s whole subtree; `FLAT_COMPOSE` when the handle or viewport is stale.
    fn upb_tree_subtree_flat_mode(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| jint::from(t.subtree_flat_mode(handle)))
            .unwrap_or(jint::from(crate::upb_node_tree::FLAT_COMPOSE))
    }
);

critical_nav!(
    /// `UpbNodeTree::subtree_flat_reasons`: the `FLAT_REASON_*` bits of `handle`'s whole
    /// subtree, bit-cast to `jint` (`FLAT_REASON_DOWNGRADED` is the sign bit); 0 when stale.
    fn upb_tree_subtree_flat_reasons(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| t.subtree_flat_reasons(handle) as jint).unwrap_or(0)
    }
);

critical_nav!(
    /// `UpbNodeTree::text_color_transition_source`: the node whose text-color transition animates
    /// `handle`'s color (`handle` or an ancestor it inherits its color from), or -1 when none.
    fn upb_tree_text_color_transition_source(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.text_color_transition_source(handle).unwrap_or(-1))
            .unwrap_or(-1)
    }
);

critical_nav!(
    /// `UpbNodeTree::takes_text_color_from`: 1 when `handle` takes its text color from
    /// `ancestor` (so `ancestor`'s hover / pressed color reaches it), else 0.
    fn upb_tree_takes_text_color_from(
        viewport_handle: jlong,
        handle: jlong,
        ancestor: jlong,
    ) -> jint {
        with_tree(viewport_handle, |t| jint::from(t.takes_text_color_from(handle, ancestor)))
            .unwrap_or(0)
    }
);

critical_nav!(
    /// Precomputed low 64-bit word (`typo_lo`) of `handle`'s scalar typography layout.
    fn upb_tree_typo_lo(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.text_typography(handle).0 as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// Precomputed high 64-bit word (`typo_hi`) of `handle`'s scalar typography layout.
    fn upb_tree_typo_hi(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.text_typography(handle).1 as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// `UpbNodeTree::edge_kinds`: the `DimensionValue` arm of every padding and
    /// margin edge of `handle`, so the host calls one field accessor per set edge.
    fn upb_tree_edge_kinds(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.edge_kinds(handle) as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// Diagnostic: whether `handle` is a Stack kept unflattened only by its own padding, margin,
    /// or flex (`UpbNodeTree::flatten_blocked_by_child_box_model`).
    fn upb_tree_flatten_box_model_blocked(viewport_handle: jlong, handle: jlong) -> jboolean {
        let blocked = with_tree(viewport_handle, |t| t.flatten_blocked_by_child_box_model(handle))
            .unwrap_or(false);
        if blocked {
            1
        } else {
            0
        }
    }
);

critical_nav!(
    /// Stamp of `handle`'s coalesced paragraph text (`0` when none); changes on every rebuild.
    fn upb_tree_coalesced_text_rev(viewport_handle: jlong, handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.coalesced_text_rev(handle) as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// Bitmask of present submessages on `node` and `node.layout_style()`, read
    /// in a single `@CriticalNative` call so Kotlin style helpers can
    /// short-circuit absent submessages without issuing 8-20 individual field
    /// JNI calls per node.
    fn upb_tree_style_presence_mask(viewport_handle: jlong, handle: jlong) -> jint {
        with_tree(viewport_handle, |t| {
            let flags = t.render_flags(handle);
            if flags == 0 {
                return 0;
            }
            use crate::upb_node_tree::*;
            let mut mask: jint = 0;
            if (flags & RENDER_FLAG_HAS_LAYOUT_STYLE) != 0 {
                mask |= 1 << 0;
            }
            if (flags & STYLE_MASK_PADDING) != 0 {
                mask |= 1 << 1;
            }
            if (flags & STYLE_MASK_MARGIN) != 0 {
                mask |= 1 << 2;
            }
            if (flags & STYLE_MASK_BORDER) != 0 {
                mask |= 1 << 3;
            }
            if (flags & STYLE_MASK_RADIUS) != 0 {
                mask |= 1 << 4;
            }
            if (flags & STYLE_MASK_OUTLINE) != 0 {
                mask |= 1 << 5;
            }
            if (flags & STYLE_MASK_TEXT_STYLE) != 0 {
                mask |= 1 << 6;
            }
            if (flags & STYLE_MASK_INSET) != 0 {
                mask |= 1 << 7;
            }
            if (flags & STYLE_MASK_TRANSFORM) != 0 {
                mask |= 1 << 8;
            }
            if (flags & STYLE_MASK_BORDER_SIDES) != 0 {
                mask |= 1 << 9;
            }
            if (flags & STYLE_MASK_BACKGROUND_GRADIENT) != 0 {
                mask |= 1 << 10;
            }
            if (flags & RENDER_FLAG_HAS_ANIMATION) != 0 {
                mask |= 1 << 11;
            }
            mask
        })
        .unwrap_or(0)
    }
);

/// Resolves an authored node id to a handle.
///
/// Takes a string, so it cannot be a critical native.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_find_by_id(
    mut env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    id: jni::objects::JString<'_>,
) -> jlong {
    let id_str = crate::jni_bridge::jstring_to_rust_string(&mut env, id);
    if id_str.is_empty() {
        return INVALID_NODE_HANDLE;
    }
    with_tree(viewport_handle, |t| t.find_by_id(&id_str)).unwrap_or(INVALID_NODE_HANDLE)
}

/// Serializes one arena node -- without its children -- to `UINode` proto
/// bytes.
///
/// Children are deliberately excluded: under copy-on-write the slot table, not
/// the proto's `children` field, is the tree, so the field can be stale for an
/// edited run; and every consumer of these bytes reads sub-messages of the
/// node itself (`actions`, `state_bindings`, `svg_element`, `animation`,
/// `validation_rules`), never the subtree. Serializing a container's whole
/// subtree for that was the single largest per-node allocation on the render
/// path.
///
/// Not a critical native: it allocates a serialization buffer and a `byte[]`.
/// Returns null for an unresolvable viewport or node handle.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_node_proto_bytes(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        t.node(handle).and_then(|node| {
            ::protobuf::Serialize::serialize(&crate::upb_node_tree::copy_node_shallow(node)).ok()
        })
    })
    .flatten();

    match maybe_bytes {
        Some(bytes) => match env.byte_array_from_slice(&bytes) {
            Ok(arr) => arr.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

critical_nav!(
    /// Revision of the published tree: 0 for a freshly loaded generation, +1
    /// per applied edit batch. Lets a host tell two trees of the same
    /// generation apart without comparing pointers.
    fn upb_tree_revision(viewport_handle: jlong) -> jlong {
        with_tree(viewport_handle, |t| t.revision() as jlong).unwrap_or(0)
    }
);

critical_nav!(
    /// Whether edits have left enough dead weight in the published tree that
    /// the host should schedule `nativeTreeCompact` at its next idle point.
    fn upb_tree_needs_compaction(viewport_handle: jlong) -> jboolean {
        let needed = with_tree(viewport_handle, |t| t.needs_compaction()).unwrap_or(false);
        if needed {
            1
        } else {
            0
        }
    }
);

/// Rebuilds the published tree into one fresh arena under a **new
/// generation**. Every handle the host holds becomes stale, exactly as on a
/// layout load, so this belongs at idle or at a navigation boundary, never on
/// the update path. Returns whether a compaction was published.
///
/// Not a critical native: it allocates the new arena and may take the edit
/// lock.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_compact(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
) -> jboolean {
    let compacted =
        crate::jni_bridge::with_viewport(viewport_handle, |viewport| viewport.compact_tree())
            .unwrap_or(false);
    if compacted {
        1
    } else {
        0
    }
}

/// Returns the packed character-range styled text spans (`8 * span_count` 32-bit ints) for
/// `handle`, or `null` if the node has no spans.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_text_spans(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jni::sys::jintArray {
    let maybe_ints = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        packed_spans_to_ints(t.text_spans(handle))
    })
    .flatten();
    ints_to_jintarray(&env, maybe_ints)
}

/// Returns the packed spans of `handle`'s `truncation_indicator.styled_runs`
/// (`UpbNodeTree::indicator_text_spans`, `8 * span_count` 32-bit ints), or `null` when it has
/// none.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_indicator_text_spans(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jni::sys::jintArray {
    let maybe_ints = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        packed_spans_to_ints(&t.indicator_text_spans(handle))
    })
    .flatten();
    ints_to_jintarray(&env, maybe_ints)
}

/// Flattens `spans` into `PACKED_TEXT_SPAN_WORDS` ints each, or `None` when empty.
fn packed_spans_to_ints(spans: &[AetherPackedTextSpan]) -> Option<Vec<jint>> {
    if spans.is_empty() {
        return None;
    }
    let mut ints = Vec::with_capacity(spans.len() * PACKED_TEXT_SPAN_WORDS);
    for span in spans {
        ints.push(span.start_utf16);
        ints.push(span.end_utf16);
        ints.push(span.fg_argb as jint);
        ints.push(span.bg_argb as jint);
        ints.push(span.font_size_bits as jint);
        ints.push(span.font_weight);
        ints.push(span.style_flags as jint);
        ints.push(span.run_ref as jint);
    }
    Some(ints)
}

/// `ints` as a new Java `int[]`, or `null` for `None` (or when the array cannot be made).
fn ints_to_jintarray(env: &JNIEnv<'_>, ints: Option<Vec<jint>>) -> jni::sys::jintArray {
    let Some(ints) = ints else {
        return std::ptr::null_mut();
    };
    let Ok(len) = i32::try_from(ints.len()) else {
        return std::ptr::null_mut();
    };
    let Ok(arr) = env.new_int_array(len) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&arr, 0, &ints).is_err() {
        return std::ptr::null_mut();
    }
    arr.into_raw()
}

/// Returns the runtime-coalesced text string for `handle` when its inline `NODE_TYPE_TEXT`
/// children were concatenated at runtime, or `null` when the node uses `node.text_value()`
/// directly.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_coalesced_text(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jni::sys::jstring {
    let maybe_str = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        t.coalesced_text(handle).map(|s| s.to_string())
    })
    .flatten();

    match maybe_str {
        Some(s) => match env.new_string(&s) {
            Ok(jstr) => jstr.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// Set in an `upb_tree_item_topologies` count when the item is
/// [`UpbNodeTree::item_guaranteed_nonempty`]; counts are capped far below it.
pub const TOPOLOGY_NONEMPTY_BIT: jni::sys::jint = 1 << 30;

/// Fills `out_phases[i]` with the `STYLE_PHASE_*` bits (layout 1, text 2, paint 4) of
/// `handles[i]` (`AetherHostState::take_dirty_phases`: handles a data update just reported
/// changed; unknown ones read as 7) and forgets them. Returns the number written, 0 on failure
/// (the caller then treats every handle as all-phase). Plain native: it takes arrays.
#[no_mangle]
pub unsafe extern "system" fn upb_viewport_take_dirty_phases<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    handles: jni::objects::JLongArray<'local>,
    out_phases: jni::objects::JByteArray<'local>,
) -> jint {
    let Some(n) =
        crate::jni_bridge::jarray_len_nonneg(&mut env, &handles, "get_array_length(handles)")
    else {
        return 0;
    };
    let Some(out_len) =
        crate::jni_bridge::jarray_len_nonneg(&mut env, &out_phases, "get_array_length(out_phases)")
    else {
        return 0;
    };
    if out_len < n || n == 0 {
        return 0;
    }
    let mut input = vec![0i64; n as usize];
    if let Err(e) = env.get_long_array_region(&handles, 0, &mut input) {
        crate::jni_bridge::report_jni_failure(&mut env, "get_long_array_region(handles)", &e);
        return 0;
    }
    let Some(phases) =
        crate::jni_bridge::with_viewport(viewport_handle, |v| v.take_dirty_phases(&input))
    else {
        return 0;
    };
    let bytes: Vec<i8> = phases.into_iter().map(|p| p as i8).collect();
    if let Err(e) = env.set_byte_array_region(&out_phases, 0, &bytes) {
        crate::jni_bridge::report_jni_failure(&mut env, "set_byte_array_region(out_phases)", &e);
        return 0;
    }
    n
}

/// Fills `out_hashes[i]` / `out_counts[i]` with [`UpbNodeTree::item_topology`]
/// of `handles[i]`, for every item of a lazy list in one call, and returns the
/// number of entries written (0 on failure). The arrays belong to the caller.
/// Plain native: it walks whole item subtrees.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_item_topologies<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    handles: jni::objects::JLongArray<'local>,
    out_hashes: jni::objects::JLongArray<'local>,
    out_counts: jni::objects::JIntArray<'local>,
) -> jni::sys::jint {
    let Some(n) =
        crate::jni_bridge::jarray_len_nonneg(&mut env, &handles, "get_array_length(handles)")
    else {
        return 0;
    };
    let Some(hashes_len) =
        crate::jni_bridge::jarray_len_nonneg(&mut env, &out_hashes, "get_array_length(out_hashes)")
    else {
        return 0;
    };
    let Some(counts_len) =
        crate::jni_bridge::jarray_len_nonneg(&mut env, &out_counts, "get_array_length(out_counts)")
    else {
        return 0;
    };
    if hashes_len < n || counts_len < n || n == 0 {
        return 0;
    }
    let mut input = vec![0i64; n as usize];
    if let Err(e) = env.get_long_array_region(&handles, 0, &mut input) {
        crate::jni_bridge::report_jni_failure(&mut env, "get_long_array_region(handles)", &e);
        return 0;
    }
    let Some((hashes, counts)) = with_tree(viewport_handle, |t| {
        let mut hashes = Vec::with_capacity(input.len());
        let mut counts = Vec::with_capacity(input.len());
        for &h in &input {
            let (hash, count) = t.item_topology(h);
            let nonempty = if t.item_guaranteed_nonempty(h) { TOPOLOGY_NONEMPTY_BIT } else { 0 };
            hashes.push(hash as i64);
            counts.push(count as jni::sys::jint | nonempty);
        }
        (hashes, counts)
    }) else {
        return 0;
    };
    if let Err(e) = env.set_long_array_region(&out_hashes, 0, &hashes) {
        crate::jni_bridge::report_jni_failure(&mut env, "set_long_array_region(out_hashes)", &e);
        return 0;
    }
    if let Err(e) = env.set_int_array_region(&out_counts, 0, &counts) {
        crate::jni_bridge::report_jni_failure(&mut env, "set_int_array_region(out_counts)", &e);
        return 0;
    }
    n
}

/// The shared lazy-scroll plan of `scroll_view` in one call
/// ([`crate::lazy_scroll_host::plan_lazy_scroll_packed`] documents the
/// layout), or null for a closed viewport or on JNI failure. Plain native: it
/// walks the ScrollView's item list and allocates the result.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_tree_plan_lazy_scroll(
    mut env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    scroll_view: jlong,
    is_virtualized: jboolean,
    host_overrides: jint,
    viewport_width_dp: jni::sys::jfloat,
    viewport_height_dp: jni::sys::jfloat,
) -> jni::sys::jlongArray {
    let Some(packed) = with_tree(viewport_handle, |t| {
        crate::lazy_scroll_host::plan_lazy_scroll_packed(
            t,
            scroll_view,
            is_virtualized != 0,
            host_overrides as u32,
            viewport_width_dp,
            viewport_height_dp,
        )
    }) else {
        return std::ptr::null_mut();
    };
    crate::jni_bridge::handles_to_jlongarray(&mut env, &packed)
}

/// Encodes a slice of bytes into a `jbyteArray`, or null if empty or on JNI failure.
fn option_bytes_to_jbytearray(env: &JNIEnv<'_>, maybe_bytes: Option<Vec<u8>>) -> jbyteArray {
    match maybe_bytes {
        Some(bytes) if !bytes.is_empty() => match env.byte_array_from_slice(&bytes) {
            Ok(arr) => arr.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        _ => std::ptr::null_mut(),
    }
}

pub(crate) use crate::cursor_codec;

#[no_mangle]
pub unsafe extern "system" fn upb_tree_node_actions_buffer(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        let node = t.node(handle)?;
        let actions = node.actions();
        if actions.is_empty() {
            return None;
        }
        let mut buf = Vec::with_capacity(actions.len() * 64);
        cursor_codec::write_i32(&mut buf, actions.len() as i32);
        for action in actions.iter() {
            cursor_codec::write_action(&mut buf, action);
        }
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

/// The `actions` of one styled run of `handle`, in the `nativeNodeActionsBuffer` format, or null.
/// `run_ref` is a packed span's `run_ref`: a `styled_runs` index, or
/// `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i` for `truncation_indicator.styled_runs[i]`.
#[no_mangle]
pub unsafe extern "system" fn upb_tree_run_actions_buffer(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
    run_ref: jint,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        let node = t.node(handle)?;
        let run_ref = run_ref as u32;
        let indicator = run_ref & crate::upb_node_tree::PACKED_TEXT_SPAN_RUN_REF_INDICATOR != 0;
        let index = (run_ref & !crate::upb_node_tree::PACKED_TEXT_SPAN_RUN_REF_INDICATOR) as usize;
        let actions = if indicator {
            node.truncation_indicator().styled_runs().get(index)?.actions()
        } else if !node.styled_runs().is_empty() {
            node.styled_runs().get(index)?.actions()
        } else {
            t.node_at_slot(index)?.actions()
        };
        if actions.is_empty() {
            return None;
        }
        let mut buf = Vec::with_capacity(actions.len() * 64);
        cursor_codec::write_i32(&mut buf, actions.len() as i32);
        for action in actions.iter() {
            cursor_codec::write_action(&mut buf, action);
        }
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_tree_node_state_bindings_buffer(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        let node = t.node(handle)?;
        let bindings = node.state_bindings();
        if bindings.is_empty() {
            return None;
        }
        let mut buf = Vec::with_capacity(bindings.len() * 48);
        cursor_codec::write_i32(&mut buf, bindings.len() as i32);
        for b in bindings.iter() {
            cursor_codec::write_str(&mut buf, aether_style_kv::effective_binding_key(b).as_bytes());
            cursor_codec::write_nullable_expr(&mut buf, b.has_ast(), b.ast());
        }
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_tree_node_validation_rules_buffer(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        let node = t.node(handle)?;
        let rules = node.validation_rules();
        if rules.is_empty() {
            return None;
        }
        let mut buf = Vec::with_capacity(rules.len() * 32);
        cursor_codec::write_i32(&mut buf, rules.len() as i32);
        for r in rules.iter() {
            cursor_codec::write_nullable_expr(&mut buf, r.has_cel_condition(), r.cel_condition());
        }
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_tree_node_svg_element_buffer(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = with_tree(viewport_handle, |t| {
        if handle == INVALID_NODE_HANDLE {
            return None;
        }
        let node = t.node(handle)?;
        if !node.has_svg_element() {
            return None;
        }
        let mut buf = Vec::with_capacity(128);
        cursor_codec::write_svg_element(&mut buf, node.svg_element());
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_svg_animation_info(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jlong {
    let (anim, fps) = crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
        viewport.svg_animation_info(handle)
    })
    .unwrap_or((false, 0));
    let lo = i64::from(anim);
    let hi = (fps.max(0) as i64) << 32;
    hi | lo
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_eval_svg_display_list(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
    target_width: jni::sys::jfloat,
    target_height: jni::sys::jfloat,
    t_sec: jni::sys::jdouble,
    dt_sec: jni::sys::jdouble,
    pointer_x: jni::sys::jdouble,
    pointer_y: jni::sys::jdouble,
    pointer_down: jboolean,
    is_trusted: jboolean,
) -> jbyteArray {
    let maybe_bytes = crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
        let bytes = viewport.eval_svg_display_list_with_trust(
            handle,
            target_width,
            target_height,
            t_sec,
            dt_sec,
            pointer_x,
            pointer_y,
            pointer_down != 0,
            is_trusted != 0,
        );
        if bytes.is_empty() {
            None
        } else {
            Some(bytes)
        }
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_canvas_2d_info(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
) -> jbyteArray {
    let maybe_bytes = crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
        let (w, h, anim, fps) = viewport.canvas_2d_info(handle);
        let mut buf = Vec::with_capacity(16);
        buf.extend_from_slice(&w.to_le_bytes());
        buf.extend_from_slice(&h.to_le_bytes());
        buf.extend_from_slice(&(i32::from(anim)).to_le_bytes());
        buf.extend_from_slice(&fps.to_le_bytes());
        Some(buf)
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_eval_canvas_display_list(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_handle: jlong,
    handle: jlong,
    width: jni::sys::jdouble,
    height: jni::sys::jdouble,
    dpr: jni::sys::jdouble,
    t_sec: jni::sys::jdouble,
    dt_sec: jni::sys::jdouble,
    pointer_x: jni::sys::jdouble,
    pointer_y: jni::sys::jdouble,
    pointer_down: jboolean,
    is_trusted: jboolean,
) -> jbyteArray {
    let maybe_bytes = crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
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
        if bytes.is_empty() {
            None
        } else {
            Some(bytes)
        }
    })
    .flatten();
    option_bytes_to_jbytearray(&env, maybe_bytes)
}

#[no_mangle]
pub unsafe extern "system" fn upb_set_canvas_animating(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    animating: jboolean,
) {
    crate::BoaRuntime::set_canvas_animating(animating != 0);
}

#[no_mangle]
pub unsafe extern "system" fn upb_set_script_thread_boost(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    level: jni::sys::jint,
) {
    crate::BoaRuntime::set_script_thread_boost(u8::try_from(level.max(0)).unwrap_or(u8::MAX));
}

/// Drains recent canvas-tick script-thread durations as little-endian `u32`
/// microseconds (benchmarks), or `null` when there are none.
#[no_mangle]
pub unsafe extern "system" fn upb_take_canvas_draw_durations_us(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
) -> jbyteArray {
    let durations = crate::BoaRuntime::take_canvas_draw_durations_us();
    let bytes = (!durations.is_empty())
        .then(|| durations.iter().flat_map(|us| us.to_le_bytes()).collect::<Vec<u8>>());
    option_bytes_to_jbytearray(&env, bytes)
}

/// Registration table consumed by `RegisterNatives`.
///
/// Kept in the same shape as the generated table so both can be registered by
/// the same code path in `jni_bridge`.
pub fn tree_accessor_methods() -> Vec<(&'static str, &'static str, *mut std::ffi::c_void)> {
    vec![
        ("nativeTreeRoot", "(J)J", upb_tree_root as *mut std::ffi::c_void),
        ("nativeTreeNodeCount", "(J)I", upb_tree_node_count as *mut std::ffi::c_void),
        ("nativeTreeGeneration", "(J)I", upb_tree_generation as *mut std::ffi::c_void),
        ("nativeTreeRevision", "(J)J", upb_tree_revision as *mut std::ffi::c_void),
        ("nativeTreeNeedsCompaction", "(J)Z", upb_tree_needs_compaction as *mut std::ffi::c_void),
        ("nativeTreeCompact", "(J)Z", upb_tree_compact as *mut std::ffi::c_void),
        ("nativeTreeChildCount", "(JJ)I", upb_tree_child_count as *mut std::ffi::c_void),
        ("nativeTreeChild", "(JJI)J", upb_tree_child as *mut std::ffi::c_void),
        ("nativeTreeParent", "(JJ)J", upb_tree_parent as *mut std::ffi::c_void),
        ("nativeTreeIndexInParent", "(JJ)I", upb_tree_index_in_parent as *mut std::ffi::c_void),
        ("nativeTreeLoggedParent", "(JJ)J", upb_tree_logged_parent as *mut std::ffi::c_void),
        (
            "nativeTreeLoggedSiblingIndex",
            "(JJ)I",
            upb_tree_logged_sibling_index as *mut std::ffi::c_void,
        ),
        ("nativeTreeIsValid", "(JJ)Z", upb_tree_is_valid as *mut std::ffi::c_void),
        ("nativeTreeHoverStyle", "(JJ)J", upb_tree_hover_style as *mut std::ffi::c_void),
        ("nativeTreeActiveStyle", "(JJ)J", upb_tree_active_style as *mut std::ffi::c_void),
        ("nativeTreeStateStyle", "(JJI)J", upb_tree_state_style as *mut std::ffi::c_void),
        (
            "nativeTreeInteractionStates",
            "(JJ)I",
            upb_tree_interaction_states as *mut std::ffi::c_void,
        ),
        ("nativeTreeStyleRef", "(JJII)I", upb_tree_style_ref as *mut std::ffi::c_void),
        (
            "nativeTakeDirtyPhases",
            "(J[J[B)I",
            upb_viewport_take_dirty_phases as *mut std::ffi::c_void,
        ),
        ("nativeTreeRenderFlags", "(JJ)J", upb_tree_render_flags as *mut std::ffi::c_void),
        ("nativeTreeTypoLo", "(JJ)J", upb_tree_typo_lo as *mut std::ffi::c_void),
        ("nativeTreeTypoHi", "(JJ)J", upb_tree_typo_hi as *mut std::ffi::c_void),
        ("nativeTreeEdgeKinds", "(JJ)J", upb_tree_edge_kinds as *mut std::ffi::c_void),
        ("nativeGetSubtreeFlatMode", "(JJ)I", upb_tree_subtree_flat_mode as *mut std::ffi::c_void),
        (
            "nativeGetSubtreeFlatReasons",
            "(JJ)I",
            upb_tree_subtree_flat_reasons as *mut std::ffi::c_void,
        ),
        (
            "nativeTakesTextColorFrom",
            "(JJJ)I",
            upb_tree_takes_text_color_from as *mut std::ffi::c_void,
        ),
        (
            "nativeTextColorTransitionSource",
            "(JJ)J",
            upb_tree_text_color_transition_source as *mut std::ffi::c_void,
        ),
        (
            "nativeTreeCoalescedTextRev",
            "(JJ)J",
            upb_tree_coalesced_text_rev as *mut std::ffi::c_void,
        ),
        (
            "nativeTreeFlattenBlockedByChildBoxModel",
            "(JJ)Z",
            upb_tree_flatten_box_model_blocked as *mut std::ffi::c_void,
        ),
        (
            "nativeTreeStylePresenceMask",
            "(JJ)I",
            upb_tree_style_presence_mask as *mut std::ffi::c_void,
        ),
        (
            "nativeTreeFindById",
            "(JLjava/lang/String;)J",
            upb_tree_find_by_id as *mut std::ffi::c_void,
        ),
        ("nativeNodeProtoBytes", "(JJ)[B", upb_tree_node_proto_bytes as *mut std::ffi::c_void),
        (
            "nativeNodeActionsBuffer",
            "(JJ)[B",
            upb_tree_node_actions_buffer as *mut std::ffi::c_void,
        ),
        ("nativeRunActionsBuffer", "(JJI)[B", upb_tree_run_actions_buffer as *mut std::ffi::c_void),
        (
            "nativeNodeStateBindingsBuffer",
            "(JJ)[B",
            upb_tree_node_state_bindings_buffer as *mut std::ffi::c_void,
        ),
        (
            "nativeNodeValidationRulesBuffer",
            "(JJ)[B",
            upb_tree_node_validation_rules_buffer as *mut std::ffi::c_void,
        ),
        (
            "nativeNodeSvgElementBuffer",
            "(JJ)[B",
            upb_tree_node_svg_element_buffer as *mut std::ffi::c_void,
        ),
        ("nativeTreeTextSpans", "(JJ)[I", upb_tree_text_spans as *mut std::ffi::c_void),
        (
            "nativeTreeIndicatorTextSpans",
            "(JJ)[I",
            upb_tree_indicator_text_spans as *mut std::ffi::c_void,
        ),
        (
            "nativeTreeItemTopologies",
            "(J[J[J[I)I",
            upb_tree_item_topologies as *mut std::ffi::c_void,
        ),
        ("nativePlanLazyScroll", "(JJZIFF)[J", upb_tree_plan_lazy_scroll as *mut std::ffi::c_void),
        (
            "nativeTreeCoalescedText",
            "(JJ)Ljava/lang/String;",
            upb_tree_coalesced_text as *mut std::ffi::c_void,
        ),
        ("nativeSvgAnimationInfo", "(JJ)J", upb_svg_animation_info as *mut std::ffi::c_void),
        (
            "nativeEvalSvgDisplayList",
            "(JJFFDDDDZZ)[B",
            upb_eval_svg_display_list as *mut std::ffi::c_void,
        ),
        ("nativeCanvas2DInfo", "(JJ)[B", upb_canvas_2d_info as *mut std::ffi::c_void),
        (
            "nativeEvalCanvasDisplayList",
            "(JJDDDDDDDZZ)[B",
            upb_eval_canvas_display_list as *mut std::ffi::c_void,
        ),
        ("nativeSetCanvasAnimating", "(Z)V", upb_set_canvas_animating as *mut std::ffi::c_void),
        (
            "nativeSetScriptThreadBoost",
            "(I)V",
            upb_set_script_thread_boost as *mut std::ffi::c_void,
        ),
        (
            "nativeTakeCanvasDrawDurationsUs",
            "()[B",
            upb_take_canvas_draw_durations_us as *mut std::ffi::c_void,
        ),
        (
            "nativeSetTemplateArchetypesEnabled",
            "(Z)V",
            upb_set_template_archetypes_enabled as *mut std::ffi::c_void,
        ),
        (
            "nativeClearTemplateArchetypeCache",
            "()V",
            upb_clear_template_archetype_cache as *mut std::ffi::c_void,
        ),
        (
            "nativeRegisterFastTextFont",
            "(Ljava/lang/String;IIIZZ)I",
            upb_register_fast_text_font as *mut std::ffi::c_void,
        ),
        ("nativeMeasureFastText", "(JJJJIFIIFFZ)J", upb_measure_fast_text as *mut std::ffi::c_void),
        (
            "nativeSetFastTextSolveContext",
            "(JFFZ)V",
            upb_set_fast_text_solve_context as *mut std::ffi::c_void,
        ),
        (
            "nativeFetchFastTextGlyphs",
            "(JJ[I[I[F)I",
            upb_fetch_fast_text_glyphs as *mut std::ffi::c_void,
        ),
        ("nativeFastTextHitTest", "(JJFF)I", upb_fast_text_hit_test as *mut std::ffi::c_void),
        (
            "nativeSetFastTextFontFallback",
            "(ZLjava/lang/String;)Z",
            upb_set_fast_text_font_fallback as *mut std::ffi::c_void,
        ),
        (
            "nativeSetFastTextGlyphAdvanceMode",
            "(I)V",
            upb_set_fast_text_glyph_advance_mode as *mut std::ffi::c_void,
        ),
        (
            "nativeFastTextFontFile",
            "(I)Ljava/lang/String;",
            upb_fast_text_font_file as *mut std::ffi::c_void,
        ),
        (
            "nativeFastTextBidiLevels",
            "(Ljava/lang/String;Z)[B",
            upb_fast_text_bidi_levels as *mut std::ffi::c_void,
        ),
    ]
}

#[path = "jni_fast_text_and_scene.rs"]
mod jni_fast_text_and_scene;

pub use jni_fast_text_and_scene::*;
