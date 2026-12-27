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

//! FastText and FlatScene JNI entry points over the arena-backed render tree.

use super::*;
use crate::jni_bridge::{
    bytes_to_jbytearray, jarray_len_nonneg, jstring_to_rust_string, report_jni_failure,
    rust_str_to_jstring,
};

/// FastText's bidi level of each UTF-16 unit of `text` in a layout of direction `rtl`, for the
/// device parity test's comparison with the platform's ICU bidi. Null on failure.
#[no_mangle]
pub unsafe extern "system" fn upb_fast_text_bidi_levels<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    text: jni::objects::JString<'local>,
    rtl: jboolean,
) -> jni::sys::jbyteArray {
    if text.as_raw().is_null() {
        return std::ptr::null_mut();
    }
    let text = jstring_to_rust_string(&mut env, text);
    if text.is_empty() {
        return bytes_to_jbytearray(&mut env, &[]);
    }
    let run = std::panic::AssertUnwindSafe(|| crate::fast_text::bidi_levels_utf16(&text, rtl != 0));
    let Ok(levels) = std::panic::catch_unwind(run) else {
        return std::ptr::null_mut();
    };
    bytes_to_jbytearray(&mut env, &levels)
}

/// Mirrors `PerfFlags.fastTextFontFallback` and the default locale list (comma separated
/// BCP 47 tags) into FastText, installing the platform font fallback resolver (`AFontMatcher`)
/// when turning it on. Returns whether per-cluster font fallback is now possible: the flag is on
/// and a resolver is installed.
#[no_mangle]
pub unsafe extern "system" fn upb_set_fast_text_font_fallback<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    enabled: jboolean,
    locale_tags: jni::objects::JString<'local>,
) -> jboolean {
    let tags = jstring_to_rust_string(&mut env, locale_tags);
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::set_default_locale(&tags);
        let installed = enabled != 0 && crate::fast_text::install_platform_font_fallback_resolver();
        crate::fast_text::set_font_fallback_enabled(enabled != 0);
        installed
    });
    jboolean::from(std::panic::catch_unwind(run).unwrap_or(false))
}

/// Sets how FastText advances glyphs to match the platform's text measurement (0 rounded, 1
/// FreeType grid-fitted at the integer ppem, 2 linear), as the host probed it with a `Paint`.
#[no_mangle]
pub unsafe extern "system" fn upb_set_fast_text_glyph_advance_mode<'local>(
    _env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    mode: jint,
) {
    use crate::fast_text::GlyphAdvanceMode;
    let mode = match mode {
        1 => GlyphAdvanceMode::GridFit,
        2 => GlyphAdvanceMode::Linear,
        _ => GlyphAdvanceMode::Rounded,
    };
    let _ = std::panic::catch_unwind(|| crate::fast_text::set_glyph_advance_mode(mode));
}

/// The font file of FastText face `font_id` as `"<ttc index>\t<weight>\t<italic 0|1>\t<path>"`,
/// or null: how the host builds the platform `Font` for a face it did not register (a font
/// fallback face).
#[no_mangle]
pub unsafe extern "system" fn upb_fast_text_font_file<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    font_id: jint,
) -> jni::sys::jstring {
    let run = std::panic::AssertUnwindSafe(|| crate::fast_text::font_file_info(font_id));
    let Some((path, ttc_index, weight, italic)) = std::panic::catch_unwind(run).ok().flatten()
    else {
        return std::ptr::null_mut();
    };
    rust_str_to_jstring(&mut env, &format!("{ttc_index}\t{weight}\t{}\t{path}", u8::from(italic)))
}

#[no_mangle]
pub unsafe extern "system" fn upb_register_fast_text_font<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    path: jni::objects::JString<'local>,
    ttc_index: jint,
    family_code: jint,
    weight: jint,
    italic: jboolean,
    is_fallback: jboolean,
) -> jint {
    let path_str = jstring_to_rust_string(&mut env, path);
    if path_str.is_empty() {
        return -1;
    }
    let run = std::panic::AssertUnwindSafe(|| {
        crate::fast_text::register_font(
            &path_str,
            ttc_index.max(0) as u32,
            family_code.clamp(0, 255) as u8,
            weight.clamp(100, 900) as u16,
            italic != 0,
            is_fallback != 0,
        )
    });
    std::panic::catch_unwind(run).unwrap_or(-1)
}

