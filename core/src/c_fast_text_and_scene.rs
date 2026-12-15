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

//! FastText and FlatScene C ABI entry points over the arena-backed render tree.

use super::*;

// ---------------------------------------------------------------------------
// FastText C ABI (`FastText.swift`)
// ---------------------------------------------------------------------------

/// Registers a `.ttf` or `.ttc` font file at `path_ptr[..path_len]` (face `ttc_index`) and returns
/// its `font_id`, or `-1` on failure.
#[no_mangle]
pub unsafe extern "C" fn c_upb_register_fast_text_font(
    path_ptr: *const u8,
    path_len: usize,
    ttc_index: i32,
    family_code: i32,
    weight: i32,
    italic: u8,
    is_fallback: u8,
) -> i32 {
    if path_ptr.is_null() || path_len == 0 {
        return -1;
    }
    let Ok(path) = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len)) else {
        return -1;
    };
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::register_font(
            path,
            ttc_index.max(0) as u32,
            family_code.clamp(0, 255) as u8,
            weight.clamp(100, 900) as u16,
            italic != 0,
            is_fallback != 0,
        )
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

/// Installs a fallback resolver over the faces registered as fallbacks
/// (`c_upb_register_fast_text_font` with `is_fallback`), for hosts with no platform font matcher.
/// Never replaces a platform or hermetic-test resolver. Returns 1 when one is
/// installed.
#[no_mangle]
pub extern "C" fn c_aether_install_registered_font_fallback() -> u8 {
    let run = std::panic::AssertUnwindSafe(crate::fast_text::install_registered_fallback_resolver);
    u8::from(std::panic::catch_unwind(run).unwrap_or(false))
}

// ---------------------------------------------------------------------------
// Flat ICON symbol metrics (`flat_icon.rs`, `MediaComponents.swift` `FlatIconSymbolMetrics`)
// ---------------------------------------------------------------------------

/// Makes flat icons lay out at their registered symbol frames (`on != 0`) or in square boxes.
#[no_mangle]
pub extern "C" fn c_aether_set_icon_symbol_metrics_mode(on: u8) {
    crate::flat_icon::set_icon_symbol_metrics_mode(on != 0);
}

/// Records that icon `name_ptr[..name_len]` (UTF-8) at CSS weight `weight` (0: unset) has a
/// frame of `width_per_pt` x `height_per_pt` per point of size. Invalid input is ignored.
#[no_mangle]
pub unsafe extern "C" fn c_aether_register_icon_symbol_metrics(
    name_ptr: *const u8,
    name_len: usize,
    weight: i32,
    width_per_pt: f32,
    height_per_pt: f32,
) {
    if name_ptr.is_null() || name_len == 0 {
        return;
    }
    let Ok(name) = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len)) else {
        return;
    };
    let run = std::panic::AssertUnwindSafe(|| {
        crate::flat_icon::register_icon_symbol_metrics(name, weight, width_per_pt, height_per_pt)
    });
    let _ = std::panic::catch_unwind(run);
}

/// Copies the app's bundled fonts, encoded as `app_fonts::encoded` describes (UTF-8), into
/// `out_ptr[..out_cap]` and returns their full length: a caller whose buffer was too small calls
/// again with at least that capacity. `out_ptr` may be null to only read the length.
#[no_mangle]
pub unsafe extern "C" fn c_aether_app_fonts_encoded(out_ptr: *mut u8, out_cap: usize) -> usize {
    let encoded = crate::app_fonts::encoded();
    let bytes = encoded.as_bytes();
    if !out_ptr.is_null() && out_cap >= bytes.len() {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len());
    }
    bytes.len()
}

/// `app_fonts::generation`: advances whenever the app's fonts change.
#[no_mangle]
pub extern "C" fn c_aether_app_fonts_generation() -> u64 {
    crate::app_fonts::generation()
}

/// Hands FastText the font file of a bundled face (`app_fonts::register_app_font_face`):
/// `path_ptr[..path_len]` and `family_ptr[..family_len]` are UTF-8.
#[no_mangle]
pub unsafe extern "C" fn c_aether_register_app_font_face(
    path_ptr: *const u8,
    path_len: usize,
    family_ptr: *const u8,
    family_len: usize,
    weight: i32,
    max_weight: i32,
    italic: u8,
) -> i32 {
    if path_ptr.is_null() || path_len == 0 || family_ptr.is_null() || family_len == 0 {
        return -1;
    }
    let (Ok(path), Ok(family)) = (
        std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len)),
        std::str::from_utf8(std::slice::from_raw_parts(family_ptr, family_len)),
    ) else {
        return -1;
    };
    let run = std::panic::AssertUnwindSafe(|| {
        crate::app_fonts::register_app_font_face(
            path,
            family,
            weight.clamp(1, 1000) as u16,
            max_weight.clamp(0, 1000) as u16,
            italic != 0,
        )
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

/// Resolves the 0-based collection index (`ttc_index`) in `path_ptr[..path_len]` whose PostScript
/// name matches `ps_ptr[..ps_len]` (or `0` for single-face files or if unmatched).
#[no_mangle]
pub unsafe extern "C" fn c_upb_resolve_ttc_index(
    path_ptr: *const u8,
    path_len: usize,
    ps_ptr: *const u8,
    ps_len: usize,
) -> i32 {
    if path_ptr.is_null() || path_len == 0 || ps_ptr.is_null() || ps_len == 0 {
        return 0;
    }
    let (Ok(path), Ok(ps)) = (
        std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len)),
        std::str::from_utf8(std::slice::from_raw_parts(ps_ptr, ps_len)),
    ) else {
        return 0;
    };
    let run = std::panic::AssertUnwindSafe(|| crate::fast_text::resolve_ttc_index(path, ps));
    std::panic::catch_unwind(run).map_or(0, |idx| idx as i32)
}

