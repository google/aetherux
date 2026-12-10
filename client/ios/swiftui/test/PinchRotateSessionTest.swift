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

@testable import AetherUXSdk

#if os(iOS)
  import UIKit
#endif

/// `PinchRotateSession` (STATE_SEMANTICS.md §31.4): the writes a pinch / rotate makes, the spring
/// back, and the end events, which fire once each, `onPinchEnd` then `onRotateEnd`, only when the
/// last recognizer tracking fingers ends. On iOS also the UIKit overlay the iOS 16-17 path uses.
final class PinchRotateSessionTest: XCTestCase {

  /// A state store and an action log behind a session's host.
  private final class Recorder: @unchecked Sendable {
    var values: [String: Double] = [:]
    var events: [(String, InteractionEvent)] = []

    func host(_ spec: GesturePhysicsSpec, reduceMotion: Bool = true) -> PinchRotateSession.Host {
      PinchRotateSession.Host(
        spec: spec, hasTransformEnd: true, reduceMotion: reduceMotion,
        read: { [unowned self] key, fallback in key.flatMap { self.values[$0] } ?? fallback },
        write: { [unowned self] key, value, _ in self.values[key] = value },
        dispatch: { [unowned self] trigger, event in self.events.append((trigger, event)) })
    }

    func number(_ event: InteractionEvent, _ name: String) -> Double? {
      for (key, value) in event.fields where key == name {
        if case .number(let n) = value { return n }
      }
      return nil
    }
  }

  private let photo = GesturePhysicsSpec(
    scaleKey: "zoom", rotationKey: "angle", minScale: 1, maxScale: 4, minRotation: -45,
    maxRotation: 45, transformBehavior: 3)

  func testEndEventsFireOnceWhenTheLastRecognizerEnds() {
    let r = Recorder()
    r.values = ["zoom": 2, "angle": 10]
    let session = PinchRotateSession(host: r.host(photo))
    session.began(.pinch)
    session.changed(.pinch, value: 1.5, focal: CGPoint(x: 40, y: 60))
    session.changed(.rotate, value: 20, focal: CGPoint(x: 42.4, y: 61.6))
    session.changed(.pinch, value: 1.75, focal: CGPoint(x: 44, y: 62))
    XCTAssertEqual(r.values["zoom"] ?? 0, 3.5, accuracy: 1e-9, "scale multiplies the start value")
    XCTAssertEqual(r.values["angle"] ?? 0, 30, accuracy: 1e-9, "rotation adds degrees")

    session.ended(.pinch)
    XCTAssertTrue(session.isActive, "a finger is still tracked by the rotation recognizer")
    XCTAssertTrue(r.events.isEmpty, "no end event before the last finger lifts")

    session.ended(.rotate)
    XCTAssertFalse(session.isActive)
    XCTAssertEqual(r.events.map { $0.0 }, ["onPinchEnd", "onRotateEnd"])
    for (trigger, event) in r.events {
      XCTAssertEqual(r.number(event, "scale") ?? 0, 3.5, accuracy: 1e-9, trigger)
      XCTAssertEqual(r.number(event, "rotation") ?? 0, 30, accuracy: 1e-9, trigger)
      XCTAssertEqual(r.number(event, "focalX"), 44, "the live centroid, rounded")
      XCTAssertEqual(r.number(event, "focalY"), 62)
    }

    session.ended(.rotate)
    XCTAssertEqual(r.events.count, 2, "a repeated end does not fire again")
  }

  func testAPinchWithoutRotationFinishesOnItsOwnEnd() {
    let r = Recorder()
    let session = PinchRotateSession(host: r.host(photo))
    session.ended(.rotate)
    XCTAssertTrue(r.events.isEmpty, "a recognizer that never began does not end anything")
    session.changed(.pinch, value: 2, focal: CGPoint(x: 5, y: 7))
    session.ended(.pinch)
    XCTAssertEqual(r.events.map { $0.0 }, ["onPinchEnd", "onRotateEnd"])
    XCTAssertEqual(r.number(r.events[1].1, "scale") ?? 0, 2, accuracy: 1e-9)
    XCTAssertEqual(r.number(r.events[1].1, "rotation"), 0)
  }

