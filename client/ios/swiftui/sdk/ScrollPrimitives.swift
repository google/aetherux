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

import Combine
import SwiftUI
import aether_client_core_shared

/// Scroll view semantics shared by every client (STATE_SEMANTICS.md §13). The pure functions
/// mirror `core/src/scroll_primitives.rs`, whose vectors the tests replay. Positions are along the
/// scroll axis from the logical leading edge.
public enum ScrollPrimitives {
  /// `ScrollSnapMode` numbers (layout.proto).
  public static let snapNone: Int32 = 0
  public static let snapStart: Int32 = 1
  public static let snapCenter: Int32 = 2
  public static let snapEnd: Int32 = 3
  /// `ScrollSnapDeceleration.NORMAL`: a fling decays freely, then snaps.
  public static let decelerationNormal: Int32 = 1

  public static let triggerScroll = "onScroll"
  public static let triggerScrollStart = "onScrollStart"
  public static let triggerScrollEnd = "onScrollEnd"
  static let triggers = [triggerScroll, triggerScrollStart, triggerScrollEnd]

  public static func resolveAlign(_ align: String, snapMode: Int32) -> String {
    switch align {
    case "start", "center", "end", "nearest": return align
    default:
      switch snapMode {
      case snapCenter: return "center"
      case snapEnd: return "end"
      default: return "start"
      }
    }
  }

  /// `index` clamped to `[0, count - 1]`, or -1 when there are no items.
  public static func clampIndex(_ index: Int64, count: Int) -> Int {
    guard count > 0 else { return -1 }
    return Int(min(max(index, 0), Int64(count - 1)))
  }

  /// How far to scroll from the current offset so the item `[itemStart, itemEnd)` (relative to the
  /// viewport's leading edge) lands where `align` asks. Unclamped.
  public static func alignDelta(
    itemStart: Double, itemEnd: Double, viewport: Double, align: String
  ) -> Double {
    switch align {
    case "center": return (itemStart + itemEnd) / 2 - viewport / 2
    case "end": return itemEnd - viewport
    case "nearest":
      if itemStart >= 0 && itemEnd <= viewport { return 0 }
      if itemStart < 0 || itemEnd - itemStart > viewport { return itemStart }
      return itemEnd - viewport
    default: return itemStart
    }
  }

  /// `core/src/scroll_primitives.rs::align_offset`.
  public static func alignOffset(
    itemStart: Double, itemEnd: Double, offset: Double, viewport: Double, content: Double,
    align: String
  ) -> Double {
    let target =
      offset
      + alignDelta(
        itemStart: itemStart - offset, itemEnd: itemEnd - offset, viewport: viewport, align: align)
    return min(max(target, 0), max(content - viewport, 0))
  }

  /// `core/src/scroll_primitives.rs::active_item`: `spans` holds `start, end` pairs in logical
  /// order.
  public static func activeItem(
    spans: [Double], viewportStart: Double, viewportEnd: Double, snapMode: Int32
  ) -> Int {
    let n = spans.count / 2
    if snapMode == snapCenter {
      let centre = (viewportStart + viewportEnd) / 2
      var best = -1
      var bestD = Double.infinity
      for i in 0..<n {
        let s = spans[2 * i]
        let e = spans[2 * i + 1]
        if s <= centre && centre < e { return i }
        if e <= viewportStart || s >= viewportEnd { continue }
        let d = centre < s ? s - centre : centre - e
        if d < bestD {
          best = i
          bestD = d
        }
      }
      return best
    }
    for i in 0..<n where spans[2 * i + 1] > viewportStart && spans[2 * i] < viewportEnd {
      return i
    }
    return -1
  }

  /// `core/src/scroll_primitives.rs::scroll_link` (§13): the offset a scroll view writes to its
  /// scroll-linked keys, clamped to `[0, extent]` and rounded to 0.1, and its fraction of the extent
  /// rounded to 4 decimals (0 when the content does not scroll).
  public static func scrollLink(offset: Double, viewport: Double, content: Double) -> (
    Double, Double
  ) {
    let extent = max(0, content - viewport)
    let clamped = offset.isFinite ? min(max(offset, 0), extent) : 0
    let progress = extent > 0 ? clamped / extent : 0
    return ((clamped * 10).rounded() / 10, (progress * 10_000).rounded() / 10_000)
  }