/// Shapes and breaks `TEXT` node `handle` in `viewport_ptr`, returning `((width_px as i64) << 32)
/// | (height_px as u32 as i64)` or `ERR_FALLBACK` (`-1`) when the node must fall back to the
/// platform text stack.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_measure_fast_text(
    viewport_ptr: i64,
    handle: i64,
    typo_lo: i64,
    typo_hi: i64,
    max_lines: i32,
    letter_spacing_sp: f32,
    min_width_px: i32,
    max_width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
) -> i64 {
    let run = std::panic::AssertUnwindSafe(|| {
        with_tree(viewport_ptr, |tree| {
            crate::fast_text::measure_tree_node_fast_text(
                viewport_ptr,
                tree,
                handle,
                typo_lo,
                typo_hi,
                max_lines,
                letter_spacing_sp,
                min_width_px,
                max_width_px,
                density,
                font_scale,
                is_rtl != 0,
            )
        })
        .unwrap_or(crate::fast_text::ERR_FALLBACK)
    });
    std::panic::catch_unwind(run).unwrap_or(crate::fast_text::ERR_FALLBACK)
}

/// Configures the thread-local FastText solve context for `viewport_ptr`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_set_fast_text_solve_context(
    viewport_ptr: i64,
    density: f32,
    font_scale: f32,
    enabled: u8,
) {
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::set_solve_context(viewport_ptr, density, font_scale, enabled != 0);
    });
    let _ = std::panic::catch_unwind(run);
}

/// Copies the cached positioned glyph runs, glyph IDs, and `[x, y]` positions for `(viewport_ptr,
/// handle)` into caller-supplied buffers. Returns `((run_count as i32) << 16) | (glyph_count as
/// i32)` on success, `-2` when any buffer capacity is too small, or `-1` when no cached layout is
/// present.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_fetch_fast_text_glyphs(
    viewport_ptr: i64,
    handle: i64,
    out_runs: *mut i32,
    runs_cap: i32,
    out_glyphs: *mut i32,
    glyphs_cap: i32,
    out_positions: *mut f32,
    pos_cap: i32,
) -> i32 {
    if out_runs.is_null()
        || out_glyphs.is_null()
        || out_positions.is_null()
        || runs_cap < 0
        || glyphs_cap < 0
        || pos_cap < 0
    {
        return -1;
    }
    let runs_slice = std::slice::from_raw_parts_mut(out_runs, runs_cap as usize);
    let glyphs_slice = std::slice::from_raw_parts_mut(out_glyphs, glyphs_cap as usize);
    let pos_slice = std::slice::from_raw_parts_mut(out_positions, pos_cap as usize);
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::fetch_node_fast_text_glyphs(
            viewport_ptr,
            handle,
            runs_slice,
            glyphs_slice,
            pos_slice,
        )
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

/// Hit-tests styled runs of `handle` in `viewport_ptr` at `(x_px, y_px)` relative to the text
/// origin. Returns the 32-bit `run_ref` bit-pattern, or `-1` when no interactive run is hit.
#[no_mangle]
pub unsafe extern "C" fn c_upb_fast_text_hit_test(
    viewport_ptr: i64,
    handle: i64,
    x_px: f32,
    y_px: f32,
) -> i32 {
    let run = std::panic::AssertUnwindSafe(|| {
        with_tree(viewport_ptr, |tree| {
            crate::fast_text::fast_text_hit_test(viewport_ptr, tree, handle, x_px, y_px)
        })
        .unwrap_or(-1)
    });
    let r = std::panic::catch_unwind(run).unwrap_or(-1);
    if r < 0 || r > i64::from(u32::MAX) {
        -1
    } else {
        (r as u32) as i32
    }
}

/// Mirrors `PerfFlags.fastTextFontFallback` and the default BCP 47 locale tag list into
/// FastText, installing the platform font fallback resolver when enabled. Returns `1` when
/// per-cluster fallback is active (`enabled != 0` and a resolver is installed), else `0`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_set_fast_text_font_fallback(
    enabled: u8,
    locale_ptr: *const u8,
    locale_len: usize,
) -> u8 {
    let tags = if locale_ptr.is_null() || locale_len == 0 {
        ""
    } else {
        std::str::from_utf8(std::slice::from_raw_parts(locale_ptr, locale_len)).unwrap_or("")
    };
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::set_default_locale(tags);
        let installed = enabled != 0 && crate::fast_text::install_platform_font_fallback_resolver();
        crate::fast_text::set_font_fallback_enabled(enabled != 0);
        installed
    });
    u8::from(std::panic::catch_unwind(run).unwrap_or(false))
}