critical_nav!(
    #[allow(clippy::too_many_arguments)]
    fn upb_measure_fast_text(
        viewport_handle: jlong,
        handle: jlong,
        typo_lo: jlong,
        typo_hi: jlong,
        max_lines: jint,
        letter_spacing_sp: jni::sys::jfloat,
        min_width_px: jint,
        max_width_px: jint,
        density: jni::sys::jfloat,
        font_scale: jni::sys::jfloat,
        is_rtl: jboolean,
    ) -> jlong {
        let run = std::panic::AssertUnwindSafe(|| {
            with_tree(viewport_handle, |tree| {
                crate::fast_text::measure_tree_node_fast_text(
                    viewport_handle,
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
);

critical_nav!(
    fn upb_set_fast_text_solve_context(
        viewport_handle: jlong,
        density: jni::sys::jfloat,
        font_scale: jni::sys::jfloat,
        enabled: jboolean,
    ) -> () {
        let run = std::panic::AssertUnwindSafe(|| {
            crate::fast_text::set_solve_context(viewport_handle, density, font_scale, enabled != 0);
        });
        let _ = std::panic::catch_unwind(run);
    }
);

critical_nav!(
    fn upb_fast_text_hit_test(
        viewport_handle: jlong,
        handle: jlong,
        x_px: jni::sys::jfloat,
        y_px: jni::sys::jfloat,
    ) -> jint {
        let run = std::panic::AssertUnwindSafe(|| {
            with_tree(viewport_handle, |tree| {
                crate::fast_text::fast_text_hit_test(viewport_handle, tree, handle, x_px, y_px)
            })
            .unwrap_or(-1)
        });
        // `run_ref`s are `styled_runs` indices or `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i`
        // (`0x8000_0000 | i`), which fit a 32-bit `jint` bit-pattern (`-1` when no run is hit).
        let r = std::panic::catch_unwind(run).unwrap_or(-1);
        if r < 0 || r > i64::from(u32::MAX) {
            -1
        } else {
            (r as u32) as jint
        }
    }
);

#[no_mangle]
pub unsafe extern "system" fn upb_fetch_fast_text_glyphs<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    handle: jlong,
    out_runs: jni::objects::JIntArray<'local>,
    out_glyphs: jni::objects::JIntArray<'local>,
    out_positions: jni::objects::JFloatArray<'local>,
) -> jint {
    let Some(runs_cap) = jarray_len_nonneg(&mut env, &out_runs, "get_array_length(out_runs)")
    else {
        return -1;
    };
    let Some(glyphs_cap) = jarray_len_nonneg(&mut env, &out_glyphs, "get_array_length(out_glyphs)")
    else {
        return -1;
    };
    let Some(pos_cap) =
        jarray_len_nonneg(&mut env, &out_positions, "get_array_length(out_positions)")
    else {
        return -1;
    };
    let runs_cap = runs_cap as usize;
    let glyphs_cap = glyphs_cap as usize;
    let pos_cap = pos_cap as usize;
    let res = crate::fast_text::with_cached_node_fast_text_glyphs(
        viewport_handle,
        handle,
        |runs, base_fg_argb, glyphs, positions| -> jint {
            let run_count = runs.len();
            let glyph_count = glyphs.len();
            if run_count > 0x7FFF || glyph_count > 0xFFFF {
                return -1;
            }
            let needed_run_ints = run_count * crate::fast_text::INTS_PER_POSITIONED_RUN;
            if runs_cap < needed_run_ints || glyphs_cap < glyph_count || pos_cap < glyph_count * 2 {
                return -2;
            }
            if run_count > 0 {
                let mut flat_runs = [0i32; 64 * crate::fast_text::INTS_PER_POSITIONED_RUN];
                let mut heap_runs: Vec<i32>;
                let run_slice: &mut [i32] = if needed_run_ints <= flat_runs.len() {
                    &mut flat_runs[..needed_run_ints]
                } else {
                    heap_runs = vec![0i32; needed_run_ints];
                    &mut heap_runs[..]
                };
                for (i, r) in runs.iter().enumerate() {
                    let base = i * crate::fast_text::INTS_PER_POSITIONED_RUN;
                    run_slice[base] = r.font_id;
                    run_slice[base + 1] = r.size_px_bits;
                    run_slice[base + 2] = if r.fg_argb != 0 { r.fg_argb } else { base_fg_argb };
                    run_slice[base + 3] = r.bg_argb;
                    run_slice[base + 4] = r.decoration_flags;
                    run_slice[base + 5] = r.start_glyph;
                    run_slice[base + 6] = r.glyph_count;
                    run_slice[base + 7] = r.start_x_bits;
                    run_slice[base + 8] = r.end_x_bits;
                    run_slice[base + 9] = r.baseline_y_bits;
                }
                if let Err(e) = env.set_int_array_region(&out_runs, 0, run_slice) {
                    report_jni_failure(&mut env, "set_int_array_region(out_runs)", &e);
                    return -1;
                }
            }
            if glyph_count > 0 {
                if let Err(e) = env.set_int_array_region(&out_glyphs, 0, glyphs) {
                    report_jni_failure(&mut env, "set_int_array_region(out_glyphs)", &e);
                    return -1;
                }
                if let Err(e) = env.set_float_array_region(&out_positions, 0, positions) {
                    report_jni_failure(&mut env, "set_float_array_region(out_positions)", &e);
                    return -1;
                }
            }
            ((run_count as i32) << 16) | (glyph_count as i32)
        },
    );
    res.unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "system" fn upb_set_template_archetypes_enabled(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    enabled: jboolean,
) {
    crate::upb_parser::set_template_archetypes_enabled(enabled != 0);
}

#[no_mangle]
pub unsafe extern "system" fn upb_clear_template_archetype_cache(
    _env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
) {
    crate::upb_parser::clear_template_archetype_cache();
}

// ---------------------------------------------------------------------------
// Flat-canvas scenes (`com.google.aetherux.render.FlatSceneBridge`)
// ---------------------------------------------------------------------------

pub use crate::flat_scene::{
    flat_scene_array_length, flat_scene_changed_strings_mask_refs, flat_scene_diff_mask_refs,
    flat_scene_ints, flat_scene_pack_meta, flat_scene_ref, flat_scene_string_hash,
    last_flat_scene_fallback, set_last_flat_scene_fallback, viewport_flat_scene,
    viewport_measure_eager_row_heights, SceneArc, FLAT_ARRAY_A11Y_NODES, FLAT_ARRAY_GLYPH_IDS,
    FLAT_ARRAY_GLYPH_POSITIONS, FLAT_ARRAY_GLYPH_RUNS, FLAT_ARRAY_HIT_REGIONS,
    FLAT_ARRAY_HYBRID_MOUNTS, FLAT_ARRAY_LOGGED_NODES, FLAT_ARRAY_PAINT_OPS, FLAT_ARRAY_STRINGS,
    FLAT_DIFF_A11Y_NODES, FLAT_DIFF_ALL, FLAT_DIFF_GLYPH_IDS, FLAT_DIFF_GLYPH_POSITIONS,
    FLAT_DIFF_GLYPH_RUNS, FLAT_DIFF_HIT_REGIONS, FLAT_DIFF_HYBRID_MOUNTS, FLAT_DIFF_LOGGED_NODES,
    FLAT_DIFF_PAINT_OPS, FLAT_DIFF_STRINGS,
};

/// Builds (or takes from the viewport's solve cache) the flat-canvas scene of
/// list item `item` laid out at `width_px`. Returns an owned snapshot pointer
/// for the `nativeFlatScene*` readers, to be freed with
/// `nativeReleaseFlatScene`, or 0 when the item must render through Compose;
/// `nativeFlatSceneLastFallback` then returns why. Call on one thread per
/// viewport (the UI thread or one prefetch thread): FastText's caches are
/// thread-local.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_build_flat_scene<'local>(
    _env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item: jlong,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
    active_handle: jlong,
) -> jlong {
    use crate::flat_scene::SCENE_FALLBACK_LAYOUT;
    let run = std::panic::AssertUnwindSafe(|| {
        crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
            viewport_flat_scene(
                viewport,
                viewport_handle,
                item,
                width_px,
                density,
                font_scale,
                is_rtl != 0,
                dark != 0,
                native_text_parity != 0,
                active_handle,
            )
        })
        .unwrap_or(Err(crate::flat_scene::SCENE_FALLBACK_STALE))
    });
    let result = std::panic::catch_unwind(run).unwrap_or(Err(SCENE_FALLBACK_LAYOUT));
    let (ptr, reasons) = match result {
        Ok(scene) => (Box::into_raw(Box::new(scene)) as jlong, 0),
        Err(reasons) => (0, reasons),
    };
    set_last_flat_scene_fallback(reasons);
    ptr
}

/// Builds, diffs, and swaps a flat scene in a single JNI call.
///
/// When `item` is [`crate::upb_node_tree::INVALID_NODE_HANDLE`], builds the viewport's root node.
/// On success, frees `prev_ptr` (when non-zero), writes 4 `jlong`s into `out_meta`:
/// - `out_meta[0] = ((width_px as i64) << 32) | (height_px as u32 as i64)`
/// - `out_meta[1] = (diff_mask as u32 as i64) | ((strings.len() as i64) << 32)`
/// - `out_meta[2] = changed_strings_mask`
/// - `out_meta[3] = ((a11y_nodes.len() * INTS_PER_A11Y_NODE) as i64) | (((tree_revision as u32) as
///   i64) << 32)`
/// and returns the new `SceneArc` pointer. On fallback, leaves `prev_ptr` untouched, stores the
/// fallback bits in `LAST_FLAT_SCENE_FALLBACK`, and returns `0`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_build_and_diff_flat_scene<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item: jlong,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
    active_handle: jlong,
    prev_ptr: jlong,
    out_meta: jni::objects::JLongArray<'local>,
) -> jlong {
    use crate::flat_scene::{SCENE_FALLBACK_LAYOUT, SCENE_FALLBACK_STALE};
    let run = std::panic::AssertUnwindSafe(|| {
        crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
            viewport_flat_scene(
                viewport,
                viewport_handle,
                item,
                width_px,
                density,
                font_scale,
                is_rtl != 0,
                dark != 0,
                native_text_parity != 0,
                active_handle,
            )
        })
        .unwrap_or(Err(SCENE_FALLBACK_STALE))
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
            if !out_meta.as_raw().is_null() {
                if let Err(e) = env.set_long_array_region(&out_meta, 0, &meta) {
                    report_jni_failure(&mut env, "set_long_array_region(out_meta)", &e);
                }
            }
            let new_ptr = Box::into_raw(Box::new(scene)) as jlong;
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
/// `new_ptr`), writes `[packed_size, diff_mask | (strings_len << 32), changed_strings_mask,
/// a11y_ints_len | (tree_revision << 32)]` into `out_meta`, and returns `diff_mask`.
#[no_mangle]
pub unsafe extern "system" fn upb_diff_and_swap_flat_scene<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    prev_ptr: jlong,
    new_ptr: jlong,
    out_meta: jni::objects::JLongArray<'local>,
) -> jint {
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
    if !out_meta.as_raw().is_null() {
        if let Err(e) = env.set_long_array_region(&out_meta, 0, &meta) {
            report_jni_failure(&mut env, "set_long_array_region(out_meta)", &e);
        }
    }
    if prev_ptr != 0 && prev_ptr != new_ptr {
        drop(unsafe { Box::from_raw(prev_ptr as *mut SceneArc) });
    }
    diff_mask
}

#[allow(clippy::too_many_arguments)]
fn prefetch_flat_scenes_impl<'local>(
    env: &mut JNIEnv<'local>,
    viewport_handle: jlong,
    item_handles: &jni::objects::JLongArray<'local>,
    from: jint,
    to: jint,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
    mut urls_out: Option<&mut Vec<std::sync::Arc<str>>>,
) -> jint {
    let Some(len) = jarray_len_nonneg(env, item_handles, "get_array_length(item_handles)") else {
        return 0;
    };
    let from = from.clamp(0, len);
    let to = to.clamp(from, len);
    if from == to {
        return 0;
    }
    let mut items = vec![0 as jlong; (to - from) as usize];
    if env.get_long_array_region(item_handles, from, &mut items).is_err() {
        let _ = env.exception_clear();
        return 0;
    }
    let mut built = 0;
    for item in items {
        let run = std::panic::AssertUnwindSafe(|| {
            crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
                viewport_flat_scene(
                    viewport,
                    viewport_handle,
                    item,
                    width_px,
                    density,
                    font_scale,
                    is_rtl != 0,
                    dark != 0,
                    native_text_parity != 0,
                    crate::upb_node_tree::INVALID_NODE_HANDLE,
                )
                .ok()
            })
        });
        match std::panic::catch_unwind(run) {
            Ok(Some(Some(scene))) => {
                built += 1;
                if let Some(out) = urls_out.as_deref_mut() {
                    scene.collect_image_urls(out, crate::flat_scene::MAX_PREFETCH_IMAGE_URLS);
                }
            }
            Ok(Some(None)) | Err(_) => {}
            // The viewport closed.
            Ok(None) => break,
        }
    }
    built
}

