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

/// The collapsing header's math (STATE_SEMANTICS.md §13), mirroring
/// `common/src/collapsing_header.rs` and pinned by
/// `conformance/testdata/collapsing_header_vectors.json` (`CollapsingHeaderTest`).
public enum CollapsingHeaderMath {
  public static let variantMedium: Int32 = 2
  public static let variantSmall: Int32 = 3
  public static let exitUntilCollapsed: Int32 = 1
  public static let enterAlways: Int32 = 2
  public static let pinned: Int32 = 3

  /// `(expanded, collapsed)` points for `variant` in the Apple or Material family.
  public static func metrics(variant: Int32, apple: Bool) -> (Double, Double) {
    if apple { return variant == variantSmall ? (44, 44) : (96, 44) }
    switch variant {
    case variantMedium: return (112, 64)
    case variantSmall: return (64, 64)
    default: return (152, 64)
    }
  }

  public static func minHeight(behavior: Int32, expanded: Double, collapsed: Double) -> Double {
    switch behavior {
    case enterAlways: return collapsed < expanded ? collapsed : 0
    case pinned: return expanded
    default: return min(collapsed, expanded)
    }
  }

  private static func finite0(_ v: Double) -> Double { v.isFinite ? v : 0 }

  public static func height(
    behavior: Int32, expanded: Double, collapsed: Double, offset: Double, previous: Double,
    delta: Double
  ) -> Double {
    let off = max(finite0(offset), 0)
    let lo = minHeight(behavior: behavior, expanded: expanded, collapsed: collapsed)
    switch behavior {
    case pinned:
      return expanded
    case enterAlways:
      let prev = previous.isFinite ? previous : expanded
      let h = min(max(prev - finite0(delta), lo), expanded)
      return min(max(max(h, expanded - off), lo), expanded)
    default:
      return min(max(expanded - off, lo), expanded)
    }
  }

  /// How far `height` has collapsed, in [0, 1] (4 decimals, half away from zero).
  public static func fraction(
    behavior: Int32, expanded: Double, collapsed: Double, height: Double
  ) -> Double {
    let range = expanded - minHeight(behavior: behavior, expanded: expanded, collapsed: collapsed)
    guard range > 0, height.isFinite else { return 0 }
    let f = min(max((expanded - height) / range, 0), 1)
    return (f * 10_000).rounded() / 10_000
  }

  public static func snapHeight(
    behavior: Int32, expanded: Double, collapsed: Double, height: Double
  ) -> Double? {
    let lo = minHeight(behavior: behavior, expanded: expanded, collapsed: collapsed)
    guard expanded - lo > 0, height.isFinite, height < expanded, height > lo else { return nil }
    return fraction(behavior: behavior, expanded: expanded, collapsed: collapsed, height: height)
      < 0.5 ? expanded : lo
  }

  public static func snapOffset(
    behavior: Int32, expanded: Double, collapsed: Double, offset: Double
  ) -> Double? {
    if behavior == enterAlways || behavior == pinned { return nil }
    let h = height(
      behavior: behavior, expanded: expanded, collapsed: collapsed, offset: offset,
      previous: expanded, delta: 0)
    return snapHeight(behavior: behavior, expanded: expanded, collapsed: collapsed, height: h)
      .map { expanded - $0 }
  }
}

extension UpbNode {
  /// Whether this node is a collapsing header's container: it has the config, and its first child
  /// (the header) is followed by a vertical scroll view.
  func isCollapsingHeaderContainer(vp: Int64) -> Bool {
    guard isValid, hasCollapsingHeader(vp: vp), childCount(vp: vp) >= 2 else { return false }
    let scroll = child(vp: vp, index: 1)
    return scroll.isValid
      && ClientNodeType.fromProtoType(scroll.type(vp: vp)) == .scrollView
      && scroll.directionVal(vp: vp) != STACK_DIRECTION_HORIZONTAL
  }

  /// Whether this scroll view is the one a collapsing header follows (its parent's second child).
  func isCollapsingHeaderScroll(vp: Int64) -> Bool {
    guard isValid else { return false }
    let p = parent(vp: vp)
    return p.isCollapsingHeaderContainer(vp: vp) && p.child(vp: vp, index: 1).handle == handle
  }
}

/// The header's height, following its scroll view's offset (§13), the collapsed fraction written
/// to its state key when it changes (once per layout pass at most), and the snap target when the
/// scroll goes idle. Mutated on the main thread only (SwiftUI's view updates and preference
/// callbacks).
final class CollapsingHeaderModel: ObservableObject, @unchecked Sendable {
  @Published private(set) var height: Double = 152
  var behavior: Int32 = CollapsingHeaderMath.exitUntilCollapsed
  var expanded: Double = 152
  var collapsed: Double = 64
  var snaps = true
  var onFraction: (Double) -> Void = { _ in }
  private(set) var offset: Double = 0
  private var lastFraction: Double? = nil