/// Sets how FastText advances glyphs (`0` rounded, `1` grid-fit, `2` linear).
#[no_mangle]
pub extern "C" fn c_upb_set_fast_text_glyph_advance_mode(mode: i32) {
    use crate::fast_text::GlyphAdvanceMode;
    let mode = match mode {
        1 => GlyphAdvanceMode::GridFit,
        2 => GlyphAdvanceMode::Linear,
        _ => GlyphAdvanceMode::Rounded,
    };
    let _ = std::panic::catch_unwind(|| crate::fast_text::set_glyph_advance_mode(mode));
}

/// Writes `"<ttc_index>\t<weight>\t<italic 0|1>\t<path>"` as UTF-8 bytes into `out_buf` (up to
/// `buf_cap`) and returns the full byte length, or `-1` if `font_id` is unknown.
#[no_mangle]
pub unsafe extern "C" fn c_upb_fast_text_font_file(
    font_id: i32,
    out_buf: *mut u8,
    buf_cap: i32,
) -> i32 {
    let run = std::panic::AssertUnwindSafe(|| crate::fast_text::font_file_info(font_id));
    let Some((path, ttc_index, weight, italic)) = std::panic::catch_unwind(run).ok().flatten()
    else {
        return -1;
    };
    let formatted = format!("{ttc_index}\t{weight}\t{}\t{path}", u8::from(italic));
    let bytes = formatted.as_bytes();
    let Ok(full_len) = i32::try_from(bytes.len()) else {
        return -1;
    };
    if !out_buf.is_null() && buf_cap > 0 {
        let n = bytes.len().min(buf_cap as usize);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    full_len
}

/// Writes the UTF-16 bidi levels of `text_ptr[..text_len]` into `out_buf` (up to `buf_cap`) and
/// returns the total number of UTF-16 code units, or `-1` on invalid input.
#[no_mangle]
pub unsafe extern "C" fn c_upb_fast_text_bidi_levels(
    text_ptr: *const u8,
    text_len: usize,
    rtl: u8,
    out_buf: *mut u8,
    buf_cap: i32,
) -> i32 {
    let text = if text_len == 0 {
        ""
    } else if text_ptr.is_null() {
        return -1;
    } else {
        let Ok(s) = std::str::from_utf8(std::slice::from_raw_parts(text_ptr, text_len)) else {
            return -1;
        };
        s
    };
    let run = std::panic::AssertUnwindSafe(|| crate::fast_text::bidi_levels_utf16(text, rtl != 0));
    let Ok(levels) = std::panic::catch_unwind(run) else {
        return -1;
    };
    let Ok(full_len) = i32::try_from(levels.len()) else {
        return -1;
    };
    if !out_buf.is_null() && buf_cap > 0 {
        let n = levels.len().min(buf_cap as usize);
        std::ptr::copy_nonoverlapping(levels.as_ptr(), out_buf, n);
    }
    full_len
}

// ---------------------------------------------------------------------------
// FlatScene C ABI (`FlatScene.swift`)
// ---------------------------------------------------------------------------

use crate::flat_scene::{
    flat_scene_array_length, flat_scene_changed_strings_mask_refs, flat_scene_diff_mask_refs,
    flat_scene_ints, flat_scene_pack_meta, flat_scene_ref, flat_scene_string_hash,
    last_flat_scene_fallback, set_last_flat_scene_fallback, viewport_flat_scene,
    viewport_measure_eager_row_heights, SceneArc, FLAT_DIFF_ALL, SCENE_FALLBACK_LAYOUT,
    SCENE_FALLBACK_STALE,
};

/// Builds (or takes from the viewport's solve cache) the flat-canvas scene of `item` laid out at
/// `width_px`. Returns an owned snapshot pointer to be freed with [`c_upb_release_flat_scene`], or
/// `0` on fallback (with reasons recorded for [`c_upb_flat_scene_last_fallback`]).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_build_flat_scene(
    viewport_ptr: i64,
    item: i64,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
    active_handle: i64,
) -> i64 {
    if viewport_ptr == 0 {
        set_last_flat_scene_fallback(SCENE_FALLBACK_STALE);
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let run = std::panic::AssertUnwindSafe(|| {
        viewport_flat_scene(
            viewport,
            viewport_ptr,
            item,
            width_px,
            density,
            font_scale,
            is_rtl != 0,
            dark != 0,
            native_text_parity != 0,
            active_handle,
        )
    });
    let result = std::panic::catch_unwind(run).unwrap_or(Err(SCENE_FALLBACK_LAYOUT));
    let (ptr, reasons) = match result {
        Ok(scene) => (Box::into_raw(Box::new(scene)) as i64, 0),
        Err(reasons) => (0, reasons),
    };
    set_last_flat_scene_fallback(reasons);
    ptr
}

/// Builds, diffs against `prev_ptr`, frees `prev_ptr` on success, writes 4 `i64`s into
/// `out_meta4`, and returns the new `SceneArc` pointer (or `0` on fallback).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_build_and_diff_flat_scene(
    viewport_ptr: i64,
    item: i64,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
    active_handle: i64,
    prev_ptr: i64,
    out_meta4: *mut i64,
) -> i64 {
    if viewport_ptr == 0 {
        set_last_flat_scene_fallback(SCENE_FALLBACK_STALE);
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let run = std::panic::AssertUnwindSafe(|| {
        viewport_flat_scene(
            viewport,
            viewport_ptr,
            item,
            width_px,
            density,
            font_scale,
            is_rtl != 0,
            dark != 0,
            native_text_parity != 0,
            active_handle,
        )
    });
    let result = std::panic::catch_unwind(run).unwrap_or(Err(SCENE_FALLBACK_LAYOUT));
    match result {
        Ok(scene) => {
            set_last_flat_scene_fallback(0);
            let (diff_mask, strings_mask) = match unsafe { flat_scene_ref(prev_ptr) } {
                Some(prev) => (
                    flat_scene_diff_mask_refs(prev, &scene),
                    flat_scene_changed_strings_mask_refs(prev, &scene),
                ),
                None => (FLAT_DIFF_ALL, -1),
            };
            let meta = flat_scene_pack_meta(&scene, diff_mask, strings_mask);
            if !out_meta4.is_null() {
                std::ptr::copy_nonoverlapping(meta.as_ptr(), out_meta4, 4);
            }
            let new_ptr = Box::into_raw(Box::new(scene)) as i64;
            if prev_ptr != 0 && prev_ptr != new_ptr {
                drop(unsafe { Box::from_raw(prev_ptr as *mut SceneArc) });
            }
            new_ptr
        }
        Err(reasons) => {
            set_last_flat_scene_fallback(reasons);
            0
        }
    }
}

/// Diffs `new_ptr` against `prev_ptr`, frees `prev_ptr` (when non-zero and distinct from
/// `new_ptr`), writes 4 `i64`s into `out_meta4`, and returns `diff_mask`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_diff_and_swap_flat_scene(
    prev_ptr: i64,
    new_ptr: i64,
    out_meta4: *mut i64,
) -> i32 {
    let Some(next) = (unsafe { flat_scene_ref(new_ptr) }) else {
        return FLAT_DIFF_ALL;
    };
    let (diff_mask, strings_mask) = match unsafe { flat_scene_ref(prev_ptr) } {
        Some(prev) => (
            flat_scene_diff_mask_refs(prev, next),
            flat_scene_changed_strings_mask_refs(prev, next),
        ),
        None => (FLAT_DIFF_ALL, -1),
    };
    let meta = flat_scene_pack_meta(next, diff_mask, strings_mask);
    if !out_meta4.is_null() {
        std::ptr::copy_nonoverlapping(meta.as_ptr(), out_meta4, 4);
    }
    if prev_ptr != 0 && prev_ptr != new_ptr {
        drop(unsafe { Box::from_raw(prev_ptr as *mut SceneArc) });
    }
    diff_mask
}

