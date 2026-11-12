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
import UIKit
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Cross-platform accessibility-tree conformance, iOS side
/// (`conformance/testdata/a11y_conformance_corpus.json`; the Android side is
/// `A11yConformanceTest.kt`).
///
/// Each corpus case is mounted and the accessibility tree VoiceOver would see (the UIKit
/// accessibility container hierarchy of the hosting view: SwiftUI's accessibility nodes and the
/// flat canvas's `UIAccessibilityElement`s alike) is reduced to normalized records
/// `{nodeId, role, label, value, heading, states, customActions}` for every element with an
/// `accessibilityIdentifier` (the node's `data-testid`): traits give the role (`.button`, `.link`,
/// `.image`, `.adjustable` -> slider, `.header` -> heading) and states (`.notEnabled` -> disabled,
/// `.selected`), `accessibilityLabel` / `accessibilityValue` the label and value (an
/// `Expanded`/`Collapsed` value the expanded/collapsed state), and `accessibilityCustomActions`
/// the custom actions.
///
/// Every case runs in flat-canvas mode (`flatCanvasLists` + `fastText`), whose flat canvas
/// exposes UIKit accessibility elements, and must match the corpus's `expected` records exactly;
/// its `absent` nodes must not be in the tree. The standard SwiftUI tree runs the same check, but
/// SwiftUI vends no accessibility elements to an in-process client, so that test skips (with the
/// reason) while it finds none. Known gaps are listed per platform, mode, case and node in
/// `conformance/testdata/a11y_conformance_allowlist.json` with a reason; an entry that starts
/// matching fails, so the list only shrinks. Every record is printed as an `A11Y_ACTUAL` line.
@MainActor
final class A11yConformanceTest: XCTestCase {

  private struct Corpus: Decodable {
    struct Case: Decodable {
      let id: String
      let screen_pb_base64: String
      let expected: [Record]
      let absent: [String]
    }
    let cases: [Case]
  }

  struct Record: Codable, Equatable {
    var nodeId: String
    var role: String
    var label: String
    var value: String
    var heading: Bool
    var states: [String]
    var customActions: [String]
  }

  private static let corpusSuffix = "conformance/testdata/a11y_conformance_corpus.json"
  private static let allowlistSuffix = "conformance/testdata/a11y_conformance_allowlist.json"
  private static let minFlatRecords = 21

  func testStandardTreeMatchesA11yCorpus() throws {
    try runCorpus(flatCanvas: false)
  }

  func testFlatCanvasMatchesA11yCorpus() throws {
    try runCorpus(flatCanvas: true)
  }

  private func runCorpus(flatCanvas: Bool) throws {
    let mode = flatCanvas ? "flat_canvas" : "standard"
    guard let corpusURL = GoldenRoutes.runfileURL(suffix: Self.corpusSuffix),
      let allowURL = GoldenRoutes.runfileURL(suffix: Self.allowlistSuffix)
    else {
      XCTFail("a11y corpus or allowlist missing from runfiles")
      return
    }
    let corpus = try JSONDecoder().decode(Corpus.self, from: Data(contentsOf: corpusURL))
    let allowRoot =
      try JSONSerialization.jsonObject(with: Data(contentsOf: allowURL)) as? [String: Any] ?? [:]
    let allowlist = (allowRoot["divergences"] as? [String: String] ?? [:]).filter {
      $0.key.hasPrefix("ios/\(mode)/")
    }

    let prevFlat = PerfFlags.flatCanvasLists
    let prevFast = PerfFlags.fastText
    let prevProbe = LayoutBoundsProbe.enabled
    PerfFlags.flatCanvasLists = flatCanvas
    PerfFlags.fastText = flatCanvas
    LayoutBoundsProbe.enabled = true
    defer {
      PerfFlags.flatCanvasLists = prevFlat
      PerfFlags.fastText = prevFast
      LayoutBoundsProbe.enabled = prevProbe
    }

    let host = GoldenRouteHost()
    var failures: [String] = []
    var diverged = Set<String>()
    var compared = 0
    var fromFlat = 0
    var found = 0
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    for c in corpus.cases {
      let pb = try XCTUnwrap(Data(base64Encoded: c.screen_pb_base64), "bad base64 in \(c.id)")
      let (actual, flat) = try extract(TestLinker.link(pb), host: host)
      fromFlat += flat
      found += actual.count
      for (_, rec) in actual.sorted(by: { $0.key < $1.key }) {
        let json = String(decoding: try encoder.encode(rec), as: UTF8.self)
        print("A11Y_ACTUAL ios \(mode) \(c.id) \(json)")
      }
      for want in c.expected {
        let key = "ios/\(mode)/\(c.id)/\(want.nodeId)"
        compared += 1
        let mismatch: String?
        if let got = actual[want.nodeId] {
          mismatch = got == want ? nil : "expected \(want), got \(got)"
        } else {
          mismatch = "missing from the accessibility tree"
        }
        if let mismatch {
          diverged.insert(key)
          if allowlist[key] == nil { failures.append("\(key): \(mismatch)") }
        }
      }
      for nodeId in c.absent where actual[nodeId] != nil {
        let key = "ios/\(mode)/\(c.id)/\(nodeId)"
        diverged.insert(key)
        if allowlist[key] == nil {
          failures.append("\(key): hidden node is in the accessibility tree")
        }
      }
    }
    if !flatCanvas && found == 0 {
      // SwiftUI vends its accessibility nodes only to an out-of-process assistive client
      // (VoiceOver, XCUITest); in a unit test the hosting view exposes no element, so the
      // standard tree cannot be read here. The flat canvas draws UIKit accessibility elements,
      // which `testFlatCanvasMatchesA11yCorpus` reads. Follow-up: an XCUITest runner for the
      // standard tree. Should SwiftUI start exposing elements here, this test runs in full.
      throw XCTSkip("SwiftUI exposes no accessibility elements to an in-process client")
    }
    for key in allowlist.keys.sorted() where !diverged.contains(key) {
      failures.append("\(key) now conforms; delete it from the allowlist")
    }
    print("A11Y ios \(mode): compared=\(compared) diverged=\(diverged.count) fromFlat=\(fromFlat)")
    XCTAssertGreaterThanOrEqual(compared, 20)
    if flatCanvas {
      XCTAssertGreaterThanOrEqual(
        fromFlat, Self.minFlatRecords,
        "too few records came from a flat canvas; flat-canvas mode would not test the flat path")
    }
    XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
  }

