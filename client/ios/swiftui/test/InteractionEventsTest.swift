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
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// Milestone 3 interaction semantics: `$event` (§10), visibility (§11) and once (§12).
@MainActor
final class InteractionEventsTests: XCTestCase {

  func testEventScopeRoundTripsThroughARowScope() {
    let event = InteractionEvent([("value", .number(0.75)), ("checked", .bool(true))])
    let merged = event.merged(into: Data())
    XCTAssertEqual(InteractionEvent.extractFields(fromScope: merged), event.encodeFields())
    XCTAssertNil(InteractionEvent.extractFields(fromScope: Data()))
  }

  /// `core/src/visibility.rs::CROSSING_VECTORS`.
  func testVisibilityCrossingMatchesTheSharedVectors() {
    let vectors: [(Float, Float?, [Float], [Int])] = [
      (0, nil, [0, 0.01, 0.5, 0, 0.2], [0, 1, 0, -1, 1]),
      (0.5, nil, [0.4, 0.5, 0.5, 0.49, 0.6], [0, 1, 0, -1, 1]),
      (0.5, 0.3, [0.6, 0.4, 0.31, 0.29, 0.45, 0.5], [1, 0, 0, -1, 0, 1]),
      (0.2, 0.9, [0.3, 0.25, 0.19], [1, 0, -1]),
      (1, nil, [0.99, 1, 0.999], [0, 1, -1]),
      (0.5, nil, [2, Float.nan], [1, -1]),
    ]
    for (i, v) in vectors.enumerated() {
      let exit = Visibility.exitRatio(enter: v.0, exit: v.1)
      var entered = false
      for (step, ratio) in v.2.enumerated() {
        let got = Visibility.crossing(
          entered: entered, ratio: ratio, enter: v.0, exit: exit)
        XCTAssertEqual(got, v.3[step], "vector \(i) step \(step)")
        if got == 1 { entered = true } else if got == -1 { entered = false }
      }
    }
  }

  func testVisibilityTrackerFiresOnCrossings() {
    func action(_ trigger: String, _ ratio: Float, exit: Float? = nil) -> ClientAction {
      var a = ClientAction()
      a.trigger = trigger
      a.intersectionRatio = ratio
      a.intersectionExitRatio = exit
      return a
    }
    var fired: [String] = []
    let tracker = VisibilityTracker(
      actions: [
        action("onVisible", 0.5, exit: 0.3), action("onHidden", 0.5, exit: 0.3),
        action("onVisibilityChange", 0), action("onTap", 0),
      ]
    ) { a, e in
      let dir = e.fields.first { $0.0 == "direction" }?.1
      fired.append("\(a.trigger):\(dir == .string("increase") ? "increase" : "decrease")")
    }
    for r: Float in [0, 0.2, 0.6, 0.4, 0.2, 0] { tracker.update(ratio: r) }
    XCTAssertEqual(
      fired,
      [
        "onVisibilityChange:increase", "onVisible:increase", "onHidden:decrease",
        "onVisibilityChange:decrease",
      ])
  }

  func testVisibleRatioClipsToTheViewport() {
    let viewport = CGRect(x: 0, y: 0, width: 100, height: 100)
    XCTAssertEqual(
      Visibility.visibleRatio(
        frame: CGRect(x: 50, y: 0, width: 100, height: 100),
        viewport: viewport), 0.5)
    XCTAssertEqual(
      Visibility.visibleRatio(
        frame: CGRect(x: 200, y: 0, width: 10, height: 10),
        viewport: viewport), 0)
    XCTAssertEqual(
      Visibility.visibleRatio(
        frame: CGRect(x: 10, y: 10, width: 0, height: 0),
        viewport: viewport), 1)
  }

  func testOnceRegistryMarksEachKeyOnce() {
    let registry = OnceRegistry()
    XCTAssertFalse(registry.hasFired("node:a"))
    XCTAssertTrue(registry.markFired("node:a"))
    XCTAssertFalse(registry.markFired("node:a"))
    XCTAssertTrue(registry.hasFired("node:a"))
    XCTAssertTrue(registry.markFired("key:video-7"))
    registry.clear()
    XCTAssertFalse(registry.hasFired("node:a"))
  }