/// The fallback bits of this thread's last flat-scene build (`FLAT_REASON_* | SCENE_FALLBACK_*`),
/// or `0` when it built a scene.
#[no_mangle]
pub extern "C" fn c_upb_flat_scene_last_fallback() -> i32 {
    last_flat_scene_fallback() as i32
}

/// Frees an owned `FlatSceneSnapshot` pointer returned by [`c_upb_build_flat_scene`]. `0` is
/// ignored.
#[no_mangle]
pub unsafe extern "C" fn c_upb_release_flat_scene(ptr: i64) {
    if ptr != 0 {
        drop(unsafe { Box::from_raw(ptr as *mut SceneArc) });
    }
}

/// Frees a batch of owned `FlatSceneSnapshot` pointers returned by [`c_upb_build_flat_scene`].
/// Zero entries are ignored.
#[no_mangle]
pub unsafe extern "C" fn c_upb_release_flat_scenes(ptrs: *const i64, count: i32) {
    if ptrs.is_null() || count <= 0 {
        return;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptrs, count as usize) };
    for &ptr in slice {
        if ptr != 0 {
            drop(unsafe { Box::from_raw(ptr as *mut SceneArc) });
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn prefetch_flat_scenes_inner(
    viewport_ptr: i64,
    item_handles: *const i64,
    count: i32,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
    mut urls_out: Option<&mut Vec<std::sync::Arc<str>>>,
) -> i32 {
    if viewport_ptr == 0 || item_handles.is_null() || count <= 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let items = std::slice::from_raw_parts(item_handles, count as usize);
    let mut built = 0;
    for &item in items {
        if viewport.render_tree.load().is_none() {
            break;
        }
        let run = std::panic::AssertUnwindSafe(|| {
            viewport_flat_scene(
                viewport,
                viewport_ptr,
                item,
                width_px,
                density,
                font_scale,
                is_rtl != 0,
                dark != 0,
                native_text_parity != 0,
                INVALID_NODE_HANDLE,
            )
            .ok()
        });
        if let Ok(Some(scene)) = std::panic::catch_unwind(run) {
            built += 1;
            if let Some(out) = urls_out.as_deref_mut() {
                scene.collect_image_urls(out, crate::flat_scene::MAX_PREFETCH_IMAGE_URLS);
            }
        }
    }
    built
}

/// Builds and caches the scenes of `item_handles[..count]` on the calling thread. Returns how many
/// items have a scene (built or already cached).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_prefetch_flat_scenes(
    viewport_ptr: i64,
    item_handles: *const i64,
    count: i32,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
) -> i32 {
    prefetch_flat_scenes_inner(
        viewport_ptr,
        item_handles,
        count,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity,
        None,
    )
}

/// Like [`c_upb_prefetch_flat_scenes`], also encoding distinct `OP_DRAW_IMAGE_SLOT` URLs across the
/// prefetched scenes as NUL-separated UTF-8 bytes into `out_urls[..out_urls_cap]`. Writes the
/// required byte length to `*out_urls_len` (when non-null). When `out_urls` is null or
/// `out_urls_cap` is smaller than the required length, no bytes are copied and the caller may retry
/// with a larger buffer (hitting the populated scene cache).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_prefetch_flat_scenes_with_urls(
    viewport_ptr: i64,
    item_handles: *const i64,
    count: i32,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
    out_urls: *mut u8,
    out_urls_cap: i32,
    out_urls_len: *mut i32,
) -> i32 {
    if !out_urls_len.is_null() {
        *out_urls_len = 0;
    }
    let mut urls = Vec::new();
    let built = prefetch_flat_scenes_inner(
        viewport_ptr,
        item_handles,
        count,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity,
        Some(&mut urls),
    );
    let encoded = crate::flat_scene::encode_nul_urls(&urls);
    if let Ok(len) = i32::try_from(encoded.len()) {
        if !out_urls_len.is_null() {
            *out_urls_len = len;
        }
        if len > 0 && !out_urls.is_null() && out_urls_cap >= len {
            std::ptr::copy_nonoverlapping(encoded.as_ptr(), out_urls, encoded.len());
        }
    }
    built
}