  /// Mounts `data` and returns the normalized records by node id and how many came from flat
  /// canvas accessibility elements.
  private func extract(_ data: Data, host: GoldenRouteHost) throws -> ([String: Record], Int) {
    let viewport = UiViewportState()
    let stateStore = StateStore()
    let tracker = NodeInvalidationTracker()
    LayoutBoundsProbe.clear()
    defer {
      host.unmount()
      LayoutBoundsProbe.clear()
      withExtendedLifetime(viewport) {}
    }
    try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    host.mount(root: upbRoot(vp: vp), viewport: viewport, stateStore: stateStore, tracker: tracker)
    GoldenRoutes.settle(0.1)
    host.layout()

    var records: [String: Record] = [:]
    var flat = 0
    var visited = Set<ObjectIdentifier>()
    func visit(_ obj: NSObject, inFlatHost: Bool, depth: Int) {
      guard depth < 64, visited.insert(ObjectIdentifier(obj)).inserted else { return }
      if let view = obj as? UIView, view.isHidden || view.alpha == 0 { return }
      if obj.accessibilityElementsHidden { return }
      let isFlatHost = inFlatHost || String(describing: type(of: obj)) == "FlatHostView"
      if obj.isAccessibilityElement, let element = obj as? NSObject {
        let id = (element as? UIAccessibilityIdentification)?.accessibilityIdentifier ?? ""
        if !id.isEmpty, records[id] == nil {
          records[id] = Self.record(id, element)
          if isFlatHost || element is FlatAccessibilityElement { flat += 1 }
        }
      }
      var children: [NSObject] = []
      if let elements = obj.accessibilityElements as? [NSObject] {
        children = elements
      } else {
        let n = obj.accessibilityElementCount()
        if n != NSNotFound, n > 0 {
          children = (0..<n).compactMap { obj.accessibilityElement(at: $0) as? NSObject }
        }
      }
      if children.isEmpty, let view = obj as? UIView {
        children = view.subviews
      }
      for child in children { visit(child, inFlatHost: isFlatHost, depth: depth + 1) }
    }
    visit(host.hostingController.view, inFlatHost: false, depth: 0)
    return (records, flat)
  }

  private static func record(_ id: String, _ e: NSObject) -> Record {
    let flatElem = e as? FlatAccessibilityElement
    let traits = e.accessibilityTraits
    let heading = traits.contains(.header)
    let role: String
    if let r = flatElem?.role {
      switch r {
      case FlatScene.A11Y_ROLE_BUTTON: role = "button"
      case FlatScene.A11Y_ROLE_LINK: role = "link"
      case FlatScene.A11Y_ROLE_IMAGE: role = "image"
      case FlatScene.A11Y_ROLE_HEADING: role = "heading"
      case FlatScene.A11Y_ROLE_TAB: role = "tab"
      case FlatScene.A11Y_ROLE_CHECKBOX: role = "checkbox"
      case FlatScene.A11Y_ROLE_SWITCH: role = "switch"
      case FlatScene.A11Y_ROLE_SLIDER: role = "slider"
      case FlatScene.A11Y_ROLE_RADIO: role = "radio"
      case FlatScene.A11Y_ROLE_COMBOBOX: role = "combobox"
      default: role = heading ? "heading" : ""
      }
    } else if traits.contains(.button) {
      role = "button"
    } else if traits.contains(.link) {
      role = "link"
    } else if traits.contains(.image) {
      role = "image"
    } else if traits.contains(.adjustable) {
      role = "slider"
    } else if traits.contains(.tabBar) {
      role = "tab"
    } else if heading {
      role = "heading"
    } else {
      role = ""
    }
    let value = e.accessibilityValue ?? ""
    var states = Set<String>()
    if traits.contains(.notEnabled) { states.insert("disabled") }
    if traits.contains(.selected) { states.insert("selected") }
    if flatElem?.isChecked == true { states.insert("checked") }
    switch flatElem?.liveRegion {
    case 1: states.insert("live-polite")
    case 2: states.insert("live-assertive")
    default: break
    }
    switch value.split(separator: ",").first.map({ $0.trimmingCharacters(in: .whitespaces) }) {
    case "Expanded": states.insert("expanded")
    case "Collapsed": states.insert("collapsed")
    default: break
    }
    let actions = (e.accessibilityCustomActions ?? []).map { $0.name }.sorted()
    return Record(
      nodeId: id, role: role,
      label: (e.accessibilityLabel ?? "").trimmingCharacters(in: .whitespacesAndNewlines),
      value: value, heading: heading, states: states.sorted(), customActions: actions)
  }
}