  /// `core/src/scroll_primitives.rs::scroll_transition_phase` (§13): 0 while a node spanning
  /// `[itemStart, itemEnd]` is fully visible in (or covers) the viewport, running to -1 past the
  /// leading edge and +1 past the trailing edge by the hidden fraction of min(node, viewport)
  /// length. Logical coordinates along the scroll axis; rounded to 4 decimals.
  public static func scrollTransitionPhase(
    itemStart: Double, itemEnd: Double, viewportStart: Double, viewportEnd: Double
  ) -> Double {
    let finite =
      itemStart.isFinite && itemEnd.isFinite && viewportStart.isFinite && viewportEnd.isFinite
    let viewportLen = viewportEnd - viewportStart
    guard finite, viewportLen > 0 else { return 0 }
    let len = itemEnd - itemStart
    let side: Double = itemStart < viewportStart ? -1 : 1
    if len <= 0 {
      return itemStart >= viewportStart && itemStart <= viewportEnd ? 0 : side
    }
    let visible = max(0, min(itemEnd, viewportEnd) - max(itemStart, viewportStart))
    let ratio = min(visible / min(len, viewportLen), 1)
    if ratio >= 1 { return 0 }
    return (side * (1 - ratio) * 10_000).rounded() / 10_000
  }

  /// `core/src/scroll_primitives.rs::scroll_transition_value` (§13): `identity` at phase 0,
  /// interpolated to `leading` at -1 or `trailing` at +1 (nil keeps the identity).
  public static func scrollTransitionValue(
    phase: Double, identity: Double, leading: Double?, trailing: Double?
  ) -> Double {
    guard phase.isFinite else { return identity }
    let target = (phase < 0 ? leading : trailing) ?? identity
    return identity + (target - identity) * min(abs(phase), 1)
  }

  /// `core/src/scroll_primitives.rs::logical_scroll_position` (§13): the logical position of a
  /// horizontal scroll (0 at the leading edge) when the platform reports `position` with `origin`
  /// in RTL: 0 already logical, 1 negative, 2 from the physical left edge (SwiftUI geometry
  /// frames, UIKit's `contentOffset`).
  public static func logicalScrollPosition(
    position: Double, viewport: Double, content: Double, rtl: Bool, origin: Int
  ) -> Double {
    if !rtl || origin == 0 { return position }
    return origin == 1 ? -position : max(0, content - viewport) - position
  }

  /// `core/src/scroll_primitives.rs::next_auto_advance`; -1 stops.
  public static func nextAutoAdvance(_ current: Int, count: Int, loop: Bool) -> Int {
    if count <= 0 { return -1 }
    if current + 1 < count { return current + 1 }
    return loop && count > 1 ? 0 : -1
  }

  /// The `ScrollViewProxy` anchor of an alignment. Logical, so it holds on either axis and in RTL.
  static func anchor(_ align: String) -> UnitPoint {
    switch align {
    case "center": return .center
    case "end": return .bottomTrailing
    default: return .topLeading
    }
  }
}

/// The logical items of a scroll view (§13): its children, with a single wrapper STACK unwrapped
/// and repeater instances spliced in, each with its parent.
func aetherScrollLogicalItems(_ scroll: UpbNode, vp: Int64) -> [(node: UpbNode, parent: UpbNode)] {
  var container = scroll
  let kids = scroll.children(vp: vp)
  if kids.count == 1, ClientNodeType.fromProtoType(kids[0].type(vp: vp)) == .stack {
    container = kids[0]
  }
  var out: [(node: UpbNode, parent: UpbNode)] = []
  for c in container.children(vp: vp) {
    if ClientNodeType.fromProtoType(c.type(vp: vp)) == .each {
      for row in c.children(vp: vp) { out.append((row, c)) }
    } else {
      out.append((c, container))
    }
  }
  return out
}

/// Index scrolling of one mounted scroll view: `count` logical items, `scrollTo` puts item `i`
/// where the alignment asks. The auto-advance task dies with the registration.
@MainActor
final class ScrollItemController {
  let snapMode: Int32
  let count: @MainActor () -> Int
  let scrollTo: @MainActor (Int, String, Bool) -> Void
  var autoAdvance: Task<Void, Never>?
  var cancelOnDrag = true