/// Measures the layout heights (in pixels) of `item_handles[..count]` without building or encoding
/// paint/glyph/hit/a11y arrays, writing each row's height into `out_heights_px[..count]`. Returns
/// `count` when every item measured cleanly, or `0` if any item failed flat measurement.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn c_upb_measure_eager_row_heights(
    viewport_ptr: i64,
    item_handles: *const i64,
    count: i32,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: u8,
    dark: u8,
    native_text_parity: u8,
    out_heights_px: *mut i32,
) -> i32 {
    if viewport_ptr == 0 || item_handles.is_null() || out_heights_px.is_null() || count <= 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let items = std::slice::from_raw_parts(item_handles, count as usize);
    let out = std::slice::from_raw_parts_mut(out_heights_px, count as usize);
    for h in out.iter_mut() {
        *h = -1;
    }
    let run = std::panic::AssertUnwindSafe(|| {
        viewport_measure_eager_row_heights(
            viewport,
            viewport_ptr,
            items,
            width_px,
            density,
            font_scale,
            is_rtl != 0,
            dark != 0,
            native_text_parity != 0,
            out,
        ) as i32
    });
    std::panic::catch_unwind(run).unwrap_or(0)
}

/// The fallback bits recorded for `item` when its flat scene build failed after classification, or
/// `0`.
#[no_mangle]
pub unsafe extern "C" fn c_upb_get_flat_downgraded(viewport_ptr: i64, item: i64) -> i32 {
    if viewport_ptr == 0 {
        return 0;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let run = std::panic::AssertUnwindSafe(|| {
        let tree_guard = viewport.render_tree.load();
        tree_guard.as_ref().map_or(0, |tree| viewport.flex_solve_cache.flat_downgraded(tree, item))
    });
    std::panic::catch_unwind(run).unwrap_or(0) as i32
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_width_px(ptr: i64) -> i32 {
    unsafe { flat_scene_ref(ptr) }.map_or(0, |s| s.width_px)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_height_px(ptr: i64) -> i32 {
    unsafe { flat_scene_ref(ptr) }.map_or(0, |s| s.height_px)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_diff_mask(prev_ptr: i64, new_ptr: i64) -> i32 {
    let (Some(prev), Some(next)) =
        (unsafe { flat_scene_ref(prev_ptr) }, unsafe { flat_scene_ref(new_ptr) })
    else {
        return FLAT_DIFF_ALL;
    };
    flat_scene_diff_mask_refs(prev, next)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_changed_strings_mask(prev_ptr: i64, new_ptr: i64) -> i64 {
    let (Some(prev), Some(next)) =
        (unsafe { flat_scene_ref(prev_ptr) }, unsafe { flat_scene_ref(new_ptr) })
    else {
        return -1;
    };
    flat_scene_changed_strings_mask_refs(prev, next)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_string_hash(ptr: i64, index: i32) -> i64 {
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return 0 };
    flat_scene_string_hash(scene, index)
}

#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_array_length(ptr: i64, kind: i32) -> i32 {
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
    flat_scene_array_length(scene, kind)
}

/// Copies int array `kind` into `out` (capacity `cap`). Returns the number of ints copied, `-2`
/// when `cap` is too small, or `-1` on a null scene/buffer or unknown kind.
#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_copy_ints(
    ptr: i64,
    kind: i32,
    out: *mut i32,
    cap: i32,
) -> i32 {
    if out.is_null() || cap < 0 {
        return -1;
    }
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
    let Some(ints) = flat_scene_ints(scene, kind) else { return -1 };
    let Ok(len) = i32::try_from(ints.len()) else { return -1 };
    if cap < len {
        return -2;
    }
    if len > 0 {
        std::ptr::copy_nonoverlapping(ints.as_ptr(), out, len as usize);
    }
    len
}

/// Copies the interleaved glyph positions into `out` (capacity `cap`). Returns the number of
/// floats copied, `-2` when `cap` is too small, or `-1` on a null scene/buffer.
#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_copy_floats(ptr: i64, out: *mut f32, cap: i32) -> i32 {
    if out.is_null() || cap < 0 {
        return -1;
    }
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
    let positions = &scene.glyph_positions;
    let Ok(len) = i32::try_from(positions.len()) else { return -1 };
    if cap < len {
        return -2;
    }
    if len > 0 {
        std::ptr::copy_nonoverlapping(positions.as_ptr(), out, len as usize);
    }
    len
}

/// Returns a borrowed UTF-8 byte pointer for `scene.strings[index]` (valid while `ptr` is alive)
/// and writes its byte length to `*out_len`, or returns null if `ptr` is null or `index` is out of
/// bounds.
#[no_mangle]
pub unsafe extern "C" fn c_upb_flat_scene_string_slice(
    ptr: i64,
    index: i32,
    out_len: *mut usize,
) -> *const u8 {
    if !out_len.is_null() {
        *out_len = 0;
    }
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return std::ptr::null() };
    let Some(s) = usize::try_from(index).ok().and_then(|i| scene.strings.get(i)) else {
        return std::ptr::null();
    };
    if !out_len.is_null() {
        *out_len = s.len();
    }
    s.as_ptr()
}

// ---------------------------------------------------------------------------
// Anti-aliased TrueType vector glyph outline rasterizer for headless tests
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct OutlineEdge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

struct OutlineEdgeCollector {
    gx: f32,
    gy: f32,
    scale: f32,
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    edges: Vec<OutlineEdge>,
}

impl OutlineEdgeCollector {
    fn new(gx: f32, gy: f32, scale: f32) -> Self {
        Self {
            gx,
            gy,
            scale,
            start_x: gx,
            start_y: gy,
            cur_x: gx,
            cur_y: gy,
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
            edges: Vec::with_capacity(48),
        }
    }

    #[inline]
    fn push_line_to(&mut self, sx: f32, sy: f32) {
        if (sy - self.cur_y).abs() > 1e-5 {
            self.min_x = self.min_x.min(self.cur_x).min(sx);
            self.max_x = self.max_x.max(self.cur_x).max(sx);
            self.min_y = self.min_y.min(self.cur_y).min(sy);
            self.max_y = self.max_y.max(self.cur_y).max(sy);
            self.edges.push(OutlineEdge { x0: self.cur_x, y0: self.cur_y, x1: sx, y1: sy });
        }
        self.cur_x = sx;
        self.cur_y = sy;
    }
}

impl rustybuzz::ttf_parser::OutlineBuilder for OutlineEdgeCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        let sx = self.gx + x * self.scale;
        let sy = self.gy - y * self.scale;
        self.start_x = sx;
        self.start_y = sy;
        self.cur_x = sx;
        self.cur_y = sy;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let sx = self.gx + x * self.scale;
        let sy = self.gy - y * self.scale;
        self.push_line_to(sx, sy);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0x = self.cur_x;
        let p0y = self.cur_y;
        let p1x = self.gx + x1 * self.scale;
        let p1y = self.gy - y1 * self.scale;
        let p2x = self.gx + x * self.scale;
        let p2y = self.gy - y * self.scale;
        const STEPS: usize = 8;
        for i in 1..=STEPS {
            let t = (i as f32) / (STEPS as f32);
            let mt = 1.0 - t;
            let qx = mt * mt * p0x + 2.0 * mt * t * p1x + t * t * p2x;
            let qy = mt * mt * p0y + 2.0 * mt * t * p1y + t * t * p2y;
            self.push_line_to(qx, qy);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0x = self.cur_x;
        let p0y = self.cur_y;
        let p1x = self.gx + x1 * self.scale;
        let p1y = self.gy - y1 * self.scale;
        let p2x = self.gx + x2 * self.scale;
        let p2y = self.gy - y2 * self.scale;
        let p3x = self.gx + x * self.scale;
        let p3y = self.gy - y * self.scale;
        const STEPS: usize = 12;
        for i in 1..=STEPS {
            let t = (i as f32) / (STEPS as f32);
            let mt = 1.0 - t;
            let cx = mt * mt * mt * p0x
                + 3.0 * mt * mt * t * p1x
                + 3.0 * mt * t * t * p2x
                + t * t * t * p3x;
            let cy = mt * mt * mt * p0y
                + 3.0 * mt * mt * t * p1y
                + 3.0 * mt * t * t * p2y
                + t * t * t * p3y;
            self.push_line_to(cx, cy);
        }
    }

    fn close(&mut self) {
        let sx = self.start_x;
        let sy = self.start_y;
        self.push_line_to(sx, sy);
    }
}

