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
use crate::StateStore;
use std::collections::HashMap;
use std::sync::Arc;

/// A viewport with a state store and `rows` text nodes under `root`; row `i` is bound to
/// `keys[i % keys.len()]`.
fn viewport_with_bound_rows(rows: usize, keys: &[&str]) -> (Arc<AetherHostState>, Arc<StateStore>) {
    let viewport = Arc::new(AetherHostState::new());
    let state_store = Arc::new(StateStore::new());
    viewport.set_state_store(state_store.clone());
    viewport.apply_patch_instruction(
        0,
        String::new(),
        "root".to_string(),
        1,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );
    for i in 0..rows {
        viewport.apply_patch_instruction(
            0,
            "root".to_string(),
            format!("row_{i}"),
            2,
            HashMap::from([("value".to_string(), "initial".to_string())]),
            HashMap::new(),
            HashMap::from([("value".to_string(), keys[i % keys.len()].to_string())]),
        );
    }
    (viewport, state_store)
}

fn row_handles(viewport: &AetherHostState, rows: usize) -> Vec<i64> {
    let guard = viewport.render_tree.load();
    let tree = guard.as_ref().expect("render tree present");
    let mut handles: Vec<i64> = (0..rows).map(|i| tree.find_by_id(&format!("row_{i}"))).collect();
    handles.sort_unstable();
    handles
}

fn vp_ptr(viewport: &Arc<AetherHostState>) -> i64 {
    Arc::as_ptr(viewport) as i64
}

/// Drains the per-thread changed-handle stash into a fresh buffer of `cap` elements.
fn take_stash(cap: usize) -> Vec<i64> {
    let mut buf = vec![0_i64; cap];
    let n = unsafe { c_upb_viewport_take_changed_handles(buf.as_mut_ptr(), buf.len()) };
    buf.truncate(n);
    buf
}

fn sorted(mut v: Vec<i64>) -> Vec<i64> {
    v.sort_unstable();
    v
}