  init(
    snapMode: Int32, count: @escaping @MainActor () -> Int,
    scrollTo: @escaping @MainActor (Int, String, Bool) -> Void
  ) {
    self.snapMode = snapMode
    self.count = count
    self.scrollTo = scrollTo
  }

  /// A user drag (§13): cancels the auto-advance unless it opted out.
  func onUserDrag() {
    if cancelOnDrag { autoAdvance?.cancel() }
  }
}

/// Mounted scroll views index scroll can target, by store and node id.
@MainActor
final class ScrollItemControllers {
  static let shared = ScrollItemControllers()
  private var controllers: [String: ScrollItemController] = [:]

  static func key(_ stateStore: StateStore, _ nodeId: String) -> String {
    "\(ObjectIdentifier(stateStore)):\(nodeId)"
  }

  func register(_ c: ScrollItemController, stateStore: StateStore, nodeId: String) {
    guard !nodeId.isEmpty else { return }
    controllers[Self.key(stateStore, nodeId)] = c
  }

  func unregister(_ c: ScrollItemController, stateStore: StateStore, nodeId: String) {
    let k = Self.key(stateStore, nodeId)
    guard controllers[k] === c else { return }
    controllers.removeValue(forKey: k)
    c.autoAdvance?.cancel()
  }

  func controller(stateStore: StateStore, nodeId: String) -> ScrollItemController? {
    controllers[Self.key(stateStore, nodeId)]
  }

  /// Scrolls `target` to logical item `index` (clamped) and, with `intervalMs > 0`, advances one
  /// item per interval (§13). A later call on the same target replaces the auto-advance.
  func scrollToItem(
    stateStore: StateStore, target: String, index: Int64, align: String, animated: Bool,
    intervalMs: Int32, loop: Bool, cancelOnInteraction: Bool
  ) {
    guard let c = controller(stateStore: stateStore, nodeId: target) else { return }
    c.autoAdvance?.cancel()
    c.autoAdvance = nil
    let resolved = ScrollPrimitives.resolveAlign(align, snapMode: c.snapMode)
    let first = ScrollPrimitives.clampIndex(index, count: c.count())
    guard first >= 0 else { return }
    c.cancelOnDrag = cancelOnInteraction
    c.scrollTo(first, resolved, animated)
    guard intervalMs > 0 else { return }
    c.autoAdvance = Task { @MainActor [weak c] in
      var current = first
      while !Task.isCancelled {
        try? await Task.sleep(nanoseconds: UInt64(intervalMs) * 1_000_000)
        guard !Task.isCancelled, let c else { return }
        let next = ScrollPrimitives.nextAutoAdvance(current, count: c.count(), loop: loop)
        if next < 0 { return }
        c.scrollTo(next, resolved, animated)
        current = next
      }
    }
  }
}

/// Edge fade (§13): masks the content with a gradient along the scroll axis, transparent to
/// opaque over `start` at the leading edge and `end` at the trailing edge (flipped in RTL by
/// SwiftUI's own leading / trailing).
struct ScrollFadeModifier: ViewModifier {
  let start: CGFloat
  let end: CGFloat
  let horizontal: Bool

  @ViewBuilder
  func body(content: Content) -> some View {
    if start <= 0 && end <= 0 {
      content
    } else {
      content.mask(
        GeometryReader { g in
          let len = max(horizontal ? g.size.width : g.size.height, 1)
          let lead = min(max(start / len, 0), 1)
          let trail = min(max(end / len, 0), 1)
          LinearGradient(
            stops: [
              .init(color: lead > 0 ? .clear : .black, location: 0),
              .init(color: .black, location: lead),
              .init(color: .black, location: max(1 - trail, lead)),
              .init(color: trail > 0 ? .clear : .black, location: 1),
            ],
            startPoint: horizontal ? .leading : .top,
            endPoint: horizontal ? .trailing : .bottom)
        })
    }
  }
}

/// Item frames of a logical scroll row, by logical index, in the scroll view's coordinate space.
struct ScrollItemFramesKey: PreferenceKey {
  static let defaultValue: [Int: CGRect] = [:]
  static func reduce(value: inout [Int: CGRect], nextValue: () -> [Int: CGRect]) {
    value.merge(nextValue()) { $1 }
  }
}

