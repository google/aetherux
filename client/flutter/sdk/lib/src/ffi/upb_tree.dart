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

// ignore_for_file: camel_case_types, non_constant_identifier_names

@ffi.DefaultAsset('package:aether_flutter/aether_client_core_flutter')
library;

import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

import 'core_bridge.dart' as core;
import 'upb_ffi_utils.dart';
import 'upb_node.g.dart';

/// Mirrors `#[repr(C)] pub struct PackedTextSpan` (32 bytes = 8 words) in
/// `core/src/upb_node_tree_pack.rs`.
final class PackedTextSpan extends ffi.Struct {
  @ffi.Int32()
  external int startUtf16;

  @ffi.Int32()
  external int endUtf16;

  @ffi.Uint32()
  external int fgArgb;

  @ffi.Uint32()
  external int bgArgb;

  @ffi.Uint32()
  external int fontSizeBits;

  @ffi.Int32()
  external int fontWeight;

  @ffi.Uint32()
  external int styleFlags;

  @ffi.Uint32()
  external int runRef;
}

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_upb_viewport_retain',
  isLeaf: true,
)
external int c_upb_viewport_retain(int viewportPtr);

@ffi.Native<ffi.Void Function(ffi.Int64)>(symbol: 'c_upb_viewport_release')
external void c_upb_viewport_release(int viewportPtr);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_upb_tree_root',
  isLeaf: true,
)
external int c_upb_tree_root(int viewportPtr);

@ffi.Native<ffi.Int32 Function(ffi.Int64)>(
  symbol: 'c_upb_tree_node_count',
  isLeaf: true,
)
external int c_upb_tree_node_count(int viewportPtr);

@ffi.Native<ffi.Int32 Function(ffi.Int64)>(
  symbol: 'c_upb_tree_generation',
  isLeaf: true,
)
external int c_upb_tree_generation(int viewportPtr);

@ffi.Native<ffi.Int64 Function(ffi.Int64)>(
  symbol: 'c_upb_tree_revision',
  isLeaf: true,
)
external int c_upb_tree_revision(int viewportPtr);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_upb_tree_needs_compaction',
  isLeaf: true,
)
external int c_upb_tree_needs_compaction(int viewportPtr);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(symbol: 'c_upb_tree_compact')
external int c_upb_tree_compact(int viewportPtr);

@ffi.Native<ffi.Int32 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_child_count',
  isLeaf: true,
)
external int c_upb_tree_child_count(int viewportPtr, int handle);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64, ffi.Int32)>(
  symbol: 'c_upb_tree_child',
  isLeaf: true,
)
external int c_upb_tree_child(int viewportPtr, int handle, int index);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_parent',
  isLeaf: true,
)
external int c_upb_tree_parent(int viewportPtr, int handle);

/// The node whose text-color transition (STATE_SEMANTICS.md §17.3) animates
/// `handle`'s color: `handle`, an ancestor it inherits its color from, or `-1`
/// when none (`UpbNodeTree::text_color_transition_source`).
@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_text_color_transition_source',
  isLeaf: true,
)
external int c_upb_tree_text_color_transition_source(
  int viewportPtr,
  int handle,
);

@ffi.Native<ffi.Int32 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_index_in_parent',
  isLeaf: true,
)
external int c_upb_tree_index_in_parent(int viewportPtr, int handle);

@ffi.Native<ffi.Uint8 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_is_valid',
  isLeaf: true,
)
external int c_upb_tree_is_valid(int viewportPtr, int handle);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_hover_style',
  isLeaf: true,
)
external int c_upb_tree_hover_style(int viewportPtr, int handle);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_active_style',
  isLeaf: true,
)
external int c_upb_tree_active_style(int viewportPtr, int handle);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64, ffi.Uint32)>(
  symbol: 'c_upb_tree_state_style',
  isLeaf: true,
)
external int c_upb_tree_state_style(int viewportPtr, int handle, int mask);

@ffi.Native<ffi.Uint32 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_interaction_states',
  isLeaf: true,
)
external int c_upb_tree_interaction_states(int viewportPtr, int handle);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_render_flags',
  isLeaf: true,
)
external int c_upb_tree_render_flags(int viewportPtr, int handle);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_edge_kinds',
  isLeaf: true,
)
external int c_upb_tree_edge_kinds(int viewportPtr, int handle);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_typo_lo',
  isLeaf: true,
)
external int c_upb_tree_typo_lo(int viewportPtr, int handle);

@ffi.Native<ffi.Uint64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_tree_typo_hi',
  isLeaf: true,
)
external int c_upb_tree_typo_hi(int viewportPtr, int handle);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint64>,
    ffi.Pointer<ffi.Uint64>,
  )