/// Builds and caches the scenes of `item_handles[from..to)` on the calling
/// thread (one dedicated prefetch thread per list: FastText's caches are
/// thread-local). Returns how many items have a scene (built or already
/// cached). Stops early when the viewport closes. The scenes are kept in the
/// viewport's cache, so a later `nativeBuildFlatScene` with the same
/// arguments returns them without building.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_prefetch_flat_scenes<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item_handles: jni::objects::JLongArray<'local>,
    from: jint,
    to: jint,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
) -> jint {
    prefetch_flat_scenes_impl(
        &mut env,
        viewport_handle,
        &item_handles,
        from,
        to,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity,
        None,
    )
}

/// Like [`upb_prefetch_flat_scenes`], storing the built/cached scene count in `out_built[0]` (when
/// non-null and length >= 1) and returning a NUL-separated UTF-8 byte array of distinct
/// `OP_DRAW_IMAGE_SLOT` URLs across those scenes (or null when none).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_prefetch_flat_scenes_with_urls<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item_handles: jni::objects::JLongArray<'local>,
    from: jint,
    to: jint,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
    out_built: jni::objects::JIntArray<'local>,
) -> jni::sys::jbyteArray {
    let mut urls = Vec::new();
    let built = prefetch_flat_scenes_impl(
        &mut env,
        viewport_handle,
        &item_handles,
        from,
        to,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity,
        Some(&mut urls),
    );
    if !out_built.as_raw().is_null() {
        let len = match env.get_array_length(&out_built) {
            Ok(n) => n,
            Err(_) => {
                let _ = env.exception_clear();
                0
            }
        };
        if len >= 1 && env.set_int_array_region(&out_built, 0, &[built]).is_err() {
            let _ = env.exception_clear();
        }
    }
    let encoded = crate::flat_scene::encode_nul_urls(&urls);
    if encoded.is_empty() {
        return std::ptr::null_mut();
    }
    match env.byte_array_from_slice(&encoded) {
        Ok(arr) => arr.into_raw(),
        Err(_) => {
            let _ = env.exception_clear();
            std::ptr::null_mut()
        }
    }
}

