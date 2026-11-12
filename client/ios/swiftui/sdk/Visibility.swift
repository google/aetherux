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

/// Visibility triggers (STATE_SEMANTICS.md §11). Mirrors Android's `Visibility.kt` and the
/// core reference `core/src/visibility.rs`.
public enum Visibility {
  /// `IntersectionDirection` numbers (layout.proto).
  static let directionIncrease: Int32 = 1
  static let directionDecrease: Int32 = 2

  /// The triggers the per-node tracker handles.
  static let trackedTriggers: Set<String> = [
    "onVisible", "onHidden", "onVisibilityChange", "onDwellCancel",
  ]
  /// Every visibility trigger, including the visibility-group ones (§15).
  static let allTriggers: Set<String> = trackedTriggers.union(["onActive", "onInactive"])

  /// +1 enters, -1 leaves, 0 nothing; `exit` is already clamped (`exitRatio`).
  public static func crossing(entered: Bool, ratio: Float, enter: Float, exit: Float) -> Int {
    let r = ratio.isNaN ? 0 : min(max(ratio, 0), 1)
    if !entered {
      return (enter <= 0 ? r > 0 : r >= enter) ? 1 : 0
    }
    return (exit <= 0 ? r <= 0 : r < exit) ? -1 : 0
  }

  /// `intersection_exit_ratio` defaulted to, and clamped to at most, the enter ratio.
  public static func exitRatio(enter: Float, exit: Float?) -> Float {
    let e = enter.isNaN ? 0 : min(max(enter, 0), 1)
    let x = exit.flatMap { $0.isNaN ? nil : min(max($0, 0), 1) } ?? e
    return min(x, e)
  }

  /// The visible fraction of `frame` (global coordinates) inside `viewport`.
  static func visibleRatio(frame: CGRect, viewport: CGRect) -> Float {
    if frame.width <= 0 || frame.height <= 0 {
      return viewport.contains(frame.origin) ? 1 : 0
    }
    let visible = frame.intersection(viewport)
    guard !visible.isNull else { return 0 }
    return Float(min(1, (visible.width * visible.height) / (frame.width * frame.height)))
  }
}

/// One node's visibility actions: each keeps its own entered state against its own thresholds.
@MainActor
public final class VisibilityTracker {
  private final class Entry {
    let action: ClientAction
    let enter: Float
    let exit: Float
    var entered = false
    var dwell: Task<Void, Never>?
    init(_ action: ClientAction) {
      self.action = action
      enter = action.intersectionRatio.isNaN ? 0 : min(max(action.intersectionRatio, 0), 1)
      exit = Visibility.exitRatio(
        enter: action.intersectionRatio, exit: action.intersectionExitRatio)
    }
  }

  private var entries: [Entry]
  private var lastRatio: Float = 0
  var fire: (ClientAction, InteractionEvent) -> Void
  // Visibility groups (§15): the node competes in the group of its first onActive / onInactive.
  private let groupActions: [ClientAction]
  private let groupSpec: ClientAction?
  private let groupKey: String?
  private var activeDwells: [Task<Void, Never>] = []

  public init(
    actions: [ClientAction], key: String = "",
    fire: @escaping (ClientAction, InteractionEvent) -> Void
  ) {
    entries = actions.filter { Visibility.trackedTriggers.contains($0.trigger) }.map(
      Entry.init)
    groupActions = actions.filter { $0.trigger == "onActive" || $0.trigger == "onInactive" }
    groupSpec = groupActions.first { $0.trigger == "onActive" } ?? groupActions.first
    groupKey = groupSpec.map { "\(key):\($0.visibilityGroup)" }
    self.fire = fire
  }

  public var isEmpty: Bool { entries.isEmpty && groupActions.isEmpty }

  private func groupEvent(_ a: ClientAction, _ ratio: Float) -> InteractionEvent {
    InteractionEvent([
      ("visibleRatio", .number(Double(ratio))), ("group", .string(a.visibilityGroup)),
    ])
  }

