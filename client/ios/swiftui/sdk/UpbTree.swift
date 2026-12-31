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

import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// `UpbNode` is generated into `UpbNode.swift` as a single `let handle: Int64` value type.
extension UpbNode: @unchecked Sendable {}

// Direct C ABI symbols implemented in `core/src/c_node_tree.rs`.
// Calling via `@_silgen_name` bypasses UniFFI boxing and marshalling, matching
// Android's `@CriticalNative` register-passed calling convention.

@_silgen_name("c_upb_tree_root")
internal func c_upb_tree_root(_ viewportPtr: Int64) -> Int64

@_silgen_name("c_upb_tree_node_count")
internal func c_upb_tree_node_count(_ viewportPtr: Int64) -> Int32

@_silgen_name("c_upb_tree_generation")
internal func c_upb_tree_generation(_ viewportPtr: Int64) -> Int32

@_silgen_name("c_upb_tree_revision")
internal func c_upb_tree_revision(_ viewportPtr: Int64) -> Int64

@_silgen_name("c_upb_tree_needs_compaction")
internal func c_upb_tree_needs_compaction(_ viewportPtr: Int64) -> UInt8

/// Returns 1 when a compaction was published (every handle is then stale).
@discardableResult
@_silgen_name("c_upb_tree_compact")
internal func c_upb_tree_compact(_ viewportPtr: Int64) -> UInt8

@_silgen_name("c_upb_tree_child_count")
internal func c_upb_tree_child_count(_ viewportPtr: Int64, _ handle: Int64) -> Int32

@_silgen_name("c_upb_tree_child")
internal func c_upb_tree_child(_ viewportPtr: Int64, _ handle: Int64, _ index: Int32) -> Int64

@_silgen_name("c_upb_tree_parent")
internal func c_upb_tree_parent(_ viewportPtr: Int64, _ handle: Int64) -> Int64

@_silgen_name("c_upb_tree_index_in_parent")
internal func c_upb_tree_index_in_parent(_ viewportPtr: Int64, _ handle: Int64) -> Int32

@_silgen_name("c_upb_tree_logged_parent")
internal func c_upb_tree_logged_parent(_ viewportPtr: Int64, _ handle: Int64) -> Int64

@_silgen_name("c_upb_tree_logged_sibling_index")
internal func c_upb_tree_logged_sibling_index(_ viewportPtr: Int64, _ handle: Int64) -> Int32

@_silgen_name("c_upb_tree_is_valid")
internal func c_upb_tree_is_valid(_ viewportPtr: Int64, _ handle: Int64) -> UInt8

@_silgen_name("c_upb_tree_hover_style")
internal func c_upb_tree_hover_style(_ viewportPtr: Int64, _ handle: Int64) -> Int64

@_silgen_name("c_upb_tree_active_style")
internal func c_upb_tree_active_style(_ viewportPtr: Int64, _ handle: Int64) -> Int64

/// `UpbNodeTree::state_style`: the handle whose style is the node's with active mask `mask`
/// (`StyleState` bits), cumulative; the node itself for a mask it styles no state of.
@_silgen_name("c_upb_tree_state_style")
internal func c_upb_tree_state_style(_ viewportPtr: Int64, _ handle: Int64, _ mask: UInt32)
  -> Int64

/// `UpbNodeTree::interaction_states`: the `StyleState` bits the node styles (0 when stale).
@_silgen_name("c_upb_tree_interaction_states")
internal func c_upb_tree_interaction_states(_ viewportPtr: Int64, _ handle: Int64) -> UInt32

/// `UpbNodeTree::style_ref`: writes the facet ids `[layout, text, paint]` (0 = none) with active
/// mask `mask` to `outIds` (three `UInt32`s) and returns 1; 0 (nothing written) for a stale
/// handle.
@_silgen_name("c_upb_tree_style_ref")
internal func c_upb_tree_style_ref(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ mask: UInt32,
  _ outIds: UnsafeMutablePointer<UInt32>?
) -> UInt8

/// `AetherHostState::take_dirty_phases`: writes the `StylePhase` bits of each of the `len`
/// handles to `outPhases` (unknown handles: `StylePhase.all`) and forgets them. Returns the
/// count written, 0 on failure (treat every handle as all-phase).
@_silgen_name("c_upb_viewport_take_dirty_phases")
internal func c_upb_viewport_take_dirty_phases(
  _ viewportPtr: Int64,
  _ handles: UnsafePointer<Int64>?,
  _ len: Int,
  _ outPhases: UnsafeMutablePointer<UInt8>?
) -> Int

@_silgen_name("c_upb_tree_render_flags")
internal func c_upb_tree_render_flags(_ viewportPtr: Int64, _ handle: Int64) -> UInt64

@_silgen_name("c_upb_tree_edge_kinds")
internal func c_upb_tree_edge_kinds(_ viewportPtr: Int64, _ handle: Int64) -> UInt64

/// The core's cooperative memory-pressure handler (`aether_core_trim_memory`): 1 = light (regex
/// cache, script GC), 2 = moderate / backgrounded (also template archetypes, pre-derived layouts,
/// unpinned entities, the script VM thread), 3 = critical (also the entity rollback stack).
@_silgen_name("c_upb_trim_memory")
internal func c_upb_trim_memory(_ level: UInt32)

@_silgen_name("c_upb_trim_events_total")
internal func c_upb_trim_events_total() -> UInt64

@_silgen_name("c_upb_tree_subtree_flat_mode")
internal func c_upb_tree_subtree_flat_mode(_ viewportPtr: Int64, _ handle: Int64) -> Int32

@_silgen_name("c_upb_tree_subtree_flat_reasons")
internal func c_upb_tree_subtree_flat_reasons(_ viewportPtr: Int64, _ handle: Int64) -> UInt32
/// `1` when the `TEXT` node at `handle` takes its color from `ancestor` (its own color unset and no
/// node between them setting one), so the ancestor's hover / pressed color reaches it.
@_silgen_name("c_upb_tree_takes_text_color_from")
internal func c_upb_tree_takes_text_color_from(
  _ viewportPtr: Int64, _ handle: Int64, _ ancestor: Int64
) -> UInt8

/// The node whose text-color transition (§17.3) animates `handle`'s color: `handle`, an ancestor
/// it inherits its color from, or `-1` when none (`UpbNodeTree::text_color_transition_source`).
@_silgen_name("c_upb_tree_text_color_transition_source")
internal func c_upb_tree_text_color_transition_source(_ viewportPtr: Int64, _ handle: Int64)
  -> Int64

@_silgen_name("c_upb_tree_typo_lo")
internal func c_upb_tree_typo_lo(_ viewportPtr: Int64, _ handle: Int64) -> UInt64

@_silgen_name("c_upb_tree_typo_hi")
internal func c_upb_tree_typo_hi(_ viewportPtr: Int64, _ handle: Int64) -> UInt64

@_silgen_name("c_upb_tree_text_typography")
internal func c_upb_tree_text_typography(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outLo: UnsafeMutablePointer<UInt64>?,
  _ outHi: UnsafeMutablePointer<UInt64>?
)

@_silgen_name("c_upb_viewport_has_state_derivation")
internal func c_upb_viewport_has_state_derivation(_ viewportPtr: Int64) -> UInt8