/// Snap (§13) on iOS 17+: the item whose start, centre or end is nearest the proposed target's
/// matching edge or centre is aligned to it. Without NORMAL deceleration, a fling moves at most
/// one item from the current one. iOS 16 does not snap.
@available(iOS 17.0, macOS 14.0, *)
struct SnapBehavior: ScrollTargetBehavior {
  /// Item spans in content coordinates, in logical order.
  let spans: [(Double, Double)]
  let currentOffset: Double
  let snapMode: Int32
  let oneItem: Bool
  var horizontal: Bool = true

  func updateTarget(_ target: inout SwiftUI.ScrollTarget, context: ScrollTargetBehaviorContext) {
    guard !spans.isEmpty else { return }
    let viewport = Double(horizontal ? context.containerSize.width : context.containerSize.height)
    func anchorOf(_ s: (Double, Double)) -> Double {
      switch snapMode {
      case ScrollPrimitives.snapCenter: return (s.0 + s.1) / 2
      case ScrollPrimitives.snapEnd: return s.1
      default: return s.0
      }
    }
    func viewportAnchor(_ offset: Double) -> Double {
      switch snapMode {
      case ScrollPrimitives.snapCenter: return offset + viewport / 2
      case ScrollPrimitives.snapEnd: return offset + viewport
      default: return offset
      }
    }
    func nearest(_ offset: Double) -> Int {
      let a = viewportAnchor(offset)
      var best = 0
      for i in spans.indices where abs(anchorOf(spans[i]) - a) < abs(anchorOf(spans[best]) - a) {
        best = i
      }
      return best
    }
    var index = nearest(Double(horizontal ? target.rect.minX : target.rect.minY))
    if oneItem {
      let current = nearest(currentOffset)
      index = min(max(index, current - 1), current + 1)
    }
    let align =
      snapMode == ScrollPrimitives.snapCenter
      ? "center" : snapMode == ScrollPrimitives.snapEnd ? "end" : "start"
    let x = ScrollPrimitives.alignOffset(
      itemStart: spans[index].0, itemEnd: spans[index].1, offset: currentOffset,
      viewport: viewport,
      content: Double(horizontal ? context.contentSize.width : context.contentSize.height),
      align: align)
    if horizontal {
      target.rect.origin.x = CGFloat(x)
    } else {
      target.rect.origin.y = CGFloat(x)
    }
  }
}

/// iOS 18+ / macOS 15+ scroll phases: `onChange(interacting, idle)` on each phase change.
private struct ScrollPhaseModifier: ViewModifier {
  let onChange: (Bool, Bool) -> Void

  @ViewBuilder
  func body(content: Content) -> some View {
    if #available(iOS 18.0, macOS 15.0, *) {
      content.onScrollPhaseChange { _, phase in
        onChange(phase == .interacting, phase == .idle)
      }
    } else {
      content
    }
  }
}

private struct SnapModifier: ViewModifier {
  let behavior: Any?

  @ViewBuilder
  func body(content: Content) -> some View {
    if #available(iOS 17.0, macOS 14.0, *), let b = behavior as? SnapBehavior {
      content.scrollTargetBehavior(b)
    } else {
      content
    }
  }
}

/// A horizontal ScrollView with scroll primitives (STATE_SEMANTICS.md §13): an `HStack` of the
/// logical items (`aetherScrollLogicalItems`), measured per item, so index scroll, snap and the
/// active item count the same items as the other clients. A single wrapper STACK is unwrapped: its
/// gap becomes the row's spacing and its padding the row's padding (its background is not drawn).
struct LogicalScrollRow: View {
  let scroll: UpbNode
  let vp: Int64
  let context: SwiftUIComponentContext
  let nodeId: String
  let snapMode: Int32
  let deceleration: Int32
  let activeKey: String?
  let triggers: Set<String>
  let spacing: CGFloat
  let showsIndicators: Bool
  /// A horizontal row, else a vertical column.
  var horizontal: Bool = true

  @State private var frames: [Int: CGRect] = [:]
  @Environment(\.layoutDirection) private var layoutDirection
  @State private var viewport: CGFloat = 0
  @State private var lastActive: Int?
  @State private var lastOffset: Double?
  @State private var scrolling = false
  @State private var settleGeneration = 0
  @State private var programmaticUntil = Date.distantPast
  @State private var controller: ScrollItemController?
  /// The collapsing header the enclosing container draws (§13), when this is its scroll view.
  @Environment(\.aetherCollapsingHeader) private var collapsingHeaderEnv
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var headerSettle = 0

