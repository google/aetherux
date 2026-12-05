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

import ChartScene
import Foundation
import MermaidLive
import XCTest

private let flowchart =
  "flowchart LR\n  A[Client] -->|gRPC| B{Auth}\n  B --> C[(DB)]\n  click C openDb \"Open\"\n"

private let families: [String: String] = [
  "flowchart": flowchart,
  "sequence": "sequenceDiagram\n  Alice->>Bob: hi\n  Bob-->>Alice: hello\n",
  "state": "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy\n",
  "class": "classDiagram\n  Animal <|-- Dog\n",
  "er": "erDiagram\n  USER ||--o{ ORDER : places\n",
  "pie": "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2\n",
  "xychart": "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n",
]

private struct FakeProvider: MermaidModelProvider {
  let replies: [String]
  let calls = Counter()

  final class Counter: @unchecked Sendable {
    var sent: [[AIChatMessage]] = []
  }

  func complete(_ messages: [AIChatMessage]) async throws -> String {
    calls.sent.append(messages)
    return replies[min(calls.sent.count - 1, replies.count - 1)]
  }
}

final class MermaidLiveTests: XCTestCase {
  func testEveryFamilyRendersDecodesAndHasHitTargets() throws {
    for (name, code) in families {
      let r = try MermaidRenderer.render(code, theme: .light)
      let scene = try XCTUnwrap(r.scene, name)
      XCTAssertTrue(r.report.drawn, name)
      XCTAssertFalse(scene.items.isEmpty, name)
      XCTAssertEqual(r.report.hits.map(\.id), scene.hits.map(\.id), name)
      XCTAssertFalse(scene.hits.isEmpty, name)
    }
  }

  func testTapsResolveToTheAuthorsIds() throws {
    let scene = try XCTUnwrap(MermaidRenderer.render(flowchart).scene)
    let c = try XCTUnwrap(scene.hits.first { $0.id == "C" })
    XCTAssertEqual(c.callback, "openDb")
    XCTAssertEqual(c.tooltip, "Open")
    XCTAssertEqual(scene.hitTest(c.x + c.width / 2, c.y + c.height / 2)?.id, "C")
    XCTAssertNil(scene.hitTest(-1000, -1000))
  }

  func testOutlinesDecideTapsOnPieSlicesAndDiamonds() throws {
    let r = try MermaidRenderer.render("pie\n  \"A\" : 1\n  \"B\" : 1\n  \"C\" : 1\n")
    let scene = try XCTUnwrap(r.scene)
    XCTAssertEqual(r.report.hits.map(\.polygon.count), scene.hits.map(\.polygon.count))
    let a = try XCTUnwrap(scene.hits.first { $0.id == "A" })
    let (cx, cy) = (a.polygon[0], a.polygon[1])
    func at(_ deg: Float, _ k: Float) -> String? {
      let t = deg * .pi / 180
      return scene.hitTest(cx + k * 110 * cos(t), cy + k * 110 * sin(t))?.id
    }
    // At 40 degrees both A's and B's boxes hold the point (A's is smaller); it is in B.
    XCTAssertEqual(at(40, 0.6), "B")
    XCTAssertEqual(at(20, 0.6), "A")
    XCTAssertNil(at(-45, 1.05))

    let flow = try XCTUnwrap(MermaidRenderer.render(flowchart).scene)
    let b = try XCTUnwrap(flow.hits.first { $0.id == "B" })
    XCTAssertEqual(b.polygon.count, 8)
    XCTAssertEqual(flow.hitTest(b.x + b.width / 2, b.y + b.height / 2)?.id, "B")
    XCTAssertNil(flow.hitTest(b.x + 1, b.y + 1))
  }

  func testEdgesAreOptInAndLoseToNodes() throws {
    let code = "flowchart LR\n  A e1@-->|go| B\n"
    XCTAssertFalse(
      try XCTUnwrap(MermaidRenderer.render(code).scene).hits.contains { $0.kind == "edge" })
    let r = try MermaidRenderer.render(code, edgeHits: true)
    let scene = try XCTUnwrap(r.scene)
    let e = try XCTUnwrap(scene.hits.first { $0.kind == "edge" })
    XCTAssertEqual([e.id, e.label, e.from, e.to], ["e1", "go", "A", "B"])
    XCTAssertEqual(r.report.hits.map(\.to), scene.hits.map(\.to))
    XCTAssertEqual(scene.hitTest((e.polygon[0] + e.polygon[2]) / 2, e.polygon[1])?.id, "e1")
    let ranked = ChartScene(
      width: 10, height: 10, viewBox: [0, 0, 10, 10], items: [],
      hits: [
        HitTarget(kind: "subgraph", id: "g", label: "", x: 0, y: 0, width: 4, height: 4),
        HitTarget(
          kind: "edge", id: "e", label: "", x: 0, y: 0, width: 10, height: 4,
          polygon: [0, 2, 10, 2], strokeSlop: 2),
        HitTarget(kind: "node", id: "n", label: "", x: 0, y: 0, width: 100, height: 100),
      ])
    XCTAssertEqual(ranked.hitTest(1, 2)?.id, "n", "nodes beat edges")
    XCTAssertEqual(ranked.hits.map(\.rank), [2, 1, 0])
  }