/// Measures the height in device pixels of `item_handles[from..to)` laid out at `width_px`,
/// writing the result into `out_heights_px[0..to-from)` (`-1` when an item cannot be laid out
/// flat). Returns how many items succeeded (`>= 0`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn upb_measure_eager_row_heights<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item_handles: jni::objects::JLongArray<'local>,
    from: jint,
    to: jint,
    width_px: jint,
    density: jni::sys::jfloat,
    font_scale: jni::sys::jfloat,
    is_rtl: jboolean,
    dark: jboolean,
    native_text_parity: jboolean,
    out_heights_px: jni::objects::JIntArray<'local>,
) -> jint {
    let Some(len) = jarray_len_nonneg(&mut env, &item_handles, "get_array_length(item_handles)")
    else {
        return 0;
    };
    let Some(out_len) =
        jarray_len_nonneg(&mut env, &out_heights_px, "get_array_length(out_heights_px)")
    else {
        return 0;
    };
    let from = from.clamp(0, len);
    let to = to.clamp(from, len).min(from.saturating_add(out_len));
    if from == to {
        return 0;
    }
    let count = (to - from) as usize;
    let mut items = vec![0 as jlong; count];
    if env.get_long_array_region(&item_handles, from, &mut items).is_err() {
        let _ = env.exception_clear();
        return 0;
    }
    let mut heights = vec![-1 as jint; count];
    let run = std::panic::AssertUnwindSafe(|| {
        crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
            viewport_measure_eager_row_heights(
                viewport,
                viewport_handle,
                &items,
                width_px,
                density,
                font_scale,
                is_rtl != 0,
                dark != 0,
                native_text_parity != 0,
                &mut heights,
            ) as jint
        })
    });
    let measured = match std::panic::catch_unwind(run) {
        Ok(Some(n)) => n,
        _ => return 0,
    };
    if env.set_int_array_region(&out_heights_px, 0, &heights).is_err() {
        let _ = env.exception_clear();
        return 0;
    }
    measured
}