  /// `core/src/visibility.rs::group_election_vectors` (§15).
  func testVisibilityGroupsElectTopmostWithHysteresis() {
    let groups = VisibilityGroups.shared
    groups.reset()
    defer { groups.reset() }
    var events: [String] = []
    func member(_ id: String) -> VisibilityGroups.Member {
      VisibilityGroups.Member(
        onActive: { _ in events.append("+\(id)") }, onInactive: { _ in events.append("-\(id)") })
    }
    func report(_ id: String, top: CGFloat, ratio: CGFloat) {
      groups.report(
        GroupCandidate(
          key: id, group: "autoplay",
          visible: CGRect(x: 0, y: top, width: 100, height: 100 * ratio), area: 10_000,
          enter: 0.5, exit: 0.3),
        member: member(id))
    }
    report("1", top: 300, ratio: 1)
    report("2", top: 100, ratio: 0.4)
    groups.electAll()
    XCTAssertEqual(events, ["+1"])
    report("2", top: 100, ratio: 0.6)
    groups.electAll()
    XCTAssertEqual(events, ["+1", "-1", "+2"])
    report("2", top: 0, ratio: 0.35)
    groups.electAll()
    XCTAssertEqual(groups.activeNode("autoplay"), "2")
    groups.setOcclusion(edge: VisibilityGroups.edgeTop, points: 20, id: "bar")
    groups.electAll()
    XCTAssertEqual(groups.activeNode("autoplay"), "1")
    groups.remove("1")
    groups.electAll()
    XCTAssertEqual(events.last, "-1")
  }

  /// A canvas teardown removes its members silently, even the active one (§15).
  func testVisibilityGroupsCanvasTeardownIsSilent() {
    let groups = VisibilityGroups.shared
    groups.reset()
    defer { groups.reset() }
    final class Log { var events: [String] = [] }
    let log = Log()
    let store = StateStore()
    let key = "\(ObjectIdentifier(store)):video"
    groups.report(
      GroupCandidate(
        key: key, group: "autoplay", visible: CGRect(x: 0, y: 0, width: 100, height: 100),
        area: 10_000, enter: 0.5, exit: 0.3),
      member: VisibilityGroups.Member(
        onActive: { _ in log.events.append("+") }, onInactive: { _ in log.events.append("-") }))
    groups.electAll()
    XCTAssertEqual(log.events, ["+"])
    groups.remove(key)  // the member's own unmount, in the same turn as the teardown
    groups.removeCanvas(store)
    groups.electAll()
    XCTAssertEqual(log.events, ["+"])
    XCTAssertNil(groups.activeNode("autoplay"))
  }