  private var space: String { "aetherScroll:\(scroll.handle)" }

  private var collapsingHeader: CollapsingHeaderLink? {
    guard !horizontal, let link = collapsingHeaderEnv, link.scrollHandle == scroll.handle else {
      return nil
    }
    return link
  }

  /// The header follows the offset; before iOS 18 (no scroll phase), a rest of 200 ms settles it.
  private func headerOffsetChanged(_ geom: CollapsingHeaderGeometry?, proxy: ScrollViewProxy) {
    guard let link = collapsingHeader, let geom else { return }
    if viewport > 0 {
      link.model.extent = max(0, geom.contentHeight - Double(viewport))
    }
    link.model.update(offset: geom.offset)
    if link.nativeNavBar || phaseDriven { return }
    headerSettle &+= 1
    let generation = headerSettle
    Task { @MainActor in
      try? await Task.sleep(nanoseconds: 200_000_000)
      guard generation == headerSettle else { return }
      snapHeader(proxy: proxy)
    }
  }

  /// A header left part-way settles to the nearer end (§13): the content scrolls to its top or
  /// to the collapse distance, or an enter-always header moves on its own.
  private func snapHeader(proxy: ScrollViewProxy) {
    guard let link = collapsingHeader, !link.nativeNavBar else { return }
    let target = link.model.snapTarget()
    let animation: Animation? = reduceMotion ? nil : .easeOut(duration: 0.25)
    if let offset = target.offset {
      let id =
        offset <= 0
        ? CollapsingHeaderAnchor.top(scroll.handle)
        : CollapsingHeaderAnchor.collapsed(scroll.handle)
      withAnimation(animation) { proxy.scrollTo(id, anchor: .top) }
    } else if let h = target.height {
      withAnimation(animation) { link.model.setHeight(h) }
    }
  }

  /// Executes a two-way `collapsed_fraction_key` scroll request (0 expands, 1 collapses).
  private func performHeaderScrollRequest(proxy: ScrollViewProxy) {
    guard let link = collapsingHeader, let target = link.model.pendingScrollOffset else { return }
    let animation: Animation? = reduceMotion ? nil : .easeOut(duration: 0.25)
    let id =
      target <= 0
      ? CollapsingHeaderAnchor.top(scroll.handle)
      : CollapsingHeaderAnchor.collapsed(scroll.handle)
    withAnimation(animation) { proxy.scrollTo(id, anchor: .top) }
  }

  /// The padding of a single wrapper STACK the logical items unwrap, else none.
  private var wrapperPadding: EdgeInsets {
    let kids = scroll.children(vp: vp)
    guard kids.count == 1, ClientNodeType.fromProtoType(kids[0].type(vp: vp)) == .stack else {
      return EdgeInsets()
    }
    return resolveNodeInsets(
      node: kids[0], vp: vp, viewportState: context.viewportState, parentSize: nil,
      isMargin: false, layoutDirection: context.renderEnv?.layoutDirection ?? .leftToRight)
  }

  private func anchorId(_ i: Int) -> String { "\u{1}item:\(scroll.handle):\(i)" }

  /// Whether this horizontal scroll's geometry runs right-to-left in physical coordinates: its
  /// items' frames do (as `spans` reads them), or, with fewer than two measured items, the layout
  /// direction is RTL. Scroll-linked state then flips the probe's position (§13).
  private func physicalRtl(count: Int) -> Bool {
    guard horizontal else { return false }
    if count > 1, let a = frames[0], let b = frames[count - 1] { return a.minX > b.minX }
    return layoutDirection == .rightToLeft
  }

  /// Logical spans relative to the viewport's leading edge, flipped when the frames run
  /// right-to-left.
  private func spans(count: Int) -> [Double] {
    var out = [Double](repeating: -1, count: count * 2)
    let rtl =
      horizontal && count > 1 && (frames[0]?.minX ?? 0) > (frames[count - 1]?.minX ?? 0)
    for i in 0..<count {
      guard let f = frames[i] else {
        out[2 * i] = -2
        out[2 * i + 1] = -1
        continue
      }
      if !horizontal {
        out[2 * i] = Double(f.minY)
        out[2 * i + 1] = Double(f.maxY)
        continue
      }
      let s = rtl ? Double(viewport - f.maxX) : Double(f.minX)
      out[2 * i] = s
      out[2 * i + 1] = s + Double(f.width)
    }
    return out
  }