  func testValuesPastTheLimitsRubberBandThenSettleInside() {
    let r = Recorder()
    r.values = ["zoom": 3, "angle": 40]
    let session = PinchRotateSession(host: r.host(photo))
    session.changed(.pinch, value: 2, focal: nil)
    session.changed(.rotate, value: 30, focal: nil)
    let scale = GesturePhysics.boundedScale(
      start: 3, gestureScale: 2, min: 1, max: 4, behavior: 3)
    let rotation = GesturePhysics.boundedRotation(
      start: 40, gestureDegrees: 30, min: -45, max: 45, behavior: 3)
    XCTAssertGreaterThan(scale, 4)
    XCTAssertLessThan(scale, 6)
    XCTAssertEqual(r.values["zoom"] ?? 0, scale, accuracy: 1e-9)
    XCTAssertEqual(r.values["angle"] ?? 0, rotation, accuracy: 1e-9)

    session.ended(.pinch)
    session.ended(.rotate)
    XCTAssertEqual(r.values["zoom"], 4, "reduce motion jumps to the limit")
    XCTAssertEqual(r.values["angle"], 45)
    XCTAssertEqual(r.number(r.events[0].1, "scale"), 4, "the event carries the settled values")
    XCTAssertEqual(r.number(r.events[0].1, "rotation"), 45)
  }

  func testClampNeverPassesTheLimits() {
    let r = Recorder()
    r.values = ["zoom": 3]
    var spec = photo
    spec.transformBehavior = 2
    let session = PinchRotateSession(host: r.host(spec))
    session.changed(.pinch, value: 2, focal: nil)
    XCTAssertEqual(r.values["zoom"], 4)
    session.ended(.pinch)
    XCTAssertNil(session.settleTask)
  }

  func testSpringBackRunsOnTheReleaseSpring() async {
    let r = Recorder()
    r.values = ["zoom": 1]
    let session = PinchRotateSession(host: r.host(photo, reduceMotion: false))
    session.changed(.pinch, value: 0.5, focal: nil)
    let under = r.values["zoom"] ?? 1
    XCTAssertLessThan(under, 1)
    session.ended(.pinch)
    XCTAssertEqual(r.values["zoom"], under, "the spring starts from the released value")
    await session.settleTask?.value
    XCTAssertEqual(r.values["zoom"], 1, "and settles exactly on the limit")
  }

  func testANewInteractionStopsTheSpringBack() async {
    let r = Recorder()
    r.values = ["zoom": 1]
    let session = PinchRotateSession(host: r.host(photo, reduceMotion: false))
    session.changed(.pinch, value: 0.5, focal: nil)
    session.ended(.pinch)
    let task = session.settleTask
    XCTAssertNotNil(task)
    session.began(.pinch)
    XCTAssertNil(session.settleTask)
    await task?.value
    XCTAssertTrue(task?.isCancelled ?? false)
  }

  #if os(iOS)
    @MainActor
    func testRecognizerStatesDriveTheSession() {
      let r = Recorder()
      r.values = ["zoom": 1, "angle": 0]
      let session = PinchRotateSession(host: r.host(photo))
      session.handle(.pinch, state: .began, value: 1.2, focal: CGPoint(x: 1, y: 2))
      session.handle(.rotate, state: .changed, value: 15, focal: CGPoint(x: 3, y: 4))
      XCTAssertEqual(r.values["zoom"] ?? 0, 1.2, accuracy: 1e-9)
      XCTAssertEqual(r.values["angle"] ?? 0, 15, accuracy: 1e-9)
      session.handle(.pinch, state: .ended, value: 1.2, focal: CGPoint(x: 99, y: 99))
      XCTAssertTrue(r.events.isEmpty)
      session.handle(.rotate, state: .cancelled, value: 15, focal: CGPoint(x: 99, y: 99))
      XCTAssertEqual(r.events.map { $0.0 }, ["onPinchEnd", "onRotateEnd"])
      XCTAssertEqual(r.number(r.events[0].1, "focalX"), 3, "an end does not move the focal point")
    }

    @MainActor
    func testOverlayNeverTakesATouchAndRecognizesFromTheWindow() {
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
      let overlay = PinchRotateOverlayView(session: PinchRotateSession())
      overlay.frame = CGRect(x: 20, y: 40, width: 200, height: 100)
      XCTAssertNil(overlay.hitTest(CGPoint(x: 10, y: 10), with: nil), "children keep their touches")

      window.addSubview(overlay)
      XCTAssertTrue(overlay.pinch.view === window)
      XCTAssertTrue(overlay.rotation.view === window)
      for recognizer in [overlay.pinch, overlay.rotation] as [UIGestureRecognizer] {
        XCTAssertFalse(recognizer.cancelsTouchesInView, "taps and scrolling still see the touches")
        XCTAssertFalse(recognizer.delaysTouchesBegan)
        XCTAssertTrue(recognizer.delegate === overlay.gate)
        XCTAssertTrue(
          overlay.gate.gestureRecognizer(
            recognizer, shouldRecognizeSimultaneouslyWith: UIPanGestureRecognizer()),
          "simultaneous with the drag and every other recognizer")
      }

      overlay.removeFromSuperview()
      XCTAssertNil(overlay.pinch.view, "leaving the window removes the recognizers")
      XCTAssertNil(overlay.rotation.view)
    }
  #endif
}