/// The fallback bits recorded for `item` when its flat scene build failed
/// after classification (text FastText cannot lay out, paint or layout the
/// flat path cannot reproduce), or 0. The host renders such an item with
/// Compose. The record is dropped by an edit on, under or above the item, an
/// environment or token change, or a font registration.
#[no_mangle]
pub unsafe extern "system" fn upb_get_flat_downgraded<'local>(
    _env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    viewport_handle: jlong,
    item: jlong,
) -> jint {
    let run = std::panic::AssertUnwindSafe(|| {
        crate::jni_bridge::with_viewport(viewport_handle, |viewport| {
            let tree_guard = viewport.render_tree.load();
            tree_guard
                .as_ref()
                .map_or(0, |tree| viewport.flex_solve_cache.flat_downgraded(tree, item))
        })
        .unwrap_or(0)
    });
    std::panic::catch_unwind(run).unwrap_or(0) as jint
}

critical_nav!(
    /// The fallback bits of this thread's last `nativeBuildFlatScene`
    /// (`FLAT_REASON_*` | `SCENE_FALLBACK_*`), or 0 when it built a scene.
    fn upb_flat_scene_last_fallback() -> jint {
        last_flat_scene_fallback() as jint
    }
);

critical_nav!(
    /// Frees a `nativeBuildFlatScene` pointer. 0 is ignored.
    fn upb_release_flat_scene(ptr: jlong) -> () {
        if ptr != 0 {
            // SAFETY: `ptr` came from `Box::into_raw` in `upb_build_flat_scene`
            // and the caller releases it once.
            drop(unsafe { Box::from_raw(ptr as *mut SceneArc) });
        }
    }
);

