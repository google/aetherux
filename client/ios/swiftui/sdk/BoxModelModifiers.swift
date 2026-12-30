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

// Box-model layout, paint/border facet caches, style modifiers, and accessibility modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#endif

@MainActor
extension NodeRenderer {
  func stackShouldFillWidth(isAbsNode: Bool, nodeTypeVal: ClientNodeType) -> Bool {
    guard !isAbsNode else { return false }
    if nodeTypeVal == .router || nodeTypeVal == .route {
      let precomputed = PerfFlags.precomputedTreeAndAbi
      let hasExplicitW =
        precomputed
        ? (flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0
        : (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
      if hasExplicitW {
        if let wf = node.widthFraction(vp: vp) { return wf >= 1.0 }
        if node.widthCgFloat(vp: vp, viewportState: viewportState) != nil { return false }
      }
      return true
    }
    let isFillableInBox =
      parentType == .box
      && (nodeTypeVal == .text || nodeTypeVal == .input || nodeTypeVal == .picker
        || nodeTypeVal == .datePicker
        || (nodeTypeVal == .progress && node.progressStyleVal(vp: vp) != .circular)
        || nodeTypeVal == .slider)
    guard nodeTypeVal.isStackLayout || nodeTypeVal == .box || isFillableInBox else { return false }
    let precomputed = PerfFlags.precomputedTreeAndAbi
    let hasAlignSelf =
      precomputed
      ? (flags & RENDER_FLAG_HAS_ALIGN_SELF) != 0
      : (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
    let alignSelf =
      hasAlignSelf
      ? node.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      : nil
    let isGridBoxParent = parentType == .box && !(parent?.isBoxFlowContainer(vp: vp) ?? false)
    var effGridJustify: String? = nil
    if isGridBoxParent {
      if let a = alignSelf, !a.isEmpty, a != "auto", !AlignSelfModifier.cssKeywords.contains(a) {
        return false
      }
      let justifySelf =
        hasAlignSelf
        ? node.justifySelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        : nil
      let normJ = (justifySelf?.isEmpty == false && justifySelf != "auto") ? justifySelf : nil
      effGridJustify = normJ ?? (alignSelf == "center" ? "center" : nil)
      if let j = effGridJustify, j != "normal", j != "stretch" {
        return false
      }
      if (effGridJustify == nil || effGridJustify == "normal")
        && (flags & RENDER_FLAG_HAS_ASPECT_RATIO) != 0
      {
        return false
      }
      if (flags & STYLE_MASK_MARGIN) != 0 {
        let autoEdges = node.marginAutoEdges(vp: vp, layoutDirection: layoutDirection)
        if autoEdges.left || autoEdges.right { return false }
      }
    } else {
      if let alignSelf = alignSelf, !alignSelf.isEmpty, alignSelf != "stretch" {
        return false
      }
    }
    if precomputed {
      if (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0 { return true }
      if (flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0 {
        if let wf = node.widthFraction(vp: vp) { return wf >= 1.0 }
        if node.widthCgFloat(vp: vp, viewportState: viewportState) != nil { return false }
      }
    } else if (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0 {
      if let wf = node.widthFraction(vp: vp) { return wf >= 1.0 }
      if node.widthCgFloat(vp: vp, viewportState: viewportState) != nil { return false }
    }
    if isStackLayout(parentType) && parentDirection == STACK_DIRECTION_HORIZONTAL {
      return false
    }
    if isFillableInBox, let p = parent {
      let pFlags = p.renderFlags(vp: vp)
      if !boxHasDefiniteOrStretchedWidth(
        box: p, boxFlags: pFlags, vp: vp, viewportState: viewportState)
      {
        return false
      }
    }
    if isGridBoxParent {
      if effGridJustify == "stretch" {
        return true
      }
    } else if alignSelf == "stretch" {
      return true
    }
    return stackFillsWidth(parent: parent, vp: vp, viewportState: viewportState)
  }

  func stackShouldFillHeight(
    isAbsNode: Bool,
    nodeTypeVal: ClientNodeType,
    effectiveLayoutDirection: LayoutDirection = .leftToRight
  ) -> Bool {
    guard !isAbsNode else { return false }
    if nodeTypeVal == .router || nodeTypeVal == .route {
      let precomputed = PerfFlags.precomputedTreeAndAbi
      let hasExplicitH =
        precomputed
        ? (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0
        : (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
      if hasExplicitH {
        if let hf = node.heightFraction(vp: vp) { return hf >= 1.0 }
        if node.heightCgFloat(vp: vp, viewportState: viewportState) != nil { return false }
      }
      return true
    }
    guard nodeTypeVal.isStackLayout || nodeTypeVal == .box, parentType == .box,
      let parent = parent
    else { return false }
    let pFlags = parent.renderFlags(vp: vp)
    guard (pFlags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0 else { return false }
    let precomputed = PerfFlags.precomputedTreeAndAbi
    let hasExplicitH =
      precomputed
      ? (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0
      : (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
    if hasExplicitH
      && (node.heightCgFloat(vp: vp, viewportState: viewportState) != nil
        || node.heightFraction(vp: vp) != nil)
    {
      return false
    }
    let hasAlignSelf =
      precomputed
      ? (flags & RENDER_FLAG_HAS_ALIGN_SELF) != 0
      : (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
    let alignSelf =
      hasAlignSelf
      ? node.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      : nil
    let normA = (alignSelf?.isEmpty == false && alignSelf != "auto") ? alignSelf : nil
    if let a = normA, !AlignSelfModifier.cssKeywords.contains(a) {
      return false
    }
    let parentAlign =
      parent.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let normPA = (parentAlign?.isEmpty == false && parentAlign != "auto") ? parentAlign : nil
    let effAlign = normA ?? normPA
    if let ea = effAlign, ea != "normal" {
      if ea != "stretch" { return false }
    } else if (flags & RENDER_FLAG_HAS_ASPECT_RATIO) != 0 {
      return false
    }
    if (flags & STYLE_MASK_MARGIN) != 0 {
      let autoEdges = node.marginAutoEdges(vp: vp, layoutDirection: effectiveLayoutDirection)
      if autoEdges.top || autoEdges.bottom { return false }
    }
    return true
  }

  func resolvePadding(node: UpbNode, isMargin: Bool) -> EdgeInsets {
    let kinds = node.edgeKinds(vp: vp)
    var parentSize = parentWidth
    if parentSize == nil, node.hasPercentageEdge(vp: vp, isMargin: isMargin, edgeKinds: kinds) {
      parentSize = staticContainingBlockWidth(of: node, vp: vp, viewportState: viewportState)
    }
    return resolveNodeInsets(
      node: node, vp: vp, viewportState: viewportState, parentSize: parentSize,
      isMargin: isMargin, layoutDirection: layoutDirection, edgeKinds: kinds)
  }
}

/// `node`'s padding (or margin, when `isMargin`) as SwiftUI insets, percentages resolved against
/// `parentSize`. Logical `start`/`end` map to SwiftUI `leading`/`trailing` (which flip in RTL) and
/// win over physical `left`/`right` on the same resolved edge. Physical `left`/`right` stay on
/// physical left/right even in `.rightToLeft` by swapping into `trailing`/`leading`.
///
/// `edgeKinds` is ``UpbNode/edgeKinds(vp:)`` when the caller already read it; otherwise it is read
/// here. Each set edge then costs exactly one accessor call, and a node with no padding (or margin)
/// costs one C call in total.
func resolveNodeInsets(
  node: UpbNode,
  vp: Int64,
  viewportState: AetherHostState,
  parentSize: CGFloat?,
  isMargin: Bool,
  layoutDirection: LayoutDirection = .leftToRight,
  edgeKinds: UInt64? = nil
) -> EdgeInsets {
  let group = UpbEdgeKinds.group(edgeKinds ?? node.edgeKinds(vp: vp), isMargin: isMargin)
  guard group != 0 else { return EdgeInsets() }
  func value(_ slot: Int) -> CGFloat? {
    return node.insetEdgeCgFloat(
      slot, kind: UpbEdgeKinds.kind(ofEdge: slot, inGroup: group), isMargin: isMargin, vp: vp,
      viewportState: viewportState, parentSize: parentSize)
  }
  let topVal = value(UpbEdgeKinds.top) ?? 0.0
  let bottomVal = value(UpbEdgeKinds.bottom) ?? 0.0
  let leftVal = value(UpbEdgeKinds.left)
  let rightVal = value(UpbEdgeKinds.right)
  let startVal = value(UpbEdgeKinds.start)
  let endVal = value(UpbEdgeKinds.end)
  let isRtl = layoutDirection == .rightToLeft
  let leadingVal = (startVal ?? (isRtl ? rightVal : leftVal)) ?? 0.0
  let trailingVal = (endVal ?? (isRtl ? leftVal : rightVal)) ?? 0.0
  return EdgeInsets(top: topVal, leading: leadingVal, bottom: bottomVal, trailing: trailingVal)
}

extension UpbNode {
  /// Whether any padding (or margin, when `isMargin`) edge is a percentage. Pass `edgeKinds` when
  /// already read (``edgeKinds(vp:)``) to skip the C call.
  func hasPercentageEdge(vp: Int64, isMargin: Bool, edgeKinds: UInt64? = nil) -> Bool {
    guard isValid else { return false }
    return UpbEdgeKinds.hasPercentage(
      inGroup: UpbEdgeKinds.group(edgeKinds ?? self.edgeKinds(vp: vp), isMargin: isMargin))
  }

  /// One padding (or margin) edge (``UpbEdgeKinds/left`` ... ``UpbEdgeKinds/end``) whose
  /// `DimensionValue` arm is `kind`, reading only that arm's accessor. `nil` when the edge is unset
  /// or uses an arm insets ignore (`auto`, `vw`, `vh`).
  func insetEdgeCgFloat(
    _ edge: Int, kind: UInt64, isMargin: Bool, vp: Int64, viewportState: AetherHostState?,
    parentSize: CGFloat?
  ) -> CGFloat? {
    switch kind {
    case UpbEdgeKinds.dp:
      return CGFloat(insetEdgeDp(edge, isMargin: isMargin, vp: vp))
    case UpbEdgeKinds.token:
      return resolveTokenKeyToCgFloat(
        insetEdgeTokenKey(edge, isMargin: isMargin, vp: vp), viewportState: viewportState)
    case UpbEdgeKinds.percentage:
      return CGFloat(insetEdgePercentage(edge, isMargin: isMargin, vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    default:
      return nil
    }
  }

  private func insetEdgeDp(_ edge: Int, isMargin: Bool, vp: Int64) -> Float {
    switch (isMargin, edge) {
    case (false, UpbEdgeKinds.left): return layoutStylePaddingLeftDp(vp: vp)
    case (false, UpbEdgeKinds.top): return layoutStylePaddingTopDp(vp: vp)
    case (false, UpbEdgeKinds.right): return layoutStylePaddingRightDp(vp: vp)
    case (false, UpbEdgeKinds.bottom): return layoutStylePaddingBottomDp(vp: vp)
    case (false, UpbEdgeKinds.start): return layoutStylePaddingStartDp(vp: vp)
    case (false, _): return layoutStylePaddingEndDp(vp: vp)
    case (true, UpbEdgeKinds.left): return layoutStyleMarginLeftDp(vp: vp)
    case (true, UpbEdgeKinds.top): return layoutStyleMarginTopDp(vp: vp)
    case (true, UpbEdgeKinds.right): return layoutStyleMarginRightDp(vp: vp)
    case (true, UpbEdgeKinds.bottom): return layoutStyleMarginBottomDp(vp: vp)
    case (true, UpbEdgeKinds.start): return layoutStyleMarginStartDp(vp: vp)
    case (true, _): return layoutStyleMarginEndDp(vp: vp)
    }
  }

  private func insetEdgeTokenKey(_ edge: Int, isMargin: Bool, vp: Int64) -> String {
    switch (isMargin, edge) {
    case (false, UpbEdgeKinds.left): return layoutStylePaddingLeftTokenKey(vp: vp)
    case (false, UpbEdgeKinds.top): return layoutStylePaddingTopTokenKey(vp: vp)
    case (false, UpbEdgeKinds.right): return layoutStylePaddingRightTokenKey(vp: vp)
    case (false, UpbEdgeKinds.bottom): return layoutStylePaddingBottomTokenKey(vp: vp)
    case (false, UpbEdgeKinds.start): return layoutStylePaddingStartTokenKey(vp: vp)
    case (false, _): return layoutStylePaddingEndTokenKey(vp: vp)
    case (true, UpbEdgeKinds.left): return layoutStyleMarginLeftTokenKey(vp: vp)
    case (true, UpbEdgeKinds.top): return layoutStyleMarginTopTokenKey(vp: vp)
    case (true, UpbEdgeKinds.right): return layoutStyleMarginRightTokenKey(vp: vp)
    case (true, UpbEdgeKinds.bottom): return layoutStyleMarginBottomTokenKey(vp: vp)
    case (true, UpbEdgeKinds.start): return layoutStyleMarginStartTokenKey(vp: vp)
    case (true, _): return layoutStyleMarginEndTokenKey(vp: vp)
    }
  }

  private func insetEdgePercentage(_ edge: Int, isMargin: Bool, vp: Int64) -> Float {
    switch (isMargin, edge) {
    case (false, UpbEdgeKinds.left): return layoutStylePaddingLeftPercentage(vp: vp)
    case (false, UpbEdgeKinds.top): return layoutStylePaddingTopPercentage(vp: vp)
    case (false, UpbEdgeKinds.right): return layoutStylePaddingRightPercentage(vp: vp)
    case (false, UpbEdgeKinds.bottom): return layoutStylePaddingBottomPercentage(vp: vp)
    case (false, UpbEdgeKinds.start): return layoutStylePaddingStartPercentage(vp: vp)
    case (false, _): return layoutStylePaddingEndPercentage(vp: vp)
    case (true, UpbEdgeKinds.left): return layoutStyleMarginLeftPercentage(vp: vp)
    case (true, UpbEdgeKinds.top): return layoutStyleMarginTopPercentage(vp: vp)
    case (true, UpbEdgeKinds.right): return layoutStyleMarginRightPercentage(vp: vp)
    case (true, UpbEdgeKinds.bottom): return layoutStyleMarginBottomPercentage(vp: vp)
    case (true, UpbEdgeKinds.start): return layoutStyleMarginStartPercentage(vp: vp)
    case (true, _): return layoutStyleMarginEndPercentage(vp: vp)
    }
  }
}

/// The CSS containing-block width a percentage padding or margin of `node` resolves against:
/// its parent's content-box width (CSS Box Model §6.2), or the canvas width for the root.
///
/// SwiftUI gives a child no handle on its parent's laid-out width, so this is resolved
/// statically, from authored `width` (a length, or a percentage of the parent's own containing
/// block) minus the parent's padding and border. It is `nil` when the parent's width depends on
/// layout (flex-grown, stretched, content-sized), and callers fall back to the canvas width.
func staticContainingBlockWidth(
  of node: UpbNode, vp: Int64, viewportState: AetherHostState, depth: Int = 0
) -> CGFloat? {
  let parent = node.parent(vp: vp)
  guard parent.isValid else { return aetherViewportBounds().width }
  guard depth < 32 else { return nil }
  let containing = staticContainingBlockWidth(
    of: parent, vp: vp, viewportState: viewportState, depth: depth + 1)
  let rawBorderBox: CGFloat
  if let w = parent.widthCgFloat(vp: vp, viewportState: viewportState) {
    rawBorderBox = w
  } else if let f = parent.widthFraction(vp: vp), let c = containing {
    rawBorderBox = c * f
  } else if let c = containing {
    let pFlags = parent.renderFlags(vp: vp)
    let pType =
      PerfFlags.precomputedTreeAndAbi
      ? renderFlagsNodeType(pFlags, node: parent, vp: vp)
      : ClientNodeType.fromProtoType(parent.type(vp: vp))
    if (pFlags & RENDER_FLAG_IS_FULL_WIDTH) != 0
      || ((pType.isStackLayout || pType == .box || pType == .scrollView || pType == .router
        || pType == .route || pType == .screen)
        && boxHasDefiniteOrStretchedWidth(
          box: parent, boxFlags: pFlags, vp: vp, viewportState: viewportState))
    {
      let margin = resolveNodeInsets(
        node: parent, vp: vp, viewportState: viewportState, parentSize: c, isMargin: true)
      rawBorderBox = max(0.0, c - margin.leading - margin.trailing)
    } else {
      return nil
    }
  } else {
    return nil
  }
  var borderBox = rawBorderBox
  if let minW = parent.minWidthCgFloat(vp: vp, viewportState: viewportState) {
    borderBox = max(borderBox, minW)
  }
  if let maxW = parent.maxWidthCgFloat(vp: vp, viewportState: viewportState) {
    borderBox = min(borderBox, maxW)
  }
  let pad = resolveNodeInsets(
    node: parent, vp: vp, viewportState: viewportState, parentSize: containing,
    isMargin: false)
  let uniform = parent.borderVal(vp: vp, viewportState: viewportState)?.width ?? 0.0
  let sides = parent.borderSidesVal(vp: vp, viewportState: viewportState)
  let borderH =
    (sides?.effectiveLeft(layoutDirection: .leftToRight)?.width ?? uniform)
    + (sides?.effectiveRight(layoutDirection: .leftToRight)?.width ?? uniform)
  return max(0.0, borderBox - pad.leading - pad.trailing - borderH)
}

/// Whether a static (non-absolute) STACK or BOX under `parent` stretches to its container's width.
func stackFillsWidth(
  parent: UpbNode?, parentFlags: UInt64 = 0, vp: Int64, viewportState: AetherHostState
) -> Bool {
  guard let parent = parent else { return true }
  let flags = parentFlags != 0 ? parentFlags : parent.renderFlags(vp: vp)
  let parentIsAbsolute =
    (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
    && parent.isPositionAbsolute(vp: vp)
  if parentIsAbsolute {
    let hasInset = (flags & STYLE_MASK_INSET) != 0
    let hasStartOrLeft =
      parent.insetLeftCgFloat(vp: vp, viewportState: viewportState) != nil
      || parent.insetStartCgFloat(vp: vp, viewportState: viewportState) != nil
    let hasEndOrRight =
      parent.insetRightCgFloat(vp: vp, viewportState: viewportState) != nil
      || parent.insetEndCgFloat(vp: vp, viewportState: viewportState) != nil
    let stretchesHoriz = hasInset && hasStartOrLeft && hasEndOrRight
    let hasWidth =
      (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0
      || ((flags & (RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_HAS_SIZE_CONSTRAINTS)) != 0
        && (parent.widthCgFloat(vp: vp, viewportState: viewportState) != nil
          || parent.widthFraction(vp: vp) != nil))
    if !stretchesHoriz && !hasWidth { return false }
  }
  let precomputed = PerfFlags.precomputedTreeAndAbi
  let parentType =
    precomputed
    ? renderFlagsNodeType(flags, node: parent, vp: vp)
    : ClientNodeType.fromProtoType(parent.type(vp: vp))
  let parentHasContainerLayout = (flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
  let parentIsHorizontalStack =
    (parentType.isStackLayout || parentType == .box)
    && (precomputed
      ? (flags & RENDER_FLAG_IS_HORIZONTAL_STACK) != 0
      : (parentHasContainerLayout && parent.directionVal(vp: vp) == STACK_DIRECTION_HORIZONTAL))
  if parentIsHorizontalStack { return false }
  if parentType.isStackLayout || (parentType == .box && parent.isBoxFlowContainer(vp: vp)) {
    let hasNonStretchAlign =
      precomputed
      ? (flags & RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0
      : (parentHasContainerLayout
        && {
          guard
            let a = parent.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines)
              .lowercased(), !a.isEmpty
          else { return false }
          return a != "stretch"
        }())
    if hasNonStretchAlign { return false }
  } else if parentType == .box {
    if parentHasContainerLayout,
      let j = parent.justifyItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines)
        .lowercased(),
      !j.isEmpty, j != "auto", j != "normal", j != "stretch"
    {
      return false
    }
  }
  return true
}

func boxHasDefiniteOrStretchedWidth(
  box: UpbNode, boxFlags: UInt64, vp: Int64, viewportState: AetherHostState
) -> Bool {
  if (boxFlags & (RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_IS_FULL_WIDTH)) != 0 {
    return true
  }
  if (boxFlags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0 && box.isPositionAbsolute(vp: vp) {
    let hasInset = (boxFlags & STYLE_MASK_INSET) != 0
    let hasStartOrLeft =
      box.insetLeftCgFloat(vp: vp, viewportState: viewportState) != nil
      || box.insetStartCgFloat(vp: vp, viewportState: viewportState) != nil
    let hasEndOrRight =
      box.insetRightCgFloat(vp: vp, viewportState: viewportState) != nil
      || box.insetEndCgFloat(vp: vp, viewportState: viewportState) != nil
    return hasInset && hasStartOrLeft && hasEndOrRight
  }
  if (boxFlags & RENDER_FLAG_HAS_ALIGN_SELF) != 0,
    let a = box.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
    !a.isEmpty, a != "auto", a != "stretch"
  {
    return false
  }
  let gp = box.parent(vp: vp)
  guard gp.isValid else { return true }
  return stackFillsWidth(parent: gp, vp: vp, viewportState: viewportState)
}

/// Applies `modifier` when `isActive`, and passes `content` straight through otherwise.
///
/// This is how the node renderer skips a whole segment of treatments a node does not use: one
/// inactive gate costs SwiftUI a single conditional, where the segment's modifiers cost one
/// `ModifiedContent` (and usually one conditional) each even when every one of them is a no-op.
/// Flipping `isActive` swaps the branch, which re-creates `content`'s subtree, so callers derive
/// it from what the node can use rather than from transient interaction state.
struct GatedModifier<Modifier: ViewModifier>: ViewModifier {
  let isActive: Bool
  let modifier: Modifier

  @ViewBuilder
  func body(content: Content) -> some View {
    if isActive {
      content.modifier(modifier)
    } else {
      content
    }
  }
}

extension View {
  /// `modifier`, applied only when `isActive`; see `GatedModifier`.
  func gated<Modifier: ViewModifier>(_ isActive: Bool, _ modifier: Modifier) -> some View {
    self.modifier(GatedModifier(isActive: isActive, modifier: modifier))
  }
}

/// `.padding(insets)` as a modifier, so it can be composed into a gated segment.
struct NodePaddingModifier: ViewModifier {
  let insets: EdgeInsets

  @ViewBuilder
  func body(content: Content) -> some View {
    if !PerfFlags.mergedModifiers || insets != EdgeInsets() {
      content.padding(insets)
    } else {
      content
    }
  }
}

/// `.layoutPriority(priority)` as a modifier.
struct NodeLayoutPriorityModifier: ViewModifier {
  let priority: Double

  func body(content: Content) -> some View {
    content.layoutPriority(priority)
  }
}

/// Named coordinate space of the screen, which `position: fixed` nodes are placed in.
let aetherScreenSpace = "\u{1}aether_screen"

/// Resolved `position: absolute` geometry for one node, consumed by
/// `AbsolutePositioningModifier`.
struct AbsoluteLayout {
  let isStretchedHorizontally: Bool
  let isStretchedVertically: Bool
  let widthCg: CGFloat?
  /// `width: 100%`: fill the parent instead of taking `widthCg`.
  let widthIsMatch: Bool
  let heightCg: CGFloat?
  let heightIsMatch: Bool
  var posLeft: CGFloat?
  var posRight: CGFloat?
  var posTop: CGFloat?
  var posBottom: CGFloat?
  var alignment: Alignment
  var offsetX: CGFloat
  var offsetY: CGFloat
  /// `position: fixed`: the containing block is the screen.
  var isFixed: Bool = false
  /// Percentage insets, to add to the lengths above once the containing block's size is known.
  var fractions = InsetFractions()
  /// The parent's padding, which is part of the containing block of an absolute child.
  var parentPadding = CGSize.zero
  var isRtl: Bool = false

  /// Whether the geometry depends on the size or the place of the containing block.
  var readsContainingBlock: Bool { return isFixed || !fractions.isEmpty }

  /// This layout with its percentage insets resolved in a containing block of `size`.
  func resolved(in size: CGSize) -> AbsoluteLayout {
    let left = (isRtl ? fractions.trailing : fractions.leading).map { $0 * size.width }
    let right = (isRtl ? fractions.leading : fractions.trailing).map { $0 * size.width }
    let top = fractions.top.map { $0 * size.height }
    let bottom = fractions.bottom.map { $0 * size.height }
    var result = self
    // The static position on an axis with no inset is the container's start.
    result.alignment = Alignment(
      horizontal: posLeft == nil && posRight == nil ? .leading : alignment.horizontal,
      vertical: posTop == nil && posBottom == nil ? .top : alignment.vertical)
    if isStretchedHorizontally {
      result.posLeft = (posLeft ?? 0.0) + (fractions.leading ?? 0.0) * size.width
      result.posRight = (posRight ?? 0.0) + (fractions.trailing ?? 0.0) * size.width
    } else {
      // `offsetX` / `offsetY` move the node from the edge it is aligned to.
      result.offsetX += left ?? right.map { -$0 } ?? 0.0
    }
    if isStretchedVertically {
      result.posTop = (posTop ?? 0.0) + (top ?? 0.0)
      result.posBottom = (posBottom ?? 0.0) + (bottom ?? 0.0)
    } else {
      result.offsetY += top ?? bottom.map { -$0 } ?? 0.0
    }
    return result
  }
}

// MARK: - Node decoration modifiers
//
// Each optional treatment of a node is a `ViewModifier` whose `if`/`else` lives inside its own
// `body(content:)`. Composed with `.modifier(...)` the node's static type grows by one
// `ModifiedContent` per step, whereas a chain of `@ViewBuilder` helper functions doubles the
// type's width at every conditional level (see `renderUpbNodeContent`).

/// `position: absolute` sizing and anchoring; a static node (`layout == nil`) passes through.
struct AbsolutePositioningModifier: ViewModifier {
  let layout: AbsoluteLayout?
  var captureNodeId: String = ""
  var captureMargin: EdgeInsets = EdgeInsets()

  @ViewBuilder
  func body(content: Content) -> some View {
    if let layout = layout {
      if layout.readsContainingBlock {
        GeometryReader { geo in
          let block = containingBlock(of: layout, in: geo)
          positioned(content, layout.resolved(in: block.size))
            .frame(
              width: max(0.0, block.width - layout.parentPadding.width),
              height: max(0.0, block.height - layout.parentPadding.height)
            )
            .offset(x: block.minX, y: block.minY)
        }
      } else {
        positioned(content, layout)
      }
    } else {
      content
    }
  }

  /// The containing block in the coordinates of `geo`, the box the parent gives this node: that box
  /// plus the parent's padding, or for a `fixed` node the screen. An axis with no inset keeps the
  /// parent's box, where the node has its static position.
  private func containingBlock(of layout: AbsoluteLayout, in geo: GeometryProxy) -> CGRect {
    guard layout.isFixed else {
      return CGRect(
        x: 0.0, y: 0.0,
        width: geo.size.width + layout.parentPadding.width,
        height: geo.size.height + layout.parentPadding.height)
    }
    let screen = aetherViewportBounds().size
    let origin = geo.frame(in: .named(aetherScreenSpace)).origin
    let hasInsetH = layout.posLeft != nil || layout.posRight != nil
    let hasInsetV = layout.posTop != nil || layout.posBottom != nil
    return CGRect(
      x: hasInsetH ? -origin.x : 0.0,
      y: hasInsetV ? -origin.y : 0.0,
      width: hasInsetH ? screen.width : geo.size.width,
      height: hasInsetV ? screen.height : geo.size.height)
  }

  private func positioned(_ content: Content, _ layout: AbsoluteLayout) -> some View {
    // The capture sits inside `.offset`, which its GeometryReader frame already reflects; on a
    // stretched axis it excludes the inset padding, which is not part of the node's box.
    let h = layout.isStretchedHorizontally
    let v = layout.isStretchedVertically
    return vertical(horizontal(content, layout), layout)
      .modifier(
        BoundsCaptureModifier(
          isEnabled: !captureNodeId.isEmpty,
          nodeId: captureNodeId,
          margin: EdgeInsets(
            top: captureMargin.top + (v ? layout.posTop ?? 0.0 : 0.0),
            leading: captureMargin.leading + (h ? layout.posLeft ?? 0.0 : 0.0),
            bottom: captureMargin.bottom + (v ? layout.posBottom ?? 0.0 : 0.0),
            trailing: captureMargin.trailing + (h ? layout.posRight ?? 0.0 : 0.0)
          ),
          offsetStart: 0.0,
          offsetTop: 0.0
        )
      )
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: layout.alignment)
      .offset(x: layout.offsetX, y: layout.offsetY)
  }

  @ViewBuilder
  private func horizontal<V: View>(_ view: V, _ layout: AbsoluteLayout) -> some View {
    if layout.isStretchedHorizontally {
      view
        .frame(maxWidth: .infinity)
        .padding(.leading, layout.posLeft ?? 0.0)
        .padding(.trailing, layout.posRight ?? 0.0)
    } else {
      view
        .frame(width: layout.widthIsMatch ? nil : layout.widthCg)
        .frame(maxWidth: layout.widthIsMatch ? .infinity : nil)
    }
  }

  @ViewBuilder
  private func vertical<V: View>(_ view: V, _ layout: AbsoluteLayout) -> some View {
    if layout.isStretchedVertically {
      view
        .frame(maxHeight: .infinity)
        .padding(.top, layout.posTop ?? 0.0)
        .padding(.bottom, layout.posBottom ?? 0.0)
    } else {
      view
        .frame(height: layout.heightIsMatch ? nil : layout.heightCg)
        .frame(maxHeight: layout.heightIsMatch ? .infinity : nil)
    }
  }
}

struct AspectRatioModifier: ViewModifier {
  let ratio: CGFloat?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let ratio = ratio {
      content.aspectRatio(ratio, contentMode: .fit)
    } else {
      content
    }
  }
}

/// CSS `align-self`, interpreted against the parent's axis.
struct AlignSelfModifier: ViewModifier {
  let alignSelf: String?
  let parentType: ClientNodeType?
  let parentDirection: Int32
  var layoutDirection: LayoutDirection = .leftToRight
  /// Box child inline-axis override and the parent Box's per-axis defaults.
  var justifySelf: String? = nil
  var boxAlignItems: String? = nil
  var boxJustifyItems: String? = nil

  static let cssKeywords: Set<String> = [
    "normal", "stretch", "baseline", "start", "flex-start", "self-start", "center", "end",
    "flex-end", "self-end",
  ]

  private static func normalized(_ value: String?) -> String? {
    guard let v = value?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
      !v.isEmpty
    else { return nil }
    return v
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    let a = Self.normalized(alignSelf)
    let j = Self.normalized(justifySelf)
    if a != nil || j != nil {
      if isStackLayout(parentType) {
        content
      } else if parentType == .box {
        content.frame(
          maxWidth: .infinity,
          maxHeight: .infinity,
          alignment: boxChildAlignment(alignSelf: a, justifySelf: j)
        )
      } else {
        content
      }
    } else {
      content
    }
  }

  /// Mirrors Android `resolveChildBoxAlignment`: CSS keywords resolve each axis separately
  /// (block axis from `align_self` else the Box's `align_items`, inline axis from
  /// `justify_self` else `justify_items`); legacy compound values keep `boxAlignment`.
  private func boxChildAlignment(alignSelf a: String?, justifySelf j: String?) -> Alignment {
    if j != nil || (a.map { Self.cssKeywords.contains($0) } ?? false) {
      let horizontal = j ?? (a == "center" ? "center" : boxJustifyItems)
      return resolveBoxZStackAlignment(alignItems: a ?? boxAlignItems, justifyItems: horizontal)
    }
    return Self.boxAlignment(a ?? "", layoutDirection: layoutDirection)
  }

  static func boxAlignment(
    _ alignStr: String, layoutDirection: LayoutDirection = .leftToRight
  ) -> Alignment {
    let isRtl = layoutDirection == .rightToLeft
    switch alignStr {
    case "top-start", "start":
      return .topLeading
    case "top-left", "left":
      return isRtl ? .topTrailing : .topLeading
    case "top-center", "top":
      return .top
    case "top-end", "end":
      return .topTrailing
    case "top-right", "right":
      return isRtl ? .topLeading : .topTrailing
    case "center-start":
      return .leading
    case "center-left":
      return isRtl ? .trailing : .leading
    case "center":
      return .center
    case "center-end":
      return .trailing
    case "center-right":
      return isRtl ? .leading : .trailing
    case "bottom-start":
      return .bottomLeading
    case "bottom-left":
      return isRtl ? .bottomTrailing : .bottomLeading
    case "bottom-center", "bottom":
      return .bottom
    case "bottom-end":
      return .bottomTrailing
    case "bottom-right":
      return isRtl ? .bottomLeading : .bottomTrailing
    default:
      return .center
    }
  }
}

extension UpbNode {
  /// Whether this node is a row `STACK` that scrolls its items sideways (`overflow-x: auto|scroll`,
  /// or `overflow`). Mirrors Android `isHorizontallyScrollableRow` (`NodeStyleModifiers.kt`).
  func isHorizontallyScrollableStack(
    vp: Int64,
    flags: UInt64,
    nodeType: ClientNodeType,
    precomputed: Bool = PerfFlags.precomputedTreeAndAbi
  ) -> Bool {
    guard nodeType == .stack, (flags & RENDER_FLAG_HAS_LAYOUT_STYLE) != 0 else { return false }
    let isHorizontal =
      precomputed
      ? (flags & RENDER_FLAG_IS_HORIZONTAL_STACK) != 0
      : ((flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
        && directionVal(vp: vp) == STACK_DIRECTION_HORIZONTAL)
    guard isHorizontal, !flexWrapVal(vp: vp) else { return false }
    let overflowX = overflowXVal(vp: vp)
    let mode = overflowX != 0 ? overflowX : overflowVal(vp: vp)
    return mode == 3 || mode == 4
  }

  /// Whether this node is a `STACK` that scrolls its own content on either axis. It applies its
  /// padding inside the scroll.
  func isScrollableStack(
    vp: Int64,
    flags: UInt64,
    nodeType: ClientNodeType,
    precomputed: Bool = PerfFlags.precomputedTreeAndAbi
  ) -> Bool {
    return isVerticallyScrollableStack(
      vp: vp, flags: flags, nodeType: nodeType, precomputed: precomputed)
      || isHorizontallyScrollableStack(
        vp: vp, flags: flags, nodeType: nodeType, precomputed: precomputed)
  }

  /// Whether this node is a vertical `STACK` that scrolls its own content along the Y axis via
  /// CSS `overflow-y: auto|scroll` / `overflow: auto|scroll` (`3` or `4`, e.g. `.ae-doc-main` and
  /// `.ae-doc-sidebar`). Mirrors Android `isVerticallyScrollableStack` (`NodeStyleModifiers.kt`).
  func isVerticallyScrollableStack(
    vp: Int64,
    flags: UInt64,
    nodeType: ClientNodeType,
    precomputed: Bool = PerfFlags.precomputedTreeAndAbi
  ) -> Bool {
    guard nodeType == .stack else { return false }
    let isHorizontal =
      precomputed
      ? (flags & RENDER_FLAG_IS_HORIZONTAL_STACK) != 0
      : ((flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
        && directionVal(vp: vp) == STACK_DIRECTION_HORIZONTAL)
    if isHorizontal { return false }
    if (flags & RENDER_FLAG_HAS_LAYOUT_STYLE) != 0 {
      let oy = overflowYVal(vp: vp)
      if oy == 3 || oy == 4 { return true }
      let ov = overflowVal(vp: vp)
      if ov == 3 || ov == 4 { return true }
    }
    return false
  }
}

// MARK: - Percent Sizing and Layout View Modifiers

/// Percent sizing relative to the parent node.
///
/// Uses the parent dimensions the renderer already measured (`parentWidth` / `parentHeight`) and
/// only falls back to a `GeometryReader` when neither is known, so most percent-sized nodes stay
/// out of the geometry pass and keep their intrinsic size in the other axis.
public struct PercentFrameModifier: ViewModifier {
  public let widthPercent: Double?
  public let heightPercent: Double?
  public let fixedWidth: CGFloat?
  public let fixedHeight: CGFloat?
  public let widthIsMatch: Bool
  public let heightIsMatch: Bool
  public let parentWidth: CGFloat?
  public let parentHeight: CGFloat?

  public init(
    widthPercent: Double?, heightPercent: Double?, fixedWidth: CGFloat?, fixedHeight: CGFloat?,
    widthIsMatch: Bool, heightIsMatch: Bool,
    parentWidth: CGFloat? = nil, parentHeight: CGFloat? = nil
  ) {
    self.widthPercent = widthPercent
    self.heightPercent = heightPercent
    self.fixedWidth = fixedWidth
    self.fixedHeight = fixedHeight
    self.widthIsMatch = widthIsMatch
    self.heightIsMatch = heightIsMatch
    self.parentWidth = parentWidth
    self.parentHeight = parentHeight
  }

  private func resolvedWidth(container: CGFloat?) -> CGFloat? {
    if let pct = widthPercent, let container = container { return container * CGFloat(pct) }
    if widthIsMatch { return container }
    return fixedWidth
  }

  private func resolvedHeight(container: CGFloat?) -> CGFloat? {
    if let pct = heightPercent, let container = container { return container * CGFloat(pct) }
    if heightIsMatch { return container }
    return fixedHeight
  }

  private var needsWidthMeasurement: Bool {
    parentWidth == nil && (widthPercent != nil || widthIsMatch)
  }

  private var needsHeightMeasurement: Bool {
    parentHeight == nil && (heightPercent != nil || heightIsMatch)
  }

  @ViewBuilder
  public func body(content: Content) -> some View {
    if needsWidthMeasurement || needsHeightMeasurement {
      GeometryReader { geo in
        content.frame(
          width: resolvedWidth(container: parentWidth ?? geo.size.width),
          height: resolvedHeight(container: parentHeight ?? geo.size.height),
          alignment: .center
        )
      }
    } else {
      content.frame(
        width: resolvedWidth(container: parentWidth),
        height: resolvedHeight(container: parentHeight),
        alignment: .center
      )
      .frame(
        maxWidth: widthIsMatch && parentWidth == nil ? .infinity : nil,
        maxHeight: heightIsMatch && parentHeight == nil ? .infinity : nil,
        alignment: .center
      )
    }
  }
}

extension View {
  public func applyTypedFrameSize(
    widthCg: CGFloat?, widthFraction: CGFloat?,
    heightCg: CGFloat?, heightFraction: CGFloat?,
    shouldFillWidth: Bool = false,
    parentWidth: CGFloat? = nil,
    parentHeight: CGFloat? = nil
  ) -> some View {
    modifier(
      TypedFrameSizeModifier(
        widthCg: widthCg, widthFraction: widthFraction,
        heightCg: heightCg, heightFraction: heightFraction,
        shouldFillWidth: shouldFillWidth,
        parentWidth: parentWidth, parentHeight: parentHeight))
  }

  public func applyTypedFrameConstraints(
    minW: CGFloat?, maxW: CGFloat?, minH: CGFloat?, maxH: CGFloat?
  ) -> some View {
    modifier(TypedFrameConstraintsModifier(minW: minW, maxW: maxW, minH: minH, maxH: maxH))
  }

  @ViewBuilder
  public func applyFrameConstraints(
    minWidth: String?, maxWidth: String?, minHeight: String?, maxHeight: String?
  ) -> some View {
    let minW = minWidth.flatMap { resolveThemeSize($0) }
    let maxW = maxWidth.flatMap { resolveThemeSize($0) }
    let minH = minHeight.flatMap { resolveThemeSize($0) }
    let maxH = maxHeight.flatMap { resolveThemeSize($0) }

    if minW != nil || maxW != nil || minH != nil || maxH != nil {
      self.frame(
        minWidth: minW,
        idealWidth: nil,
        maxWidth: maxW,
        minHeight: minH,
        idealHeight: nil,
        maxHeight: maxH,
        alignment: .center
      )
    } else {
      self
    }
  }

  public func applyClipBounds(_ clip: Bool) -> some View {
    modifier(ClipBoundsModifier(clip: clip))
  }

  public func applyOffset(top: CGFloat?, start: CGFloat?) -> some View {
    modifier(TypedOffsetModifier(top: top, start: start))
  }
}

struct TypedFrameSizeModifier: ViewModifier {
  let widthCg: CGFloat?
  let widthFraction: CGFloat?
  let heightCg: CGFloat?
  let heightFraction: CGFloat?
  let shouldFillWidth: Bool
  let parentWidth: CGFloat?
  let parentHeight: CGFloat?

  @ViewBuilder
  func body(content: Content) -> some View {
    let widthIsMatch = widthFraction == 1.0
    let heightIsMatch = heightFraction == 1.0
    let finalWidthIsMatch =
      widthIsMatch || (shouldFillWidth && widthCg == nil && widthFraction == nil)

    if let wFrac = widthFraction, !widthIsMatch {
      content.modifier(
        PercentFrameModifier(
          widthPercent: Double(wFrac),
          heightPercent: (heightFraction != nil && !heightIsMatch) ? Double(heightFraction!) : nil,
          fixedWidth: widthCg,
          fixedHeight: heightCg,
          widthIsMatch: finalWidthIsMatch,
          heightIsMatch: heightIsMatch,
          parentWidth: parentWidth,
          parentHeight: parentHeight
        ))
    } else if let hFrac = heightFraction, !heightIsMatch {
      content.modifier(
        PercentFrameModifier(
          widthPercent: nil,
          heightPercent: Double(hFrac),
          fixedWidth: widthCg,
          fixedHeight: heightCg,
          widthIsMatch: finalWidthIsMatch,
          heightIsMatch: heightIsMatch,
          parentWidth: parentWidth,
          parentHeight: parentHeight
        ))
    } else {
      let fixedW = finalWidthIsMatch ? nil : widthCg
      let fixedH = heightIsMatch ? nil : heightCg
      let maxW: CGFloat? = finalWidthIsMatch ? .infinity : nil
      let maxH: CGFloat? = heightIsMatch ? .infinity : nil
      if !PerfFlags.mergedModifiers {
        content
          .frame(
            width: fixedW,
            height: fixedH,
            alignment: .center
          )
          .frame(
            maxWidth: maxW,
            maxHeight: maxH,
            alignment: .center
          )
      } else if (fixedW != nil || fixedH != nil) && (maxW != nil || maxH != nil) {
        content
          .frame(width: fixedW, height: fixedH, alignment: .center)
          .frame(maxWidth: maxW, maxHeight: maxH, alignment: .center)
      } else if fixedW != nil || fixedH != nil {
        content.frame(width: fixedW, height: fixedH, alignment: .center)
      } else if maxW != nil || maxH != nil {
        content.frame(maxWidth: maxW, maxHeight: maxH, alignment: .center)
      } else {
        content
      }
    }
  }
}

struct TypedFrameConstraintsModifier: ViewModifier {
  let minW: CGFloat?
  let maxW: CGFloat?
  let minH: CGFloat?
  let maxH: CGFloat?

  @ViewBuilder
  func body(content: Content) -> some View {
    if minW != nil || maxW != nil || minH != nil || maxH != nil {
      content.frame(
        minWidth: minW,
        idealWidth: nil,
        maxWidth: maxW,
        minHeight: minH,
        idealHeight: nil,
        maxHeight: maxH
      )
    } else {
      content
    }
  }
}

struct ClipBoundsModifier: ViewModifier {
  let clip: Bool

  @ViewBuilder
  func body(content: Content) -> some View {
    if clip {
      content.clipped()
    } else {
      content
    }
  }
}

struct TypedOffsetModifier: ViewModifier {
  let top: CGFloat?
  let start: CGFloat?

  @ViewBuilder
  func body(content: Content) -> some View {
    if top != nil || start != nil {
      content.offset(x: start ?? 0.0, y: top ?? 0.0)
    } else {
      content
    }
  }
}

/// Single-pass `SwiftUI.Layout` fusing inner `padding`, explicit/fractional/match `width`/`height`,
/// `[minW, maxW]` / `[minH, maxH]` constraints, relative `offset`, and (when `usesPaint == false`
/// and `usesTransform == false`) outer `margin` into one `AttributeGraph` layout node.
struct BoxModelLayout: SwiftUI.Layout {
  let padding: EdgeInsets
  let outerMargin: EdgeInsets
  let widthCg: CGFloat?
  let widthFraction: CGFloat?
  let heightCg: CGFloat?
  let heightFraction: CGFloat?
  let shouldFillWidth: Bool
  let shouldFillHeight: Bool
  let isStackChild: Bool
  let aspectRatio: CGFloat?
  let parentWidth: CGFloat?
  let parentHeight: CGFloat?
  let minW: CGFloat?
  let maxW: CGFloat?
  let minH: CGFloat?
  let maxH: CGFloat?
  let offsetTop: CGFloat?
  let offsetStart: CGFloat?
  var contentAlignment: Alignment = .topLeading
  var isRtl: Bool = false

  func sizeThatFits(
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGSize {
    let padH = padding.leading + padding.trailing
    let padV = padding.top + padding.bottom
    let marginH = outerMargin.leading + outerMargin.trailing
    let marginV = outerMargin.top + outerMargin.bottom

    // 1. Subtract outer margin (when fused) and apply outer min/max constraints to incoming proposal.
    let postMarginW = proposal.width.map { $0.isFinite ? max(0.0, $0 - marginH) : $0 }
    let postMarginH = proposal.height.map { $0.isFinite ? max(0.0, $0 - marginV) : $0 }
    let constrainedProposalW = Self.clamp(postMarginW, min: minW, max: maxW)
    let constrainedProposalH = Self.clamp(postMarginH, min: minH, max: maxH)

    // 2. Resolve fixed or fractional target border-box dimensions.
    let widthIsMatch = (widthFraction == 1.0)
    let heightIsMatch = (heightFraction == 1.0)
    let finalWidthIsMatch =
      widthIsMatch || (shouldFillWidth && widthCg == nil && widthFraction == nil)
    let finalHeightIsMatch =
      heightIsMatch || (shouldFillHeight && heightCg == nil && heightFraction == nil)

    // A stack child takes the size its stack assigns. The exception is a `0` proposal on an axis
    // the child only fills (no authored size): that is the stack's min-content probe for a growing
    // item's automatic minimum (`FlexStackLayout`), which needs the content's size.
    let fixedBoxW: CGFloat? = {
      if isStackChild, let pw = postMarginW, pw.isFinite,
        widthCg != nil || widthFraction != nil || (shouldFillWidth && pw > 0)
      {
        return pw
      }
      if let wFrac = widthFraction, !widthIsMatch {
        if let cw = parentWidth ?? constrainedProposalW, cw.isFinite {
          return cw * wFrac
        }
        return widthCg
      }
      return finalWidthIsMatch ? nil : widthCg
    }()

    let fixedBoxH: CGFloat? = {
      if isStackChild, let ph = postMarginH, ph.isFinite,
        heightCg != nil || heightFraction != nil || (shouldFillHeight && ph > 0)
      {
        return ph
      }
      if let hFrac = heightFraction, !heightIsMatch {
        if let ch = parentHeight ?? constrainedProposalH, ch.isFinite {
          return ch * hFrac
        }
        return heightCg
      }
      if !finalHeightIsMatch, let h = heightCg {
        return h
      }
      if !finalHeightIsMatch, let ar = aspectRatio, ar > 0.0, let fw = fixedBoxW {
        return fw / ar
      }
      return nil
    }()

    // Fast path: if both axes have resolved fixed dimensions, no child measurement is needed to
    // determine the outer box size.
    if let fw = fixedBoxW, let fh = fixedBoxH {
      let clampedW = isStackChild ? fw : (Self.clamp(fw, min: minW, max: maxW) ?? fw)
      let clampedH = isStackChild ? fh : (Self.clamp(fh, min: minH, max: maxH) ?? fh)
      return CGSize(width: clampedW + marginH, height: clampedH + marginV)
    }

    // 3. Propose inner content-box size to the child.
    let boxProposalW = fixedBoxW ?? constrainedProposalW
    let boxProposalH = fixedBoxH ?? constrainedProposalH
    let childProposalW = boxProposalW.map { $0.isFinite ? max(0.0, $0 - padH) : $0 }
    let childProposalH = boxProposalH.map { $0.isFinite ? max(0.0, $0 - padV) : $0 }

    let childSize =
      subviews.first?.sizeThatFits(
        ProposedViewSize(width: childProposalW, height: childProposalH)
      ) ?? .zero
    let paddedChildW = childSize.width + padH
    let paddedChildH = childSize.height + padV

    // 4. Compute border-box dimensions, matching `.frame(maxWidth: .infinity)` (`[paddedChildW, .infinity]`)
    //    when `finalWidthIsMatch` / `finalHeightIsMatch` is active.
    let rawBoxW: CGFloat = {
      if let fw = fixedBoxW { return fw }
      if finalWidthIsMatch, let cpw = constrainedProposalW, cpw.isFinite {
        return max(cpw, paddedChildW)
      }
      return paddedChildW
    }()

    let finalBoxW =
      (isStackChild && fixedBoxW != nil)
      ? rawBoxW : (Self.clamp(rawBoxW, min: minW, max: maxW) ?? rawBoxW)

    let rawBoxH: CGFloat = {
      if let fh = fixedBoxH { return fh }
      if finalHeightIsMatch, let cph = constrainedProposalH, cph.isFinite {
        return max(cph, paddedChildH)
      }
      if let ar = aspectRatio, ar > 0.0, finalBoxW > 0.0 {
        return finalBoxW / ar
      }
      return paddedChildH
    }()

    let finalBoxH =
      (isStackChild && fixedBoxH != nil)
      ? rawBoxH : (Self.clamp(rawBoxH, min: minH, max: maxH) ?? rawBoxH)

    return CGSize(width: finalBoxW + marginH, height: finalBoxH + marginV)
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    guard let child = subviews.first else { return }

    let padH = padding.leading + padding.trailing
    let padV = padding.top + padding.bottom
    let marginH = outerMargin.leading + outerMargin.trailing
    let marginV = outerMargin.top + outerMargin.bottom

    let innerW = max(0.0, bounds.width - marginH - padH)
    let innerH = max(0.0, bounds.height - marginV - padV)

    let originX =
      bounds.minX + outerMargin.leading + padding.leading + (offsetStart ?? 0.0)
    let originY =
      bounds.minY + outerMargin.top + padding.top + (offsetTop ?? 0.0)

    if contentAlignment == .topLeading {
      child.place(
        at: CGPoint(x: originX, y: originY),
        anchor: .topLeading,
        proposal: ProposedViewSize(width: innerW, height: innerH)
      )
    } else {
      let childSize = child.sizeThatFits(ProposedViewSize(width: innerW, height: innerH))
      let ax: CGFloat = {
        switch contentAlignment.horizontal {
        case .center: return 0.5
        case .trailing: return isRtl ? 0.0 : 1.0
        default: return isRtl ? 1.0 : 0.0
        }
      }()
      let ay: CGFloat = {
        switch contentAlignment.vertical {
        case .center: return 0.5
        case .bottom: return 1.0
        default: return 0.0
        }
      }()
      let placeX = originX + (innerW - childSize.width) * ax
      let placeY = originY + (innerH - childSize.height) * ay
      child.place(
        at: CGPoint(x: placeX, y: placeY),
        anchor: .topLeading,
        proposal: ProposedViewSize(width: childSize.width, height: childSize.height)
      )
    }
  }

  func explicitAlignment(
    of guide: VerticalAlignment,
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGFloat? {
    guard guide == .firstTextBaseline, let child = subviews.first else { return nil }
    let padH = padding.leading + padding.trailing
    let padV = padding.top + padding.bottom
    let marginH = outerMargin.leading + outerMargin.trailing
    let marginV = outerMargin.top + outerMargin.bottom
    let innerW = max(0.0, bounds.width - marginH - padH)
    let innerH = max(0.0, bounds.height - marginV - padV)
    let dims = child.dimensions(in: ProposedViewSize(width: innerW, height: innerH))
    guard dims.height > 0.0 else {
      return bounds.maxY - outerMargin.bottom
    }
    let ay: CGFloat = {
      switch contentAlignment.vertical {
      case .center: return 0.5
      case .bottom: return 1.0
      default: return 0.0
      }
    }()
    let originY =
      bounds.minY + outerMargin.top + padding.top + (offsetTop ?? 0.0)
      + (innerH - dims.height) * ay
    return originY + dims[guide]
  }

  @inline(__always)
  private static func clamp(_ value: CGFloat?, min minVal: CGFloat?, max maxVal: CGFloat?)
    -> CGFloat?
  {
    guard var v = value else { return nil }
    let lo = minVal
    let hi: CGFloat? = {
      guard let m = maxVal, m.isFinite else { return nil }
      if let l = lo, l > m { return l }
      return m
    }()
    if let l = lo, v < l { v = l }
    if let h = hi, v > h { v = h }
    return v
  }
}

struct BoxModelModifier: ViewModifier {
  let padding: EdgeInsets
  let outerMargin: EdgeInsets
  let widthCg: CGFloat?
  let widthFraction: CGFloat?
  let heightCg: CGFloat?
  let heightFraction: CGFloat?
  let shouldFillWidth: Bool
  var shouldFillHeight: Bool = false
  var isStackChild: Bool = false
  var aspectRatio: CGFloat? = nil
  let parentWidth: CGFloat?
  let parentHeight: CGFloat?
  let minW: CGFloat?
  let maxW: CGFloat?
  let minH: CGFloat?
  let maxH: CGFloat?
  let offsetTop: CGFloat?
  let offsetStart: CGFloat?
  var contentAlignment: Alignment = .topLeading
  var isRtl: Bool = false

  @ViewBuilder
  func body(content: Content) -> some View {
    if PerfFlags.mergedModifiers && PerfFlags.fusedBoxModelLayout {
      BoxModelLayout(
        padding: padding,
        outerMargin: outerMargin,
        widthCg: widthCg,
        widthFraction: widthFraction,
        heightCg: heightCg,
        heightFraction: heightFraction,
        shouldFillWidth: shouldFillWidth,
        shouldFillHeight: shouldFillHeight,
        isStackChild: isStackChild,
        aspectRatio: aspectRatio,
        parentWidth: parentWidth,
        parentHeight: parentHeight,
        minW: minW,
        maxW: maxW,
        minH: minH,
        maxH: maxH,
        offsetTop: offsetTop,
        offsetStart: offsetStart,
        contentAlignment: contentAlignment,
        isRtl: isRtl
      ) {
        content
      }
    } else {
      content
        .modifier(NodePaddingModifier(insets: padding))
        .modifier(
          TypedFrameSizeModifier(
            widthCg: widthCg,
            widthFraction: widthFraction,
            heightCg: heightCg,
            heightFraction: heightFraction,
            shouldFillWidth: shouldFillWidth,
            parentWidth: parentWidth,
            parentHeight: parentHeight
          )
        )
        .modifier(TypedFrameConstraintsModifier(minW: minW, maxW: maxW, minH: minH, maxH: maxH))
        .modifier(
          TypedOffsetModifier(top: offsetTop, start: offsetStart.map { isRtl ? -$0 : $0 }))
    }
  }
}

// MARK: - Stack Alignment Resolution Helpers

func resolveHStackAlignment(_ alignItems: String?) -> VerticalAlignment {
  switch alignItems?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "top", "start": return .top
  case "bottom", "end": return .bottom
  case "baseline": return .firstTextBaseline
  default: return .center
  }
}

func resolveVStackAlignment(_ alignItems: String?) -> HorizontalAlignment {
  switch alignItems?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "center": return .center
  case "right", "end": return .trailing
  default: return .leading
  }
}