#[inline]
fn blend_argb_over(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let inv_sa = 255 - sa;
    let da = (dst >> 24) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let out_a = sa + (da * inv_sa + 127) / 255;
    let out_r = (sr * sa + dr * inv_sa + 127) / 255;
    let out_g = (sg * sa + dg * inv_sa + 127) / 255;
    let out_b = (sb * sa + db * inv_sa + 127) / 255;
    (out_a.min(255) << 24) | (out_r.min(255) << 16) | (out_g.min(255) << 8) | out_b.min(255)
}

fn rasterize_collected_edges(
    collector: &OutlineEdgeCollector,
    bold_extra: f32,
    fg_argb: u32,
    pixels: &mut [u32],
    canvas_w: i32,
    canvas_h: i32,
    coverage_buf: &mut Vec<f32>,
    crossings_buf: &mut Vec<(f32, i32)>,
) {
    if collector.edges.is_empty() || !collector.min_x.is_finite() {
        return;
    }
    let x0 = (collector.min_x.floor() as i32).max(0).min(canvas_w);
    let x1 = ((collector.max_x + bold_extra).ceil() as i32).max(0).min(canvas_w);
    let y0 = (collector.min_y.floor() as i32).max(0).min(canvas_h);
    let y1 = (collector.max_y.ceil() as i32).max(0).min(canvas_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let row_w = (x1 - x0) as usize;
    let base_alpha = ((fg_argb >> 24) & 0xFF) as f32;
    let rgb_mask = fg_argb & 0x00FF_FFFF;

    for py in y0..y1 {
        coverage_buf.clear();
        coverage_buf.resize(row_w, 0.0);

        for sub_y in 0..4 {
            let sy = (py as f32) + ((sub_y as f32) + 0.5) * 0.25;
            crossings_buf.clear();
            for e in &collector.edges {
                if e.y0 <= sy && e.y1 > sy {
                    let t = (sy - e.y0) / (e.y1 - e.y0);
                    crossings_buf.push((e.x0 + t * (e.x1 - e.x0), 1));
                } else if e.y1 <= sy && e.y0 > sy {
                    let t = (sy - e.y1) / (e.y0 - e.y1);
                    crossings_buf.push((e.x1 + t * (e.x0 - e.x1), -1));
                }
            }
            if crossings_buf.len() < 2 {
                continue;
            }
            crossings_buf
                .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut winding = 0i32;
            let mut span_start = 0.0f32;
            for &(ix, dir) in crossings_buf.iter() {
                if winding == 0 {
                    span_start = ix;
                }
                winding += dir;
                if winding == 0 {
                    let sx0 = span_start.max(x0 as f32);
                    let sx1 = (ix + bold_extra).min(x1 as f32);
                    if sx1 > sx0 {
                        let p_start = (sx0.floor() as i32).clamp(x0, x1 - 1);
                        let p_end = ((sx1.ceil() as i32) - 1).clamp(x0, x1 - 1);
                        for px in p_start..=p_end {
                            let left = (px as f32).max(sx0);
                            let right = ((px + 1) as f32).min(sx1);
                            if right > left {
                                coverage_buf[(px - x0) as usize] += (right - left) * 0.25;
                            }
                        }
                    }
                }
            }
        }

        let row_offset = (py as usize) * (canvas_w as usize) + (x0 as usize);
        for (i, &cov) in coverage_buf.iter().enumerate() {
            let c = cov.clamp(0.0, 1.0);
            if c > (1.0 / 255.0) {
                let a = (base_alpha * c).round().clamp(1.0, 255.0) as u32;
                let src = (a << 24) | rgb_mask;
                let dst_idx = row_offset + i;
                pixels[dst_idx] = blend_argb_over(pixels[dst_idx], src);
            }
        }
    }
}

/// Rasterizes `glyph_count` positioned glyphs of `font_id` at `font_size_px` onto the ARGB8888
/// buffer `out_pixels[..canvas_w * canvas_h]`. Returns the number of glyphs processed, or `0`
/// if `font_id` has no outline face.
#[allow(clippy::too_many_arguments)]
pub unsafe fn rasterize_fast_text_glyphs(
    font_id: i32,
    font_size_px: f32,
    fg_argb: u32,
    style_flags: u32,
    dx: f32,
    dy: f32,
    glyph_ids_ptr: *const i32,
    glyph_positions_ptr: *const f32,
    glyph_count: i32,
    out_pixels: *mut u32,
    canvas_w: i32,
    canvas_h: i32,
) -> i32 {
    if out_pixels.is_null()
        || glyph_ids_ptr.is_null()
        || glyph_positions_ptr.is_null()
        || glyph_count <= 0
        || canvas_w <= 0
        || canvas_h <= 0
        || !font_size_px.is_finite()
        || font_size_px <= 0.0
        || (fg_argb >> 24) == 0
    {
        return 0;
    }
    let count = glyph_count as usize;
    let Some(pixel_len) = (canvas_w as usize).checked_mul(canvas_h as usize) else {
        return 0;
    };
    let glyph_ids = std::slice::from_raw_parts(glyph_ids_ptr, count);
    let glyph_positions = std::slice::from_raw_parts(glyph_positions_ptr, count * 2);
    let pixels = std::slice::from_raw_parts_mut(out_pixels, pixel_len);

    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::with_loaded_font(font_id, |entry| {
            let face = entry.face.as_ref()?;
            let scale = font_size_px / (entry.upem.max(1) as f32);
            let fake_bold = (style_flags & (crate::fast_text::DECORATION_FAKE_BOLD as u32)) != 0;
            let bold_extra = if fake_bold { (font_size_px * 0.035).clamp(0.35, 1.25) } else { 0.0 };
            let mut coverage_buf = Vec::with_capacity(64);
            let mut crossings_buf = Vec::with_capacity(32);
            let mut processed = 0i32;

            for i in 0..count {
                let gid = rustybuzz::ttf_parser::GlyphId(glyph_ids[i] as u16);
                let gx = dx + glyph_positions[i * 2];
                let gy = dy + glyph_positions[i * 2 + 1];
                let mut collector = OutlineEdgeCollector::new(gx, gy, scale);
                if face.outline_glyph(gid, &mut collector).is_some() {
                    rasterize_collected_edges(
                        &collector,
                        bold_extra,
                        fg_argb,
                        pixels,
                        canvas_w,
                        canvas_h,
                        &mut coverage_buf,
                        &mut crossings_buf,
                    );
                }
                processed += 1;
            }
            Some(processed)
        })
        .flatten()
        .unwrap_or(0)
    });
    std::panic::catch_unwind(run).unwrap_or(0)
}

