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
import D3Live
import Foundation
import SwiftUI
import XCTest

final class D3LiveTests: XCTestCase {
  func testRendersBarAndDonutChartsWithPolygonHitTesting() throws {
    let code = """
      const x = d3.scaleBand().domain(data.map(d => d.k)).range([24, width - 24]).padding(0.2);
      const y = d3.scaleLinear().domain([0, 100]).range([height - 20, 20]);
      svg.selectAll("rect").data(data).join("rect")
        .attr("id", d => `bar-${d.k}`)
        .attr("x", d => x(d.k))
        .attr("y", d => y(d.v))
        .attr("width", x.bandwidth())
        .attr("height", d => y(0) - y(d.v))
        .attr("fill", "#2563eb");
      """
    let r = try D3Renderer.render(
      code,
      dataJson: #"[{"k":"A","v":35},{"k":"B","v":80}]"#,
      width: 360,
      height: 240,
      theme: .light,
      svg: true)
    let scene = try XCTUnwrap(r.scene)
    XCTAssertTrue(r.report.ok)
    XCTAssertEqual(scene.hits.count, 2)
    XCTAssertTrue(r.svg?.hasPrefix("<svg") ?? false)
    let b = try XCTUnwrap(scene.hits.first { $0.id == "bar-B" })
    XCTAssertEqual(scene.hitTest(b.x + b.width / 2, b.y + b.height / 2)?.id, "bar-B")
    XCTAssertFalse(D3Renderer.version.isEmpty)
  }

  func testReportsDlDiagnosticsOnInvalidScript() throws {
    let bad = try D3Renderer.render("const broken = {{{;")
    XCTAssertNil(bad.scene)
    XCTAssertFalse(bad.report.ok)
    XCTAssertEqual(bad.report.diagnostics.first?.code, "DL101")
  }

  func testLinksCarryEndpointsAndHitHandlerRoutesSelection() throws {
    let code = """
      const nodes = [{id: "API", x: 40, y: 110}, {id: "DB", x: 320, y: 110}];
      svg.selectAll("line").data([{source: nodes[0], target: nodes[1]}]).join("line")
        .attr("x1", d => d.source.x).attr("y1", d => d.source.y)
        .attr("x2", d => d.target.x).attr("y2", d => d.target.y)
        .attr("stroke", "#888").attr("stroke-width", 3);
      svg.selectAll("circle").data(nodes).join("circle")
        .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 14).attr("fill", theme.accent);
      """
    let scene = try XCTUnwrap(
      D3Renderer.render(code, width: 360, height: 220, theme: .light).scene)
    let edge = try XCTUnwrap(scene.hitTest(180, 110))
    XCTAssertEqual(edge.kind, "edge")
    XCTAssertEqual(edge.from, "API")
    XCTAssertEqual(edge.to, "DB")

    var selected: Set<String> = []
    var edges: [String] = []
    let binding = Binding(get: { selected }, set: { selected = $0 })
    let withoutEdges = try XCTUnwrap(
      chartHitHandler(onMark: { _ in }, onEdge: nil, selection: binding))
    withoutEdges(edge)
    XCTAssertEqual(selected, [])
    let handler = try XCTUnwrap(
      chartHitHandler(onMark: nil, onEdge: { edges.append($0.id) }, selection: binding))
    handler(edge)
    XCTAssertEqual(edges, ["API->DB"])
    XCTAssertEqual(selected, ["API->DB"])
    XCTAssertNil(chartHitHandler(onMark: nil, onEdge: nil, selection: nil))
  }

  func testAIEditorSelectsOfflineEditsWithSelectionAndUndoes() async throws {
    let code = """
      svg.selectAll("rect").data(data, d => d.k).join("rect")
        .attr("id", d => "bar-" + d.k).attr("x", (d, i) => 20 + i * 60).attr("y", d => 100 - d.v)
        .attr("width", 40).attr("height", d => d.v).attr("fill", theme.accent);
      svg.append("text").attr("x", 10).attr("y", 120).attr("fill", theme.text).text("Revenue");
      """
    let data = #"[{"k":"Q1","v":40},{"k":"Q2","v":90},{"k":"Q3","v":65}]"#
    let fixed = code.replacingOccurrences(
      of: "theme.accent", with: #"d => d.k === "Q2" ? theme.palette[1] : theme.accent"#)
    let model = ScriptedModel(replies: ["```js\nbroken(\n```", "```js\n\(fixed)\n```\nHighlighted Q2."])
    let editor = D3AIEditor(provider: model, width: 300, height: 160)
    let sel = try editor.select(code, dataJson: data, query: "the highest bar")
    XCTAssertEqual(sel.ids, ["bar-Q2"])
    let r = try await editor.edit(
      code, dataJson: data, instruction: "make this orange", selectedIds: sel.ids,
      constraints: D3EditConstraints(preservePicks: sel.ids))
    XCTAssertTrue(r.applied, "\(r.violations)")
    XCTAssertEqual(r.attempts, 2)
    XCTAssertEqual(r.summary, "Highlighted Q2.")
    let prompts = await model.prompts
    XCTAssertTrue(prompts.first?.contains("bar-Q2") ?? false)
    XCTAssertTrue(prompts.last?.contains("DL101") ?? false)
    XCTAssertEqual(editor.undo(current: r.code), code)
    XCTAssertEqual(editor.redo(), r.code)
  }
}

/// Replies with canned answers and records the last user prompt of each call.
actor ScriptedModel: ChartModelProvider {
  var replies: [String]
  var prompts: [String] = []

  init(replies: [String]) { self.replies = replies }

  func complete(_ messages: [AIChatMessage]) async throws -> String {
    prompts.append(messages.last?.content ?? "")
    return replies.removeFirst()
  }
}
