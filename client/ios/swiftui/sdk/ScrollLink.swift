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

import SwiftUI
import aether_client_core_shared

/// A scroll view's position for scroll-linked state (STATE_SEMANTICS.md §13), in points along
/// its axis.
struct ScrollLinkSample: Equatable, Sendable {
  var offset: Double
  var viewport: Double
  var content: Double
}

/// The content's offset and length in the scroll view's coordinate space, reported by
/// `ScrollLinkContentProbe` before iOS 18.
struct ScrollLinkContentKey: PreferenceKey {
  static let defaultValue: ScrollLinkSample? = nil
  static func reduce(value: inout ScrollLinkSample?, nextValue: () -> ScrollLinkSample?) {
    if let next = nextValue() { value = next }
  }
}

extension UpbNode {
  /// `(scroll_offset_key, scroll_progress_key)` of a scroll view, `nil` when it sets neither.
  func scrollLinkKeys(vp: Int64) -> (offset: String?, progress: String?)? {
    guard isValid else { return nil }
    let o = scrollOffsetKey(vp: vp)
    let p = scrollProgressKey(vp: vp)
    if o.isEmpty && p.isEmpty { return nil }
    return (o.isEmpty ? nil : o, p.isEmpty ? nil : p)
  }
}

/// iOS 16-17, and RTL horizontal scrolls on every version: a zero-size probe at the content's
/// origin that reports the content's physical offset (`-minX` / `-minY`) and length in the scroll
/// view's named coordinate space. iOS 18+ reads `ScrollGeometry` for other scrolls, so the probe is
/// inert there.
struct ScrollLinkContentProbe: ViewModifier {
  let active: Bool
  let space: String
  let horizontal: Bool
  @Environment(\.layoutDirection) private var layoutDirection
  private var rtl: Bool { layoutDirection == .rightToLeft }

  @ViewBuilder
  func body(content: Content) -> some View {
    if active {
      if #available(iOS 18.0, macOS 15.0, *), !(horizontal && rtl) {
        content
      } else {
        content.background(
          GeometryReader { g in
            let f = g.frame(in: .named(space))
            Color.clear.preference(
              key: ScrollLinkContentKey.self,
              value: ScrollLinkSample(
                offset: Double(horizontal ? -f.minX : -f.minY), viewport: 0,
                content: Double(horizontal ? f.width : f.height)))
          })
      }
    } else {
      content
    }
  }
}

/// Writes a scroll view's scroll-linked state (STATE_SEMANTICS.md §13): on iOS 18+ from
/// `onScrollGeometryChange`, before that (and for RTL horizontal scrolls) from
/// `ScrollLinkContentProbe` and the measured viewport. An RTL probe position is physical (from the
/// left edge) and is flipped to the logical one. Values are clamped to the extent, so the bounce is
/// never reported, and a frame that moves less than the rounding writes nothing. Never an action
/// dispatch.
struct ScrollLinkModifier: ViewModifier {
  let offsetKey: String?
  let progressKey: String?
  let horizontal: Bool
  let space: String
  /// The probe's frames run right-to-left (`LogicalScrollRow.physicalRtl`).
  let physicalRtl: Bool
  let stateStore: StateStore
  let trust: RouteTrust
  /// An RTL layout: horizontal scrolls then read the probe on every iOS version.
  @Environment(\.layoutDirection) private var layoutDirection
  private var rtl: Bool { layoutDirection == .rightToLeft }
  @State private var viewport: Double = 0
  @State private var last: [Double]? = nil
  /// The probe's latest sample, rewritten when the viewport is measured or the frames' direction
  /// is known: the content's preference can arrive before either.
  @State private var probed: ScrollLinkSample? = nil

  /// Writes the latest probe sample once the viewport has been measured.
  private func flushProbe() {
    guard var sample = probed, viewport > 0 else { return }
    sample.viewport = viewport
    write(sample, physical: physicalRtl)
  }

  private func write(_ s: ScrollLinkSample, physical: Bool) {
    let logical = ScrollPrimitives.logicalScrollPosition(
      position: s.offset, viewport: s.viewport, content: s.content, rtl: physical, origin: 2)
    let (offset, progress) = ScrollPrimitives.scrollLink(
      offset: logical, viewport: s.viewport, content: s.content)
    if last == [offset, progress] { return }
    last = [offset, progress]
    func text(_ v: Double) -> String {
      v == v.rounded() ? String(Int(v)) : String(v)
    }
    if let offsetKey {
      writeGatedState(
        key: offsetKey, value: text(offset), source: .layoutCommand, stateStore: stateStore,
        trust: trust)
    }
    if let progressKey {
      writeGatedState(
        key: progressKey, value: text(progress), source: .layoutCommand, stateStore: stateStore,
        trust: trust)
    }
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    if offsetKey == nil && progressKey == nil {
      content
    } else if #available(iOS 18.0, macOS 15.0, *), !(horizontal && rtl) {
      content.onScrollGeometryChange(for: ScrollLinkSample.self) { g in
        horizontal
          ? ScrollLinkSample(
            offset: Double(g.contentOffset.x + g.contentInsets.leading),
            viewport: Double(g.containerSize.width), content: Double(g.contentSize.width))
          : ScrollLinkSample(
            offset: Double(g.contentOffset.y + g.contentInsets.top),
            viewport: Double(g.containerSize.height), content: Double(g.contentSize.height))
      } action: { _, sample in
        write(sample, physical: false)
      }
    } else {
      content
        .coordinateSpace(name: space)
        .background(
          GeometryReader { g in
            Color.clear
              .onAppear {
                viewport = Double(horizontal ? g.size.width : g.size.height)
                flushProbe()
              }
              .onChange(of: horizontal ? g.size.width : g.size.height) { v in
                viewport = Double(v)
                flushProbe()
              }
          }
        )
        .onPreferenceChange(ScrollLinkContentKey.self) { sample in
          probed = sample
          flushProbe()
        }
        .onChange(of: physicalRtl) { _ in flushProbe() }
    }
  }
}

extension View {
  /// Scroll-linked state for the scroll view this modifies (§13); `contentProbe` goes on its
  /// content. Inert when `node` sets no scroll-linked key.
  func aetherScrollLink(
    node: UpbNode, vp: Int64, context: SwiftUIComponentContext, horizontal: Bool, space: String,
    physicalRtl: Bool
  ) -> some View {
    let keys = node.scrollLinkKeys(vp: vp)
    return modifier(
      ScrollLinkModifier(
        offsetKey: keys?.offset, progressKey: keys?.progress, horizontal: horizontal,
        space: space, physicalRtl: physicalRtl, stateStore: context.stateStore,
        trust: context.resolvedTrust))
  }

  /// The content half of `aetherScrollLink`: the probe (iOS 16-17, and RTL horizontal scrolls).
  func aetherScrollLinkContent(node: UpbNode, vp: Int64, horizontal: Bool, space: String)
    -> some View
  {
    modifier(
      ScrollLinkContentProbe(
        active: node.scrollLinkKeys(vp: vp) != nil, space: space, horizontal: horizontal))
  }
}