/// Shapes and rasterizes a UTF-8 string `text_ptr[..text_len]` directly onto `out_pixels` using
/// `FastText`'s loaded TrueType faces (with automatic per-character fallback across registered
/// fonts). Used for `<Input>` values/placeholders and standalone text labels.
#[allow(clippy::too_many_arguments)]
pub unsafe fn rasterize_fast_text_string(
    text_ptr: *const u8,
    text_len: usize,
    family_code: i32,
    weight: i32,
    italic: u8,
    font_size_px: f32,
    fg_argb: u32,
    x: f32,
    y: f32,
    max_w: f32,
    max_h: f32,
    out_pixels: *mut u32,
    canvas_w: i32,
    canvas_h: i32,
) -> i32 {
    if text_ptr.is_null()
        || text_len == 0
        || out_pixels.is_null()
        || canvas_w <= 0
        || canvas_h <= 0
        || !font_size_px.is_finite()
        || font_size_px <= 0.0
        || (fg_argb >> 24) == 0
    {
        return 0;
    }
    let Ok(text) = std::str::from_utf8(std::slice::from_raw_parts(text_ptr, text_len)) else {
        return 0;
    };
    let Some(pixel_len) = (canvas_w as usize).checked_mul(canvas_h as usize) else {
        return 0;
    };
    let pixels = std::slice::from_raw_parts_mut(out_pixels, pixel_len);

    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::ensure_headless_fonts();
        let Ok(mgr) = crate::fast_text::font_manager().read() else {
            return 0;
        };
        let fam = family_code.clamp(0, 255) as u8;
        let w = weight.clamp(100, 900) as u16;
        let ital = italic != 0;
        let Some(primary) = mgr.select_font(fam, w, ital) else {
            return 0;
        };
        if primary.face.is_none() {
            return 0;
        }

        let ascender_px = (primary.ascender_norm * font_size_px).max(font_size_px * 0.78);
        let line_h_px = (font_size_px * 1.25).max(font_size_px + 2.0);
        let wrap_w = if max_w > 0.0 { max_w } else { canvas_w as f32 };
        let limit_y = if max_h > 0.0 { y + max_h + line_h_px * 0.5 } else { canvas_h as f32 };
        let mut coverage_buf = Vec::with_capacity(64);
        let mut crossings_buf = Vec::with_capacity(32);
        let mut cur_y = y;
        let mut drawn = 0i32;

        for raw_line in text.split('\n') {
            if cur_y + font_size_px * 0.5 > limit_y {
                break;
            }
            let mut cur_x = x;
            for (word_idx, word) in raw_line.split_whitespace().enumerate() {
                let prefix_space = if word_idx > 0 { font_size_px * 0.27 } else { 0.0 };
                // Pick the best loaded face covering `word` (primary first, then any loaded face).
                let chosen = if crate::fast_text::face_covers(primary, word) {
                    primary
                } else {
                    mgr.fonts
                        .iter()
                        .find(|f| f.face.is_some() && crate::fast_text::face_covers(f, word))
                        .unwrap_or(primary)
                };
                let Some(face) = chosen.face.as_ref() else {
                    continue;
                };
                let scale = font_size_px / (chosen.upem.max(1) as f32);
                let fake_bold = w >= 600 && chosen.needs_synthetic_bold();
                let bold_extra =
                    if fake_bold { (font_size_px * 0.035).clamp(0.35, 1.25) } else { 0.0 };

                let mut buf = rustybuzz::UnicodeBuffer::new();
                buf.push_str(word);
                let glyph_buf = rustybuzz::shape(face, &[], buf);
                let infos = glyph_buf.glyph_infos();
                let positions = glyph_buf.glyph_positions();
                let word_w: f32 = positions.iter().map(|p| (p.x_advance as f32) * scale).sum();

                if cur_x > x && (cur_x + prefix_space + word_w) > (x + wrap_w) {
                    cur_x = x;
                    cur_y += line_h_px;
                    if cur_y + font_size_px * 0.5 > limit_y {
                        break;
                    }
                } else {
                    cur_x += prefix_space;
                }

                let baseline_y = cur_y + ascender_px;
                let mut pen_x = cur_x;
                for (info, pos) in infos.iter().zip(positions.iter()) {
                    let gx = pen_x + (pos.x_offset as f32) * scale;
                    let gy = baseline_y - (pos.y_offset as f32) * scale;
                    let gid = rustybuzz::ttf_parser::GlyphId(info.glyph_id as u16);
                    let mut collector = OutlineEdgeCollector::new(gx, gy, scale);
                    if face.outline_glyph(gid, &mut collector).is_some() {
                        rasterize_collected_edges(
                            &collector,
                            bold_extra,
                            fg_argb,
                            pixels,
                            canvas_w,
                            canvas_h,
                            &mut coverage_buf,
                            &mut crossings_buf,
                        );
                    }
                    pen_x += (pos.x_advance as f32) * scale;
                    drawn += 1;
                }
                cur_x = pen_x;
            }
            cur_y += line_h_px;
        }
        drawn
    });
    std::panic::catch_unwind(run).unwrap_or(0)
}