  /// `core/src/scroll_primitives.rs`'s vectors (§13).
  func testScrollPrimitivesMatchTheSharedVectors() {
    typealias P = ScrollPrimitives
    let three: [Double] = [0, 100, 110, 210, 220, 320]
    let active: [([Double], Double, Double, Int32, Int)] = [
      (three, 0, 150, P.snapNone, 0),
      (three, 99, 249, P.snapNone, 0),
      (three, 100, 250, P.snapNone, 1),
      (three, 105, 255, P.snapStart, 1),
      (three, 60, 210, P.snapCenter, 1),
      (three, 30, 180, P.snapCenter, 0),
      (three, 31, 181, P.snapCenter, 1),
      ([0, 100], 200, 300, P.snapNone, -1),
      ([0, 100], 200, 300, P.snapCenter, -1),
      ([], 0, 100, P.snapNone, -1),
    ]
    for (i, v) in active.enumerated() {
      XCTAssertEqual(
        P.activeItem(spans: v.0, viewportStart: v.1, viewportEnd: v.2, snapMode: v.3), v.4,
        "active \(i)")
    }
    let align: [(Double, Double, Double, Double, Double, String, Double)] = [
      (300, 400, 0, 200, 1000, "start", 300),
      (300, 400, 0, 200, 1000, "center", 250),
      (300, 400, 0, 200, 1000, "end", 200),
      (900, 1000, 0, 200, 1000, "start", 800),
      (0, 100, 500, 200, 1000, "center", 0),
      (300, 400, 250, 200, 1000, "nearest", 250),
      (300, 400, 350, 200, 1000, "nearest", 300),
      (300, 400, 0, 200, 1000, "nearest", 200),
      (50, 100, 0, 200, 150, "end", 0),
    ]
    for (i, v) in align.enumerated() {
      XCTAssertEqual(
        P.alignOffset(
          itemStart: v.0, itemEnd: v.1, offset: v.2, viewport: v.3, content: v.4, align: v.5),
        v.6, "align \(i)")
    }
    // `SCROLL_LINK_VECTORS` (§13).
    let link: [(Double, Double, Double, Double, Double)] = [
      (0, 600, 1800, 0, 0), (300, 600, 1800, 300, 0.25), (1200, 600, 1800, 1200, 1),
      (-40, 600, 1800, 0, 0), (1260, 600, 1800, 1200, 1), (12, 600, 400, 0, 0),
      (123.456, 600, 1600, 123.5, 0.1235), (1, 100, 103, 1, 0.3333),
    ]
    for (off, vp, content, wantOff, wantP) in link {
      let (o, p) = P.scrollLink(offset: off, viewport: vp, content: content)
      XCTAssertEqual(o, wantOff, accuracy: 1e-9, "\(off)")
      XCTAssertEqual(p, wantP, accuracy: 1e-9, "\(off)")
    }
    // `SCROLL_LINK_RTL_VECTORS` (§13): (position, viewport, content, origin) -> (offset, progress).
    let rtl: [(Double, Double, Double, Int, Double, Double)] = [
      (0, 300, 1000, 0, 0, 0), (350, 300, 1000, 0, 350, 0.5), (700, 300, 1000, 0, 700, 1),
      (-40, 300, 1000, 0, 0, 0), (760, 300, 1000, 0, 700, 1),
      (0, 300, 1000, 1, 0, 0), (-350, 300, 1000, 1, 350, 0.5), (-700, 300, 1000, 1, 700, 1),
      (25, 300, 1000, 1, 0, 0), (-780, 300, 1000, 1, 700, 1),
      (700, 300, 1000, 2, 0, 0), (350, 300, 1000, 2, 350, 0.5), (175, 300, 1000, 2, 525, 0.75),
      (0, 300, 1000, 2, 700, 1), (740, 300, 1000, 2, 0, 0), (-30, 300, 1000, 2, 700, 1),
      (0, 300, 200, 2, 0, 0), (-10, 300, 200, 1, 0, 0),
    ]
    for (pos, vp, content, origin, wantOff, wantP) in rtl {
      let logical = P.logicalScrollPosition(
        position: pos, viewport: vp, content: content, rtl: true, origin: origin)
      let (o, p) = P.scrollLink(offset: logical, viewport: vp, content: content)
      XCTAssertEqual(o, wantOff, accuracy: 1e-9, "rtl \(pos) origin \(origin)")
      XCTAssertEqual(p, wantP, accuracy: 1e-9, "rtl \(pos) origin \(origin)")
      XCTAssertEqual(
        P.logicalScrollPosition(
          position: pos, viewport: vp, content: content, rtl: false, origin: origin), pos)
    }
    // `SCROLL_TRANSITION_PHASE_VECTORS` / `SCROLL_TRANSITION_VALUE_VECTORS` (§13).
    let phases: [(Double, Double, Double, Double, Double)] = [
      (100, 200, 0, 600, 0), (-50, 50, 0, 600, -0.5), (550, 650, 0, 600, 0.5),
      (-25, 75, 0, 600, -0.25), (-100, 0, 0, 600, -1), (600, 700, 0, 600, 1),
      (-900, -800, 0, 600, -1), (-200, 1000, 0, 600, 0), (-300, 500, 0, 600, -0.1667),
      (200, 1000, 0, 600, 0.3333), (950, 1050, 1000, 1600, -0.5), (300, 300, 0, 600, 0),
      (-10, -10, 0, 600, -1), (0, 100, 0, 0, 0),
    ]
    for (s, e, vs, ve, want) in phases {
      XCTAssertEqual(
        P.scrollTransitionPhase(itemStart: s, itemEnd: e, viewportStart: vs, viewportEnd: ve),
        want, accuracy: 1e-9, "phase \(s)..\(e) in \(vs)..\(ve)")
    }
    let values: [(Double, Double, Double?, Double?, Double)] = [
      (0, 1, 0.3, 0.3, 1), (-0.5, 1, 0.3, 0.3, 0.65), (0.25, 0, -20, 20, 5),
      (-0.25, 0, -20, 20, -5), (1, 1, nil, 0.5, 0.5), (-1, 1, nil, 0.5, 1), (-2, 0, 30, 30, 30),
    ]
    for (phase, identity, leading, trailing, want) in values {
      XCTAssertEqual(
        P.scrollTransitionValue(
          phase: phase, identity: identity, leading: leading, trailing: trailing),
        want, accuracy: 1e-9, "value at \(phase)")
    }
    // A spec applies each edge's values with the identities filled in.
    let spec = ScrollTransitionSpec(
      leading: ScrollTransitionEdge(opacity: 0.3, offsetY: -20),
      trailing: ScrollTransitionEdge(opacity: 0.3, offsetY: 20))
    XCTAssertEqual(spec.opacity(-0.5), 0.65, accuracy: 1e-9)
    XCTAssertEqual(spec.offsetY(0.25), 5, accuracy: 1e-9)
    XCTAssertEqual(spec.scale(1), 1, accuracy: 1e-9)
    XCTAssertEqual(ScrollTransitionSpec.identity.opacity(-1), 1, accuracy: 1e-9)
    XCTAssertEqual(P.nextAutoAdvance(0, count: 3, loop: false), 1)
    XCTAssertEqual(P.nextAutoAdvance(2, count: 3, loop: false), -1)
    XCTAssertEqual(P.nextAutoAdvance(2, count: 3, loop: true), 0)
    XCTAssertEqual(P.nextAutoAdvance(0, count: 1, loop: true), -1)
    XCTAssertEqual(P.nextAutoAdvance(0, count: 0, loop: true), -1)
    XCTAssertEqual(P.resolveAlign("", snapMode: P.snapCenter), "center")
    XCTAssertEqual(P.resolveAlign("", snapMode: P.snapNone), "start")
    XCTAssertEqual(P.clampIndex(9, count: 4), 3)
    XCTAssertEqual(P.clampIndex(-2, count: 4), 0)
    XCTAssertEqual(P.clampIndex(0, count: 0), -1)
  }

  /// An index scroll clamps, takes the snap alignment by default, and auto-advances (§13).
  func testIndexScrollDrivesTheRegisteredController() async throws {
    let store = StateStore()
    final class Calls { var list: [String] = [] }
    let calls = Calls()
    let c = ScrollItemController(
      snapMode: ScrollPrimitives.snapCenter, count: { 3 },
      scrollTo: { i, align, _ in calls.list.append("\(i):\(align)") })
    let registry = ScrollItemControllers.shared
    registry.register(c, stateStore: store, nodeId: "shelf")
    defer { registry.unregister(c, stateStore: store, nodeId: "shelf") }
    registry.scrollToItem(
      stateStore: store, target: "shelf", index: 9, align: "", animated: false, intervalMs: 0,
      loop: false, cancelOnInteraction: true)
    XCTAssertEqual(calls.list, ["2:center"])
    calls.list.removeAll()
    registry.scrollToItem(
      stateStore: store, target: "shelf", index: 0, align: "start", animated: false,
      intervalMs: 5, loop: false, cancelOnInteraction: true)
    await c.autoAdvance?.value
    XCTAssertEqual(calls.list, ["0:start", "1:start", "2:start"])
  }
}