critical_nav!(
    fn upb_flat_scene_width_px(ptr: jlong) -> jint {
        unsafe { flat_scene_ref(ptr) }.map_or(0, |s| s.width_px)
    }
);

critical_nav!(
    fn upb_flat_scene_height_px(ptr: jlong) -> jint {
        unsafe { flat_scene_ref(ptr) }.map_or(0, |s| s.height_px)
    }
);

critical_nav!(
    /// Bitmask (`1 << FLAT_ARRAY_*`) of arrays that differ between `prev_ptr`
    /// and `new_ptr`, or `FLAT_DIFF_ALL` if either pointer is null. Returns 0
    /// when both pointers refer to identical scene contents.
    fn upb_flat_scene_diff_mask(prev_ptr: jlong, new_ptr: jlong) -> jint {
        let (Some(prev), Some(next)) =
            (unsafe { flat_scene_ref(prev_ptr) }, unsafe { flat_scene_ref(new_ptr) })
        else {
            return FLAT_DIFF_ALL;
        };
        flat_scene_diff_mask_refs(prev, next)
    }
);

critical_nav!(
    /// Bitmask (`1 << i` for `i < 64`) of string-table entries in `new_ptr`
    /// that differ from `prev_ptr` at the same index, or `-1` (`u64::MAX`)
    /// when `new_ptr` has more than 64 strings or either pointer is null.
    fn upb_flat_scene_changed_strings_mask(prev_ptr: jlong, new_ptr: jlong) -> jlong {
        let (Some(prev), Some(next)) =
            (unsafe { flat_scene_ref(prev_ptr) }, unsafe { flat_scene_ref(new_ptr) })
        else {
            return -1;
        };
        flat_scene_changed_strings_mask_refs(prev, next)
    }
);

critical_nav!(
    /// Non-zero 64-bit FNV-1a content hash of entry `index` in `ptr`'s string
    /// table, or 0 when `ptr` is null or `index` is out of bounds.
    fn upb_flat_scene_string_hash(ptr: jlong, index: jint) -> jlong {
        let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return 0 };
        flat_scene_string_hash(scene, index)
    }
);

critical_nav!(
    /// Length of array `kind` (`FLAT_ARRAY_*`): ints, floats or strings; -1
    /// for an unknown kind or a null scene.
    fn upb_flat_scene_array_length(ptr: jlong, kind: jint) -> jint {
        let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
        flat_scene_array_length(scene, kind)
    }
);

/// Copies int array `kind` into the head of `out`. Returns the number of ints
/// copied, -2 when `out` is too small (size it with
/// `nativeFlatSceneArrayLength`), or -1 on a null scene, an unknown kind or a
/// JNI failure.
#[no_mangle]
pub unsafe extern "system" fn upb_flat_scene_copy_ints<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    ptr: jlong,
    kind: jint,
    out: jni::objects::JIntArray<'local>,
) -> jint {
    let Some(cap) = jarray_len_nonneg(&mut env, &out, "get_array_length(out ints)") else {
        return -1;
    };
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
    let Some(ints) = flat_scene_ints(scene, kind) else { return -1 };
    let Ok(len) = jint::try_from(ints.len()) else { return -1 };
    if cap < len {
        return -2;
    }
    if len > 0 {
        if let Err(e) = env.set_int_array_region(&out, 0, &ints) {
            report_jni_failure(&mut env, "set_int_array_region(out ints)", &e);
            return -1;
        }
    }
    len
}