#[test]
fn apply_changed_key_with_null_buffer_stashes_every_handle() {
    let (viewport, store) = viewport_with_bound_rows(3, &["title"]);
    let expected = row_handles(&viewport, 3);
    store.set_state("title".to_string(), "v1".to_string());
    let key = "title";
    let total = unsafe {
        c_upb_viewport_apply_changed_key(
            vp_ptr(&viewport),
            key.as_ptr(),
            key.len(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(total, 3);
    assert_eq!(sorted(take_stash(16)), expected);
    assert!(take_stash(16).is_empty(), "the stash is cleared once taken");

    // A null buffer with a non-zero capacity still writes nothing and stashes everything.
    store.set_state("title".to_string(), "v2".to_string());
    let total = unsafe {
        c_upb_viewport_apply_changed_key(
            vp_ptr(&viewport),
            key.as_ptr(),
            key.len(),
            std::ptr::null_mut(),
            64,
        )
    };
    assert_eq!(total, 3);
    assert_eq!(sorted(take_stash(16)), expected);
}

#[test]
fn apply_changed_key_overflowing_the_buffer_stashes_the_full_list() {
    const ROWS: usize = 100;
    const CAP: usize = 64;
    let (viewport, store) = viewport_with_bound_rows(ROWS, &["title"]);
    let expected = row_handles(&viewport, ROWS);
    store.set_state("title".to_string(), "changed".to_string());
    let key = "title";
    let mut buf = vec![0_i64; CAP];
    let total = unsafe {
        c_upb_viewport_apply_changed_key(
            vp_ptr(&viewport),
            key.as_ptr(),
            key.len(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    assert_eq!(total, ROWS as i64);
    // The stash holds the full list (first `CAP` included), so a host can either take
    // everything or append the tail past what it already has.
    let stashed = take_stash(ROWS);
    assert_eq!(stashed.len(), ROWS);
    assert_eq!(&stashed[..CAP], &buf[..], "the buffer holds the first `CAP` handles");
    assert_eq!(sorted(stashed), expected);

    // A list that fits leaves nothing stashed.
    store.set_state("title".to_string(), "again".to_string());
    let mut big = vec![0_i64; ROWS];
    let total = unsafe {
        c_upb_viewport_apply_changed_key(
            vp_ptr(&viewport),
            key.as_ptr(),
            key.len(),
            big.as_mut_ptr(),
            big.len(),
        )
    };
    assert_eq!(total, ROWS as i64);
    assert_eq!(sorted(big), expected);
    assert!(take_stash(ROWS).is_empty(), "a list that fits is not stashed");
}

#[test]
fn apply_changed_keys_overflowing_the_buffer_stashes_the_full_list() {
    const ROWS: usize = 100;
    const CAP: usize = 64;
    let (viewport, store) = viewport_with_bound_rows(ROWS, &["a", "b"]);
    let expected = row_handles(&viewport, ROWS);
    store.set_state("a".to_string(), "a1".to_string());
    store.set_state("b".to_string(), "b1".to_string());
    let keys = b"a\0b";
    let mut buf = vec![0_i64; CAP];
    let total = unsafe {
        c_upb_viewport_apply_changed_keys(
            vp_ptr(&viewport),
            keys.as_ptr(),
            keys.len(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    assert_eq!(total, ROWS as i64);
    let stashed = take_stash(ROWS);
    assert_eq!(&stashed[..CAP], &buf[..]);
    assert_eq!(sorted(stashed), expected);
}

#[test]
fn apply_changed_keys_matches_single_key_calls_in_one_reconcile() {
    const ROWS: usize = 10;
    let (viewport, store) = viewport_with_bound_rows(ROWS, &["a", "b"]);
    let mut buf = vec![0_i64; ROWS];

    // Batched: both keys in one call, one published edit batch.
    store.set_state("a".to_string(), "a1".to_string());
    store.set_state("b".to_string(), "b1".to_string());
    let before = viewport.tree_revision();
    let keys = b"a\0b";
    let total = unsafe {
        c_upb_viewport_apply_changed_keys(
            vp_ptr(&viewport),
            keys.as_ptr(),
            keys.len(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    assert_eq!(total, ROWS as i64);
    let batched = sorted(buf[..ROWS].to_vec());
    assert_eq!(viewport.tree_revision(), before + 1, "the batch reconciles once");

    // Single-key calls for the same change report the same handles in total.
    store.set_state("a".to_string(), "a2".to_string());
    store.set_state("b".to_string(), "b2".to_string());
    let before = viewport.tree_revision();
    let mut singles = Vec::new();
    for key in ["a", "b"] {
        let n = unsafe {
            c_upb_viewport_apply_changed_key(
                vp_ptr(&viewport),
                key.as_ptr(),
                key.len(),
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        assert_eq!(n, (ROWS / 2) as i64);
        singles.extend_from_slice(&buf[..n as usize]);
    }
    assert_eq!(viewport.tree_revision(), before + 2);
    assert_eq!(sorted(singles), batched);
    assert_eq!(batched, row_handles(&viewport, ROWS));
}

#[test]
fn apply_changed_keys_skips_empty_segments() {
    const ROWS: usize = 4;
    let (viewport, store) = viewport_with_bound_rows(ROWS, &["a", "b"]);
    let expected = row_handles(&viewport, ROWS);
    let mut buf = vec![0_i64; ROWS];
    for (round, keys) in [&b"a\0b\0"[..], &b"\0\0a\0\0b"[..], &b"a\0b\0\0"[..]].iter().enumerate() {
        store.set_state("a".to_string(), format!("a{round}"));
        store.set_state("b".to_string(), format!("b{round}"));
        let total = unsafe {
            c_upb_viewport_apply_changed_keys(
                vp_ptr(&viewport),
                keys.as_ptr(),
                keys.len(),
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        assert_eq!(total, ROWS as i64, "keys {keys:?}");
        assert_eq!(sorted(buf.clone()), expected, "keys {keys:?}");
    }

    // A key nothing is bound to is handled and changes nothing.
    let unbound = b"nobody";
    let total = unsafe {
        c_upb_viewport_apply_changed_keys(
            vp_ptr(&viewport),
            unbound.as_ptr(),
            unbound.len(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    assert_eq!(total, 0);
}

#[test]
fn apply_changed_keys_declines_bad_input() {
    let (viewport, store) = viewport_with_bound_rows(2, &["a"]);
    let vp = vp_ptr(&viewport);
    let mut buf = vec![0_i64; 4];
    let call = |ptr: *const u8, len: usize, buf: &mut Vec<i64>| unsafe {
        c_upb_viewport_apply_changed_keys(vp, ptr, len, buf.as_mut_ptr(), buf.len())
    };
    let single = |ptr: *const u8, len: usize, buf: &mut Vec<i64>| unsafe {
        c_upb_viewport_apply_changed_key(vp, ptr, len, buf.as_mut_ptr(), buf.len())
    };

    // Leave something in the stash: every declined call must clear it.
    store.set_state("a".to_string(), "x".to_string());
    let key = b"a";
    assert_eq!(
        unsafe { c_upb_viewport_apply_changed_keys(vp, key.as_ptr(), 1, std::ptr::null_mut(), 0) },
        2
    );

    assert_eq!(call(std::ptr::null(), 3, &mut buf), -1, "null keys");
    assert!(take_stash(4).is_empty(), "a declined call clears a stale stash");
    assert_eq!(call(key.as_ptr(), 0, &mut buf), -1, "zero length");
    let invalid = [b'a', 0, 0xff, 0xfe];
    assert_eq!(call(invalid.as_ptr(), invalid.len(), &mut buf), -1, "invalid UTF-8");
    let only_separators = [0_u8, 0, 0];
    assert_eq!(call(only_separators.as_ptr(), 3, &mut buf), -1, "no key");
    assert_eq!(
        unsafe { c_upb_viewport_apply_changed_keys(0, key.as_ptr(), 1, buf.as_mut_ptr(), 4) },
        -1,
        "null viewport"
    );

    assert_eq!(single(std::ptr::null(), 1, &mut buf), -1, "null key");
    assert_eq!(single(key.as_ptr(), 0, &mut buf), -1, "zero length");
    assert_eq!(single(invalid[2..].as_ptr(), 2, &mut buf), -1, "invalid UTF-8");

    // Without a state store neither entry point handles the call.
    let bare = Arc::new(AetherHostState::new());
    assert_eq!(
        unsafe {
            c_upb_viewport_apply_changed_keys(vp_ptr(&bare), key.as_ptr(), 1, buf.as_mut_ptr(), 4)
        },
        -1
    );
    assert_eq!(
        unsafe {
            c_upb_viewport_apply_changed_key(vp_ptr(&bare), key.as_ptr(), 1, buf.as_mut_ptr(), 4)
        },
        -1
    );
    assert!(take_stash(4).is_empty());
}

#[test]
fn fast_text_and_flat_scene_c_abi_round_trip() {
    crate::fast_text::ensure_headless_fonts();
    let (viewport, store) = viewport_with_bound_rows(2, &["title"]);
    let vp = vp_ptr(&viewport);

    // 1. Bidi levels and glyph advance mode via C ABI (keep default `Rounded` = 0 so parallel
    // golden scene tests observe the default advance mode).
    c_upb_set_fast_text_glyph_advance_mode(0);
    let locale = b"en-US";
    let _ = unsafe { c_upb_set_fast_text_font_fallback(1, locale.as_ptr(), locale.len()) };
    let sample = "Hello אבג";
    let mut bidi_buf = [0u8; 32];
    let bidi_len = unsafe {
        c_upb_fast_text_bidi_levels(
            sample.as_ptr(),
            sample.len(),
            0,
            bidi_buf.as_mut_ptr(),
            bidi_buf.len() as i32,
        )
    };
    assert_eq!(bidi_len as usize, sample.encode_utf16().count());
    assert_eq!(bidi_buf[0], 0);
    assert!(bidi_buf[(bidi_len as usize) - 1] >= 1);

    // 2. Measure and fetch glyphs for `row_0` via C ABI.
    let row0 = row_handles(&viewport, 2)[0];
    let mut typo_lo: u64 = 0;
    let mut typo_hi: u64 = 0;
    unsafe {
        crate::c_node_tree::c_upb_tree_text_typography(vp, row0, &mut typo_lo, &mut typo_hi);
    }
    unsafe { c_upb_set_fast_text_solve_context(vp, 2.0, 1.0, 1) };
    let packed_wh = unsafe {
        c_upb_measure_fast_text(
            vp,
            row0,
            typo_lo as i64,
            typo_hi as i64,
            i32::MAX,
            f32::NAN,
            0,
            720,
            2.0,
            1.0,
            0,
        )
    };
    assert!(packed_wh > 0, "measure_fast_text succeeded: {packed_wh}");
    let mut runs = [0i32; 60];
    let mut glyphs = [0i32; 64];
    let mut positions = [0f32; 128];
    let rg = unsafe {
        c_upb_fetch_fast_text_glyphs(
            vp,
            row0,
            runs.as_mut_ptr(),
            runs.len() as i32,
            glyphs.as_mut_ptr(),
            glyphs.len() as i32,
            positions.as_mut_ptr(),
            positions.len() as i32,
        )
    };
    assert!(rg > 0, "fetch_fast_text_glyphs returned {rg}");
    let run_count = (rg >> 16) & 0x7FFF;
    let glyph_count = rg & 0xFFFF;
    assert!(run_count >= 1 && glyph_count >= 1);

    // 3. Build, inspect, diff, and release a FlatScene via C ABI.
    let root = unsafe { c_upb_tree_root(vp) };
    let ptr1 = unsafe { c_upb_build_flat_scene(vp, root, 720, 2.0, 1.0, 0, 0, 0, -1) };
    assert_ne!(ptr1, 0, "fallback: {:#x}", c_upb_flat_scene_last_fallback());
    assert_eq!(unsafe { c_upb_flat_scene_width_px(ptr1) }, 720);
    assert!(unsafe { c_upb_flat_scene_height_px(ptr1) } > 0);
    let ops_len =
        unsafe { c_upb_flat_scene_array_length(ptr1, crate::flat_scene::FLAT_ARRAY_PAINT_OPS) };
    assert!(ops_len > 0);
    let mut ops = vec![0i32; ops_len as usize];
    assert_eq!(
        unsafe {
            c_upb_flat_scene_copy_ints(
                ptr1,
                crate::flat_scene::FLAT_ARRAY_PAINT_OPS,
                ops.as_mut_ptr(),
                ops_len,
            )
        },
        ops_len
    );
    let pos_len = unsafe {
        c_upb_flat_scene_array_length(ptr1, crate::flat_scene::FLAT_ARRAY_GLYPH_POSITIONS)
    };
    assert!(pos_len > 0);
    let mut pos_out = vec![0f32; pos_len as usize];
    assert_eq!(
        unsafe { c_upb_flat_scene_copy_floats(ptr1, pos_out.as_mut_ptr(), pos_len) },
        pos_len
    );
    let str_count =
        unsafe { c_upb_flat_scene_array_length(ptr1, crate::flat_scene::FLAT_ARRAY_STRINGS) };
    if str_count > 0 {
        let mut slen: usize = 0;
        let sptr = unsafe { c_upb_flat_scene_string_slice(ptr1, 0, &mut slen) };
        assert!(!sptr.is_null());
        assert!(unsafe { c_upb_flat_scene_string_hash(ptr1, 0) } != 0);
    }

    // Update state and call `c_upb_build_and_diff_flat_scene`.
    store.set_state("title".to_string(), "updated text".to_string());
    let key = b"title";
    let _ = unsafe {
        c_upb_viewport_apply_changed_key(vp, key.as_ptr(), key.len(), std::ptr::null_mut(), 0)
    };
    let mut meta = [0i64; 4];
    let ptr2 = unsafe {
        c_upb_build_and_diff_flat_scene(
            vp,
            root,
            720,
            2.0,
            1.0,
            0,
            0,
            0,
            -1,
            ptr1,
            meta.as_mut_ptr(),
        )
    };
    assert_ne!(ptr2, 0);
    let diff_mask = (meta[1] & 0xFFFF_FFFF) as i32;
    assert!(diff_mask != 0, "state change produced non-zero diff_mask");
    let expected_h = unsafe { c_upb_flat_scene_height_px(ptr2) };
    let items = [root];
    let mut heights = [0i32; 1];
    let measured = unsafe {
        c_upb_measure_eager_row_heights(
            vp,
            items.as_ptr(),
            1,
            720,
            2.0,
            1.0,
            0,
            0,
            0,
            heights.as_mut_ptr(),
        )
    };
    assert_eq!(measured, 1);
    assert_eq!(heights[0], expected_h);
    unsafe { c_upb_release_flat_scene(ptr2) };
}

#[test]
fn c_upb_prefetch_flat_scenes_with_urls_reports_length_and_copies_on_retry() {
    crate::fast_text::ensure_headless_fonts();
    let viewport = Arc::new(AetherHostState::new());
    let state_store = Arc::new(StateStore::new());
    viewport.set_state_store(state_store);
    viewport.apply_patch_instruction(
        0,
        String::new(),
        "root".to_string(),
        1,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );
    let url_entries = [
        ("img_0", "https://example.com/one.png"),
        ("img_1", "https://example.com/two.png"),
        ("img_2", "https://example.com/one.png"),
    ];
    for (id, url) in url_entries {
        viewport.apply_patch_instruction(
            0,
            "root".to_string(),
            id.to_string(),
            4, // NODE_TYPE_IMAGE
            HashMap::from([("url".to_string(), url.to_string())]),
            HashMap::new(),
            HashMap::new(),
        );
    }
    let vp = vp_ptr(&viewport);
    let handles: Vec<i64> = {
        let guard = viewport.render_tree.load();
        let tree = guard.as_ref().unwrap();
        url_entries.iter().map(|(id, _)| tree.find_by_id(id)).collect()
    };
    let expected = b"https://example.com/one.png\0https://example.com/two.png";

    // Null buffer probes required byte length.
    let mut probe_len: i32 = -1;
    let built_probe = unsafe {
        c_upb_prefetch_flat_scenes_with_urls(
            vp,
            handles.as_ptr(),
            handles.len() as i32,
            720,
            2.0,
            1.0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            0,
            &mut probe_len,
        )
    };
    assert_eq!(built_probe, 3);
    assert_eq!(probe_len as usize, expected.len());

    // Undersized buffer is left untouched while reporting the full required length.
    let mut tiny = [0xAAu8; 4];
    let mut tiny_len: i32 = -1;
    let built_tiny = unsafe {
        c_upb_prefetch_flat_scenes_with_urls(
            vp,
            handles.as_ptr(),
            handles.len() as i32,
            720,
            2.0,
            1.0,
            0,
            0,
            0,
            tiny.as_mut_ptr(),
            tiny.len() as i32,
            &mut tiny_len,
        )
    };
    assert_eq!(built_tiny, 3);
    assert_eq!(tiny_len as usize, expected.len());
    assert_eq!(tiny, [0xAAu8; 4]);

    // Retry with an exact-size buffer copies the NUL-separated URLs.
    let mut full = vec![0u8; probe_len as usize];
    let mut full_len: i32 = -1;
    let built_full = unsafe {
        c_upb_prefetch_flat_scenes_with_urls(
            vp,
            handles.as_ptr(),
            handles.len() as i32,
            720,
            2.0,
            1.0,
            0,
            0,
            0,
            full.as_mut_ptr(),
            full.len() as i32,
            &mut full_len,
        )
    };
    assert_eq!(built_full, 3);
    assert_eq!(full_len as usize, expected.len());
    assert_eq!(full.as_slice(), expected);
}

#[test]
fn mcp_apps_c_abi_vectors_match_mcp_apps_tests() {
    use crate::c_bridge::*;
    use protobuf::Serialize as _;

    let lock = crate::test_link::lock();
    let mut e = crate::layout_rust_proto::McpAppEmbed::new();
    e.set_id("seat_map");
    e.set_server("flights");
    e.set_resource_uri("ui://flights/seat-map");
    e.accepted_formats_mut().push(crate::layout_rust_proto::McpAppFormat::Html);

    let mut root = crate::layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(crate::layout_rust_proto::NodeType::Box);
    let mut slot = crate::layout_rust_proto::UINode::new();
    slot.set_id("seat_map");
    slot.set_type(crate::layout_rust_proto::NodeType::Html);
    slot.mcp_app_slot_mut().set_embed_id("seat_map");
    slot.mcp_app_slot_mut().set_role(crate::layout_rust_proto::McpAppSlotRole::Sole);
    root.children_mut().push(slot);

    let mut screen = crate::layout_rust_proto::UIScreen::new();
    screen.set_title("c_node_tree mcp_apps");
    screen.set_root(root);
    screen.mcp_app_embeds_mut().push(e);
    let linked = lock.bytes(&screen.serialize().unwrap());

    unsafe {
        let store = c_aether_state_store_new();
        let vp = c_aether_viewport_new();
        assert_eq!(
            c_aether_viewport_apply_layout(
                vp,
                store,
                linked.as_ptr(),
                linked.len(),
                std::ptr::null_mut(),
                0
            ),
            0
        );
        assert_eq!(c_aether_viewport_mcp_app_has_embeds(vp), 1);

        // Overflow park-and-read on a 2-byte buffer for `c_aether_viewport_mcp_app_embeds`.
        let mut tiny = [0u8; 2];
        let needed = c_aether_viewport_mcp_app_embeds(vp, tiny.as_mut_ptr(), tiny.len());
        assert!(needed > tiny.len());
        let mut parked = vec![0u8; needed];
        assert_eq!(c_aether_read_result_bytes(parked.as_mut_ptr(), needed), needed);
        assert_eq!(i32::from_le_bytes(parked[0..4].try_into().unwrap()), 1);

        let mut uri_buf = [0u8; 64];
        let uri_len = c_aether_viewport_mcp_app_uri(
            vp,
            b"seat_map".as_ptr(),
            8,
            store,
            uri_buf.as_mut_ptr(),
            uri_buf.len(),
        );
        assert_eq!(&uri_buf[..uri_len], b"ui://flights/seat-map");

        c_aether_viewport_free(vp);
        c_aether_state_store_free(store);
    }
}

#[test]
fn materialize_repeater_and_reveal_id_stash_on_null_buffer_with_nonzero_cap() {
    use protobuf::Serialize as _;

    let lock = crate::test_link::lock();
    let store = Arc::new(StateStore::new());
    let items: Vec<serde_json::Value> =
        (0..10).map(|i| serde_json::json!({ "t": format!("r{i}") })).collect();
    store.set_state("feed".to_string(), serde_json::Value::Array(items).to_string());

    let mut row = crate::layout_rust_proto::UINode::new();
    row.set_id("row");
    row.set_type(crate::layout_rust_proto::NodeType::Text);
    let mut binding = crate::layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    let mut ident = crate::ProtoIdent::new();
    ident.set_name("item");
    let mut item_expr = crate::ProtoExpr::new();
    item_expr.set_ident_expr(ident);
    let mut sel = crate::ProtoSelect::new();
    sel.set_operand(item_expr);
    sel.set_field("t");
    let mut val_expr = crate::ProtoExpr::new();
    val_expr.set_select_expr(sel);
    binding.set_ast(val_expr);
    row.state_bindings_mut().push(binding);

    let mut feed = crate::layout_rust_proto::UINode::new();
    feed.set_id("feed_each");
    feed.set_type(crate::layout_rust_proto::NodeType::Each);
    feed.repeater_mut().set_items_state_key("feed");
    feed.repeater_mut().set_item_variable_name("item");
    feed.children_mut().push(row);

    let mut root = crate::layout_rust_proto::UINode::new();
    root.set_id("scroll");
    root.set_type(crate::layout_rust_proto::NodeType::ScrollView);
    root.children_mut().push(feed);

    let mut screen = crate::layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let linked = lock.bytes(&screen.serialize().unwrap());

    let viewport = Arc::new(AetherHostState::new());
    viewport.set_repeater_window(2);
    crate::layout_cache::apply_serialized_layout(linked, viewport.clone(), store).unwrap();

    let vp = vp_ptr(&viewport);
    let each_handle = viewport.render_tree.load_full().unwrap().find_by_id("feed_each");

    // Passing `out_buf = null` with a non-zero `buf_cap` must still stash all
    // returned handles into `LAST_CHANGED_HANDLES` (matching `write_changed_handles`).
    let mat_count = unsafe {
        c_upb_viewport_materialize_repeater(vp, each_handle, 2, std::ptr::null_mut(), 64)
    };
    assert_eq!(mat_count, 1);
    assert_eq!(take_stash(16), vec![each_handle]);

    let rev_count = unsafe {
        let target = b"feed_each:7:row";
        c_upb_viewport_reveal_id(vp, target.as_ptr(), target.len(), 1, std::ptr::null_mut(), 64)
    };
    assert_eq!(rev_count, 1);
    assert_eq!(take_stash(16), vec![each_handle]);
}