  var fraction: Double {
    CollapsingHeaderMath.fraction(
      behavior: behavior, expanded: expanded, collapsed: collapsed, height: height)
  }

  /// Applies the metrics; the first call also places the header at its expanded height.
  func configure(behavior: Int32, expanded: Double, collapsed: Double, snaps: Bool) {
    let changed = self.expanded != expanded || self.collapsed != collapsed
    self.behavior = behavior
    self.expanded = expanded
    self.collapsed = collapsed
    self.snaps = snaps
    if changed || lastFraction == nil {
      height = CollapsingHeaderMath.height(
        behavior: behavior, expanded: expanded, collapsed: collapsed, offset: offset,
        previous: expanded, delta: 0)
      publishFraction()
    }
  }

  /// The content scrolled to `offset` (logical points from the top; the bounce reads as 0).
  func update(offset next: Double) {
    let h = CollapsingHeaderMath.height(
      behavior: behavior, expanded: expanded, collapsed: collapsed, offset: next,
      previous: height, delta: next.isFinite ? next - offset : 0)
    offset = next.isFinite ? max(next, 0) : 0
    if h != height { height = h }
    publishFraction()
  }

  /// Moves an enter-always header without moving the content (a snap).
  func setHeight(_ h: Double) {
    height = h
    publishFraction()
  }

  private func publishFraction() {
    let f = fraction
    if f == lastFraction { return }
    lastFraction = f
    onFraction(f)
  }

  /// When scrolling stops part-way: for exit-until-collapsed the offset to scroll to (0 or the
  /// collapse distance), for enter-always the height to settle to; nil when no snap is due.
  func snapTarget() -> (offset: Double?, height: Double?) {
    guard snaps else { return (nil, nil) }
    if behavior == CollapsingHeaderMath.enterAlways {
      return (
        nil,
        CollapsingHeaderMath.snapHeight(
          behavior: behavior, expanded: expanded, collapsed: collapsed, height: height)
      )
    }
    return (
      CollapsingHeaderMath.snapOffset(
        behavior: behavior, expanded: expanded, collapsed: collapsed, offset: offset), nil
    )
  }
}

/// What a collapsing header hands its scroll view: the scroll view it is for, the top inset its
/// content starts below (the expanded header) and the model it reports its offset to.
struct CollapsingHeaderLink: Sendable {
  let scrollHandle: Int64
  let inset: Double
  let collapseDistance: Double
  let model: CollapsingHeaderModel
}

private struct CollapsingHeaderLinkKey: EnvironmentKey {
  static let defaultValue: CollapsingHeaderLink? = nil
}

extension EnvironmentValues {
  /// The collapsing header the enclosing container draws, if any (§13).
  var aetherCollapsingHeader: CollapsingHeaderLink? {
    get { self[CollapsingHeaderLinkKey.self] }
    set { self[CollapsingHeaderLinkKey.self] = newValue }
  }
}

/// The scroll offset of a collapsing header's scroll content, measured in the scroll view's named
/// coordinate space (every iOS version; the bounce reads as a negative offset, which the math
/// clamps to 0).
struct CollapsingHeaderOffsetKey: PreferenceKey {
  static let defaultValue: Double? = nil
  static func reduce(value: inout Double?, nextValue: () -> Double?) {
    if let next = nextValue() { value = next }
  }
}

/// Anchors a snap scrolls to: the top of the content (expanded) and the collapse distance
/// (collapsed).
enum CollapsingHeaderAnchor {
  static func top(_ handle: Int64) -> String { "\u{1}ch-top:\(handle)" }
  static func collapsed(_ handle: Int64) -> String { "\u{1}ch-collapsed:\(handle)" }
}

extension View {
  /// On a collapsing header's scroll content: the top inset, the snap anchors and the offset
  /// probe. Inert when `link` is nil.
  @ViewBuilder
  func aetherCollapsingHeaderContent(link: CollapsingHeaderLink?, space: String) -> some View {
    if let link {
      self
        .padding(.top, CGFloat(link.inset))
        .overlay(alignment: .top) {
          VStack(spacing: 0) {
            Color.clear.frame(height: 0).id(CollapsingHeaderAnchor.top(link.scrollHandle))
            Color.clear.frame(height: CGFloat(max(link.collapseDistance, 0)))
            Color.clear.frame(height: 0).id(CollapsingHeaderAnchor.collapsed(link.scrollHandle))
          }
          .accessibilityHidden(true)
        }
        .background(
          GeometryReader { g in
            Color.clear.preference(
              key: CollapsingHeaderOffsetKey.self,
              value: Double(-g.frame(in: .named(space)).minY))
          })
    } else {
      self
    }
  }
}