  /// Reports the node's geometry to its visibility group (§15), if it is in one.
  public func updateGroup(visible: CGRect, area: CGFloat) {
    guard let spec = groupSpec, let groupKey else { return }
    let enter = spec.intersectionRatio.isNaN ? 0 : min(max(spec.intersectionRatio, 0), 1)
    let member = VisibilityGroups.Member(
      onActive: { [weak self] ratio in
        guard let self else { return }
        for a in self.groupActions where a.trigger == "onActive" {
          if a.dwellMs > 0 {
            let ms = UInt64(a.dwellMs)
            self.activeDwells.append(
              Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: ms * 1_000_000)
                guard !Task.isCancelled, let self else { return }
                self.fire(a, self.groupEvent(a, ratio))
              })
          } else {
            self.fire(a, self.groupEvent(a, ratio))
          }
        }
      },
      onInactive: { [weak self] ratio in
        guard let self else { return }
        self.activeDwells.forEach { $0.cancel() }
        self.activeDwells.removeAll()
        for a in self.groupActions where a.trigger == "onInactive" {
          self.fire(a, self.groupEvent(a, ratio))
        }
      })
    VisibilityGroups.shared.report(
      GroupCandidate(
        key: groupKey, group: spec.visibilityGroup, visible: visible, area: area, enter: enter,
        exit: Visibility.exitRatio(
          enter: spec.intersectionRatio, exit: spec.intersectionExitRatio)),
      member: member)
  }

  public func update(ratio: Float) {
    lastRatio = ratio
    for e in entries {
      switch Visibility.crossing(
        entered: e.entered, ratio: ratio, enter: e.enter, exit: e.exit)
      {
      case 1:
        e.entered = true
        onCrossing(e, increase: true, ratio: ratio)
      case -1:
        e.entered = false
        onCrossing(e, increase: false, ratio: ratio)
      default:
        break
      }
    }
  }

  /// Unmount: not a crossing; pending dwells are cancelled and nothing fires.
  public func dispose() {
    for e in entries {
      e.dwell?.cancel()
      e.dwell = nil
      e.entered = false
    }
    activeDwells.forEach { $0.cancel() }
    activeDwells.removeAll()
    if let groupKey { VisibilityGroups.shared.remove(groupKey) }
  }

  private func event(increase: Bool, ratio: Float) -> InteractionEvent {
    InteractionEvent([
      ("visibleRatio", .number(Double(ratio))),
      ("direction", .string(increase ? "increase" : "decrease")),
    ])
  }

  private func schedule(_ e: Entry, ms: UInt32, _ body: @escaping @MainActor () -> Void) {
    e.dwell?.cancel()
    e.dwell = Task { @MainActor in
      try? await Task.sleep(nanoseconds: UInt64(ms) * 1_000_000)
      guard !Task.isCancelled else { return }
      body()
    }
  }

  private func onCrossing(_ e: Entry, increase: Bool, ratio: Float) {
    let a = e.action
    switch a.trigger {
    case "onVisible", "onHidden":
      let defaultDir =
        a.trigger == "onVisible"
        ? Visibility.directionIncrease : Visibility.directionDecrease
      let dir = a.intersectionDirection == 0 ? defaultDir : a.intersectionDirection
      if !increase {
        e.dwell?.cancel()
        e.dwell = nil
      }
      guard (dir == Visibility.directionIncrease) == increase else { return }
      if increase, a.dwellMs > 0, a.trigger == "onVisible" {
        schedule(e, ms: a.dwellMs) { [weak self, weak e] in
          guard let self, let e, e.entered else { return }
          e.dwell = nil
          self.fire(a, self.event(increase: true, ratio: self.lastRatio))
        }
      } else {
        fire(a, event(increase: increase, ratio: ratio))
      }
    case "onVisibilityChange":
      fire(a, event(increase: increase, ratio: ratio))
    case "onDwellCancel":
      guard a.dwellMs > 0 else { return }
      if increase {
        schedule(e, ms: a.dwellMs) { [weak e] in e?.dwell = nil }
      } else if let pending = e.dwell {
        pending.cancel()
        e.dwell = nil
        fire(a, event(increase: false, ratio: ratio))
      }
    default:
      break
    }
  }
}

/// Holds a node's tracker across body re-evaluations.
@MainActor
final class VisibilityBox: ObservableObject {
  var tracker: VisibilityTracker?
}

/// The global rect of the enclosing scroll views (their viewports intersected), or nil outside
/// any. A `GeometryReader` frame is not clipped by an enclosing `ScrollView`, so visibility
/// clips by this explicitly (§11), as Compose's `boundsInWindow` and the DOM do.
private struct ScrollViewportKey: EnvironmentKey {
  static let defaultValue: CGRect? = nil
}

extension EnvironmentValues {
  var aetherScrollViewport: CGRect? {
    get { self[ScrollViewportKey.self] }
    set { self[ScrollViewportKey.self] = newValue }
  }
}

/// Publishes a scroll view's global frame to its content as `aetherScrollViewport`.
struct ScrollViewportPublisher: ViewModifier {
  @Environment(\.aetherScrollViewport) private var outer
  @State private var rect: CGRect = .null

  func body(content: Content) -> some View {
    let published: CGRect? =
      rect.isNull ? outer : (outer.map { $0.intersection(rect) } ?? rect)
    content
      .environment(\.aetherScrollViewport, published)
      .background(
        GeometryReader { g in
          Color.clear
            .onAppear { rect = g.frame(in: .global) }
            .onValueChange(of: g.frame(in: .global)) { rect = $0 }
        })
  }
}