  private func offset(_ spans: [Double]) -> Double { spans.isEmpty ? 0 : -spans[0] }

  private func event(_ type: String, count: Int) -> InteractionEvent {
    let sp = spans(count: count)
    let active = ScrollPrimitives.activeItem(
      spans: sp, viewportStart: 0, viewportEnd: Double(viewport), snapMode: snapMode)
    return InteractionEvent([
      ("type", .string(type)),
      ("scrollX", .number(horizontal ? offset(sp) : 0)),
      ("scrollY", .number(horizontal ? 0 : offset(sp))),
      ("itemIndex", .number(Double(active))),
      ("itemCount", .number(Double(count))),
    ])
  }

  private func dispatch(_ trigger: String, _ event: InteractionEvent) {
    guard triggers.contains(trigger),
      let action = scroll.typedActions(vp: vp).first(where: { $0.trigger == trigger })
    else { return }
    handleProtoAction(
      action,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.trust ?? RouteTrustRegistry.shared.trust(for: context.stateStore),
      actionKey: "\(nodeId):\(trigger)",
      scheduler: context.scheduler,
      userInitiated: false,
      event: event)
  }

  private func framesChanged(count: Int) {
    let sp = spans(count: count)
    if let activeKey {
      let active = ScrollPrimitives.activeItem(
        spans: sp, viewportStart: 0, viewportEnd: Double(viewport), snapMode: snapMode)
      if active != lastActive {
        lastActive = active
        writeGatedState(
          key: activeKey, value: String(active), source: .layoutCommand,
          stateStore: context.stateStore,
          trust: context.trust ?? RouteTrustRegistry.shared.trust(for: context.stateStore))
      }
    }
    let off = offset(sp)
    defer { lastOffset = off }
    guard let last = lastOffset, abs(last - off) > 0.5 else { return }
    // iOS 18+ reports scroll phases (`onScrollPhaseChange`): start and end come from there.
    if phaseDriven {
      dispatch(ScrollPrimitives.triggerScroll, event("onScroll", count: count))
      return
    }
    if !scrolling {
      scrolling = true
      // SwiftUI (before iOS 18) has no scroll phase: a move that no index scroll started is the
      // user's.
      if Date() > programmaticUntil {
        controller?.onUserDrag()
        dispatch(ScrollPrimitives.triggerScrollStart, event("onScrollStart", count: count))
      }
    }
    dispatch(ScrollPrimitives.triggerScroll, event("onScroll", count: count))
    // Settled once the offset rests for 150 ms (after any snap).
    settleGeneration &+= 1
    let generation = settleGeneration
    Task { @MainActor in
      try? await Task.sleep(nanoseconds: 150_000_000)
      guard generation == settleGeneration, scrolling else { return }
      scrolling = false
      dispatch(ScrollPrimitives.triggerScrollEnd, event("onScrollEnd", count: count))
    }
  }

  private var phaseDriven: Bool {
    if #available(iOS 18.0, macOS 15.0, *) { return true }
    return false
  }

  /// iOS 18+: a user drag starts the scroll, and it ends when the phase returns to idle.
  fileprivate func phaseChanged(interacting: Bool, idle: Bool, count: Int) {
    if interacting && !scrolling {
      scrolling = true
      controller?.onUserDrag()
      dispatch(ScrollPrimitives.triggerScrollStart, event("onScrollStart", count: count))
    } else if idle && scrolling {
      scrolling = false
      dispatch(ScrollPrimitives.triggerScrollEnd, event("onScrollEnd", count: count))
    }
  }