/// Copies the glyph positions into the head of `out`; as
/// [`upb_flat_scene_copy_ints`].
#[no_mangle]
pub unsafe extern "system" fn upb_flat_scene_copy_floats<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    ptr: jlong,
    out: jni::objects::JFloatArray<'local>,
) -> jint {
    let Some(cap) = jarray_len_nonneg(&mut env, &out, "get_array_length(out floats)") else {
        return -1;
    };
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return -1 };
    let positions = &scene.glyph_positions;
    let Ok(len) = jint::try_from(positions.len()) else { return -1 };
    if cap < len {
        return -2;
    }
    if len > 0 {
        if let Err(e) = env.set_float_array_region(&out, 0, positions) {
            report_jni_failure(&mut env, "set_float_array_region(out floats)", &e);
            return -1;
        }
    }
    len
}

/// Entry `index` of the scene's string table, or null.
#[no_mangle]
pub unsafe extern "system" fn upb_flat_scene_string<'local>(
    mut env: JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    ptr: jlong,
    index: jint,
) -> jni::sys::jstring {
    let Some(scene) = (unsafe { flat_scene_ref(ptr) }) else { return std::ptr::null_mut() };
    let Some(s) = usize::try_from(index).ok().and_then(|i| scene.strings.get(i)) else {
        return std::ptr::null_mut();
    };
    rust_str_to_jstring(&mut env, s)
}

/// The natives of `com.google.aetherux.render.FlatSceneBridge`.
pub fn flat_scene_methods() -> Vec<(&'static str, &'static str, *mut std::ffi::c_void)> {
    vec![
        ("nativeBuildFlatScene", "(JJIFFZZZJ)J", upb_build_flat_scene as *mut std::ffi::c_void),
        (
            "nativeBuildAndDiffFlatScene",
            "(JJIFFZZZJJ[J)J",
            upb_build_and_diff_flat_scene as *mut std::ffi::c_void,
        ),
        (
            "nativeDiffAndSwapFlatScene",
            "(JJ[J)I",
            upb_diff_and_swap_flat_scene as *mut std::ffi::c_void,
        ),
        (
            "nativeFlatSceneLastFallback",
            "()I",
            upb_flat_scene_last_fallback as *mut std::ffi::c_void,
        ),
        ("nativeReleaseFlatScene", "(J)V", upb_release_flat_scene as *mut std::ffi::c_void),
        (
            "nativePrefetchFlatScenes",
            "(J[JIIIFFZZZ)I",
            upb_prefetch_flat_scenes as *mut std::ffi::c_void,
        ),
        (
            "nativePrefetchFlatScenesWithUrls",
            "(J[JIIIFFZZZ[I)[B",
            upb_prefetch_flat_scenes_with_urls as *mut std::ffi::c_void,
        ),
        (
            "nativeMeasureEagerRowHeights",
            "(J[JIIIFFZZZ[I)I",
            upb_measure_eager_row_heights as *mut std::ffi::c_void,
        ),
        ("nativeGetFlatDowngraded", "(JJ)I", upb_get_flat_downgraded as *mut std::ffi::c_void),
        ("nativeFlatSceneWidthPx", "(J)I", upb_flat_scene_width_px as *mut std::ffi::c_void),
        ("nativeFlatSceneHeightPx", "(J)I", upb_flat_scene_height_px as *mut std::ffi::c_void),
        ("nativeFlatSceneDiffMask", "(JJ)I", upb_flat_scene_diff_mask as *mut std::ffi::c_void),
        (
            "nativeFlatSceneChangedStringsMask",
            "(JJ)J",
            upb_flat_scene_changed_strings_mask as *mut std::ffi::c_void,
        ),
        ("nativeFlatSceneStringHash", "(JI)J", upb_flat_scene_string_hash as *mut std::ffi::c_void),
        (
            "nativeFlatSceneArrayLength",
            "(JI)I",
            upb_flat_scene_array_length as *mut std::ffi::c_void,
        ),
        ("nativeFlatSceneCopyInts", "(JI[I)I", upb_flat_scene_copy_ints as *mut std::ffi::c_void),
        (
            "nativeFlatSceneCopyFloats",
            "(J[F)I",
            upb_flat_scene_copy_floats as *mut std::ffi::c_void,
        ),
        (
            "nativeFlatSceneString",
            "(JI)Ljava/lang/String;",
            upb_flat_scene_string as *mut std::ffi::c_void,
        ),
    ]
}