/// Measures the node's visible ratio against the window (clipped by enclosing scroll views) on
/// every layout and scroll change.
struct VisibilityModifier: ViewModifier {
  let actions: [ClientAction]
  /// `"<canvas>:<node id>"`: identifies the node's visibility-group candidate.
  var key: String = ""
  let fire: (ClientAction, InteractionEvent) -> Void
  @StateObject private var box = VisibilityBox()
  @Environment(\.aetherScrollViewport) private var scrollViewport

  func body(content: Content) -> some View {
    content.background(
      GeometryReader { geo in
        Color.clear
          .onAppear { report(geo.frame(in: .global)) }
          .onValueChange(of: geo.frame(in: .global)) { report($0) }
      }
    )
    .onDisappear { box.tracker?.dispose() }
  }

  @MainActor
  private func report(_ frame: CGRect) {
    let tracker: VisibilityTracker
    if let existing = box.tracker {
      tracker = existing
      tracker.fire = fire
    } else {
      tracker = VisibilityTracker(actions: actions, key: key, fire: fire)
      box.tracker = tracker
    }
    var viewport = aetherViewportBounds()
    if let clip = scrollViewport { viewport = viewport.intersection(clip) }
    if viewport.isNull { viewport = .zero }
    tracker.update(ratio: Visibility.visibleRatio(frame: frame, viewport: viewport))
    let visible = frame.intersection(viewport)
    tracker.updateGroup(
      visible: visible.isNull ? CGRect(x: frame.minX, y: frame.minY, width: 0, height: 0) : visible,
      area: frame.width * frame.height)
  }
}

/// `VisibilityModifier` when the node has visibility actions, else a no-op, so the call
/// site keeps one view type either way.
struct OptionalVisibilityModifier: ViewModifier {
  let inner: VisibilityModifier?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let inner {
      content.modifier(inner)
    } else {
      content
    }
  }
}

// MARK: - Visibility groups (STATE_SEMANTICS.md §15)

/// One candidate of a visibility group, as the election sees it (window points).
public struct GroupCandidate: Sendable {
  public let key: String
  public let group: String
  /// The visible part of the node's box.
  public let visible: CGRect
  /// The area of the node's whole box.
  public let area: CGFloat
  public let enter: Float
  public let exit: Float

  /// The visible rect with everything above `occlusionTop` clipped off.
  public func effectiveRect(occlusionTop: CGFloat) -> CGRect {
    let top = max(visible.minY, occlusionTop)
    return CGRect(x: visible.minX, y: top, width: visible.width, height: max(0, visible.maxY - top))
  }

  /// The visible ratio after the occlusion clip.
  public func effectiveRatio(occlusionTop: CGFloat) -> Float {
    let r = effectiveRect(occlusionTop: occlusionTop)
    guard area > 0 else { return visible.isNull ? 0 : 1 }
    return Float(min(1, max(0, r.width) * max(0, r.height) / area))
  }
}

/// The process-wide visibility domain: groups span every Aether canvas. Mirrors Android's
/// `VisibilityGroups` and `core/src/visibility.rs` (`elect`). Elections are coalesced to one
/// per main-queue turn.
@MainActor
public final class VisibilityGroups {
  public static let shared = VisibilityGroups()

  /// Occlusion edges; only `edgeTop` affects the election today.
  public static let edgeTop = 0

  struct Member {
    let onActive: @MainActor (Float) -> Void
    let onInactive: @MainActor (Float) -> Void
  }

  private struct Entry {
    var candidate: GroupCandidate
    let member: Member
  }

  public typealias Comparator = (GroupCandidate, GroupCandidate, CGFloat) -> Bool

  private var entries: [String: Entry] = [:]
  private var order: [String] = []
  private var active: [String: String] = [:]
  private var disabled: Set<String> = []
  private var comparators: [String: Comparator] = [:]
  private var occlusions: [String: CGFloat] = [:]
  private var electionPending = false
  private var pendingRemovals: Set<String> = []
  /// Whether layouts are right-to-left (ties go to the rightmost candidate).
  public var isRTL = false

  private var occlusionTop: CGFloat { occlusions.values.max() ?? 0 }

  /// Declares host chrome covering `edge` by `points`; `points <= 0` removes `id`.
  public func setOcclusion(edge: Int, points: CGFloat, id: String) {
    guard edge == Self.edgeTop else { return }
    if points <= 0 { occlusions.removeValue(forKey: id) } else { occlusions[id] = points }
    scheduleElection()
  }

  /// A disabled group still elects but dispatches nothing; re-enabling dispatches `onActive` for
  /// the current winner straight away.
  public func setGroupEnabled(_ group: String, _ enabled: Bool) {
    if enabled {
      if disabled.remove(group) != nil, let key = active[group], let e = entries[key] {
        e.member.onActive(e.candidate.effectiveRatio(occlusionTop: occlusionTop))
      }
    } else {
      disabled.insert(group)
    }
  }