  private func snapBehavior(count: Int) -> Any? {
    guard snapMode != ScrollPrimitives.snapNone else { return nil }
    if #available(iOS 17.0, macOS 14.0, *) {
      let sp = spans(count: count)
      let off = offset(sp)
      var content: [(Double, Double)] = []
      for i in 0..<count { content.append((sp[2 * i] + off, sp[2 * i + 1] + off)) }
      return SnapBehavior(
        spans: content, currentOffset: off, snapMode: snapMode,
        oneItem: deceleration != ScrollPrimitives.decelerationNormal,
        horizontal: horizontal)
    }
    return nil
  }

  var body: some View {
    let items = aetherScrollLogicalItems(scroll, vp: vp)
    let count = items.count
    let layout =
      horizontal
      ? AnyLayout(HStackLayout(alignment: .center, spacing: spacing))
      : AnyLayout(VStackLayout(alignment: .leading, spacing: spacing))
    ScrollViewReader { proxy in
      ScrollView(horizontal ? .horizontal : .vertical, showsIndicators: showsIndicators) {
        layout {
          ForEach(Array(items.enumerated()), id: \.offset) { i, item in
            RenderSwiftUINode(
              node: item.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .scrollView,
              parentDirection: horizontal ? STACK_DIRECTION_HORIZONTAL : STACK_DIRECTION_VERTICAL,
              parent: item.parent,
              renderEnv: context.renderEnv
            )
            .id(anchorId(i))
            .background(
              GeometryReader { g in
                Color.clear.preference(
                  key: ScrollItemFramesKey.self, value: [i: g.frame(in: .named(space))])
              })
          }
        }
        // An unwrapped wrapper STACK's padding becomes the row's content padding (§13).
        .padding(wrapperPadding)
        // A collapsing header's scroll content starts below the expanded header (§13).
        .aetherCollapsingHeaderContent(link: collapsingHeader, space: space)
        // The scrolled content is a bounds root (§17.7).
        .aetherBoundsRoot()
        .aetherScrollLinkContent(node: scroll, vp: vp, horizontal: horizontal, space: space)
      }
      .coordinateSpace(name: space)
      .onPreferenceChange(CollapsingHeaderOffsetKey.self) { geom in
        headerOffsetChanged(geom, proxy: proxy)
      }
      .onReceive(
        collapsingHeader?.model.$scrollRequestId.dropFirst().eraseToAnyPublisher()
          ?? Empty<Int, Never>().eraseToAnyPublisher()
      ) { _ in
        performHeaderScrollRequest(proxy: proxy)
      }
      // Scroll-linked state (§13).
      .aetherScrollLink(
        node: scroll, vp: vp, context: context, horizontal: horizontal, space: space,
        physicalRtl: physicalRtl(count: count))
      .modifier(SnapModifier(behavior: snapBehavior(count: count)))
      .modifier(
        ScrollPhaseModifier { interacting, idle in
          phaseChanged(interacting: interacting, idle: idle, count: count)
          if idle { snapHeader(proxy: proxy) }
        }
      )
      .background(
        GeometryReader { g in
          let len = horizontal ? g.size.width : g.size.height
          Color.clear
            .onAppear { viewport = len }
            .onChange(of: len) { viewport = $0 }
        }
      )
      .onPreferenceChange(ScrollItemFramesKey.self) { value in
        frames = value
        framesChanged(count: count)
      }
      .onAppear {
        ScrollProxyRegistry.shared.register(nodeId: nodeId, proxy: proxy)
        let c = ScrollItemController(
          snapMode: snapMode,
          count: { aetherScrollLogicalItems(scroll, vp: vp).count },
          scrollTo: { index, align, animated in
            #if canImport(UIKit)
              let shouldAnimate =
                animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
            #else
              let shouldAnimate = animated
            #endif
            programmaticUntil = Date().addingTimeInterval(shouldAnimate ? 0.6 : 0.1)
            var anchor = ScrollPrimitives.anchor(align)
            if align == "nearest" {
              let sp = spans(count: aetherScrollLogicalItems(scroll, vp: vp).count)
              guard 2 * index + 1 < sp.count else { return }
              let d = ScrollPrimitives.alignDelta(
                itemStart: sp[2 * index], itemEnd: sp[2 * index + 1], viewport: Double(viewport),
                align: "nearest")
              if d == 0 { return }
              anchor = d < 0 ? .topLeading : .bottomTrailing
            }
            if shouldAnimate {
              withAnimation { proxy.scrollTo(anchorId(index), anchor: anchor) }
            } else {
              proxy.scrollTo(anchorId(index), anchor: anchor)
            }
          })
        controller = c
        ScrollItemControllers.shared.register(
          c, stateStore: context.stateStore, nodeId: nodeId)
      }
      .onDisappear {
        settleGeneration &+= 1
        if let c = controller {
          ScrollItemControllers.shared.unregister(
            c, stateStore: context.stateStore, nodeId: nodeId)
        }
        ScrollProxyRegistry.shared.unregister(nodeId: nodeId)
      }
    }
  }
}