#[cfg(test)]
mod flat_scene_thread_tests {
    use super::*;
    use crate::flat_scene::FlatSceneSnapshot;
    use crate::upb_node_tree::flat_coverage as fc;
    use crate::upb_node_tree::{copy_node_shallow, TreeEdit, INVALID_NODE_HANDLE};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    const ITEMS: usize = 12;

    /// `nativeBuildFlatScene`'s body for `item` of the viewport behind
    /// `handle`; `None` once the handle is closed.
    fn build(handle: jlong, item: jlong) -> Option<Result<Arc<FlatSceneSnapshot>, u32>> {
        crate::jni_bridge::with_viewport(handle, |vp| {
            viewport_flat_scene(
                vp,
                handle,
                item,
                720,
                2.0,
                1.0,
                false,
                false,
                false,
                INVALID_NODE_HANDLE,
            )
        })
    }

    fn item_handles(handle: jlong) -> Vec<jlong> {
        crate::jni_bridge::with_viewport(handle, |vp| {
            let tree = vp.render_tree.load_full().expect("a published tree");
            (0..ITEMS).map(|i| tree.find_by_id(&format!("c{i}"))).collect()
        })
        .expect("an open viewport")
    }

    /// A prefetch thread builds through the viewport handle while the UI
    /// thread builds, publishes edit batches and finally closes the handle,
    /// as `upb_prefetch_flat_scenes`, `nativeBuildFlatScene`,
    /// `publish_edits` and `nativeViewportStateDestroy` do. The cached
    /// scenes match a fresh viewport's after the edits; the prefetch loop
    /// stops at the close, and the viewport is freed once it has.
    #[test]
    fn prefetch_survives_edits_and_a_concurrent_close() {
        let vp = Arc::new(crate::AetherHostState::new());
        vp.render_tree.store(Some(Arc::new(fc::heterogeneous_feed(ITEMS))));
        let weak = Arc::downgrade(&vp);
        let handle = crate::jni_bridge::insert_viewport_for_test(vp);
        let items = item_handles(handle);

        let started = Arc::new(AtomicBool::new(false));
        let builds = Arc::new(AtomicUsize::new(0));
        let prefetch = {
            let (items, started, builds) = (items.clone(), started.clone(), builds.clone());
            std::thread::spawn(move || loop {
                for &item in &items {
                    match build(handle, item) {
                        Some(Ok(_)) => {
                            builds.fetch_add(1, Ordering::Relaxed);
                            started.store(true, Ordering::Release);
                        }
                        Some(Err(bits)) => panic!("item {item}: fallback {bits:#x}"),
                        None => return,
                    }
                }
            })
        };
        while !started.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        for round in 0..6 {
            let id = format!("c{}_title", round * 2 % ITEMS);
            let value = "An edited title that wraps ".repeat(round + 1);
            crate::jni_bridge::with_viewport(handle, |vp| {
                vp.publish_edits(|tree| {
                    let title = tree.find_by_id(&id);
                    let mut edited = copy_node_shallow(tree.node(title).unwrap());
                    edited.set_text_value(&value);
                    vec![TreeEdit::ReplaceNode { handle: title, node: edited }]
                });
            });
            for &item in &items {
                build(handle, item).unwrap().unwrap();
            }
        }

        // Every scene the viewport returns now equals a fresh viewport's
        // build of the same tree.
        let tree = crate::jni_bridge::with_viewport(handle, |vp| vp.render_tree.load_full())
            .flatten()
            .unwrap();
        let fresh_vp = Arc::new(crate::AetherHostState::new());
        fresh_vp.render_tree.store(Some(tree));
        let fresh = crate::jni_bridge::insert_viewport_for_test(fresh_vp);
        for &item in &items {
            let cached = build(handle, item).unwrap().unwrap();
            let expected = build(fresh, item).unwrap().unwrap();
            let cached =
                FlatSceneSnapshot { tree_revision: expected.tree_revision, ..(*cached).clone() };
            assert_eq!(cached, *expected, "item {item}");
        }
        crate::jni_bridge::destroy_viewport_for_test(fresh);

        crate::jni_bridge::destroy_viewport_for_test(handle);
        prefetch.join().expect("the prefetch thread panicked");
        assert!(builds.load(Ordering::Relaxed) > 0);
        assert!(build(handle, items[0]).is_none(), "a closed handle builds nothing");
        assert!(weak.upgrade().is_none(), "the viewport is freed after the last build");
    }
}