  /// A custom election rule for `group`; nil restores the default.
  public func setComparator(_ group: String, _ comparator: Comparator?) {
    comparators[group] = comparator
    scheduleElection()
  }

  /// The key of `group`'s active candidate, or nil.
  public func activeNode(_ group: String) -> String? { active[group] }

  func report(_ candidate: GroupCandidate, member: Member) {
    if entries[candidate.key] == nil { order.append(candidate.key) }
    entries[candidate.key] = Entry(candidate: candidate, member: member)
    scheduleElection()
  }

  /// The node unmounted: it leaves at the next election, firing `onInactive` if it was active.
  /// Deferred so that a canvas teardown in the same main-queue turn (`removeCanvas`) removes it
  /// silently instead (§15).
  func remove(_ key: String) {
    guard entries[key] != nil else { return }
    pendingRemovals.insert(key)
    scheduleElection()
  }

  /// The canvas of `stateStore` went away: its members leave silently (§15), as Android's
  /// `UiViewportState.close` does.
  func removeCanvas(_ stateStore: AnyObject) {
    let prefix = "\(ObjectIdentifier(stateStore)):"
    let gone = entries.keys.filter { $0.hasPrefix(prefix) }
    guard !gone.isEmpty else { return }
    for key in gone {
      if let e = entries.removeValue(forKey: key), active[e.candidate.group] == key {
        active.removeValue(forKey: e.candidate.group)
      }
      pendingRemovals.remove(key)
    }
    order.removeAll { $0.hasPrefix(prefix) }
    scheduleElection()
  }

  private func flushRemovals() {
    let keys = pendingRemovals
    pendingRemovals.removeAll()
    for key in keys {
      guard let e = entries.removeValue(forKey: key) else { continue }
      order.removeAll { $0 == key }
      let group = e.candidate.group
      if active[group] == key {
        active.removeValue(forKey: group)
        if !disabled.contains(group) { e.member.onInactive(0) }
      }
    }
  }

  /// Test hook.
  func reset() {
    pendingRemovals.removeAll()
    entries.removeAll()
    order.removeAll()
    active.removeAll()
    disabled.removeAll()
    comparators.removeAll()
    occlusions.removeAll()
  }

  private func scheduleElection() {
    guard !electionPending else { return }
    electionPending = true
    DispatchQueue.main.async {
      MainActor.assumeIsolated {
        self.electionPending = false
        self.electAll()
      }
    }
  }

  private func defaultMoreProminent(
    _ a: GroupCandidate, _ b: GroupCandidate, _ occ: CGFloat
  ) -> Bool {
    let ra = a.effectiveRect(occlusionTop: occ)
    let rb = b.effectiveRect(occlusionTop: occ)
    if ra.minY != rb.minY { return ra.minY < rb.minY }
    return isRTL ? ra.maxX > rb.maxX : ra.minX < rb.minX
  }

  /// Runs every group's election now (normally once per main-queue turn).
  func electAll() {
    flushRemovals()
    let occ = occlusionTop
    var groups: [String: [Entry]] = [:]
    for key in order {
      if let e = entries[key] { groups[e.candidate.group, default: []].append(e) }
    }
    for group in Set(groups.keys).union(active.keys) {
      let members = groups[group] ?? []
      let more: (GroupCandidate, GroupCandidate) -> Bool = {
        self.comparators[group]?($0, $1, occ) ?? self.defaultMoreProminent($0, $1, occ)
      }
      func eligible(_ c: GroupCandidate) -> Bool {
        let r = c.effectiveRatio(occlusionTop: occ)
        return c.enter <= 0 ? r > 0 : r >= c.enter
      }
      var best: Entry?
      for m in members where eligible(m.candidate) {
        if best == nil || more(m.candidate, best!.candidate) { best = m }
      }
      if let curKey = active[group] {
        if let cur = entries[curKey] {
          let r = cur.candidate.effectiveRatio(occlusionTop: occ)
          let exits = cur.candidate.exit <= 0 ? r <= 0 : r < cur.candidate.exit
          let shifts =
            !exits
            && best.map { $0.candidate.key != curKey && more($0.candidate, cur.candidate) }
              == true
          if !exits && !shifts { continue }
          active.removeValue(forKey: group)
          if !disabled.contains(group) { cur.member.onInactive(r) }
        } else {
          active.removeValue(forKey: group)
        }
      }
      if let best {
        active[group] = best.candidate.key
        if !disabled.contains(group) {
          best.member.onActive(best.candidate.effectiveRatio(occlusionTop: occ))
        }
      }
    }
  }
}