>(symbol: 'c_upb_tree_text_typography', isLeaf: true)
external void c_upb_tree_text_typography(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Uint64> outLo,
  ffi.Pointer<ffi.Uint64> outHi,
);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_upb_tree_find_by_id',
  isLeaf: true,
)
external int c_upb_tree_find_by_id(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)
>(symbol: 'c_upb_tree_node_proto_bytes', isLeaf: true)
external int c_upb_tree_node_proto_bytes(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_upb_tree_state_binding_ast_bytes', isLeaf: true)
external int c_upb_tree_state_binding_ast_bytes(
  int viewportPtr,
  int handle,
  int i0,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_upb_tree_action_bytes', isLeaf: true)
external int c_upb_tree_action_bytes(
  int viewportPtr,
  int handle,
  int i0,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Uint32,
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_upb_tree_run_action_bytes', isLeaf: true)
external int c_upb_tree_run_action_bytes(
  int viewportPtr,
  int handle,
  int runRef,
  int i1,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<PackedTextSpan>, ffi.Size)
>(symbol: 'c_upb_tree_text_spans', isLeaf: true)
external int c_upb_tree_text_spans(
  int viewportPtr,
  int handle,
  ffi.Pointer<PackedTextSpan> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<PackedTextSpan>, ffi.Size)
>(symbol: 'c_upb_tree_indicator_text_spans', isLeaf: true)
external int c_upb_tree_indicator_text_spans(
  int viewportPtr,
  int handle,
  ffi.Pointer<PackedTextSpan> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(ffi.Int64, ffi.Int64, ffi.Pointer<ffi.Uint8>, ffi.Size)
>(symbol: 'c_upb_tree_coalesced_text', isLeaf: true)
external int c_upb_tree_coalesced_text(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Uint8 Function(ffi.Int64)>(
  symbol: 'c_upb_viewport_has_state_derivation',
  isLeaf: true,
)
external int c_upb_viewport_has_state_derivation(int viewportPtr);

@ffi.Native<
  ffi.Int64 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_upb_viewport_apply_changed_key')
external int c_upb_viewport_apply_changed_key(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> keyPtr,
  int keyLen,
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Int64>, ffi.Size)>(
  symbol: 'c_upb_viewport_take_changed_handles',
  isLeaf: true,
)
external int c_upb_viewport_take_changed_handles(
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Int64 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_upb_viewport_apply_tree_patches')
external int c_upb_viewport_apply_tree_patches(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> patchesPtr,
  int patchesLen,
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Void Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_viewport_set_repeater_window',
)
external void c_upb_viewport_set_repeater_window(int viewportPtr, int window);

@ffi.Native<ffi.Int64 Function(ffi.Int64, ffi.Int64)>(
  symbol: 'c_upb_viewport_repeater_pending',
  isLeaf: true,
)
external int c_upb_viewport_repeater_pending(int viewportPtr, int nodeHandle);

@ffi.Native<
  ffi.Int64 Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_upb_viewport_materialize_repeater')
external int c_upb_viewport_materialize_repeater(
  int viewportPtr,
  int nodeHandle,
  int more,
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Int64 Function(
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Int64,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_upb_viewport_reveal_id')
external int c_upb_viewport_reveal_id(
  int viewportPtr,
  ffi.Pointer<ffi.Uint8> targetPtr,
  int targetLen,
  int lookahead,
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Uint8,
    ffi.Uint32,
    ffi.Float,
    ffi.Float,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
  )
>(symbol: 'c_upb_tree_plan_lazy_scroll', isLeaf: true)
external int c_upb_tree_plan_lazy_scroll(
  int viewportPtr,
  int scrollView,
  int isVirtualized,
  int hostOverrides,
  double viewportWidthDp,
  double viewportHeightDp,
  ffi.Pointer<ffi.Int64> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Pointer<ffi.Int64>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
  )
>(symbol: 'c_upb_viewport_take_dirty_phases', isLeaf: true)
external int c_upb_viewport_take_dirty_phases(
  int viewportPtr,
  ffi.Pointer<ffi.Int64> handles,
  int len,
  ffi.Pointer<ffi.Uint8> outPhases,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Float>,
    ffi.Pointer<ffi.Float>,
    ffi.Pointer<ffi.Uint8>,
    ffi.Pointer<ffi.Int32>,
  )
>(symbol: 'c_upb_canvas_2d_info', isLeaf: true)
external void c_upb_canvas_2d_info(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Float> outWidth,
  ffi.Pointer<ffi.Float> outHeight,
  ffi.Pointer<ffi.Uint8> outAnimate,
  ffi.Pointer<ffi.Int32> outTargetFps,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Uint8,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_upb_eval_canvas_display_list')
external int c_upb_eval_canvas_display_list(
  int viewportPtr,
  int handle,
  double width,
  double height,
  double dpr,
  double tSec,
  double dtSec,
  double pointerX,
  double pointerY,
  int pointerDown,
  int isTrusted,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.Void Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Pointer<ffi.Uint8>,
    ffi.Pointer<ffi.Int32>,
  )
>(symbol: 'c_upb_svg_animation_info', isLeaf: true)
external void c_upb_svg_animation_info(
  int viewportPtr,
  int handle,
  ffi.Pointer<ffi.Uint8> outIsAnimated,
  ffi.Pointer<ffi.Int32> outTargetFps,
);

@ffi.Native<
  ffi.Size Function(
    ffi.Int64,
    ffi.Int64,
    ffi.Float,
    ffi.Float,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Double,
    ffi.Uint8,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_upb_eval_svg_display_list')
external int c_upb_eval_svg_display_list(
  int viewportPtr,
  int handle,
  double targetWidth,
  double targetHeight,
  double tSec,
  double dtSec,
  double pointerX,
  double pointerY,
  int pointerDown,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_upb_take_stashed_display_list',
  isLeaf: true,
)
external int c_upb_take_stashed_display_list(
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

/// Decoded inline styled text run unpacked from [PackedTextSpan].
final class UpbTextSpan {
  const UpbTextSpan({
    required this.start,
    required this.length,
    required this.fgArgb,
    required this.bgArgb,
    required this.fontSize,
    required this.fontWeight,
    required this.styleFlags,
    required this.runRef,
  });

  final int start;
  final int length;
  final int fgArgb;
  final int bgArgb;
  final double fontSize;
  final int fontWeight;
  final int styleFlags;
  final int runRef;

  bool get isBold => (styleFlags & (1 << 0)) != 0;
  bool get isItalic => (styleFlags & (1 << 1)) != 0;
  bool get isUnderline => (styleFlags & (1 << 2)) != 0;
  bool get isStrikethrough => (styleFlags & (1 << 3)) != 0;
  bool get isMonospace => (styleFlags & (1 << 4)) != 0;
  bool get isSmall => (styleFlags & (1 << 5)) != 0;
  bool get isSub => (styleFlags & (1 << 6)) != 0;
  bool get isSup => (styleFlags & (1 << 7)) != 0;
  bool get isCodePill => (styleFlags & (1 << 8)) != 0;
  bool get isMarkPill => (styleFlags & (1 << 9)) != 0;
  bool get isLink => (styleFlags & (1 << 10)) != 0;
  int get decorationStyleCode => (styleFlags >>> 11) & 0x7;
  bool get isAttachment => (styleFlags & (1 << 14)) != 0;
  bool get hasActions => (styleFlags & (1 << 15)) != 0;
  bool get isRoundedBg => (styleFlags & (1 << 16)) != 0;
  bool get hasFontVariations => (styleFlags & (1 << 17)) != 0;
  bool get hasLetterSpacing => (styleFlags & (1 << 19)) != 0;
  double get packedRadiusDp => ((styleFlags >>> 20) & 0x3FF) * 0.25;
  bool get hasFontFamily => (styleFlags & (1 << 30)) != 0;
}

/// High-level helper wrapping UPB render-tree navigation on a live
/// `AetherHostState` pointer.
final class UpbTree {
  const UpbTree(this.viewportPtr);

  final int viewportPtr;

  UpbNode get root => UpbNode(c_upb_tree_root(viewportPtr));

  int get nodeCount => c_upb_tree_node_count(viewportPtr);

  int get generation => c_upb_tree_generation(viewportPtr);

  int get revision => c_upb_tree_revision(viewportPtr);

  bool isValid(UpbNode node) =>
      node.isValid && c_upb_tree_is_valid(viewportPtr, node.handle) != 0;

  int childCount(UpbNode node) =>
      c_upb_tree_child_count(viewportPtr, node.handle);

  UpbNode childAt(UpbNode node, int index) =>
      UpbNode(c_upb_tree_child(viewportPtr, node.handle, index));

  UpbNode findById(String id) {
    if (id.isEmpty) {
      return UpbNode.none;
    }
    return withUtf8Bytes(
      id,
      (ptr, len) => UpbNode(c_upb_tree_find_by_id(viewportPtr, ptr, len)),
    );
  }

  int renderFlags(UpbNode node) =>
      c_upb_tree_render_flags(viewportPtr, node.handle);

  int interactionStates(UpbNode node) =>
      c_upb_tree_interaction_states(viewportPtr, node.handle);

  UpbNode stateStyle(UpbNode node, int mask) => mask == 0
      ? node
      : UpbNode(c_upb_tree_state_style(viewportPtr, node.handle, mask));

  UpbNode hoverStyle(UpbNode node) =>
      UpbNode(c_upb_tree_hover_style(viewportPtr, node.handle));

  UpbNode activeStyle(UpbNode node) =>
      UpbNode(c_upb_tree_active_style(viewportPtr, node.handle));

  int typoLo(UpbNode node) => c_upb_tree_typo_lo(viewportPtr, node.handle);

  int typoHi(UpbNode node) => c_upb_tree_typo_hi(viewportPtr, node.handle);

  String coalescedText(UpbNode node) => upbReadString(
    (ob, bc) => c_upb_tree_coalesced_text(viewportPtr, node.handle, ob, bc),
  );

  String renderedText(UpbNode node) {
    final coalesced = coalescedText(node);
    return coalesced.isNotEmpty ? coalesced : node.textValue(viewportPtr);
  }

  List<UpbTextSpan> textSpans(UpbNode node) {
    if (viewportPtr == 0 || !node.isValid) {
      return const <UpbTextSpan>[];
    }
    const inlineCap = 16;
    final scratch = pkg_ffi.calloc<PackedTextSpan>(inlineCap);
    try {
      final count = c_upb_tree_text_spans(
        viewportPtr,
        node.handle,
        scratch,
        inlineCap,
      );
      if (count <= 0) {
        return const <UpbTextSpan>[];
      }
      if (count <= inlineCap) {
        return _decodeSpans(scratch, count);
      }
      final full = pkg_ffi.calloc<PackedTextSpan>(count);
      try {
        final retry = c_upb_tree_text_spans(
          viewportPtr,
          node.handle,
          full,
          count,
        );
        final n = retry < count ? retry : count;
        return n <= 0 ? const <UpbTextSpan>[] : _decodeSpans(full, n);
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  List<UpbTextSpan> indicatorTextSpans(UpbNode node) {
    if (viewportPtr == 0 || !node.isValid) {
      return const <UpbTextSpan>[];
    }
    const inlineCap = 8;
    final scratch = pkg_ffi.calloc<PackedTextSpan>(inlineCap);
    try {
      final count = c_upb_tree_indicator_text_spans(
        viewportPtr,
        node.handle,
        scratch,
        inlineCap,
      );
      if (count <= 0) {
        return const <UpbTextSpan>[];
      }
      if (count <= inlineCap) {
        return _decodeSpans(scratch, count);
      }
      final full = pkg_ffi.calloc<PackedTextSpan>(count);
      try {
        final retry = c_upb_tree_indicator_text_spans(
          viewportPtr,
          node.handle,
          full,
          count,
        );
        final n = retry < count ? retry : count;
        return n <= 0 ? const <UpbTextSpan>[] : _decodeSpans(full, n);
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  static List<UpbTextSpan> _decodeSpans(
    ffi.Pointer<PackedTextSpan> buf,
    int count,
  ) {
    final byteView = ByteData(4);
    return List<UpbTextSpan>.generate(count, (index) {
      final raw = (buf + index).ref;
      byteView.setUint32(0, raw.fontSizeBits & 0xFFFFFFFF, Endian.little);
      final fs = byteView.getFloat32(0, Endian.little);
      final start = raw.startUtf16;
      final end = raw.endUtf16;
      return UpbTextSpan(
        start: start,
        length: end > start ? end - start : 0,
        fgArgb: raw.fgArgb & 0xFFFFFFFF,
        bgArgb: raw.bgArgb & 0xFFFFFFFF,
        fontSize: fs.isFinite && fs > 0 ? fs : 0,
        fontWeight: raw.fontWeight,
        styleFlags: raw.styleFlags,
        runRef: raw.runRef,
      );
    }, growable: false);
  }

  Uint8List? actionBytes(UpbNode node, int actionIndex) => upbReadBytes(
    (ob, bc) =>
        c_upb_tree_action_bytes(viewportPtr, node.handle, actionIndex, ob, bc),
  );

  Uint8List? runActionBytes(UpbNode node, int runRef, int actionIndex) =>
      upbReadBytes(
        (ob, bc) => c_upb_tree_run_action_bytes(
          viewportPtr,
          node.handle,
          runRef,
          actionIndex,
          ob,
          bc,
        ),
      );

  Uint8List? stateBindingAstBytes(UpbNode node, int bindingIndex) =>
      upbReadBytes(
        (ob, bc) => c_upb_tree_state_binding_ast_bytes(
          viewportPtr,
          node.handle,
          bindingIndex,
          ob,
          bc,
        ),
      );

  Uint8List? nodeProtoBytes(UpbNode node) => upbReadBytes(
    (ob, bc) => c_upb_tree_node_proto_bytes(viewportPtr, node.handle, ob, bc),
  );

  ({double width, double height, bool animate, int targetFps}) canvas2dInfo(
    UpbNode node,
  ) {
    if (viewportPtr == 0 || !node.isValid) {
      return (width: 0.0, height: 0.0, animate: false, targetFps: 60);
    }
    final outW = pkg_ffi.calloc<ffi.Float>();
    final outH = pkg_ffi.calloc<ffi.Float>();
    final outAnim = pkg_ffi.calloc<ffi.Uint8>();
    final outFps = pkg_ffi.calloc<ffi.Int32>();
    try {
      c_upb_canvas_2d_info(
        viewportPtr,
        node.handle,
        outW,
        outH,
        outAnim,
        outFps,
      );
      return (
        width: outW.value,
        height: outH.value,
        animate: outAnim.value != 0,
        targetFps: outFps.value,
      );
    } finally {
      pkg_ffi.calloc.free(outW);
      pkg_ffi.calloc.free(outH);
      pkg_ffi.calloc.free(outAnim);
      pkg_ffi.calloc.free(outFps);
    }
  }

  Uint8List? evalCanvasDisplayList(
    UpbNode node, {
    required double width,
    required double height,
    double dpr = 1.0,
    double tSec = 0.0,
    double dtSec = 0.0,
    double pointerX = -1.0,
    double pointerY = -1.0,
    bool pointerDown = false,
    bool isTrusted = true,
  }) {
    if (viewportPtr == 0 || !node.isValid) {
      return null;
    }
    const inlineCap = 4096;
    final scratch = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
    try {
      final total = c_upb_eval_canvas_display_list(
        viewportPtr,
        node.handle,
        width,
        height,
        dpr,
        tSec,
        dtSec,
        pointerX,
        pointerY,
        pointerDown ? 1 : 0,
        isTrusted ? 1 : 0,
        scratch,
        inlineCap,
      );
      if (total <= 0) {
        return null;
      }
      if (total <= inlineCap) {
        return Uint8List.fromList(scratch.asTypedList(total));
      }
      final full = pkg_ffi.calloc<ffi.Uint8>(total);
      try {
        final copied = c_upb_take_stashed_display_list(full, total);
        if (copied <= 0) {
          return null;
        }
        return Uint8List.fromList(full.asTypedList(copied));
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  ({bool isAnimated, int targetFps}) svgAnimationInfo(UpbNode node) {
    if (viewportPtr == 0 || !node.isValid) {
      return (isAnimated: false, targetFps: 0);
    }
    final outAnim = pkg_ffi.calloc<ffi.Uint8>();
    final outFps = pkg_ffi.calloc<ffi.Int32>();
    try {
      c_upb_svg_animation_info(viewportPtr, node.handle, outAnim, outFps);
      return (isAnimated: outAnim.value != 0, targetFps: outFps.value);
    } finally {
      pkg_ffi.calloc.free(outAnim);
      pkg_ffi.calloc.free(outFps);
    }
  }

  Uint8List? evalSvgDisplayList(
    UpbNode node, {
    required double targetWidth,
    required double targetHeight,
    double tSec = 0.0,
    double dtSec = 0.0,
    double pointerX = -1.0,
    double pointerY = -1.0,
    bool pointerDown = false,
    bool isTrusted = true,
  }) {
    if (viewportPtr == 0 || !node.isValid) {
      return null;
    }
    const inlineCap = 4096;
    final flags = (pointerDown ? 1 : 0) | (isTrusted ? 0 : 2);
    final scratch = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
    try {
      final total = c_upb_eval_svg_display_list(
        viewportPtr,
        node.handle,
        targetWidth,
        targetHeight,
        tSec,
        dtSec,
        pointerX,
        pointerY,
        flags,
        scratch,
        inlineCap,
      );
      if (total <= 0) {
        return null;
      }
      if (total <= inlineCap) {
        return Uint8List.fromList(scratch.asTypedList(total));
      }
      final full = pkg_ffi.calloc<ffi.Uint8>(total);
      try {
        final copied = c_upb_take_stashed_display_list(full, total);
        if (copied <= 0) {
          return null;
        }
        return Uint8List.fromList(full.asTypedList(copied));
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  UpbNode parentOf(UpbNode node) =>
      UpbNode(c_upb_tree_parent(viewportPtr, node.handle));

  int repeaterPending(UpbNode node) =>
      c_upb_viewport_repeater_pending(viewportPtr, node.handle);

  void setRepeaterWindow(int window) {
    if (viewportPtr != 0) {
      c_upb_viewport_set_repeater_window(viewportPtr, window);
    }
  }

  List<int> materializeRepeater(UpbNode node, int more) {
    if (viewportPtr == 0 || !node.isValid) {
      return const <int>[];
    }
    return _readChangedHandles(
      (scratch, cap) => c_upb_viewport_materialize_repeater(
        viewportPtr,
        node.handle,
        more,
        scratch,
        cap,
      ),
    );
  }

  List<int> revealId(String targetId, {int lookahead = 4}) {
    if (viewportPtr == 0 || targetId.isEmpty) {
      return const <int>[];
    }
    return withUtf8Bytes(
      targetId,
      (ptr, len) => _readChangedHandles(
        (scratch, cap) => c_upb_viewport_reveal_id(
          viewportPtr,
          ptr,
          len,
          lookahead,
          scratch,
          cap,
        ),
      ),
    );
  }

  List<int> _readChangedHandles(
    int Function(ffi.Pointer<ffi.Int64> scratch, int cap) invoke,
  ) {
    const inlineCap = 32;
    final scratch = pkg_ffi.calloc<ffi.Int64>(inlineCap);
    try {
      final total = invoke(scratch, inlineCap);
      if (total <= 0) {
        return const <int>[];
      }
      if (total <= inlineCap) {
        return List<int>.from(scratch.asTypedList(total), growable: false);
      }
      final full = pkg_ffi.calloc<ffi.Int64>(total);
      try {
        final copied = c_upb_viewport_take_changed_handles(full, total);
        return List<int>.from(full.asTypedList(copied), growable: false);
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  /// Applies serialized `TreePatches` (or a `LayoutResponse` envelope carrying
  /// `tree_patches`, such as a streamed layout's later frame) to the tree,
  /// returning the changed node handles, or `null` when the batch failed.
  List<int>? applyTreePatches(Uint8List patches) {
    if (patches.isEmpty || viewportPtr == 0) {
      return const <int>[];
    }
    return withNativeBytes(patches, (ptr, len) {
      const inlineCap = 32;
      final scratch = pkg_ffi.calloc<ffi.Int64>(inlineCap);
      try {
        final total = c_upb_viewport_apply_tree_patches(
          viewportPtr,
          ptr,
          len,
          scratch,
          inlineCap,
        );
        if (total < 0) {
          return null;
        }
        if (total <= inlineCap) {
          return List<int>.from(scratch.asTypedList(total), growable: false);
        }
        final full = pkg_ffi.calloc<ffi.Int64>(total);
        try {
          final copied = c_upb_viewport_take_changed_handles(full, total);
          return List<int>.from(full.asTypedList(copied), growable: false);
        } finally {
          pkg_ffi.calloc.free(full);
        }
      } finally {
        pkg_ffi.calloc.free(scratch);
      }
    });
  }

  /// Applies a single mutated state key directly to the UPB tree, returning
  /// the list of invalidated node handles (or `null` when unhandled).
  List<int>? applyChangedKey(String key) {
    if (key.isEmpty || viewportPtr == 0) {
      return const <int>[];
    }
    return withUtf8Bytes(key, (keyPtr, keyLen) {
      const inlineCap = 32;
      final scratch = pkg_ffi.calloc<ffi.Int64>(inlineCap);
      try {
        final total = c_upb_viewport_apply_changed_key(
          viewportPtr,
          keyPtr,
          keyLen,
          scratch,
          inlineCap,
        );
        if (total < 0) {
          return null;
        }
        if (total == 0) {
          return const <int>[];
        }
        if (total <= inlineCap) {
          return List<int>.from(scratch.asTypedList(total), growable: false);
        }
        final full = pkg_ffi.calloc<ffi.Int64>(total);
        try {
          final copied = c_upb_viewport_take_changed_handles(full, total);
          return List<int>.from(full.asTypedList(copied), growable: false);
        } finally {
          pkg_ffi.calloc.free(full);
        }
      } finally {
        pkg_ffi.calloc.free(scratch);
      }
    });
  }

  /// Looks up a runtime theme variable on [viewportPtr], or `null` when unset.
  String? getThemeVariable(String key) {
    if (viewportPtr == 0 || key.isEmpty) {
      return null;
    }
    return withUtf8Bytes(key, (keyPtr, keyLen) {
      const inlineCap = 256;
      final buf = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
      try {
        final len = core.c_aether_viewport_get_theme_variable(
          viewportPtr,
          keyPtr,
          keyLen,
          buf,
          inlineCap,
        );
        if (len < 0) {
          return null;
        }
        if (len == 0) {
          return '';
        }
        if (len <= inlineCap) {
          return utf8.decode(buf.asTypedList(len), allowMalformed: true);
        }
        final full = pkg_ffi.calloc<ffi.Uint8>(len);
        try {
          final copied = core.c_aether_read_result_bytes(full, len);
          return utf8.decode(full.asTypedList(copied), allowMalformed: true);
        } finally {
          pkg_ffi.calloc.free(full);
        }
      } finally {
        pkg_ffi.calloc.free(buf);
      }
    });
  }

  /// Sets runtime theme variable [key] to [value] on [viewportPtr] via
  /// `c_aether_viewport_set_theme_variable`.
  void setThemeVariable(String key, String value) {
    if (viewportPtr == 0 || key.isEmpty) {
      return;
    }
    withUtf8Bytes(
      key,
      (kPtr, kLen) => withUtf8Bytes(
        value,
        (vPtr, vLen) => core.c_aether_viewport_set_theme_variable(
          viewportPtr,
          kPtr,
          kLen,
          vPtr,
          vLen,
        ),
      ),
    );
  }

  /// Returns the companion script module (`UIScreen.script_module`) mounted on
  /// [viewportPtr], or `''` if unset.
  String get scriptModule {
    if (viewportPtr == 0) {
      return '';
    }
    const inlineCap = 4096;
    final buf = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
    try {
      final len = core.c_aether_viewport_script_module(
        viewportPtr,
        buf,
        inlineCap,
      );
      if (len <= 0) {
        return '';
      }
      if (len <= inlineCap) {
        return utf8.decode(buf.asTypedList(len), allowMalformed: true);
      }
      final full = pkg_ffi.calloc<ffi.Uint8>(len);
      try {
        final copied = core.c_aether_read_result_bytes(full, len);
        return utf8.decode(full.asTypedList(copied), allowMalformed: true);
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(buf);
    }
  }

  /// Snapshots this viewport's current `UpbNodeTree` into a lightweight
  /// standalone [UpbTree] handle (`null` if no tree is mounted).
  ///
  /// The returned [UpbTree] owns its native snapshot handle and must be
  /// released via [disposeSnapshot] (or `core.c_aether_viewport_free`) when no
  /// longer needed.
  UpbTree? snapshotTree() {
    if (viewportPtr == 0) {
      return null;
    }
    final snapPtr = core.c_aether_viewport_snapshot_tree(viewportPtr);
    if (snapPtr == 0) {
      return null;
    }
    return UpbTree(snapPtr);
  }

  /// Releases a native viewport handle created by [snapshotTree].
  void disposeSnapshot() {
    if (viewportPtr != 0) {
      core.c_aether_viewport_free(viewportPtr);
    }
  }

  /// Whether the mounted screen on [viewportPtr] declares one or more
  /// `UIScreen.mcp_app_embeds`.
  bool get mcpAppHasEmbeds =>
      viewportPtr != 0 &&
      core.c_aether_viewport_mcp_app_has_embeds(viewportPtr) != 0;

  /// Returns the mounted screen's `UIScreen.mcp_app_embeds` table as cursor
  /// bytes (`i32 count`, then `count x { str id, str server, str display_mode }`).
  Uint8List mcpAppEmbeds() {
    if (viewportPtr == 0) {
      return Uint8List(0);
    }
    return _readCBridgeBytes(
      (ob, bc) => core.c_aether_viewport_mcp_app_embeds(viewportPtr, ob, bc),
    );
  }

  /// Evaluates the current `ui://` URI of embed [id] on [viewportPtr] against
  /// [storePtr] (`''` when empty or not a string).
  String mcpAppUri(String id, int storePtr) {
    if (viewportPtr == 0 || storePtr == 0 || id.isEmpty) {
      return '';
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => _readCBridgeString(
        (ob, bc) => core.c_aether_viewport_mcp_app_uri(
          viewportPtr,
          idPtr,
          idLen,
          storePtr,
          ob,
          bc,
        ),
      ),
    );
  }

  /// Returns cursor-encoded actions (`i32 n, n x write_action`) of embed [id]
  /// for [trigger] with `$event` ([eventJson]) bound in `Action.row_scope`.
  Uint8List mcpAppActions(String id, String trigger, String eventJson) {
    if (viewportPtr == 0 || id.isEmpty || trigger.isEmpty) {
      return Uint8List(0);
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => withUtf8Bytes(
        trigger,
        (tPtr, tLen) => withUtf8Bytes(
          eventJson,
          (ePtr, eLen) => _readCBridgeBytes(
            (ob, bc) => core.c_aether_viewport_mcp_app_actions(
              viewportPtr,
              idPtr,
              idLen,
              tPtr,
              tLen,
              ePtr,
              eLen,
              ob,
              bc,
            ),
          ),
        ),
      ),
    );
  }

  /// Resets the SEP-1865 bridge session of embed [id] on [viewportPtr] and
  /// returns the `ui/resource-teardown` JSON-RPC request for the outgoing
  /// document (`''` when the previous session was not ready).
  String mcpAppResetSession(String id) {
    if (viewportPtr == 0 || id.isEmpty) {
      return '';
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => _readCBridgeString(
        (ob, bc) => core.c_aether_viewport_mcp_app_reset_session(
          viewportPtr,
          idPtr,
          idLen,
          ob,
          bc,
        ),
      ),
    );
  }

  /// Processes one incoming SEP-1865 JSON-RPC [message] from embed [id] on
  /// [viewportPtr] and returns the `BridgeOutcome` cursor bytes.
  Uint8List mcpAppHandleMessage(
    String id,
    String message,
    String theme,
    String clientVersion,
  ) {
    if (viewportPtr == 0 || id.isEmpty) {
      return Uint8List(0);
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => withUtf8Bytes(
        message,
        (mPtr, mLen) => withUtf8Bytes(
          theme,
          (thPtr, thLen) => withUtf8Bytes(
            clientVersion,
            (vPtr, vLen) => _readCBridgeBytes(
              (ob, bc) => core.c_aether_viewport_mcp_app_handle_message(
                viewportPtr,
                idPtr,
                idLen,
                mPtr,
                mLen,
                thPtr,
                thLen,
                vPtr,
                vLen,
                ob,
                bc,
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Evaluates `tool_call_result_expr` for embed [id] after its `onToolCall`
  /// action ran and returns the JSON-RPC reply string.
  String mcpAppCompleteToolCall(
    String id,
    int storePtr,
    String toolCallId,
    String eventJson,
  ) {
    if (viewportPtr == 0 || storePtr == 0 || id.isEmpty) {
      return '';
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => withUtf8Bytes(
        toolCallId,
        (tcPtr, tcLen) => withUtf8Bytes(
          eventJson,
          (ePtr, eLen) => _readCBridgeString(
            (ob, bc) => core.c_aether_viewport_mcp_app_complete_tool_call(
              viewportPtr,
              idPtr,
              idLen,
              storePtr,
              tcPtr,
              tcLen,
              ePtr,
              eLen,
              ob,
              bc,
            ),
          ),
        ),
      ),
    );
  }

  /// Returns queued SEP-1865 notifications (`i32 n, n x str message`) for a
  /// ready embed [id].
  Uint8List mcpAppPendingNotifications(String id, int storePtr, String theme) {
    if (viewportPtr == 0 || storePtr == 0 || id.isEmpty) {
      return Uint8List(0);
    }
    return withUtf8Bytes(
      id,
      (idPtr, idLen) => withUtf8Bytes(
        theme,
        (thPtr, thLen) => _readCBridgeBytes(
          (ob, bc) => core.c_aether_viewport_mcp_app_pending_notifications(
            viewportPtr,
            idPtr,
            idLen,
            storePtr,
            thPtr,
            thLen,
            ob,
            bc,
          ),
        ),
      ),
    );
  }

  /// Returns the negotiated `accept` query token (`'aether'`, `'html'`, or
  /// `'aether,html'`) declared by embed [id].
  String mcpAppAccept(String id) {
    if (viewportPtr == 0 || id.isEmpty) {
      return 'html';
    }
    final out = withUtf8Bytes(
      id,
      (idPtr, idLen) => _readCBridgeString(
        (ob, bc) => core.c_aether_viewport_mcp_app_accept(
          viewportPtr,
          idPtr,
          idLen,
          ob,
          bc,
        ),
      ),
    );
    return out.isEmpty ? 'html' : out;
  }

  /// Seeds a native `.pb` `<McpApp>` guest [StateStore] (`mcp.input`,
  /// `mcp.result`, `mcp.hostContext`, `mcp.active`, `sys.theme`, and
  /// `connectDomains` policy) from [parentStorePtr].
  void mcpAppInitGuestStore({
    required String id,
    required int parentStorePtr,
    required int guestStorePtr,
    required String guestNamespace,
    required String theme,
    required bool trusted,
    required List<String> connectDomains,
  }) {
    if (viewportPtr == 0 ||
        parentStorePtr == 0 ||
        guestStorePtr == 0 ||
        id.isEmpty) {
      return;
    }
    final domainsNul = connectDomains.join('\x00');
    withUtf8Bytes(id, (idPtr, idLen) {
      withUtf8Bytes(guestNamespace, (nsPtr, nsLen) {
        withUtf8Bytes(theme, (thPtr, thLen) {
          withUtf8Bytes(domainsNul, (dPtr, dLen) {
            core.c_aether_viewport_mcp_app_init_guest_store(
              viewportPtr,
              idPtr,
              idLen,
              parentStorePtr,
              guestStorePtr,
              nsPtr,
              nsLen,
              thPtr,
              thLen,
              trusted ? 1 : 0,
              dPtr,
              dLen,
            );
          });
        });
      });
    });
  }

  /// Re-evaluates `input_expr`, `result_expr`, and `theme` on [parentStorePtr]
  /// and pushes any changed `mcp.*` values into [guestStorePtr], returning
  /// whether any value changed.
  bool mcpAppSyncGuestStore({
    required String id,
    required int parentStorePtr,
    required int guestStorePtr,
    required String theme,
  }) {
    if (viewportPtr == 0 ||
        parentStorePtr == 0 ||
        guestStorePtr == 0 ||
        id.isEmpty) {
      return false;
    }
    return withUtf8Bytes(
          id,
          (idPtr, idLen) => withUtf8Bytes(
            theme,
            (thPtr, thLen) => core.c_aether_viewport_mcp_app_sync_guest_store(
              viewportPtr,
              idPtr,
              idLen,
              parentStorePtr,
              guestStorePtr,
              thPtr,
              thLen,
            ),
          ),
        ) !=
        0;
  }

  /// Whether the mounted screen on [viewportPtr] declares one or more
  /// `UIScreen.agent_tools`.
  bool get agentToolsHasTools =>
      viewportPtr != 0 &&
      core.c_aether_viewport_agent_tools_has_tools(viewportPtr) != 0;

  /// Returns the JSON array catalog of declared `UIScreen.agent_tools` with
  /// their current `available` status evaluated against [storePtr].
  String agentToolsCatalog(int storePtr) {
    if (viewportPtr == 0 || storePtr == 0) {
      return '[]';
    }
    final out = _readCBridgeString(
      (ob, bc) => core.c_aether_viewport_agent_tools_catalog(
        viewportPtr,
        storePtr,
        ob,
        bc,
      ),
    );
    return out.isEmpty ? '[]' : out;
  }

  /// Prepares an invocation of [nameOrWireName] with [argsJson] against
  /// [storePtr].
  Uint8List agentToolPrepareInvocation(
    String nameOrWireName,
    String argsJson,
    int storePtr,
  ) {
    if (viewportPtr == 0 || storePtr == 0 || nameOrWireName.isEmpty) {
      return Uint8List(0);
    }
    return withUtf8Bytes(
      nameOrWireName,
      (nPtr, nLen) => withUtf8Bytes(
        argsJson,
        (aPtr, aLen) => _readCBridgeBytes(
          (ob, bc) => core.c_aether_viewport_agent_tool_prepare_invocation(
            viewportPtr,
            nPtr,
            nLen,
            aPtr,
            aLen,
            storePtr,
            ob,
            bc,
          ),
        ),
      ),
    );
  }

  /// Evaluates `result_expr` of [nameOrWireName] with `$event` bound to
  /// [eventJson] (the `event_json` its invocation returned) against
  /// [storePtr] after `on_execute` ran.
  String agentToolEvaluateResult(
    String nameOrWireName,
    String eventJson,
    int storePtr,
  ) {
    if (viewportPtr == 0 || storePtr == 0 || nameOrWireName.isEmpty) {
      return '';
    }
    return withUtf8Bytes(
      nameOrWireName,
      (nPtr, nLen) => withUtf8Bytes(
        eventJson,
        (ePtr, eLen) => _readCBridgeString(
          (ob, bc) => core.c_aether_viewport_agent_tool_evaluate_result(
            viewportPtr,
            nPtr,
            nLen,
            ePtr,
            eLen,
            storePtr,
            ob,
            bc,
          ),
        ),
      ),
    );
  }

  /// The submission of a form-linked tool's form the user submitted, for the
  /// call that waited for it (`agent_tools.rs`): cursor bytes of
  /// `str event_json, str result, i32 m, m x action` (the tool's own
  /// `execute`, unless the form's `onSubmit` already ran it).
  Uint8List agentToolSubmission(
    String nameOrWireName,
    String eventJson,
    int storePtr,
  ) {
    if (viewportPtr == 0 || storePtr == 0 || nameOrWireName.isEmpty) {
      return Uint8List(0);
    }
    return withUtf8Bytes(
      nameOrWireName,
      (nPtr, nLen) => withUtf8Bytes(
        eventJson,
        (ePtr, eLen) => _readCBridgeBytes(
          (ob, bc) => core.c_aether_viewport_agent_tool_submission(
            viewportPtr,
            nPtr,
            nLen,
            ePtr,
            eLen,
            storePtr,
            ob,
            bc,
          ),
        ),
      ),
    );
  }
}

Uint8List _readCBridgeBytes(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) call,
) {
  const inlineCap = 4096;
  final buf = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
  try {
    final len = call(buf, inlineCap);
    if (len <= 0) {
      return Uint8List(0);
    }
    if (len <= inlineCap) {
      return Uint8List.fromList(buf.asTypedList(len));
    }
    final full = pkg_ffi.calloc<ffi.Uint8>(len);
    try {
      final copied = core.c_aether_read_result_bytes(full, len);
      return Uint8List.fromList(full.asTypedList(copied));
    } finally {
      pkg_ffi.calloc.free(full);
    }
  } finally {
    pkg_ffi.calloc.free(buf);
  }
}

String _readCBridgeString(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) call,
) {
  final bytes = _readCBridgeBytes(call);
  if (bytes.isEmpty) {
    return '';
  }
  return utf8.decode(bytes, allowMalformed: true);
}

/// Resolves the `GET /_aether/api/v1/mcp_apps/resolve?...` URL for [uri] and
/// [server] against [baseUrl] (`''` when [baseUrl] is not http(s)).
String mcpAppResolveRequestUrl(String baseUrl, String uri, String server) {
  if (baseUrl.isEmpty || uri.isEmpty) {
    return '';
  }
  return withUtf8Bytes(
    baseUrl,
    (bPtr, bLen) => withUtf8Bytes(
      uri,
      (uPtr, uLen) => withUtf8Bytes(
        server,
        (sPtr, sLen) => _readCBridgeString(
          (ob, bc) => core.c_aether_mcp_app_resolve_request_url(
            bPtr,
            bLen,
            uPtr,
            uLen,
            sPtr,
            sLen,
            ob,
            bc,
          ),
        ),
      ),
    ),
  );
}

/// Validates a resolver response (`c_aether_mcp_app_validate_resolution`) and
/// returns cursor bytes: `bool ok, str url, str html, str allow, str error, str kind`.
Uint8List mcpAppValidateResolution(
  String body,
  int status,
  String baseUrl, {
  required bool fromHostFunction,
}) {
  return withUtf8Bytes(
    body,
    (bPtr, bLen) => withUtf8Bytes(
      baseUrl,
      (uPtr, uLen) => _readCBridgeBytes(
        (ob, bc) => core.c_aether_mcp_app_validate_resolution(
          bPtr,
          bLen,
          status,
          uPtr,
          uLen,
          fromHostFunction ? 1 : 0,
          ob,
          bc,
        ),
      ),
    ),
  );
}

/// Resolves the `GET /_aether/api/v1/mcp_apps/resolve?...` URL for [uri],
/// [server], and [accept] against [baseUrl] (`''` when [baseUrl] is not
/// http(s)).
String mcpAppResolveRequestUrlWithAccept(
  String baseUrl,
  String uri,
  String server,
  String accept,
) {
  if (baseUrl.isEmpty || uri.isEmpty) {
    return '';
  }
  return withUtf8Bytes(
    baseUrl,
    (bPtr, bLen) => withUtf8Bytes(
      uri,
      (uPtr, uLen) => withUtf8Bytes(
        server,
        (sPtr, sLen) => withUtf8Bytes(
          accept,
          (aPtr, aLen) => _readCBridgeString(
            (ob, bc) => core.c_aether_mcp_app_resolve_request_url_with_accept(
              bPtr,
              bLen,
              uPtr,
              uLen,
              sPtr,
              sLen,
              aPtr,
              aLen,
              ob,
              bc,
            ),
          ),
        ),
      ),
    ),
  );
}

/// Validates a resolver response against [accept]
/// (`c_aether_mcp_app_validate_resolution_with_accept`) and returns cursor
/// bytes including `format`, `pb_bytes`, `trusted`, `prefers_border`, and
/// `connect_domains`.
Uint8List mcpAppValidateResolutionWithAccept(
  String body,
  int status,
  String baseUrl, {
  required bool fromHostFunction,
  String accept = 'html',
}) {
  return withUtf8Bytes(
    body,
    (bPtr, bLen) => withUtf8Bytes(
      baseUrl,
      (uPtr, uLen) => withUtf8Bytes(
        accept,
        (aPtr, aLen) => _readCBridgeBytes(
          (ob, bc) => core.c_aether_mcp_app_validate_resolution_with_accept(
            bPtr,
            bLen,
            status,
            uPtr,
            uLen,
            fromHostFunction ? 1 : 0,
            aPtr,
            aLen,
            ob,
            bc,
          ),
        ),
      ),
    ),
  );
}

/// Returns whether [url] satisfies [connectDomains] (`CSP connect-src`
/// default-deny when empty).
bool mcpAppCheckConnectUrl(String url, List<String> connectDomains) {
  if (url.isEmpty || connectDomains.isEmpty) {
    return false;
  }
  final domainsNul = connectDomains.join('\x00');
  return withUtf8Bytes(
        url,
        (uPtr, uLen) => withUtf8Bytes(
          domainsNul,
          (dPtr, dLen) =>
              core.c_aether_mcp_app_check_connect_url(uPtr, uLen, dPtr, dLen),
        ),
      ) !=
      0;
}
