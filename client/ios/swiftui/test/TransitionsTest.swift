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
import XCTest

@testable import AetherUXSdk

/// `TransitionMath` against `conformance/testdata/transition_vectors.json` (STATE_SEMANTICS.md
/// §17), the vectors the core and Android replay too.
final class TransitionsTest: XCTestCase {

  private struct Vectors: Decodable {
    let curves: [Curve]
    let timing: [TimingCase]
    let batches: [Batch]
  }

  private struct Curve: Decodable {
    let curve: String
    let points: [Double]
    let samples: [[Double]]
  }

  private struct TimingFields: Decodable {
    let duration_ms: Int?
    let delay_ms: Int?
    let curve: String?
  }

  private struct TimingCase: Decodable {
    let name: String
    let track: TimingFields
    let animation: TimingFields
    let transition_duration_ms: Int
    let want: TimingFields
  }

  private struct Batch: Decodable {
    let name: String
    let started: [[Int]]
    let end_ms: Int
  }

  private func loadVectors() throws -> Data {
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("transition_vectors.json") {
          return try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
        }
      }
    }
    let bundle = Bundle(for: type(of: self))
    if let url = bundle.url(forResource: "transition_vectors", withExtension: "json") {
      return try Data(contentsOf: url)
    }
    throw XCTSkip("transition_vectors.json not present in runfiles")
  }

  func testCurveVectors() throws {
    let v = try JSONDecoder().decode(Vectors.self, from: loadVectors())
    XCTAssertGreaterThanOrEqual(v.curves.count, 15)
    for c in v.curves {
      let p = TransitionMath.parseCurve(c.curve)
      for k in 0..<4 {
        XCTAssertEqual(p[k], c.points[k], accuracy: 1e-6, "\(c.curve) point \(k)")
      }
      for s in c.samples {
        XCTAssertEqual(
          TransitionMath.sample(p, s[0]), s[1], accuracy: 1e-4, "\(c.curve) at \(s[0])")
      }
    }
  }

  func testTimingAndBatchVectors() throws {
    let v = try JSONDecoder().decode(Vectors.self, from: loadVectors())
    for c in v.timing {
      let got = TransitionMath.resolveTiming(
        trackDurationMs: c.track.duration_ms ?? 0, trackDelayMs: c.track.delay_ms ?? 0,
        trackCurve: c.track.curve ?? "",
        animationDurationMs: c.animation.duration_ms ?? 0,
        animationDelayMs: c.animation.delay_ms ?? 0,
        animationCurve: c.animation.curve ?? "",
        transitionDurationMs: c.transition_duration_ms)
      XCTAssertEqual(
        got,
        TransitionMath.Timing(
          durationMs: c.want.duration_ms ?? 0, delayMs: c.want.delay_ms ?? 0,
          curve: c.want.curve ?? ""),
        c.name)
    }
    for b in v.batches {
      XCTAssertEqual(
        TransitionMath.batchEndMs(b.started.map { ($0[0], $0[1]) }), b.end_ms, b.name)
    }
  }

  /// Transition tracks include paint and layout-bounds specs; keyframe tracks do not.
  func testPaintTracksSelectTransitionTracks() {
    let tracks = [
      TypedAnimationTrack(
        propertyCode: 1, propertyName: "", stops: [], durationMs: 300, curve: "linear",
        transitionOnChange: true, animateOnMount: true, enterFrom: 0.25,
        animateOnUnmount: true, exitTo: 0.1),
      TypedAnimationTrack(propertyCode: 4, propertyName: "", stops: [], transitionOnChange: true),
      // A keyframe track.
      TypedAnimationTrack(propertyCode: 5, propertyName: "", stops: []),
      // Layout bounds (Milestone 5 Phase 3).
      TypedAnimationTrack(
        propertyCode: 9, propertyName: "", stops: [], transitionOnChange: true,
        animateOnMount: true, enterFrom: 8),
      TypedAnimationTrack(propertyCode: 10, propertyName: "", stops: [], transitionOnChange: true),
      TypedAnimationTrack(
        propertyCode: 11, propertyName: "", stops: [], transitionOnChange: true,
        animateOnUnmount: true, exitTo: 0),
      TypedAnimationTrack(propertyCode: 12, propertyName: "", stops: [], transitionOnChange: true),
    ]
    let specs = TransitionTrackSpec.paintTracks(
      tracks, animationDurationMs: 0, animationDelayMs: 0, animationCurve: "",
      transitionDurationMs: 500)
    XCTAssertEqual(specs.count, 6)
    XCTAssertEqual(specs[0].property, .opacity)
    XCTAssertEqual(specs[0].timing.durationMs, 300)
    XCTAssertTrue(specs[0].mount)
    XCTAssertEqual(specs[0].enterFrom, 0.25, accuracy: 1e-6)
    XCTAssertTrue(specs[0].unmount)
    XCTAssertEqual(specs[0].exitTo, 0.1, accuracy: 1e-6)
    XCTAssertEqual(specs[1].property, .translationY)
    // Falls back to the node's `transition_duration_ms`.
    XCTAssertEqual(specs[1].timing.durationMs, 500)
    XCTAssertEqual(specs[1].timing.curve, "ease-in-out")
    XCTAssertFalse(specs[1].unmount)
    XCTAssertEqual(specs[2].property, .boundsX)
    XCTAssertTrue(specs[2].mount)
    XCTAssertEqual(specs[2].enterFrom, 8, accuracy: 1e-6)
    XCTAssertEqual(specs[3].property, .boundsY)
    XCTAssertEqual(specs[4].property, .boundsWidth)
    XCTAssertTrue(specs[4].unmount)
    XCTAssertEqual(specs[4].exitTo, 0, accuracy: 1e-6)
    XCTAssertEqual(specs[5].property, .boundsHeight)
    // `bounds_origin` defaults to the parent's content box.
    XCTAssertEqual(specs[2].boundsOrigin, .parent)
  }

  /// `AnimationTrack.bounds_origin` (§17.7) decodes into the spec: 1 = bounds root, else parent.
  func testPaintTracksDecodeBoundsOrigin() {
    let tracks = [
      TypedAnimationTrack(
        propertyCode: 9, propertyName: "", stops: [], transitionOnChange: true, boundsOrigin: 1),
      TypedAnimationTrack(
        propertyCode: 10, propertyName: "", stops: [], transitionOnChange: true, boundsOrigin: 0),
      TypedAnimationTrack(propertyCode: 10, propertyName: "", stops: [], transitionOnChange: true),
    ]
    XCTAssertEqual(tracks[0].boundsOrigin, 1)
    XCTAssertEqual(tracks[2].boundsOrigin, 0)
    let specs = TransitionTrackSpec.paintTracks(
      tracks, animationDurationMs: 0, animationDelayMs: 0, animationCurve: "",
      transitionDurationMs: 0)
    XCTAssertEqual(specs.map { $0.boundsOrigin }, [.root, .parent, .parent])
  }

  /// Positions (§17.7): `PARENT` reads the parent space; `ROOT` reads the bounds root minus the
  /// ancestors' FLIP offsets; both add an inset drawn by an `.offset` the measurement misses.
  func testBoundsPosition() {
    XCTAssertEqual(
      BoundsMath.position(
        rootRaw: 300, parentRaw: 20, origin: .parent, inset: 4, ancestorsOffset: 50), 24)
    XCTAssertEqual(
      BoundsMath.position(
        rootRaw: 300, parentRaw: 20, origin: .root, inset: 4, ancestorsOffset: 50), 254)
    XCTAssertEqual(
      BoundsMath.position(
        rootRaw: 300, parentRaw: 20, origin: .root, inset: 0, ancestorsOffset: 0), 300)
  }

  /// Working-space targets add the ancestors' carry for `ROOT` only, and the FLIP offset is
  /// `presented - target`.
  func testBoundsTargetAndFlipOffset() {
    XCTAssertEqual(BoundsMath.carry(origin: .parent, ancestorsCarry: -40), 0)
    XCTAssertEqual(BoundsMath.carry(origin: .root, ancestorsCarry: -40), -40)
    XCTAssertEqual(
      BoundsMath.target(position: 100, origin: .root, ancestorsCarry: -40), 60)
    XCTAssertEqual(
      BoundsMath.target(position: 100, origin: .parent, ancestorsCarry: -40), 100)
    XCTAssertEqual(BoundsMath.flipOffset(presented: 60, target: 100), -40)
    XCTAssertTrue(BoundsMath.moved(nil, 0))
    XCTAssertFalse(BoundsMath.moved(10, 10.4))
    XCTAssertTrue(BoundsMath.moved(10, 10.5))
  }

  /// An ancestor's move carries a `ROOT` descendant (§17.7): the ancestor's started FLIP offset
  /// cancels the descendant's measured move, so the descendant starts no transition of its own,
  /// while a move of its own still does; a mount's `enter_from` stays a root position.
  func testBoundsAncestorCarry() {
    let ancestor = BoundsAncestor()
    let node = BoundsAncestor()
    node.parent = ancestor
    XCTAssertEqual(node.depth, 1)
    XCTAssertEqual(ancestor.depth, 0)

    // The node rests at root x = 150 inside the ancestor.
    let before = BoundsMath.target(
      position: BoundsMath.position(
        rootRaw: 150, parentRaw: 10, origin: .root, inset: 0,
        ancestorsOffset: node.ancestorsOffset.width),
      origin: .root, ancestorsCarry: node.ancestorsCarry.width)
    XCTAssertEqual(before, 150)

    // The ancestor moves from 100 to 200: it starts its change at its presented 100, carrying
    // descendants by -100; its model FLIP offset is 0 (presented is at its new target).
    ancestor.carry.width += 100 - 200
    ancestor.offset = .zero
    let carried = BoundsMath.target(
      position: BoundsMath.position(
        rootRaw: 250, parentRaw: 10, origin: .root, inset: 0,
        ancestorsOffset: node.ancestorsOffset.width),
      origin: .root, ancestorsCarry: node.ancestorsCarry.width)
    XCTAssertFalse(BoundsMath.moved(before, carried))

    // The node then moves 30 within the ancestor: its own transition starts.
    let own = BoundsMath.target(
      position: BoundsMath.position(
        rootRaw: 280, parentRaw: 40, origin: .root, inset: 0,
        ancestorsOffset: node.ancestorsOffset.width),
      origin: .root, ancestorsCarry: node.ancestorsCarry.width)
    XCTAssertEqual(own, 180)
    XCTAssertTrue(BoundsMath.moved(carried, own))

    // A mount at root x = 0 starts at `enter_from` plus the carry, so its FLIP offset is
    // `enter_from - position` (it is drawn at root x = 0).
    let enter = 0 + BoundsMath.carry(origin: .root, ancestorsCarry: node.ancestorsCarry.width)
    XCTAssertEqual(BoundsMath.flipOffset(presented: enter, target: own), -280)

    // An exiting ancestor's lasting FLIP offset is excluded from the node's root position.
    ancestor.offset = CGSize(width: 0, height: -60)
    XCTAssertEqual(
      BoundsMath.position(
        rootRaw: 40, parentRaw: 0, origin: .root, inset: 0,
        ancestorsOffset: node.ancestorsOffset.height), 100)
  }

  /// A size-relative slide (§17.3) splits a translation track into its dp change track and a
  /// fraction channel that runs the mount / unmount; a slide-only track keeps no dp spec.
  func testPaintTracksSplitFractionSlides() {
    let tracks = [
      TypedAnimationTrack(
        propertyCode: 4, propertyName: "", stops: [], durationMs: 200, transitionOnChange: true,
        animateOnMount: true, enterFrom: 1, animateOnUnmount: true, exitTo: -0.5,
        enterFromFraction: true, exitToFraction: true),
      TypedAnimationTrack(
        propertyCode: 3, propertyName: "", stops: [], durationMs: 200, animateOnMount: true,
        enterFrom: 1, enterFromFraction: true),
    ]
    let specs = TransitionTrackSpec.paintTracks(
      tracks, animationDurationMs: 0, animationDelayMs: 0, animationCurve: "",
      transitionDurationMs: 0)
    XCTAssertEqual(specs.map { $0.property }, [.translationY, .translationYFraction, .translationXFraction])
    XCTAssertTrue(specs[0].change)
    XCTAssertFalse(specs[0].mount || specs[0].unmount)
    XCTAssertTrue(specs[1].mount && specs[1].unmount && !specs[1].change)
    XCTAssertEqual(specs[1].enterFrom, 1, accuracy: 1e-6)
    XCTAssertEqual(specs[1].exitTo, -0.5, accuracy: 1e-6)
    XCTAssertTrue(specs[2].mount)
  }

  /// Background (2) and text (13) color change tracks join the completion batch (§17.5) as
  /// change-only pseudo tracks keyed by the resting colors.
  func testColorTracksAreChangeOnlyBatchEntries() {
    let tracks = [
      TypedAnimationTrack(
        propertyCode: 13, propertyName: "", stops: [], durationMs: 150, transitionOnChange: true),
      TypedAnimationTrack(
        propertyCode: 2, propertyName: "", stops: [], durationMs: 300, transitionOnChange: true),
      TypedAnimationTrack(
        propertyCode: 13, propertyName: "", stops: [], durationMs: 150, animateOnMount: true),
      TypedAnimationTrack(propertyCode: 1, propertyName: "", stops: [], transitionOnChange: true),
    ]
    let specs = TransitionTrackSpec.colorTracks(
      tracks, animationDurationMs: 0, animationDelayMs: 0, animationCurve: "",
      transitionDurationMs: 0)
    XCTAssertEqual(specs.map { $0.property }, [.textColor, .bgColor])
    XCTAssertEqual(specs[0].timing.durationMs, 150)
    XCTAssertTrue(specs.allSatisfy { $0.change && !$0.mount && !$0.unmount })
    XCTAssertEqual(TransitionValues.colorKey(nil), 0)
    XCTAssertNotEqual(TransitionValues.colorKey(.red), 0)
    XCTAssertNotEqual(TransitionValues.colorKey(.red), TransitionValues.colorKey(.blue))
    XCTAssertEqual(TransitionValues.colorKey(.red), TransitionValues.colorKey(.red))
  }
}