@_silgen_name("c_upb_viewport_apply_changed_key")
internal func c_upb_viewport_apply_changed_key(
  _ viewportPtr: Int64,
  _ keyPtr: UnsafePointer<UInt8>?,
  _ keyLen: Int,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int64

@_silgen_name("c_upb_viewport_take_changed_handles")
internal func c_upb_viewport_take_changed_handles(
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int

/// `c_upb_viewport_apply_changed_key` for several keys reconciled in one pass, passed as one UTF-8
/// buffer of NUL-separated keys. Same buffer contract; -1 when not handled.
@_silgen_name("c_upb_viewport_apply_changed_keys")
internal func c_upb_viewport_apply_changed_keys(
  _ viewportPtr: Int64,
  _ keysPtr: UnsafePointer<UInt8>?,
  _ keysLen: Int,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int64

/// Applies serialized `TreePatches` (or a `LayoutResponse` envelope carrying `tree_patches` and
/// optional `route_styles` / `state_delta`) against `viewportPtr`, writing changed node handles
/// into `outBuf` with the same overflow contract as `c_upb_viewport_apply_changed_keys`.
@_silgen_name("c_upb_viewport_apply_tree_patches")
internal func c_upb_viewport_apply_tree_patches(
  _ viewportPtr: Int64,
  _ patchesPtr: UnsafePointer<UInt8>?,
  _ patchesLen: Int,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int64

/// The template archetype cache (`upb_parser::set_template_archetypes_enabled`), read when a
/// layout is parsed. Only flips the switch; `c_upb_clear_template_archetype_cache` drops the cache.
@_silgen_name("c_upb_set_template_archetypes_enabled")
internal func c_upb_set_template_archetypes_enabled(_ enabled: UInt8)

@_silgen_name("c_upb_template_archetypes_enabled")
internal func c_upb_template_archetypes_enabled() -> UInt8

@_silgen_name("c_upb_clear_template_archetype_cache")
internal func c_upb_clear_template_archetype_cache()

/// Structural fingerprint and node count of each of `count` item subtrees
/// (`UpbNodeTree::item_topology`); returns `count`, or 0 for a null viewport.
@_silgen_name("c_upb_tree_item_topologies")
internal func c_upb_tree_item_topologies(
  _ viewportPtr: Int64,
  _ handles: UnsafePointer<Int64>?,
  _ count: Int,
  _ outHashes: UnsafeMutablePointer<UInt64>?,
  _ outCounts: UnsafeMutablePointer<UInt32>?
) -> Int

/// Stamp of the copy-on-write overlay backing `handle`: changes whenever an update re-merges the
/// node in place (same handle, new content); 0 while unpatched or for an invalid handle.
@_silgen_name("c_upb_tree_node_edit_stamp")
internal func c_upb_tree_node_edit_stamp(_ viewportPtr: Int64, _ handle: Int64) -> UInt64

@_silgen_name("c_upb_color_scheme_is_dark")
internal func c_upb_color_scheme_is_dark() -> UInt8

/// Whether the core's active color scheme is dark (`AetherHostState.applyColorScheme(dark:)`).
@inline(__always)
public func upbColorSchemeIsDark() -> Bool {
  c_upb_color_scheme_is_dark() != 0
}

@_silgen_name("c_upb_high_contrast_is_on")
internal func c_upb_high_contrast_is_on() -> UInt8

/// Whether the core's high contrast is on (`AetherHostState.applyContrast(high:)`).
@inline(__always)
public func upbHighContrastIsOn() -> Bool {
  c_upb_high_contrast_is_on() != 0
}

// ---------------------------------------------------------------------------
// FastText C ABI (`FastText.swift`)
// ---------------------------------------------------------------------------

@_silgen_name("c_upb_register_fast_text_font")
internal func c_upb_register_fast_text_font(
  _ pathPtr: UnsafePointer<UInt8>?,
  _ pathLen: Int,
  _ ttcIndex: Int32,
  _ familyCode: Int32,
  _ weight: Int32,
  _ italic: UInt8,
  _ isFallback: UInt8
) -> Int32

/// `core/src/flat_icon.rs`: icons lay out at their registered symbol frames (1) or in square
/// boxes (0).
@_silgen_name("c_aether_set_icon_symbol_metrics_mode")
internal func c_aether_set_icon_symbol_metrics_mode(_ on: UInt8)

/// `core/src/flat_icon.rs`: icon `name` at CSS weight `weight` has a frame of `widthPerPt` x
/// `heightPerPt` per point of size.
@_silgen_name("c_aether_register_icon_symbol_metrics")
internal func c_aether_register_icon_symbol_metrics(
  _ namePtr: UnsafePointer<UInt8>?,
  _ nameLen: Int,
  _ weight: Int32,
  _ widthPerPt: Float,
  _ heightPerPt: Float
)

@_silgen_name("c_aether_app_fonts_encoded")
internal func c_aether_app_fonts_encoded(
  _ outPtr: UnsafeMutablePointer<UInt8>?,
  _ outCap: Int
) -> Int

@_silgen_name("c_aether_app_fonts_generation")
internal func c_aether_app_fonts_generation() -> UInt64

/// Opt-in fallback over registered fallback faces, for hosts without a platform font matcher.
/// Apple platforms use CoreText and never call it; declared to keep the C ABI and
/// Swift symbol sets in step.
@_silgen_name("c_aether_install_registered_font_fallback")
internal func c_aether_install_registered_font_fallback() -> UInt8

@_silgen_name("c_aether_register_app_font_face")
internal func c_aether_register_app_font_face(
  _ pathPtr: UnsafePointer<UInt8>?,
  _ pathLen: Int,
  _ familyPtr: UnsafePointer<UInt8>?,
  _ familyLen: Int,
  _ weight: Int32,
  _ maxWeight: Int32,
  _ italic: UInt8
) -> Int32

@_silgen_name("c_upb_resolve_ttc_index")
internal func c_upb_resolve_ttc_index(
  _ pathPtr: UnsafePointer<UInt8>?,
  _ pathLen: Int,
  _ psPtr: UnsafePointer<UInt8>?,
  _ psLen: Int
) -> Int32

@_silgen_name("c_upb_measure_fast_text")
internal func c_upb_measure_fast_text(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ typoLo: Int64,
  _ typoHi: Int64,
  _ maxLines: Int32,
  _ letterSpacingSp: Float,
  _ minWidthPx: Int32,
  _ maxWidthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8
) -> Int64

@_silgen_name("c_upb_set_fast_text_solve_context")
internal func c_upb_set_fast_text_solve_context(
  _ viewportPtr: Int64,
  _ density: Float,
  _ fontScale: Float,
  _ enabled: UInt8
)

@_silgen_name("c_upb_fetch_fast_text_glyphs")
internal func c_upb_fetch_fast_text_glyphs(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outRuns: UnsafeMutablePointer<Int32>?,
  _ runsCap: Int32,
  _ outGlyphs: UnsafeMutablePointer<Int32>?,
  _ glyphsCap: Int32,
  _ outPositions: UnsafeMutablePointer<Float>?,
  _ posCap: Int32
) -> Int32

@_silgen_name("c_upb_fast_text_hit_test")
internal func c_upb_fast_text_hit_test(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ xPx: Float,
  _ yPx: Float
) -> Int32

@_silgen_name("c_upb_set_fast_text_font_fallback")
internal func c_upb_set_fast_text_font_fallback(
  _ enabled: UInt8,
  _ localePtr: UnsafePointer<UInt8>?,
  _ localeLen: Int
) -> UInt8

@_silgen_name("c_upb_set_fast_text_glyph_advance_mode")
internal func c_upb_set_fast_text_glyph_advance_mode(_ mode: Int32)

@_silgen_name("c_upb_fast_text_font_file")
internal func c_upb_fast_text_font_file(
  _ fontId: Int32,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int32
) -> Int32

@_silgen_name("c_upb_fast_text_bidi_levels")
internal func c_upb_fast_text_bidi_levels(
  _ textPtr: UnsafePointer<UInt8>?,
  _ textLen: Int,
  _ rtl: UInt8,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int32
) -> Int32

// ---------------------------------------------------------------------------
// FlatScene C ABI (`FlatScene.swift`)
// ---------------------------------------------------------------------------

@_silgen_name("c_upb_build_flat_scene")
internal func c_upb_build_flat_scene(
  _ viewportPtr: Int64,
  _ item: Int64,
  _ widthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8,
  _ dark: UInt8,
  _ nativeTextParity: UInt8,
  _ activeHandle: Int64
) -> Int64

@_silgen_name("c_upb_build_and_diff_flat_scene")
internal func c_upb_build_and_diff_flat_scene(
  _ viewportPtr: Int64,
  _ item: Int64,
  _ widthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8,
  _ dark: UInt8,
  _ nativeTextParity: UInt8,
  _ activeHandle: Int64,
  _ prevPtr: Int64,
  _ outMeta4: UnsafeMutablePointer<Int64>?
) -> Int64

@_silgen_name("c_upb_diff_and_swap_flat_scene")
internal func c_upb_diff_and_swap_flat_scene(
  _ prevPtr: Int64,
  _ newPtr: Int64,
  _ outMeta4: UnsafeMutablePointer<Int64>?
) -> Int32

@_silgen_name("c_upb_flat_scene_last_fallback")
internal func c_upb_flat_scene_last_fallback() -> Int32

@_silgen_name("c_upb_release_flat_scene")
internal func c_upb_release_flat_scene(_ ptr: Int64)

@_silgen_name("c_upb_release_flat_scenes")
internal func c_upb_release_flat_scenes(
  _ ptrs: UnsafePointer<Int64>?,
  _ count: Int32
)

@_silgen_name("c_upb_prefetch_flat_scenes")
internal func c_upb_prefetch_flat_scenes(
  _ viewportPtr: Int64,
  _ itemHandles: UnsafePointer<Int64>?,
  _ count: Int32,
  _ widthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8,
  _ dark: UInt8,
  _ nativeTextParity: UInt8
) -> Int32

@_silgen_name("c_upb_prefetch_flat_scenes_with_urls")
internal func c_upb_prefetch_flat_scenes_with_urls(
  _ viewportPtr: Int64,
  _ itemHandles: UnsafePointer<Int64>?,
  _ count: Int32,
  _ widthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8,
  _ dark: UInt8,
  _ nativeTextParity: UInt8,
  _ outUrls: UnsafeMutablePointer<UInt8>?,
  _ outUrlsCap: Int32,
  _ outUrlsLen: UnsafeMutablePointer<Int32>?
) -> Int32

@_silgen_name("c_upb_measure_eager_row_heights")
internal func c_upb_measure_eager_row_heights(
  _ viewportPtr: Int64,
  _ itemHandles: UnsafePointer<Int64>?,
  _ count: Int32,
  _ widthPx: Int32,
  _ density: Float,
  _ fontScale: Float,
  _ isRtl: UInt8,
  _ dark: UInt8,
  _ nativeTextParity: UInt8,
  _ outHeightsPx: UnsafeMutablePointer<Int32>?
) -> Int32

@_silgen_name("c_upb_get_flat_downgraded")
internal func c_upb_get_flat_downgraded(_ viewportPtr: Int64, _ item: Int64) -> Int32

@_silgen_name("c_upb_flat_scene_width_px")
internal func c_upb_flat_scene_width_px(_ ptr: Int64) -> Int32

@_silgen_name("c_upb_flat_scene_height_px")
internal func c_upb_flat_scene_height_px(_ ptr: Int64) -> Int32

@_silgen_name("c_upb_flat_scene_diff_mask")
internal func c_upb_flat_scene_diff_mask(_ prevPtr: Int64, _ newPtr: Int64) -> Int32

@_silgen_name("c_upb_flat_scene_changed_strings_mask")
internal func c_upb_flat_scene_changed_strings_mask(_ prevPtr: Int64, _ newPtr: Int64) -> Int64

@_silgen_name("c_upb_flat_scene_string_hash")
internal func c_upb_flat_scene_string_hash(_ ptr: Int64, _ index: Int32) -> Int64

@_silgen_name("c_upb_flat_scene_array_length")
internal func c_upb_flat_scene_array_length(_ ptr: Int64, _ kind: Int32) -> Int32

@_silgen_name("c_upb_flat_scene_copy_ints")
internal func c_upb_flat_scene_copy_ints(
  _ ptr: Int64,
  _ kind: Int32,
  _ out: UnsafeMutablePointer<Int32>?,
  _ cap: Int32
) -> Int32

@_silgen_name("c_upb_flat_scene_copy_floats")
internal func c_upb_flat_scene_copy_floats(
  _ ptr: Int64,
  _ out: UnsafeMutablePointer<Float>?,
  _ cap: Int32
) -> Int32

@_silgen_name("c_upb_flat_scene_string_slice")
internal func c_upb_flat_scene_string_slice(
  _ ptr: Int64,
  _ index: Int32,
  _ outLen: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>?

@_silgen_name("c_upb_viewport_set_repeater_window")
internal func c_upb_viewport_set_repeater_window(_ viewportPtr: Int64, _ window: Int64)

@_silgen_name("c_upb_viewport_repeater_pending")
internal func c_upb_viewport_repeater_pending(_ viewportPtr: Int64, _ nodeHandle: Int64) -> Int64

/// The shared lazy-scroll plan of `scrollView`, packed as `plan_lazy_scroll_packed` in
/// `core/src/lazy_scroll_host.rs` documents. Writes up to `bufCap` longs and returns the full
/// length (retry with that size when it exceeds `bufCap`); 0 for a null viewport.
/// `hostOverrides`: 1 = STACK builder overridden, 2 = EACH builder overridden.
@_silgen_name("c_upb_tree_plan_lazy_scroll")
internal func c_upb_tree_plan_lazy_scroll(
  _ viewportPtr: Int64,
  _ scrollView: Int64,
  _ isVirtualized: UInt8,
  _ hostOverrides: UInt32,
  _ viewportWidthDp: Float,
  _ viewportHeightDp: Float,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int

/// `c_upb_tree_plan_lazy_scroll` into a right-sized array, or nil for a null viewport.
internal func upbPlanLazyScrollPacked(
  vp: Int64, scrollView: Int64, isVirtualized: Bool, hostOverrides: UInt32,
  viewportWidthDp: Float, viewportHeightDp: Float
) -> [Int64]? {
  var buf = [Int64](repeating: 0, count: 256)
  for _ in 0..<2 {
    let cap = buf.count
    let len = buf.withUnsafeMutableBufferPointer {
      c_upb_tree_plan_lazy_scroll(
        vp, scrollView, isVirtualized ? 1 : 0, hostOverrides, viewportWidthDp, viewportHeightDp,
        $0.baseAddress, cap)
    }
    if len == 0 { return nil }
    if len <= cap { return Array(buf.prefix(len)) }
    buf = [Int64](repeating: 0, count: len)
  }
  return nil
}

@_silgen_name("c_upb_viewport_materialize_repeater")
internal func c_upb_viewport_materialize_repeater(
  _ viewportPtr: Int64,
  _ nodeHandle: Int64,
  _ more: Int64,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int64

@_silgen_name("c_upb_viewport_reveal_id")
internal func c_upb_viewport_reveal_id(
  _ viewportPtr: Int64,
  _ targetPtr: UnsafePointer<UInt8>?,
  _ targetLen: Int,
  _ lookahead: Int64,
  _ outBuf: UnsafeMutablePointer<Int64>?,
  _ bufCap: Int
) -> Int64

@_silgen_name("c_upb_svg_animation_info")
internal func c_upb_svg_animation_info(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outIsAnimated: UnsafeMutablePointer<UInt8>?,
  _ outTargetFps: UnsafeMutablePointer<Int32>?
)

@_silgen_name("c_upb_eval_svg_display_list")
internal func c_upb_eval_svg_display_list(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ targetWidth: Float,
  _ targetHeight: Float,
  _ tSec: Double,
  _ dtSec: Double,
  _ pointerX: Double,
  _ pointerY: Double,
  _ pointerDown: UInt8,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_canvas_2d_info")
internal func c_upb_canvas_2d_info(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outWidth: UnsafeMutablePointer<Float>?,
  _ outHeight: UnsafeMutablePointer<Float>?,
  _ outAnimate: UnsafeMutablePointer<UInt8>?,
  _ outTargetFps: UnsafeMutablePointer<Int32>?
)

@_silgen_name("c_upb_eval_canvas_display_list")
internal func c_upb_eval_canvas_display_list(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ width: Double,
  _ height: Double,
  _ dpr: Double,
  _ tSec: Double,
  _ dtSec: Double,
  _ pointerX: Double,
  _ pointerY: Double,
  _ pointerDown: UInt8,
  _ isTrusted: UInt8,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_take_stashed_display_list")
internal func c_upb_take_stashed_display_list(
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_set_canvas_animating")
public func c_upb_set_canvas_animating(_ animating: UInt8)

public typealias CMeasureTextCallback =
  @convention(c) (
    UnsafePointer<UInt8>?,
    Int,
    Float,
    UInt16,
    UInt8,
    UnsafePointer<UInt8>?,
    Int,
    UnsafeMutablePointer<Float>?
  ) -> UInt8

@_silgen_name("c_upb_register_measure_text_callback")
public func c_upb_register_measure_text_callback(_ cb: CMeasureTextCallback?)

// Precomputed 64-bit `render_flags` bitmask constants (mirrored from `core/src/upb_node_tree.rs`).
public let STYLE_MASK_PADDING: UInt64 = 1 << 0
public let STYLE_MASK_MARGIN: UInt64 = 1 << 1
public let STYLE_MASK_RADIUS: UInt64 = 1 << 2
public let STYLE_MASK_BORDER: UInt64 = 1 << 3
public let STYLE_MASK_BORDER_SIDES: UInt64 = 1 << 4
public let STYLE_MASK_OUTLINE: UInt64 = 1 << 5
public let STYLE_MASK_BOX_SHADOWS: UInt64 = 1 << 6
public let STYLE_MASK_TRANSFORM: UInt64 = 1 << 7
public let STYLE_MASK_INSET: UInt64 = 1 << 8
public let STYLE_MASK_TEXT_STYLE: UInt64 = 1 << 9
public let STYLE_MASK_BACKGROUND_GRADIENT: UInt64 = 1 << 10

public let RENDER_FLAG_HAS_SIZE_CONSTRAINTS: UInt64 = 1 << 11
public let RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX: UInt64 = 1 << 12
public let RENDER_FLAG_HAS_BACKGROUND_COLOR: UInt64 = 1 << 13
public let RENDER_FLAG_HAS_OPACITY: UInt64 = 1 << 14
public let RENDER_FLAG_HAS_Z_INDEX: UInt64 = 1 << 15
public let RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT: UInt64 = 1 << 16
public let RENDER_FLAG_IS_OVERFLOW_HIDDEN: UInt64 = 1 << 17
public let RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION: UInt64 = 1 << 18
public let RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE: UInt64 = 1 << 19
public let RENDER_FLAG_HAS_TAP_OR_NAV: UInt64 = 1 << 20
public let RENDER_FLAG_HAS_GESTURES_OR_DRAG: UInt64 = 1 << 21
public let RENDER_FLAG_HAS_A11Y_PROPS: UInt64 = 1 << 22
public let RENDER_FLAG_HAS_REACTIVE_BINDINGS: UInt64 = 1 << 23
public let RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE: UInt64 = 1 << 24
public let RENDER_FLAG_IS_PLAIN_STATIC_TEXT: UInt64 = 1 << 25
public let RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY: UInt64 = 1 << 26
public let RENDER_FLAG_HAS_CONTAINER_LAYOUT: UInt64 = 1 << 27
public let RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY: UInt64 = 1 << 28
public let RENDER_FLAG_MAY_READ_LOCAL_STORE: UInt64 = 1 << 29
public let RENDER_FLAG_HAS_INTERNAL_LIFECYCLE: UInt64 = 1 << 30
public let RENDER_FLAG_IS_VOID_ELEMENT: UInt64 = 1 << 31
public let RENDER_FLAG_HAS_ACTIONS: UInt64 = 1 << 32
public let RENDER_FLAG_HAS_SEMANTICS_EXTRAS: UInt64 = 1 << 33
public let RENDER_FLAG_HAS_LAYOUT_STYLE: UInt64 = 1 << 34
public let RENDER_FLAG_HAS_ANIMATION: UInt64 = 1 << 35
public let RENDER_FLAG_HAS_CLASS_SELECTORS: UInt64 = 1 << 36
public let RENDER_FLAG_HAS_LOGGING: UInt64 = 1 << 37
/// Set on a node when it or any descendant is a non-key-gated or statically open overlay (dialog,
/// drawer, overlay-like custom type), uses `position: fixed`, or has `onAppear` / `onDisappear`
/// lifecycle actions. Inline media (`VIDEO`, `CAMERA_VIEW`), animations, and closed state-key-gated
/// section dialogs/drawers do not set this bit. Aggregated bottom-up by the core; see
/// `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE` in `upb_node_tree.rs`.
public let RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE: UInt64 = 1 << 38
/// Set on a `STACK` slot when it is the sole child of an eligible `BOX` and carries only layout
/// container properties (`direction`, `gap`, `align_items`, `justify_content`), so `renderAetherBoxNode`
/// can fuse the `Box -> Stack` pair directly. Mirrors `RENDER_FLAG_FLATTENABLE` in `upb_node_tree.rs`.
public let RENDER_FLAG_FLATTENABLE: UInt64 = 1 << 39
public let RENDER_FLAG_MAY_BE_INVALIDATED: UInt64 = 1 << 40
public let RENDER_FLAG_HAS_EXPLICIT_WIDTH: UInt64 = 1 << 41
public let RENDER_FLAG_HAS_EXPLICIT_HEIGHT: UInt64 = 1 << 42
public let RENDER_FLAG_HAS_MIN_MAX_WIDTH: UInt64 = 1 << 43
public let RENDER_FLAG_HAS_MIN_MAX_HEIGHT: UInt64 = 1 << 44
public let RENDER_FLAG_IS_HORIZONTAL_STACK: UInt64 = 1 << 45
public let RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS: UInt64 = 1 << 46
public let RENDER_FLAG_HAS_ALIGN_SELF: UInt64 = 1 << 47
public let RENDER_FLAG_HAS_JUSTIFY_CONTENT: UInt64 = 1 << 48
public let RENDER_FLAG_HAS_GAP: UInt64 = 1 << 49
public let RENDER_FLAG_HAS_FLEX_WRAP: UInt64 = 1 << 50
public let RENDER_FLAG_NODE_TYPE_SHIFT: UInt64 = 51
public let RENDER_FLAG_NODE_TYPE_MASK: UInt64 = 0x1F
public let RENDER_FLAG_TEXT_HAS_FONT_SIZE: UInt64 = 1 << 56
public let RENDER_FLAG_TEXT_HAS_COLOR: UInt64 = 1 << 57
public let RENDER_FLAG_TEXT_HAS_FONT_WEIGHT: UInt64 = 1 << 58
public let RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN: UInt64 = 1 << 59
public let RENDER_FLAG_TEXT_HAS_EXTRAS: UInt64 = 1 << 60
public let RENDER_FLAG_IS_FULL_WIDTH: UInt64 = 1 << 61
public let RENDER_FLAG_HAS_ASPECT_RATIO: UInt64 = 1 << 62
public let RENDER_FLAG_HAS_ABSOLUTE_CHILD: UInt64 = 1 << 63

// Precomputed 128-bit `TEXT` typography bitfield constants (`typo_lo`, `typo_hi`).
// Mirrors `TYPO_*` in `core/src/upb_node_tree.rs` and `UpbTree.kt`.
public let TYPO_HI_FONT_WEIGHT_SHIFT: UInt64 = 32
public let TYPO_HI_FONT_WEIGHT_MASK: UInt64 = 0x3FF
public let TYPO_HI_FONT_SIZE_KIND_SHIFT: UInt64 = 42
public let TYPO_HI_FONT_SIZE_KIND_MASK: UInt64 = 0x3
public let TYPO_HI_LINE_HEIGHT_KIND_SHIFT: UInt64 = 44
public let TYPO_HI_LINE_HEIGHT_KIND_MASK: UInt64 = 0x3
public let TYPO_HI_COLOR_KIND_SHIFT: UInt64 = 46
public let TYPO_HI_COLOR_KIND_MASK: UInt64 = 0x3
public let TYPO_HI_FONT_STYLE_SHIFT: UInt64 = 48
public let TYPO_HI_FONT_STYLE_MASK: UInt64 = 0x3
public let TYPO_HI_FONT_FAMILY_SHIFT: UInt64 = 50
public let TYPO_HI_FONT_FAMILY_MASK: UInt64 = 0x7
/// `font_family` code of a list naming families but no generic one (`render_flags`).
public let TYPO_FONT_FAMILY_NAMED: UInt64 = 5
public let TYPO_HI_TEXT_DECORATION_SHIFT: UInt64 = 53
public let TYPO_HI_TEXT_DECORATION_MASK: UInt64 = 0x3
public let TYPO_HI_TEXT_ALIGN_SHIFT: UInt64 = 55
public let TYPO_HI_TEXT_ALIGN_MASK: UInt64 = 0x7
public let TYPO_HI_TEXT_TRANSFORM_SHIFT: UInt64 = 58
public let TYPO_HI_TEXT_TRANSFORM_MASK: UInt64 = 0x3
public let TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING: UInt64 = 1 << 60
public let TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT: UInt64 = 1 << 61
/// A TEXT node with a `class_expr`; its typography may change when the expression re-evaluates.
public let TYPO_FLAG_HAS_CLASS_EXPR: UInt64 = 1 << 62
public let TYPO_FLAG_A11Y_HEADING_ONLY: UInt64 = 1 << 63

/// The node type packed into `render_flags`. The field is 5 bits wide, so the core packs every
/// `NodeType` above 31 into a code that stands for a family: 29 for CANVAS, and 13 (CUSTOM) for
/// CUSTOM and every type from 33 up (AUDIO, ICON, ...). A caller that must tell those apart uses
/// ``renderFlagsNodeType(_:node:vp:)``.
@inline(__always)
public func renderFlagsNodeType(_ flags: UInt64) -> ClientNodeType {
  let code = Int32((flags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK)
  return ClientNodeType.fromProtoType(code)
}

/// ``renderFlagsNodeType(_:)``, with the shared CUSTOM code resolved from `node`'s own type, so
/// a `NODE_TYPE_APP_BAR` reads as `.appBar`, not `.custom`. Only that one code costs a read.
@inline(__always)
public func renderFlagsNodeType(_ flags: UInt64, node: UpbNode, vp: Int64) -> ClientNodeType {
  let packed = renderFlagsNodeType(flags)
  return packed == .custom ? node.nodeType(vp: vp) : packed
}

/// Decodes ``UpbNode/edgeKinds(vp:)``, mirroring `EDGE_KIND_*` in `core/src/upb_node_tree.rs`:
/// 3 bits per slot, six padding edges in bits `0..18`, six margin edges in `18..36` and six size
/// constraints in `36..54`. Padding and margin edges are ordered `left, top, right, bottom, start,
/// end`; size slots follow `UpbNodeTree::edge_kinds` (width, height, then min/max constraints).
public enum UpbEdgeKinds {
  public static let bitsPerEdge: UInt64 = 3
  public static let edgeMask: UInt64 = 0x7
  public static let marginShift: UInt64 = 6 * bitsPerEdge
  public static let sizeShift: UInt64 = 12 * bitsPerEdge
  /// All six edges of one padding or margin group.
  public static let groupMask: UInt64 = (1 << marginShift) - 1

  /// Unset, or an arm padding and margin ignore (`vw`, `vh`).
  public static let none: UInt64 = 0
  public static let dp: UInt64 = 1
  public static let token: UInt64 = 2
  public static let percentage: UInt64 = 3
  /// `auto`; only margins carry it, and inset resolution treats it as unset.
  public static let auto: UInt64 = 4
  public static let vw: UInt64 = 5
  public static let vh: UInt64 = 6
  public static let imageAttr: UInt64 = 7

  public static let left = 0
  public static let top = 1
  public static let right = 2
  public static let bottom = 3
  public static let start = 4
  public static let end = 5

  /// The six padding (or margin, when `isMargin`) edge kinds, shifted down to bits `0..18`.
  @inline(__always)
  public static func group(_ kinds: UInt64, isMargin: Bool) -> UInt64 {
    return (isMargin ? kinds >> marginShift : kinds) & groupMask
  }

  /// The kind of `edge` (``left`` ... ``end``) within a ``group(_:isMargin:)`` value.
  @inline(__always)
  public static func kind(ofEdge edge: Int, inGroup group: UInt64) -> UInt64 {
    return (group >> (UInt64(edge) * bitsPerEdge)) & edgeMask
  }

  /// Whether any edge of a ``group(_:isMargin:)`` value is a percentage.
  @inline(__always)
  public static func hasPercentage(inGroup group: UInt64) -> Bool {
    var rest = group
    while rest != 0 {
      if rest & edgeMask == percentage { return true }
      rest >>= bitsPerEdge
    }
    return false
  }
}

/// True for compiler-generated node ids (`n_<6 base62 chars>`, e.g. `n_000000`, `n_4F9aZ1`) which
/// carry no semantic identity across screens or sibling insertions. Mirrors `is_compiler_auto_id`
/// in `core/render_flags/src/lib.rs` and `isCompilerAutoId` in `UpbTree.kt`.
@inline(__always)
internal func isCompilerAutoId(_ id: String) -> Bool {
  let utf8 = id.utf8
  guard utf8.count == 8, id.hasPrefix("n_") else { return false }
  for byte in utf8.dropFirst(2) {
    let isAlnum =
      (byte >= 0x30 && byte <= 0x39)
      || (byte >= 0x41 && byte <= 0x5A)
      || (byte >= 0x61 && byte <= 0x7A)
    guard isAlnum else { return false }
  }
  return true
}

public let RENDER_FLAG_SEGMENT_BOX_MODEL_MASK: UInt64 =
  STYLE_MASK_PADDING | RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
  | STYLE_MASK_INSET
public let RENDER_FLAG_SEGMENT_PAINT_MASK: UInt64 =
  RENDER_FLAG_HAS_BACKGROUND_COLOR | STYLE_MASK_BACKGROUND_GRADIENT | STYLE_MASK_RADIUS
  | STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES | STYLE_MASK_OUTLINE | STYLE_MASK_BOX_SHADOWS
  | RENDER_FLAG_IS_OVERFLOW_HIDDEN | RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE
  | RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION
public let RENDER_FLAG_SEGMENT_EFFECTS_MASK: UInt64 =
  RENDER_FLAG_HAS_OPACITY | STYLE_MASK_TRANSFORM | RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION
  | RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE
public let RENDER_FLAG_SEGMENT_LAYOUT_EXTRAS_MASK: UInt64 =
  RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE | RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT
  | RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
public let RENDER_FLAG_SEGMENT_INTERACTION_MASK: UInt64 =
  RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_GESTURES_OR_DRAG | RENDER_FLAG_HAS_LOGGING
  | RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE
public let RENDER_FLAG_SEGMENT_SEMANTICS_MASK: UInt64 =
  RENDER_FLAG_HAS_A11Y_PROPS | RENDER_FLAG_HAS_SEMANTICS_EXTRAS
public let RENDER_FLAG_ANY_DECORATION_MASK: UInt64 =
  RENDER_FLAG_SEGMENT_BOX_MODEL_MASK | RENDER_FLAG_SEGMENT_PAINT_MASK
  | RENDER_FLAG_SEGMENT_EFFECTS_MASK | STYLE_MASK_MARGIN | RENDER_FLAG_SEGMENT_LAYOUT_EXTRAS_MASK
  | RENDER_FLAG_SEGMENT_INTERACTION_MASK | RENDER_FLAG_SEGMENT_SEMANTICS_MASK

@_silgen_name("c_upb_tree_find_by_id")
internal func c_upb_tree_find_by_id(
  _ viewportPtr: Int64,
  _ idPtr: UnsafePointer<UInt8>?,
  _ idLen: Int
) -> Int64

@_silgen_name("c_upb_tree_node_proto_bytes")
internal func c_upb_tree_node_proto_bytes(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_tree_state_binding_ast_bytes")
internal func c_upb_tree_state_binding_ast_bytes(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ i0: Int32,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_tree_action_bytes")
internal func c_upb_tree_action_bytes(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ i0: Int32,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

/// `actions[index]` of one styled run (a packed span's `runRef`), serialized.
@_silgen_name("c_upb_tree_run_action_bytes")
internal func c_upb_tree_run_action_bytes(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ runRef: UInt32,
  _ index: Int32,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

@_silgen_name("c_upb_tree_text_spans")
internal func c_upb_tree_text_spans(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outBuf: UnsafeMutablePointer<Int32>?,
  _ bufCapInts: Int
) -> Int

@_silgen_name("c_upb_tree_indicator_text_spans")
internal func c_upb_tree_indicator_text_spans(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outBuf: UnsafeMutablePointer<Int32>?,
  _ bufCapInts: Int
) -> Int

/// The `styled_runs` index of the run with actions under `(xPx, yPx)` in the node's cached
/// FastText layout, or -1 (`fast_text_hit_test` in the core).
@_silgen_name("c_fast_text_hit_test")
internal func c_fast_text_hit_test(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ xPx: Float,
  _ yPx: Float
) -> Int64

@_silgen_name("c_upb_tree_coalesced_text")
internal func c_upb_tree_coalesced_text(
  _ viewportPtr: Int64,
  _ handle: Int64,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int

/// Mirrors `PACKED_TEXT_SPAN_WORDS` in the core's `upb_node_tree.rs`.
public let PACKED_TEXT_SPAN_INTS: Int = 8
public let PACKED_TEXT_SPAN_FLAG_BOLD: Int32 = 1 << 0
public let PACKED_TEXT_SPAN_FLAG_ITALIC: Int32 = 1 << 1
public let PACKED_TEXT_SPAN_FLAG_UNDERLINE: Int32 = 1 << 2
public let PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH: Int32 = 1 << 3
public let PACKED_TEXT_SPAN_FLAG_MONOSPACE: Int32 = 1 << 4
public let PACKED_TEXT_SPAN_FLAG_SMALL: Int32 = 1 << 5
public let PACKED_TEXT_SPAN_FLAG_SUB: Int32 = 1 << 6
public let PACKED_TEXT_SPAN_FLAG_SUP: Int32 = 1 << 7
public let PACKED_TEXT_SPAN_FLAG_CODE_PILL: Int32 = 1 << 8
public let PACKED_TEXT_SPAN_FLAG_MARK_PILL: Int32 = 1 << 9
public let PACKED_TEXT_SPAN_FLAG_LINK: Int32 = 1 << 10
public let PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT: Int32 = 11
public let PACKED_TEXT_SPAN_DECORATION_STYLE_MASK: Int32 = 0x7
public let PACKED_TEXT_SPAN_FLAG_ATTACHMENT: Int32 = 1 << 14
public let PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS: Int32 = 1 << 15
public let PACKED_TEXT_SPAN_FLAG_ROUNDED_BG: Int32 = 1 << 16
public let PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS: Int32 = 1 << 17
public let PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE: Int32 = 1 << 18
/// The run has a `letter_spacing` (read it by `runRef`).
public let PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING: Int32 = 1 << 19
public let PACKED_TEXT_SPAN_RADIUS_SHIFT: Int32 = 20
public let PACKED_TEXT_SPAN_RADIUS_MASK: Int32 = 0x3FF
/// The run has a `font_family` (read it by `runRef`).
public let PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY: Int32 = 1 << 30
/// `runRef` of a span that is not a `styled_runs` entry (a coalesced inline child).
public let PACKED_TEXT_SPAN_RUN_REF_NONE: UInt32 = 0xFFFF_FFFF
/// `runRef` bit for an index into `truncation_indicator.styled_runs` (FastText hit tests only).
public let PACKED_TEXT_SPAN_RUN_REF_INDICATOR: UInt32 = 0x8000_0000

public struct AetherPackedTextSpan: Equatable, Sendable {
  public let startUtf16: Int
  public let endUtf16: Int
  public let fgArgb: UInt32
  public let bgArgb: UInt32
  public let fontSizeValue: Float
  public let fontWeight: Int32
  public let styleFlags: Int32
  /// Index of the source run in the node's `styled_runs` (read its other fields through the
  /// generated accessors), or `PACKED_TEXT_SPAN_RUN_REF_NONE` for a coalesced child.
  public let runRef: UInt32

  public init(
    startUtf16: Int,
    endUtf16: Int,
    fgArgb: UInt32,
    bgArgb: UInt32,
    fontSizeValue: Float,
    fontWeight: Int32,
    styleFlags: Int32,
    runRef: UInt32 = PACKED_TEXT_SPAN_RUN_REF_NONE
  ) {
    self.startUtf16 = startUtf16
    self.endUtf16 = endUtf16
    self.fgArgb = fgArgb
    self.bgArgb = bgArgb
    self.fontSizeValue = fontSizeValue
    self.fontWeight = fontWeight
    self.styleFlags = styleFlags
    self.runRef = runRef
  }
}

@_silgen_name("c_upb_viewport_retain")
internal func c_upb_viewport_retain(_ viewportPtr: Int64) -> Int64

@_silgen_name("c_upb_viewport_release")
internal func c_upb_viewport_release(_ viewportPtr: Int64)

/// Releases native peers (`UpbTreeRef` viewport strong references, retained `FlatSceneSnapshot`
/// pointers, and batch scene arrays) on a dedicated serial background queue so main-thread view
/// teardown and scroll-view eviction never block on native allocator / arena drops.
///
/// Mirrors Android's `NativeReaper.kt`.
public enum NativeReaper {
  public static let queueLabel = "com.google.aetherux.native-reaper"

  private static let queue = DispatchQueue(
    label: queueLabel,
    qos: .utility
  )
  private static let countLock = NSLock()
  nonisolated(unsafe) private static var _releasedCount: Int64 = 0

  private static func incrementReleased(by delta: Int64 = 1) {
    countLock.lock()
    _releasedCount &+= delta
    countLock.unlock()
  }

  /// Runs `free` on the serial native-reaper background queue in submission order.
  public static func release(_ free: @escaping @Sendable () -> Void) {
    queue.async {
      free()
      incrementReleased(by: 1)
    }
  }

  /// Releases a retained viewport strong reference (`c_upb_viewport_release`) on the reaper queue.
  public static func releaseViewport(_ vp: Int64) {
    guard vp != 0 else { return }
    release {
      c_upb_viewport_release(vp)
    }
  }

  /// Releases a single retained `FlatSceneSnapshot` pointer on the reaper queue.
  public static func releaseFlatScene(_ ptr: Int64) {
    guard ptr != 0 else { return }
    release {
      c_upb_release_flat_scene(ptr)
    }
  }

  /// Releases a batch of retained `FlatSceneSnapshot` pointers in a single reaper task and FFI call.
  public static func releaseFlatScenes(_ ptrs: [Int64]) {
    guard !ptrs.isEmpty else { return }
    if ptrs.count == 1 {
      releaseFlatScene(ptrs[0])
      return
    }
    release {
      ptrs.withUnsafeBufferPointer { buf in
        c_upb_release_flat_scenes(buf.baseAddress, Int32(buf.count))
      }
    }
  }

  /// Number of free tasks completed by `NativeReaper`.
  public static func releasedCount() -> Int64 {
    countLock.lock()
    defer { countLock.unlock() }
    return _releasedCount
  }

  /// Waits up to `timeoutSeconds` for all frees queued before this call to finish.
  @discardableResult
  public static func drain(timeoutSeconds: TimeInterval = 10.0) -> Bool {
    let done = DispatchSemaphore(value: 0)
    queue.async {
      done.signal()
    }
    return done.wait(timeout: .now() + timeoutSeconds) == .success
  }

  /// Parks the reaper queue until the returned `DispatchSemaphore` is signaled (`hold.signal()`),
  /// allowing tests to observe a queued free before it executes.
  public static func holdForTest() -> DispatchSemaphore {
    let hold = DispatchSemaphore(value: 0)
    let parked = DispatchSemaphore(value: 0)
    queue.async {
      parked.signal()
      hold.wait()
    }
    parked.wait()
    return hold
  }
}

/// Owns one strong reference on the Rust `Arc<AetherHostState>` behind `vp`.
///
/// A raw viewport pointer is only safe to dereference while something keeps the
/// Rust object alive. `AetherHostState.getRawPointer()` is unretained, so
/// every pointer this module hands out is taken through a `UpbTreeRef`, which
/// retains on creation and releases in `deinit`. One instance is attached to
/// each Swift `AetherHostState` (see `upbTreeRef`) and lives as long as it does.
public final class UpbTreeRef {
  public let vp: Int64

  fileprivate init?(retaining rawVp: Int64) {
    guard rawVp != 0, c_upb_viewport_retain(rawVp) != 0 else { return nil }
    self.vp = rawVp
  }

  deinit {
    NativeReaper.releaseViewport(vp)
  }
}

private final class WeakTreeRef {
  weak var ref: UpbTreeRef?
  init(_ ref: UpbTreeRef) { self.ref = ref }
}

private let viewportRegistryLock = NSLock()
/// Retained owners keyed by viewport address. Weak: the owner is held by the
/// `AetherHostState` it belongs to, and an entry whose owner is gone simply
/// resolves to nothing.
/// Guarded by `viewportRegistryLock`.
nonisolated(unsafe) private var treeRefByVp: [Int64: WeakTreeRef] = [:]
/// Tree generation -> retained owner, so a bare handle can find its viewport.
/// Generations are process-wide unique, so an entry is never ambiguous.
/// Guarded by `viewportRegistryLock`.
nonisolated(unsafe) private var treeRefByGeneration: [UInt32: WeakTreeRef] = [:]
/// Fallback for callers that registered a pointer obtained straight from
/// `getRawPointer()` (tests, mostly) rather than through `getRawPointerOrZero()`.
/// Such a pointer has no owner to track, so it is kept unretained and bounded.
/// Guarded by `viewportRegistryLock`.
nonisolated(unsafe) private var unownedPtrByGeneration: [UInt32: Int64] = [:]
private let unownedRegistryLimit = 64

private func pruneRegistryLocked() {
  treeRefByVp = treeRefByVp.filter { $0.value.ref != nil }
  treeRefByGeneration = treeRefByGeneration.filter { $0.value.ref != nil }
}

/// The retained owner for a viewport pointer, if one was created through
/// `AetherHostState.upbTreeRef`.
internal func upbTreeRef(forVp vp: Int64) -> UpbTreeRef? {
  guard vp != 0 else { return nil }
  viewportRegistryLock.lock()
  defer { viewportRegistryLock.unlock() }
  return treeRefByVp[vp]?.ref
}

/// The viewport registered last, consulted when a handle's generation is not in
/// `treeRefByGeneration` yet -- a handle minted after a layout swap and before the
/// next `upbRoot` / `upbFindById` re-registered it. The counterpart of Android's
/// `activeViewportHandle`.
/// Guarded by `viewportRegistryLock`.
nonisolated(unsafe) private var activeTreeRef: WeakTreeRef? = nil

/// Records `vp` as the owner of the tree generation it currently holds.
///
/// Called by the handle mint sites (`upbRoot`, `upbFindById`), so every generation a
/// Swift handle can carry is known before the handle exists; a layout swap bumps the
/// generation and the next root read registers the new one. Idempotent: a repeat
/// call for an already-registered generation takes the lock and writes nothing.
public func registerViewportGeneration(vp: Int64) {
  guard vp != 0 else { return }
  let gen = UInt32(bitPattern: c_upb_tree_generation(vp))
  guard gen != 0 else { return }
  viewportRegistryLock.lock()
  defer { viewportRegistryLock.unlock() }
  if let weakRef = treeRefByVp[vp], weakRef.ref != nil {
    activeTreeRef = weakRef
    if treeRefByGeneration[gen] !== weakRef {
      treeRefByGeneration[gen] = weakRef
      unownedPtrByGeneration[gen] = nil
    }
    return
  }
  if unownedPtrByGeneration[gen] == vp { return }
  if unownedPtrByGeneration.count >= unownedRegistryLimit,
    let oldest = unownedPtrByGeneration.keys.min()
  {
    unownedPtrByGeneration[oldest] = nil
  }
  unownedPtrByGeneration[gen] = vp
}

/// The retained owner of the viewport a handle was minted from, or nil when
/// that viewport is gone. Holding the returned reference keeps the viewport
/// alive for the duration of a read.
///
/// A generation the registry has not seen is checked once against the viewport
/// registered last: if that viewport's tree is on this generation now, the entry is
/// recorded and the read proceeds. That covers a handle minted by the core (or by a
/// host through the C ABI directly) after a swap and before any mint site here ran.
internal func resolveTreeRef(handle: Int64) -> UpbTreeRef? {
  guard handle != -1 else { return nil }
  let gen = UInt32(truncatingIfNeeded: UInt64(bitPattern: handle) >> 32)
  viewportRegistryLock.lock()
  if let ref = treeRefByGeneration[gen]?.ref {
    viewportRegistryLock.unlock()
    return ref
  }
  let active = activeTreeRef
  viewportRegistryLock.unlock()
  guard let active, let ref = active.ref,
    UInt32(bitPattern: c_upb_tree_generation(ref.vp)) == gen
  else { return nil }
  viewportRegistryLock.lock()
  if treeRefByGeneration[gen]?.ref == nil {
    treeRefByGeneration[gen] = active
    unownedPtrByGeneration[gen] = nil
  }
  viewportRegistryLock.unlock()
  return ref
}

@inline(__always)
internal func resolveViewportPtr(handle: Int64) -> Int64 {
  if let ref = resolveTreeRef(handle: handle) { return ref.vp }
  guard handle != -1 else { return 0 }
  let gen = UInt32(truncatingIfNeeded: UInt64(bitPattern: handle) >> 32)
  viewportRegistryLock.lock()
  defer { viewportRegistryLock.unlock() }
  return unownedPtrByGeneration[gen] ?? 0
}

@_silgen_name("c_entity_arena_put_proto")
internal func c_entity_arena_put_proto(
  _ keyPtr: UnsafePointer<UInt8>?,
  _ keyLen: Int,
  _ bytesPtr: UnsafePointer<UInt8>?,
  _ bytesLen: Int
) -> UInt8

@_silgen_name("c_entity_arena_apply_delta_proto")
internal func c_entity_arena_apply_delta_proto(
  _ bytesPtr: UnsafePointer<UInt8>?,
  _ bytesLen: Int
) -> UInt8

/// Injects raw binary Protobuf bytes for an entity into the native EntityArena via zero-copy C-ABI.
@discardableResult
public func upbEntityArenaPutProto(key: String, data: Data) -> Bool {
  var key = key
  return key.withUTF8 { keyBuf in
    data.withUnsafeBytes { rawBuf in
      let bytesPtr = rawBuf.baseAddress?.assumingMemoryBound(to: UInt8.self)
      return c_entity_arena_put_proto(keyBuf.baseAddress, keyBuf.count, bytesPtr, rawBuf.count) != 0
    }
  }
}

/// Applies a binary StateDelta protobuf to the native EntityArena via zero-copy C-ABI.
@discardableResult
public func upbEntityArenaApplyDelta(data: Data) -> Bool {
  return data.withUnsafeBytes { rawBuf in
    let bytesPtr = rawBuf.baseAddress?.assumingMemoryBound(to: UInt8.self)
    return c_entity_arena_apply_delta_proto(bytesPtr, rawBuf.count) != 0
  }
}

private struct ViewportPtrKey: EnvironmentKey {
  static let defaultValue: Int64 = 0
}

extension EnvironmentValues {
  /// The active viewport pointer for the SwiftUI view hierarchy below this point.
  public var viewportPtr: Int64 {
    get { self[ViewportPtrKey.self] }
    set { self[ViewportPtrKey.self] = newValue }
  }
}

extension Color {
  @inline(__always)
  public init(argb: UInt32) {
    let a = Double((argb >> 24) & 0xFF) / 255.0
    let r = Double((argb >> 16) & 0xFF) / 255.0
    let g = Double((argb >> 8) & 0xFF) / 255.0
    let b = Double(argb & 0xFF) / 255.0
    self.init(.sRGB, red: r, green: g, blue: b, opacity: a)
  }
}

/// Only its address is used (as the `objc_setAssociatedObject` key); the value is never read.
nonisolated(unsafe) private var upbTreeRefAssociationKey: UInt8 = 0

extension AetherHostState {
  /// The retained owner of this viewport's raw pointer, created on first use
  /// and released together with this Swift object.
  ///
  /// The read takes no lock of ours: the association is set exactly once below
  /// (double-checked under `viewportRegistryLock`) and never replaced or cleared,
  /// so the runtime's own association-table lock makes the read safe, and the
  /// value it returns is retained by the association for as long as `self` is.
  public var upbTreeRef: UpbTreeRef? {
    if let existing = objc_getAssociatedObject(self, &upbTreeRefAssociationKey) as? UpbTreeRef {
      return existing
    }
    // `getRawPointer()` is unretained; the ref below takes the strong count.
    let raw = Int64(bitPattern: self.getRawPointer())
    guard let ref = UpbTreeRef(retaining: raw) else { return nil }
    viewportRegistryLock.lock()
    if let raced = objc_getAssociatedObject(self, &upbTreeRefAssociationKey) as? UpbTreeRef {
      viewportRegistryLock.unlock()
      return raced
    }
    objc_setAssociatedObject(
      self, &upbTreeRefAssociationKey, ref, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    if treeRefByVp.count > 32 { pruneRegistryLocked() }
    treeRefByVp[ref.vp] = WeakTreeRef(ref)
    viewportRegistryLock.unlock()
    return ref
  }

  /// The viewport pointer for C ABI reads, or 0 when it cannot be retained.
  /// The pointer stays valid for as long as this object is alive.
  ///
  /// One associated-object read; the render path calls this once per node and
  /// hands `vp` down. It does not touch the generation registry: handle mint
  /// sites (`upbRoot`, `upbFindById`) register the tree generation, and
  /// `resolveTreeRef` heals a miss against the active viewport, so a pointer
  /// read here never needs to.
  @inline(__always)
  public func getRawPointerOrZero() -> Int64 {
    return upbTreeRef?.vp ?? 0
  }

  public func findNodeById(_ id: String) -> UpbNode? {
    let node = upbFindById(vp: self.getRawPointerOrZero(), id: id)
    return node.isValid ? node : nil
  }

  /// True when the viewport's script module is non-empty and its top-level
  /// execution reads/writes state or emits plugin calls. Also true when no
  /// viewport is published yet: skipping derivation is only safe when the core
  /// has positively established it is a no-op.
  @inline(__always)
  public var hasStateDerivation: Bool {
    let vp = getRawPointerOrZero()
    return vp == 0 || c_upb_viewport_has_state_derivation(vp) != 0
  }

  /// Reconciles `keys` with the rendered tree and returns the handles of every node a renderer
  /// has to invalidate -- the same contract Android's `nativeViewportStateApplyChangedKeys`
  /// returns, so both platforms invalidate synchronously from the reconcile result rather than
  /// from a deferred listener callback. Pending list deltas are always drained.
  ///
  /// With `PerfFlags.optimizedUpdates` this goes through the direct C ABI, with no UniFFI
  /// `Vec<String>` or `Vec<i64>` marshalling: one key through `c_upb_viewport_apply_changed_key`,
  /// several as one NUL-separated buffer through `c_upb_viewport_apply_changed_keys` (one
  /// reconcile pass, Android's batched `nativeApplyChangedKeys`). Otherwise, or when the C ABI
  /// reports the call as not handled, it falls back to `applyChangedKeysHandles(keys:)`.
  @discardableResult
  public func applyChangedKeysFast(
    _ keys: [String],
    notifyFlatListeners: Bool = true
  ) -> [Int64] {
    guard !keys.isEmpty else { return [] }
    let hasTreePatches = keys.contains("_aether_tree_patches")
    if hasTreePatches {
      syncRepeaterWindow()
    }
    let vp = getRawPointerOrZero()
    let genBefore = hasTreePatches && vp != 0 ? c_upb_tree_generation(vp) : 0
    if PerfFlags.optimizedUpdates && vp != 0 {
      let handles: [Int64]?
      if keys.count == 1 {
        var key = keys[0]
        handles = key.withUTF8 { utf8 in
          Self.readChangedHandles { buf, cap in
            c_upb_viewport_apply_changed_key(vp, utf8.baseAddress, utf8.count, buf, cap)
          }
        }
      } else if keys.allSatisfy({ !$0.utf8.contains(0) }) {
        var joined = [UInt8]()
        joined.reserveCapacity(keys.reduce(0) { $0 + $1.utf8.count + 1 })
        for key in keys {
          if !joined.isEmpty { joined.append(0) }
          joined.append(contentsOf: key.utf8)
        }
        handles = joined.withUnsafeBufferPointer { bytes in
          Self.readChangedHandles { buf, cap in
            c_upb_viewport_apply_changed_keys(vp, bytes.baseAddress, bytes.count, buf, cap)
          }
        }
      } else {
        handles = nil
      }
      if let handles {
        let generationChanged =
          hasTreePatches && vp != 0 && c_upb_tree_generation(vp) != genBefore
        if hasTreePatches {
          LfhCache.shared.syncNativeAssets()
        }
        if notifyFlatListeners && !handles.isEmpty {
          notifyNodesChanged(handles)
        }
        if hasTreePatches && (!handles.isEmpty || generationChanged) {
          notifyTreePatchesApplied(handles, generationChanged: generationChanged)
        }
        return handles
      }
    }
    let fallback = (try? applyChangedKeysHandles(keys: keys)) ?? []
    let generationChanged =
      hasTreePatches && vp != 0 && c_upb_tree_generation(vp) != genBefore
    if hasTreePatches {
      LfhCache.shared.syncNativeAssets()
    }
    if notifyFlatListeners && !fallback.isEmpty {
      notifyNodesChanged(fallback)
    }
    if hasTreePatches && (!fallback.isEmpty || generationChanged) {
      notifyTreePatchesApplied(fallback, generationChanged: generationChanged)
    }
    return fallback
  }

  /// Reconciles `keys` against the live viewport tree and returns the changed node handles
  /// (alias for `applyChangedKeysFast` matching Android's `AetherHostState.applyChangedKeys`).
  @discardableResult
  public func applyChangedKeys(_ keys: [String]) -> [Int64] {
    return applyChangedKeysFast(keys)
  }

  /// Applies serialized `TreePatches` (or a `LayoutResponse` envelope carrying `tree_patches` and
  /// optional `route_styles` / `state_delta`) against the live viewport tree and returns the
  /// handles of every node a renderer has to invalidate, matching Android's
  /// `AetherHostState.applyTreePatches` / `applyTreePatchesFromBackground`.
  @discardableResult
  public func applyTreePatchesFast(_ patchesBytes: Data) -> [Int64] {
    guard !patchesBytes.isEmpty else { return [] }
    syncRepeaterWindow()
    let vp = getRawPointerOrZero()
    let genBefore = vp != 0 ? c_upb_tree_generation(vp) : 0
    let handles: [Int64]
    if vp != 0,
      let cHandles = patchesBytes.withUnsafeBytes({ rawBuf -> [Int64]? in
        let ptr = rawBuf.bindMemory(to: UInt8.self).baseAddress
        return Self.readChangedHandles { buf, cap in
          c_upb_viewport_apply_tree_patches(vp, ptr, rawBuf.count, buf, cap)
        }
      })
    {
      handles = cHandles
    } else {
      handles = (try? applyTreePatches(patches: patchesBytes)) ?? []
    }
    let genAfter = vp != 0 ? c_upb_tree_generation(vp) : 0
    let generationChanged = vp != 0 && genAfter != genBefore
    LfhCache.shared.syncNativeAssets()
    if !handles.isEmpty {
      notifyNodesChanged(handles)
    }
    if !handles.isEmpty || generationChanged {
      notifyTreePatchesApplied(handles, generationChanged: generationChanged)
    }
    return handles
  }

  /// Runs one changed-handles C call against an inline buffer, then drains the core's stash when
  /// the result did not fit (`c_upb_viewport_take_changed_handles`). Nil when the call reports
  /// itself not handled (-1).
  private static func readChangedHandles(
    _ call: (UnsafeMutablePointer<Int64>?, Int) -> Int64
  ) -> [Int64]? {
    let inlineCapacity = 64
    return withUnsafeTemporaryAllocation(of: Int64.self, capacity: inlineCapacity) {
      buf -> [Int64]? in
      let total = call(buf.baseAddress, inlineCapacity)
      guard total >= 0 else { return nil }
      let count = Int(total)
      if count <= inlineCapacity {
        return Array(buf.prefix(count))
      }
      // More changed nodes than the inline buffer holds: the core kept the full list.
      var all = [Int64](repeating: 0, count: count)
      let copied = all.withUnsafeMutableBufferPointer { out in
        c_upb_viewport_take_changed_handles(out.baseAddress, out.count)
      }
      return Array(all.prefix(copied))
    }
  }

  /// The repeater window `syncRepeaterWindow()` hands the core: `PerfFlags.repeaterWindow`
  /// while repeaters under a vertical scroll render lazily, else 0 (every item mounts up front).
  ///
  /// Zero when `lazyScrollByDefault` is off or `captureLayoutBounds` is on (both render the
  /// scroll's content eagerly, so a window would only add a mount-everything round trip), and
  /// when a host overrides the `scrollview`, `stack` or `each` builder: an override renders rows
  /// the SDK cannot widen (`LazyScrollKeepReason.hostOverride`).
  static var effectiveRepeaterWindow: Int {
    guard PerfFlags.lazyScrollByDefault, !PerfFlags.captureLayoutBounds else {
      return 0
    }
    let registry = ComponentRegistry.shared
    if registry.hasHostOverride(for: .scrollView) || registry.hasHostOverride(for: .stack)
      || registry.hasHostOverride(for: .each)
    {
      return 0
    }
    return max(PerfFlags.repeaterWindow, 0)
  }

  /// Hands `effectiveRepeaterWindow` to the core. The core reads it when a repeater mounts, so
  /// this runs before every layout mount: a repeater (`EACH`) that is a child of a vertical
  /// `SCROLL_VIEW`, or of the `STACK` that is its only child, then mounts only that many items,
  /// and the renderer mounts the rest (`materializeRepeater(_:more:)`) as the list scrolls, or
  /// all at once on a path that renders it eagerly. Mirrors Android's `syncRepeaterWindow`.
  public func syncRepeaterWindow() {
    let vp = getRawPointerOrZero()
    guard vp != 0 else { return }
    c_upb_viewport_set_repeater_window(vp, Int64(Self.effectiveRepeaterWindow))
  }

  /// How many items of the repeater at `handle` its window leaves unmounted; 0 for any other
  /// node.
  public func repeaterPending(_ handle: Int64) -> Int {
    let vp = getRawPointerOrZero()
    guard vp != 0 else { return 0 }
    return Int(clamping: c_upb_viewport_repeater_pending(vp, handle))
  }

  /// Mounts `more` further items of the windowed repeater at `handle` (every remaining item when
  /// `more` is negative), appended after the mounted ones, which keep their handles. Returns the
  /// changed handles, the repeater's own among them, as `applyChangedKeysFast` does; empty when
  /// nothing was pending. Safe off the main actor: it is the reconcile a state write runs.
  @discardableResult
  public func materializeRepeater(
    _ handle: Int64,
    more: Int,
    notify: Bool = true
  ) -> [Int64] {
    let vp = getRawPointerOrZero()
    guard vp != 0 else { return [] }
    let inlineCapacity = 64
    let result: [Int64] = withUnsafeTemporaryAllocation(
      of: Int64.self, capacity: inlineCapacity
    ) { buf in
      let total = c_upb_viewport_materialize_repeater(
        vp, handle, Int64(more < 0 ? -1 : more), buf.baseAddress, inlineCapacity)
      guard total > 0 else { return [] }
      let count = Int(total)
      if count <= inlineCapacity {
        return Array(buf.prefix(count))
      }
      // More changed nodes than the inline buffer holds: the core kept the full list.
      var all = [Int64](repeating: 0, count: count)
      let copied = all.withUnsafeMutableBufferPointer { out in
        c_upb_viewport_take_changed_handles(out.baseAddress, out.count)
      }
      return Array(all.prefix(copied))
    }
    if notify && !result.isEmpty {
      notifyNodesChanged(result)
    }
    return result
  }

  /// Synchronously mounts `more` further items of the windowed repeater at `handle` without
  /// firing `notifyNodesChanged` (used when prebuilding or replanning an eager scroll view).
  @discardableResult
  public func materializeRepeaterSync(_ handle: Int64, more: Int = -1) -> [Int64] {
    materializeRepeater(handle, more: more, notify: false)
  }

  /// Mounts windowed-repeater rows until a node with `targetId` exists, plus `lookahead` rows
  /// past it, so a scroll to that id has something to land on. Instance ids are deterministic
  /// (`<each>:<index>` or `<each>:k<key>`), so the core finds the row without mounting the rest
  /// of the list. Returns the changed handles, as `materializeRepeater` does; empty when the id
  /// is already mounted or names no repeater row.
  @discardableResult
  public func revealId(_ targetId: String, lookahead: Int) -> [Int64] {
    let vp = getRawPointerOrZero()
    guard vp != 0, !targetId.isEmpty else { return [] }
    var target = targetId
    let inlineCapacity = 64
    let result: [Int64] = target.withUTF8 { utf8 in
      withUnsafeTemporaryAllocation(of: Int64.self, capacity: inlineCapacity) { buf in
        let total = c_upb_viewport_reveal_id(
          vp, utf8.baseAddress, utf8.count, Int64(max(lookahead, 0)), buf.baseAddress,
          inlineCapacity)
        guard total > 0 else { return [] }
        let count = Int(total)
        if count <= inlineCapacity {
          return Array(buf.prefix(count))
        }
        var all = [Int64](repeating: 0, count: count)
        let copied = all.withUnsafeMutableBufferPointer { out in
          c_upb_viewport_take_changed_handles(out.baseAddress, out.count)
        }
        return Array(all.prefix(copied))
      }
    }
    if !result.isEmpty {
      notifyNodesChanged(result)
    }
    return result
  }

  /// The node ids `NodeInvalidationTracker` has to re-render for `handles` in the published tree.
  /// Bindings and repeaters are addressed by node id, so every directly patched node has one; an
  /// id-less handle (an ancestor whose subtree or flattening bits flipped) has no channel of its
  /// own and resolves to its nearest identified ancestor, whose body re-renders it.
  public func nodeIds(forHandles handles: [Int64]) -> Set<String> {
    return nodeIds(forHandles: handles, isMounted: nil)
  }

  /// `nodeIds(forHandles:)`, less the unmounted nodes that sit in a hidden subtree.
  ///
  /// A `hidden` node (typed `hidden`, or a `conditional_render` that is off) renders nothing, so
  /// nothing under it mounts. A binding inside such a subtree still re-evaluates
  /// on every write and reports its node changed; left in, the id has no subscriber and the
  /// canvas would redraw everything to show nothing new. Dropping it is safe both ways: a node
  /// that turns visible is no longer hidden in the published tree and stays in, and one that
  /// turns hidden was mounted and stays in so its view can go.
  func nodeIds(forHandles handles: [Int64], isMounted: ((String) -> Bool)?) -> Set<String> {
    guard !handles.isEmpty else { return [] }
    let vp = getRawPointerOrZero()
    guard vp != 0 else { return [] }
    var ids = Set<String>()
    ids.reserveCapacity(handles.count)
    for handle in handles {
      var node = UpbNode(handle: handle)
      while node.isValid {
        let id = node.id(vp: vp)
        if !id.isEmpty {
          if let isMounted, !isMounted(id), Self.isInHiddenSubtree(node, vp: vp) { break }
          ids.insert(id)
          break
        }
        node = node.parent(vp: vp)
      }
    }
    return ids
  }

  /// Whether `node` or one of its ancestors is `hidden` in the published tree.
  static func isInHiddenSubtree(_ node: UpbNode, vp: Int64) -> Bool {
    var current = node
    while current.isValid {
      if current.hiddenVal(vp: vp) { return true }
      current = current.parent(vp: vp)
    }
    return false
  }
}

/// Handle of the render tree's root, or an invalid node if there is no tree.
@inline(__always)
public func upbRoot(vp: Int64) -> UpbNode {
  registerViewportGeneration(vp: vp)
  return UpbNode(handle: c_upb_tree_root(vp))
}

/// Resolves an authored node id, or an invalid node if it is not present.
@inline(__always)
public func upbFindById(vp: Int64, id: String) -> UpbNode {
  registerViewportGeneration(vp: vp)
  let handle: Int64 =
    id.utf8.withContiguousStorageIfAvailable { buf in
      c_upb_tree_find_by_id(vp, buf.baseAddress, buf.count)
    }
    ?? id.withCString { cstr in
      c_upb_tree_find_by_id(vp, UnsafePointer<UInt8>(OpaquePointer(cstr)), id.utf8.count)
    }
  return UpbNode(handle: handle)
}

extension UpbNode {
  /// Number of children.
  @inline(__always)
  public func childCount(vp: Int64) -> Int32 {
    return c_upb_tree_child_count(vp, handle)
  }

  /// The `index`th child, or an invalid node if out of range.
  @inline(__always)
  public func child(vp: Int64, index: Int32) -> UpbNode {
    return UpbNode(handle: c_upb_tree_child(vp, handle, index))
  }

  /// The parent, or an invalid node for the root.
  @inline(__always)
  public func parent(vp: Int64) -> UpbNode {
    return UpbNode(handle: c_upb_tree_parent(vp, handle))
  }

  /// 0-based index of this node within its parent's contiguous child run, or `-1` if this node is
  /// the root or invalid.
  @inline(__always)
  public func indexInParent(vp: Int64) -> Int32 {
    return c_upb_tree_index_in_parent(vp, handle)
  }

  /// Nearest ancestor carrying `RENDER_FLAG_HAS_LOGGING`, or an invalid node if top-level.
  @inline(__always)
  public func loggedParent(vp: Int64) -> UpbNode {
    return UpbNode(handle: c_upb_tree_logged_parent(vp, handle))
  }

  /// 0-based index of this node among direct logged children of `loggedParent(vp:)`, or `-1`.
  @inline(__always)
  public func loggedSiblingIndex(vp: Int64) -> Int32 {
    return c_upb_tree_logged_sibling_index(vp, handle)
  }

  /// Whether this handle still resolves against the viewport's current tree.
  @inline(__always)
  public func resolves(vp: Int64) -> Bool {
    return c_upb_tree_is_valid(vp, handle) != 0
  }

  /// Children in order. Materialises handles only, not nodes.
  @inline(__always)
  public func forEachChild(vp: Int64, _ action: (UpbNode) -> Void) {
    let n = childCount(vp: vp)
    var i: Int32 = 0
    while i < n {
      action(child(vp: vp, index: i))
      i += 1
    }
  }

  /// `children`, for callers that already hold the viewport pointer: no registry
  /// lookup, one child-count read and one handle read per child.
  public func children(vp: Int64) -> [UpbNode] {
    let n = childCount(vp: vp)
    guard n > 0 else { return [] }
    var out: [UpbNode] = []
    out.reserveCapacity(Int(n))
    var i: Int32 = 0
    while i < n {
      out.append(child(vp: vp, index: i))
      i += 1
    }
    return out
  }

  /// This node's hover style, or an invalid node if it declares none.
  @inline(__always)
  public func hoverStyle(vp: Int64) -> UpbNode {
    return UpbNode(handle: c_upb_tree_hover_style(vp, handle))
  }

  /// This node's active (pressed) style, or an invalid node if it declares none.
  @inline(__always)
  public func activeStyle(vp: Int64) -> UpbNode {
    return UpbNode(handle: c_upb_tree_active_style(vp, handle))
  }

  /// The `StyleState` bits this node styles: the interaction states worth tracking for it.
  @inline(__always)
  public func interactionStates(vp: Int64) -> StyleState {
    return isValid ? StyleState(rawValue: c_upb_tree_interaction_states(vp, handle)) : []
  }

  /// The node whose style is this node's with the `active` states on, cumulative
  /// (hovered-and-pressed reads the cascade's hover+pressed combo); this node itself when
  /// `active` is empty or names no state it styles.
  @inline(__always)
  public func stateStyle(vp: Int64, active: StyleState) -> UpbNode {
    if active.isEmpty || !isValid { return self }
    return UpbNode(handle: c_upb_tree_state_style(vp, handle, active.rawValue))
  }

  /// This node's facet ids with the `active` states on, or `nil` for a stale handle. A facet its
  /// style overrides (or a resolved direction) replace reads `STYLE_FACET_OWN`. Equal ids are
  /// equal resolved facets while the style table is loaded, so host objects derived from a facet
  /// can be cached by its id.
  public func styleRef(vp: Int64, active: StyleState = []) -> StyleRefIds? {
    guard isValid else { return nil }
    var ids: (UInt32, UInt32, UInt32) = (0, 0, 0)
    let ok = withUnsafeMutableBytes(of: &ids) { raw -> UInt8 in
      c_upb_tree_style_ref(
        vp, handle, active.rawValue, raw.baseAddress?.assumingMemoryBound(to: UInt32.self))
    }
    guard ok != 0 else { return nil }
    return StyleRefIds(layout: ids.0, text: ids.1, paint: ids.2)
  }

  /// Precomputed 64-bit bitmask of style and render traits for this node, or 0 for an invalid node.
  @inline(__always)
  public func renderFlags(vp: Int64) -> UInt64 {
    return isValid ? c_upb_tree_render_flags(vp, handle) : 0
  }

  /// Flat-canvas mode of this node's whole subtree: 0 = pure, 1 = hybrid, 2 = compose
  /// (`UpbNodeTree::subtree_flat_mode`). An invalid node reads as compose.
  @inline(__always)
  public func subtreeFlatMode(vp: Int64) -> Int32 {
    return isValid ? c_upb_tree_subtree_flat_mode(vp, handle) : 2
  }

  /// `FLAT_REASON_*` bits of this node's whole subtree (`UpbNodeTree::subtree_flat_reasons`), or
  /// 0 for an invalid node.
  @inline(__always)
  public func subtreeFlatReasons(vp: Int64) -> UInt32 {
    return isValid ? c_upb_tree_subtree_flat_reasons(vp, handle) : 0
  }

  /// Which `DimensionValue` arm each padding edge, margin edge and size constraint of this node
  /// uses (`UpbNodeTree::edge_kinds`), decoded with ``UpbEdgeKinds``; 0 for an invalid node or
  /// when none is set. One C call replaces the per-edge `has_dp` / `has_token_key` /
  /// `has_percentage` probes.
  @inline(__always)
  public func edgeKinds(vp: Int64) -> UInt64 {
    return isValid ? c_upb_tree_edge_kinds(vp, handle) : 0
  }

  /// Low 64 bits of precomputed `TEXT` scalar typography (`font_size` bits in `0..32`, `color.argb`
  /// in `32..64`).
  @inline(__always)
  public func typoLo(vp: Int64) -> UInt64 {
    return isValid ? c_upb_tree_typo_lo(vp, handle) : 0
  }

  /// High 64 bits of precomputed `TEXT` scalar typography (`line_height` bits, `font_weight`,
  /// kinds, enums, and `TYPO_FLAG_*` bits).
  @inline(__always)
  public func typoHi(vp: Int64) -> UInt64 {
    return isValid ? c_upb_tree_typo_hi(vp, handle) : 0
  }

  /// Both words of precomputed `TEXT` scalar typography in a single C-ABI call.
  @inline(__always)
  public func packedTypography(vp: Int64) -> (lo: UInt64, hi: UInt64) {
    guard isValid else { return (0, 0) }
    var lo: UInt64 = 0
    var hi: UInt64 = 0
    c_upb_tree_text_typography(vp, handle, &lo, &hi)
    return (lo, hi)
  }

  /// Precomputed UTF-16 character-range styled spans for this `TEXT` node (authored `styled_runs`
  /// or coalesced inline `TEXT` children), or `[]` when absent.
  public func packedTextSpans(vp: Int64) -> [AetherPackedTextSpan] {
    guard isValid, vp != 0 else { return [] }
    let stackCapSpans = 16
    var neededSpans = 0
    let fromStack: [AetherPackedTextSpan]? = withUnsafeTemporaryAllocation(
      of: Int32.self, capacity: stackCapSpans * PACKED_TEXT_SPAN_INTS
    ) { stack -> [AetherPackedTextSpan]? in
      guard let base = stack.baseAddress else { return nil }
      let spanCount = c_upb_tree_text_spans(vp, handle, base, stackCapSpans)
      neededSpans = spanCount
      guard spanCount > 0 else { return [] }
      guard spanCount <= stackCapSpans else { return nil }
      return Self.decodePackedTextSpans(base: base, spanCount: spanCount)
    }
    if let fromStack = fromStack { return fromStack }
    let spanCount = neededSpans > 0 ? neededSpans : c_upb_tree_text_spans(vp, handle, nil, 0)
    guard spanCount > 0 else { return [] }
    return withUnsafeTemporaryAllocation(
      of: Int32.self, capacity: spanCount * PACKED_TEXT_SPAN_INTS
    ) { buf in
      guard let base = buf.baseAddress else { return [] }
      let written = c_upb_tree_text_spans(vp, handle, base, spanCount)
      guard written == spanCount else { return [] }
      return Self.decodePackedTextSpans(base: base, spanCount: written)
    }
  }

  /// Packed spans of this node's `truncation_indicator.styled_runs` over the indicator text
  /// (`runRef` = `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i`), folded by the core exactly as FastText
  /// folds them (linked `style`, `semantic_tag`, `link_url`), or `[]` when it has none.
  public func indicatorPackedTextSpans(vp: Int64) -> [AetherPackedTextSpan] {
    guard isValid, vp != 0 else { return [] }
    let spanCount = c_upb_tree_indicator_text_spans(vp, handle, nil, 0)
    guard spanCount > 0 else { return [] }
    return withUnsafeTemporaryAllocation(
      of: Int32.self, capacity: spanCount * PACKED_TEXT_SPAN_INTS
    ) { buf in
      guard let base = buf.baseAddress else { return [] }
      let written = c_upb_tree_indicator_text_spans(vp, handle, base, spanCount)
      guard written == spanCount else { return [] }
      return Self.decodePackedTextSpans(base: base, spanCount: written)
    }
  }

  private static func decodePackedTextSpans(
    base: UnsafePointer<Int32>, spanCount: Int
  ) -> [AetherPackedTextSpan] {
    guard spanCount > 0 else { return [] }
    var spans: [AetherPackedTextSpan] = []
    spans.reserveCapacity(spanCount)
    for i in 0..<spanCount {
      let offset = i * PACKED_TEXT_SPAN_INTS
      let startUtf16 = Int(base[offset])
      let endUtf16 = Int(base[offset + 1])
      let fgArgb = UInt32(bitPattern: base[offset + 2])
      let bgArgb = UInt32(bitPattern: base[offset + 3])
      let fontSizeBits = UInt32(bitPattern: base[offset + 4])
      let fontSizeValue = Float(bitPattern: fontSizeBits)
      let fontWeight = base[offset + 5]
      let styleFlags = base[offset + 6]
      let runRef = UInt32(bitPattern: base[offset + 7])
      spans.append(
        AetherPackedTextSpan(
          startUtf16: startUtf16,
          endUtf16: endUtf16,
          fgArgb: fgArgb,
          bgArgb: bgArgb,
          fontSizeValue: fontSizeValue,
          fontWeight: fontWeight,
          styleFlags: styleFlags,
          runRef: runRef
        )
      )
    }
    return spans
  }

  /// Coalesced text string when this `TEXT` node has empty `text_value` and its leaf `TEXT`
  /// children were coalesced into styled spans at tree build time, or `nil` when not coalesced.
  public func coalescedText(vp: Int64) -> String? {
    guard isValid, vp != 0 else { return nil }
    let stackCap = 512
    var neededSize = 0
    let fromStack: String?? = withUnsafeTemporaryAllocation(of: UInt8.self, capacity: stackCap) {
      stack -> String?? in
      guard let base = stack.baseAddress else { return nil }
      let size = c_upb_tree_coalesced_text(vp, handle, base, stackCap)
      neededSize = size
      guard size > 0 else { return .some(nil) }
      guard size <= stackCap else { return nil }
      return .some(String(decoding: UnsafeBufferPointer(start: base, count: size), as: UTF8.self))
    }
    if let fromStack = fromStack { return fromStack }
    let size = neededSize > 0 ? neededSize : c_upb_tree_coalesced_text(vp, handle, nil, 0)
    guard size > 0 else { return nil }
    return withUnsafeTemporaryAllocation(of: UInt8.self, capacity: size) { buf in
      guard let base = buf.baseAddress else { return nil }
      let written = c_upb_tree_coalesced_text(vp, handle, base, size)
      guard written == size else { return nil }
      return String(decoding: UnsafeBufferPointer(start: base, count: written), as: UTF8.self)
    }
  }
}

extension ClientNodeType {
  public static func fromProtoType(_ t: Int32) -> ClientNodeType {
    switch t {
    case 0: return .box
    case 1: return .stack
    case 2: return .text
    case 3: return .button
    case 4: return .image
    case 5: return .input
    case 6: return .scrollView
    case 7: return .each
    case 8: return .screen
    case 9: return .router
    case 10: return .route
    case 11: return .dialog
    case 12: return .drawer
    case 13: return .custom
    case 14: return .subLayoutRef
    case 15: return .lazyView
    case 16: return .suspense
    case 17: return .errorBoundary
    case 18: return .fallback
    case 19: return .video
    case 20: return .svg
    case 21: return .html
    case 22: return .nativeView
    case 23: return .checkbox
    case 24: return .radioButton
    case 25: return .slider
    case 26: return .switch
    case 27: return .picker
    case 28: return .datePicker
    case 30: return .progress
    case 31: return .cameraView
    case 29, 32: return .canvas
    case 33: return .audio
    case 34: return .icon
    case 35: return .segmentedControl
    case 36: return .appBar
    case 37: return .dialogActions
    default: return .box
    }
  }

  /// The `ComponentRegistry` key of this type's builder: the one place a built-in's registry name
  /// is defined. Built-ins register under it (`ComponentRegistry.register(nodeType:builder:)`),
  /// dispatch looks it up, and a host overrides a built-in by registering the same key. Exhaustive
  /// on purpose: a new `ClientNodeType` without a key is a compile error.
  public var registryKey: String {
    switch self {
    case .custom: return "custom"
    case .box: return "box"
    case .stack: return "stack"
    case .text: return "text"
    case .button: return "Button"
    case .image: return "image"
    case .input: return "input"
    case .scrollView: return "scrollview"
    case .each: return "each"
    case .screen: return "Screen"
    case .router: return "Router"
    case .route: return "Route"
    case .dialog: return "dialog"
    case .drawer: return "drawer"
    case .subLayoutRef: return "SubLayoutRef"
    case .lazyView: return "LazyView"
    case .suspense: return "Suspense"
    case .errorBoundary: return "ErrorBoundary"
    case .fallback: return "Fallback"
    case .video: return "video"
    case .svg: return "svg"
    case .html: return "html"
    case .nativeView: return "NativeView"
    case .checkbox: return "Checkbox"
    case .radioButton: return "RadioButton"
    case .slider: return "Slider"
    case .switch: return "Switch"
    case .picker: return "Picker"
    case .datePicker: return "DatePicker"
    case .progress: return "Progress"
    case .cameraView: return "CameraView"
    case .canvas: return "canvas"
    case .audio: return "Audio"
    case .icon: return "Icon"
    case .segmentedControl: return "SegmentedControl"
    case .appBar: return "AppBar"
    case .dialogActions: return "DialogActions"
    }
  }

  /// Whether this type lays out as a STACK: `NODE_TYPE_STACK` itself and the built-ins
  /// `layout.proto` defines as STACK layouts (`NODE_TYPE_APP_BAR`, `NODE_TYPE_DIALOG_ACTIONS`).
  /// Sizing checks that special-case a STACK (fill, stretch, a stack parent's axis) go through
  /// this, so those built-ins size exactly as a STACK does. They render through their own builders,
  /// so the optimisations that render a STACK's children in its place (pure-layout unwrapping,
  /// lazy-scroll hoisting) stay plain-STACK only.
  public var isStackLayout: Bool {
    @inline(__always) get {
      switch self {
      case .stack, .appBar, .dialogActions: return true
      default: return false
      }
    }
  }
}

/// `ClientNodeType.isStackLayout` for an optional type (a node's `parentType`).
@inline(__always)
public func isStackLayout(_ type: ClientNodeType?) -> Bool {
  return type?.isStackLayout ?? false
}

/// The size of the `AetherHost` that hosts the screen, recorded with the `sys.viewport_*`
/// keys (`writeViewportMetrics`). CSS `vw` / `vh` are fractions of the page's viewport, which on
/// web is the area the screen renders into, so a canvas smaller than its window (a sheet, a
/// split pane, a test harness) must not resolve them against the window. `nil` until a canvas
/// has reported its size.
public enum CanvasViewport {
  nonisolated(unsafe) public static var size: CGSize?
}

/// Resolves the active window scene's bounds so `vw` / `vh` / `%` fallbacks respect
/// iPad Split View, Stage Manager, sheets, and multi-window scenes instead of physical screen size.
/// A canvas size recorded in `CanvasViewport` wins.
internal func aetherViewportBounds() -> CGRect {
  if let size = CanvasViewport.size, size.width > 0, size.height > 0 {
    return CGRect(origin: .zero, size: size)
  }
  if Thread.isMainThread {
    return MainActor.assumeIsolated {
      #if canImport(UIKit)
        for scene in UIApplication.shared.connectedScenes {
          guard let windowScene = scene as? UIWindowScene else { continue }
          if let keyWindow = windowScene.windows.first(where: { $0.isKeyWindow })
            ?? windowScene.windows.first
          {
            let bounds = keyWindow.bounds
            if bounds.width > 0 && bounds.height > 0 {
              return bounds
            }
          }
        }
        return UIScreen.main.bounds
      #elseif canImport(AppKit)
        if let keyWindow = NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first {
          let frame = keyWindow.contentLayoutRect
          if frame.width > 0 && frame.height > 0 {
            return CGRect(origin: .zero, size: frame.size)
          }
        }
        return PlatformShim.mainScreenBounds
      #else
        return PlatformShim.mainScreenBounds
      #endif
    }
  }
  return CGRect(x: 0, y: 0, width: 390, height: 844)
}

/// `StyleSet.interaction_states` bits: an active mask is any combination of them.
public struct StyleState: OptionSet, Hashable, Sendable {
  public let rawValue: UInt32
  public init(rawValue: UInt32) { self.rawValue = rawValue }

  public static let focus = StyleState(rawValue: 1)
  public static let focusVisible = StyleState(rawValue: 2)
  public static let hover = StyleState(rawValue: 4)
  public static let pressed = StyleState(rawValue: 8)
}

/// Dirty phases of a changed node (`c_upb_viewport_take_dirty_phases`): which renderer passes the
/// change invalidates. A node with neither `.layout` nor `.text` keeps its measured layout.
public struct StylePhase: OptionSet, Hashable, Sendable {
  public let rawValue: UInt8
  public init(rawValue: UInt8) { self.rawValue = rawValue }

  public static let layout = StylePhase(rawValue: 1)
  public static let text = StylePhase(rawValue: 2)
  public static let paint = StylePhase(rawValue: 4)
  public static let all: StylePhase = [.layout, .text, .paint]

  /// Whether only paint changed: layout and text measurement are unaffected.
  public var isPaintOnly: Bool { !contains(.layout) && !contains(.text) }
}

/// The facet id `UpbNode.styleRef` reports for a facet the node's style overrides replace
/// (`UINode.applied_style_overrides`): no table facet names it, so never key a cache by it.
public let STYLE_FACET_OWN: UInt32 = .max

/// A node's facet ids (`UpbNode.styleRef`); 0 is "no facet", `STYLE_FACET_OWN` a facet its style
/// overrides replace.
public struct StyleRefIds: Hashable, Sendable {
  public let layout: UInt32
  public let text: UInt32
  public let paint: UInt32
}

/// The `StylePhase` of each of `handles`, which a data update just reported changed, from the
/// core's dirty-phase record (`c_upb_viewport_take_dirty_phases`); every phase when the core has
/// none (or `vp` is 0).
internal func takeDirtyPhases(vp: Int64, handles: [Int64]) -> [StylePhase] {
  guard vp != 0, !handles.isEmpty else {
    return Array(repeating: .all, count: handles.count)
  }
  var raw = [UInt8](repeating: StylePhase.all.rawValue, count: handles.count)
  let written = handles.withUnsafeBufferPointer { hs in
    raw.withUnsafeMutableBufferPointer { out in
      c_upb_viewport_take_dirty_phases(vp, hs.baseAddress, hs.count, out.baseAddress)
    }
  }
  if written != handles.count {
    return Array(repeating: .all, count: handles.count)
  }
  return raw.map { StylePhase(rawValue: $0) }
}