/// A collapsing header's container (§13): the scroll view (child 1) fills the container with its
/// content inset by the expanded header, and the header (child 0) is drawn over its top edge at the
/// height its scroll gives it, in iOS large-title metrics (96 pt expanded, 44 pt bar) and
/// typography: the large title (34 pt bold) fades as the header collapses and the inline title
/// (17 pt semibold) fades in at its end. The title is the header's first child (or the header
/// itself when it is a TEXT); its other children are the actions, trailing in the bar.
struct CollapsingHeaderContainerView: View {
  let node: UpbNode
  let vp: Int64
  let context: SwiftUIComponentContext
  @StateObject private var model = CollapsingHeaderModel()

  private var behavior: Int32 {
    let b = node.collapsingHeaderBehavior(vp: vp)
    return b == 0 ? CollapsingHeaderMath.exitUntilCollapsed : b
  }

  private var metrics: (Double, Double) {
    CollapsingHeaderMath.metrics(variant: node.collapsingHeaderVariant(vp: vp), apple: true)
  }

  private func configure() {
    let key = node.collapsingHeaderCollapsedFractionKey(vp: vp)
    let store = context.stateStore
    let trust = context.resolvedTrust
    model.onFraction = { f in
      guard !key.isEmpty else { return }
      writeGatedState(
        key: key, value: f == f.rounded() ? String(Int(f)) : String(f), source: .layoutCommand,
        stateStore: store, trust: trust)
    }
    let snaps = !node.hasCollapsingHeaderSnap(vp: vp) || node.collapsingHeaderSnap(vp: vp)
    model.configure(
      behavior: behavior, expanded: metrics.0, collapsed: metrics.1, snaps: snaps)
  }

  var body: some View {
    let header = node.child(vp: vp, index: 0)
    let scroll = node.child(vp: vp, index: 1)
    let (expanded, collapsed) = metrics
    ZStack(alignment: .top) {
      RenderSwiftUINode(
        node: scroll,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .box,
        parent: node,
        renderEnv: context.renderEnv
      )
      .environment(
        \.aetherCollapsingHeader,
        CollapsingHeaderLink(
          scrollHandle: scroll.handle, inset: expanded,
          collapseDistance: behavior == CollapsingHeaderMath.exitUntilCollapsed
            ? expanded - collapsed : 0,
          model: model))
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      CollapsingHeaderBar(
        model: model, header: header, vp: vp, context: context,
        small: node.collapsingHeaderVariant(vp: vp) == CollapsingHeaderMath.variantSmall,
        collapsed: collapsed)
    }
    .onAppear { configure() }
    .onChange(of: node.collapsingHeaderCollapsedFractionKey(vp: vp)) { _ in configure() }
  }
}

/// The drawn bar, observing the model's height.
struct CollapsingHeaderBar: View {
  @ObservedObject var model: CollapsingHeaderModel
  let header: UpbNode
  let vp: Int64
  let context: SwiftUIComponentContext
  let small: Bool
  let collapsed: Double

  private var titleNode: UpbNode {
    header.childCount(vp: vp) == 0 ? header : header.child(vp: vp, index: 0)
  }

  @ViewBuilder
  private func title(_ font: Font, semantic: Bool) -> some View {
    let t = titleNode
    if ClientNodeType.fromProtoType(t.type(vp: vp)) == .text {
      let text = Text(t.textValueStr(vp: vp) ?? "").font(font).lineLimit(1)
      if semantic {
        text.accessibilityAddTraits(.isHeader)
      } else {
        text.accessibilityHidden(true)
      }
    } else if semantic {
      RenderSwiftUINode(
        node: t,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .appBar,
        parent: header,
        renderEnv: context.renderEnv
      )
      .accessibilityAddTraits(.isHeader)
    }
  }

  var body: some View {
    let height = model.height
    let fraction = model.fraction
    let count = header.childCount(vp: vp)
    VStack(spacing: 0) {
      ZStack {
        if !small {
          title(.headline, semantic: height <= collapsed)
            .opacity(min(max(fraction * 4 - 3, 0), 1))
        }
        HStack(spacing: 8) {
          if small {
            title(.headline, semantic: true)
          }
          Spacer(minLength: 0)
          ForEach(Array(1..<max(Int(count), 1)), id: \.self) { i in
            RenderSwiftUINode(
              node: header.child(vp: vp, index: Int32(i)),
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .appBar,
              parent: header,
              renderEnv: context.renderEnv
            )
          }
        }
        .padding(.horizontal, 16)
      }
      .frame(height: CGFloat(collapsed))
      if !small && height > collapsed {
        HStack {
          title(.largeTitle.bold(), semantic: true)
            .opacity(min(max(1 - fraction * 2, 0), 1))
          Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
        .frame(height: CGFloat(height - collapsed), alignment: .bottom)
        .clipped()
      }
    }
    .frame(maxWidth: .infinity)
    .frame(height: CGFloat(height), alignment: .top)
    .clipped()
    .background(.bar)
    .accessibilityElement(children: .contain)
  }
}