  func testPolylinesHitWithinTheirSlop() {
    let edge = HitTarget(
      kind: "message", id: "m", label: "", x: -2, y: -2, width: 14, height: 14,
      polygon: [0, 0, 10, 0, 10, 10], strokeSlop: 2)
    XCTAssertTrue(edge.contains(5, 1.9))
    XCTAssertFalse(edge.contains(5, 5))
    XCTAssertFalse(edge.contains(0, 10), "open: no closing segment")
    XCTAssertEqual(edge.area, 80, accuracy: 1e-3)
    let tie = ChartScene(
      width: 10, height: 10, viewBox: [0, 0, 10, 10], items: [],
      hits: [
        HitTarget(kind: "node", id: "under", label: "", x: 0, y: 0, width: 4, height: 4),
        HitTarget(kind: "node", id: "over", label: "", x: 0, y: 0, width: 4, height: 4),
        HitTarget(kind: "subgraph", id: "group", label: "", x: 0, y: 0, width: 4, height: 4),
      ])
    XCTAssertEqual(tie.hitTest(1, 1)?.id, "over", "ties go to the topmost target")
    let malformed = HitTarget(
      kind: "node", id: "n", label: "", x: 0, y: 0, width: 10, height: 10, polygon: [1, 1, 2])
    XCTAssertTrue(malformed.contains(0.5, 0.5))
    XCTAssertEqual(malformed.area, 100)
  }

  func testErrorsDrawNothingAndCarryDiagnostics() throws {
    let r = try MermaidRenderer.render("flowchrt LR\n  A --> B\n")
    XCTAssertNil(r.scene)
    XCTAssertEqual(r.report.diagnostics.first?.code, "ML102")
    XCTAssertEqual(r.report.diagnostics.first?.severity, .error)
    XCTAssertEqual(try MermaidRenderer.render("").report.diagnostics.first?.code, "ML101")
  }

  func testStreamingPrefixesDraw() throws {
    let code = families["sequence"]! + "  loop Every minute\n    Alice->>Bob: ping\n  end\n"
    let bytes = Array(code)
    for i in ("sequenceDiagram\n".count + 1)...bytes.count {
      let prefix = String(bytes[0..<i])
      XCTAssertTrue(try MermaidRenderer.validate(prefix, streaming: true).errors.isEmpty, prefix)
    }
  }

  func testAutoThemeTokensResolveDark() throws {
    let scene = try XCTUnwrap(MermaidRenderer.render(flowchart, theme: .auto).scene)
    var tokened: ScenePaint?
    for case .rect(_, _, _, _, _, _, let fill?, _, _) in scene.items where fill.token != nil {
      tokened = fill
      break
    }
    let fill = try XCTUnwrap(tokened)
    XCTAssertEqual(DarkTokens.resolve(fill, dark: false), fill.argb)
    XCTAssertNotEqual(DarkTokens.resolve(fill, dark: true), fill.argb)
  }

  func testUnicodeAndSvg() throws {
    let r = try MermaidRenderer.render(
      "flowchart LR\n  A[\"日本語 ✓ 😀\"] --> B[\"مرحبا\"]\n", svg: true)
    XCTAssertEqual(r.report.hits.first { $0.id == "A" }?.label, "日本語 ✓ 😀")
    XCTAssertTrue(r.svg?.hasPrefix("<svg") ?? false)
    XCTAssertFalse(MermaidRenderer.version.isEmpty)
  }

  func testMalformedCl2dThrows() throws {
    XCTAssertThrowsError(try ChartScene(cl2d: Data([1, 2, 3])))
    let r = try MermaidRenderer.render(flowchart, theme: .light)
    XCTAssertNotNil(r.scene)
    XCTAssertThrowsError(try ChartScene(cl2d: Data("XXXX".utf8) + Data(count: 40)))
  }

  func testViewportFitsCentersAndZooms() {
    let v = SceneViewport(viewWidth: 200, viewHeight: 200, viewBox: [0, 0, 100, 50])
    XCTAssertEqual(v.scale, 2)
    XCTAssertEqual(v.toScene(0, 50).0, 0)
    XCTAssertEqual(v.toScene(200, 150).1, 50)
    let z = v.zoomed(by: 2, around: 100, 100)
    XCTAssertEqual(z.scale, 4)
    XCTAssertEqual(z.toScene(100, 100).0, 50)
    XCTAssertEqual(v.zoomed(by: 1000, around: 0, 0).zoom, SceneViewport.maxZoom)
  }

  func testAIEditorRepairsOnceThenApplies() async throws {
    let provider = FakeProvider(replies: [
      "```\nflowchrt LR\n  A --> B\n```", "```mermaid\nflowchart LR\n  A --> B\n```",
    ])
    let result = try await MermaidAIEditor(provider: provider).edit("", instruction: "two boxes")
    XCTAssertTrue(result.applied)
    XCTAssertEqual(result.attempts, 2)
    XCTAssertEqual(result.code, "flowchart LR\n  A --> B\n")
    XCTAssertTrue(provider.calls.sent[1].last!.content.contains("ML102"))
  }

  func testAIEditorKeepsTheOriginalWhenRepairFails() async throws {
    let original = "flowchart LR\n  A --> B\n"
    let result = try await MermaidAIEditor(provider: FakeProvider(replies: ["nope"]))
      .edit(original, instruction: "break it")
    XCTAssertFalse(result.applied)
    XCTAssertEqual(result.code, original)
    XCTAssertEqual(result.attempts, 2)
  }

  func testExtractMermaid() {
    XCTAssertEqual(MermaidAIEditor.extractMermaid("x\n```Mermaid\npie\n```\ny"), "pie\n")
    XCTAssertEqual(MermaidAIEditor.extractMermaid("graph TD\n  A"), "graph TD\n  A\n")
  }
}
