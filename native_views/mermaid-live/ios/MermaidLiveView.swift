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

import AetherUXSdk
import Foundation
import MermaidLiveC
import SwiftUI

private let mermaidLivePolicy = NativeViewPolicy(
  declaredCapabilities: ["diagrams"],
  untrustedAllow: ["diagrams"],
  untrustedBlocked: false,
  gatedProps: ["code": ["diagrams"]]
)

/// Registers `@aether/mermaid-live` (`component: "MermaidLive"`).
public func registerMermaidLive() {
  NativeViews.register("MermaidLive", policy: mermaidLivePolicy) { scope in
    AnyView(MermaidLiveNativeView(scope: scope))
  }
}

private struct MermaidHitItem: Equatable {
  var id: String
  var kind: String
  var label: String
  var x: CGFloat
  var y: CGFloat
  var width: CGFloat
  var height: CGFloat
  var callback: String
  var tooltip: String
  /// Optional exact outline `[x0, y0, x1, y1, ...]` inside the bounds (pie slices, diamonds).
  var polygon: [CGFloat] = []
  /// When positive, `polygon` is an open polyline hit within this distance.
  var strokeSlop: CGFloat = 0
  /// An edge's source node id (`kind == "edge"`); empty otherwise.
  var from: String = ""
  /// An edge's target node id.
  var to: String = ""

  /// The area when `(px, py)` hits: inside the bounds, then inside the outline (the rules of
  /// `chart_live/crates/chart-scene/src/hit.rs` and `STATE_SEMANTICS.md` §16.1); nil otherwise.
  func area(at px: CGFloat, _ py: CGFloat) -> CGFloat? {
    guard px >= x, px <= x + width, py >= y, py <= y + height else { return nil }
    let v = polygon
    let n = v.count
    var a: CGFloat = 0
    if strokeSlop > 0 && n >= 4 && n % 2 == 0 {
      var near = false
      for i in stride(from: 0, to: n - 3, by: 2) {
        let dx = v[i + 2] - v[i]
        let dy = v[i + 3] - v[i + 1]
        let len2 = dx * dx + dy * dy
        a += len2.squareRoot() * 2 * strokeSlop
        let t = len2 > 0 ? min(max(((px - v[i]) * dx + (py - v[i + 1]) * dy) / len2, 0), 1) : 0
        let qx = v[i] + t * dx - px
        let qy = v[i + 1] + t * dy - py
        if qx * qx + qy * qy <= strokeSlop * strokeSlop { near = true }
      }
      if !near { return nil }
    } else if !(strokeSlop > 0) && n >= 6 && n % 2 == 0 {
      var inside = false
      var twice: CGFloat = 0
      var j = n - 2
      for i in stride(from: 0, to: n, by: 2) {
        let (xi, yi, xj, yj) = (v[i], v[i + 1], v[j], v[j + 1])
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi { inside.toggle() }
        twice += xj * yi - xi * yj
        j = i
      }
      if !inside { return nil }
      a = abs(twice / 2)
    }
    return a > 0 ? a : width * height
  }
}

private struct MermaidDiagItem: Equatable {
  var code: String
  var severity: String
  var line: Int
  var message: String
  var suggestedFix: String
}

private struct MermaidCompiledFrame: Equatable {
  var ae2d: Data
  var width: CGFloat
  var height: CGFloat
  var hits: [MermaidHitItem]
}

@MainActor
private final class MermaidLiveModel: ObservableObject {
  @Published var currentFrame: MermaidCompiledFrame?
  @Published var diagnostics: [MermaidDiagItem] = []
  private var lastCompileKey = ""

  func update(scope: NativeViewScope, source: String, isDark: Bool, streaming: Bool, rtl: Bool) {
    let effective = rtl ? Self.mirrorDirection(source) : source
    // Edges are hit targets only with an `onEdgeClick` handler.
    let flags: UInt32 =
      (isDark ? UInt32(MERMAID_LIVE_THEME_DARK) : UInt32(MERMAID_LIVE_THEME_LIGHT))
      | (streaming ? UInt32(MERMAID_LIVE_STREAMING) : 0)
      | (scope.hasAction("onEdgeClick") ? UInt32(MERMAID_LIVE_EDGE_HITS) : 0)
    let key = "\(flags)|\(effective)"
    guard key != lastCompileKey else { return }
    lastCompileKey = key

    var bytes = Array(effective.utf8)
    if bytes.isEmpty { bytes = [0] }
    let byteLen = effective.utf8.count
    guard
      let handle = bytes.withUnsafeBufferPointer({
        mermaid_live_render($0.baseAddress, byteLen, flags)
      })
    else {
      return
    }
    defer { mermaid_live_result_free(handle) }

    func readOutput(_ kind: UInt32) -> Data? {
      var outLen = 0
      guard let ptr = mermaid_live_result_data(handle, kind, &outLen) else { return nil }
      return Data(bytes: ptr, count: outLen)
    }

    guard let reportData = readOutput(UInt32(MERMAID_LIVE_OUTPUT_REPORT_JSON)),
      let root = (try? JSONSerialization.jsonObject(with: reportData)) as? [String: Any]
    else {
      return
    }

    let drawn = (root["drawn"] as? Bool) ?? false
    let width = CGFloat((root["width"] as? NSNumber)?.doubleValue ?? 0)
    let height = CGFloat((root["height"] as? NSNumber)?.doubleValue ?? 0)

    let rawDiags = (root["diagnostics"] as? [[String: Any]]) ?? []
    let parsedDiags: [MermaidDiagItem] = rawDiags.map { d in
      MermaidDiagItem(
        code: d["code"] as? String ?? "",
        severity: d["severity"] as? String ?? "error",
        line: (d["line"] as? NSNumber)?.intValue ?? 1,
        message: d["message"] as? String ?? "",
        suggestedFix: d["suggestedFix"] as? String ?? ""
      )
    }
    diagnostics = parsedDiags

    for diag in parsedDiags where diag.severity == "error" {
      scope.dispatch(
        "onError",
        [
          ("code", .string(diag.code)),
          ("line", .number(Double(diag.line))),
          ("message", .string(diag.message)),
          ("suggestedFix", .string(diag.suggestedFix)),
        ])
    }

    guard drawn, let ae2d = readOutput(UInt32(MERMAID_LIVE_OUTPUT_AE2D)) else {
      return
    }

    let rawHits = (root["hits"] as? [[String: Any]]) ?? []
    let parsedHits: [MermaidHitItem] = rawHits.map { h in
      MermaidHitItem(
        id: h["id"] as? String ?? "",
        kind: h["kind"] as? String ?? "",
        label: h["label"] as? String ?? "",
        x: CGFloat((h["x"] as? NSNumber)?.doubleValue ?? 0),
        y: CGFloat((h["y"] as? NSNumber)?.doubleValue ?? 0),
        width: CGFloat((h["width"] as? NSNumber)?.doubleValue ?? 0),
        height: CGFloat((h["height"] as? NSNumber)?.doubleValue ?? 0),
        callback: h["callback"] as? String ?? "",
        tooltip: h["tooltip"] as? String ?? "",
        polygon: ((h["polygon"] as? [NSNumber]) ?? []).map { CGFloat($0.doubleValue) },
        strokeSlop: CGFloat((h["strokeSlop"] as? NSNumber)?.doubleValue ?? 0),
        from: h["from"] as? String ?? "",
        to: h["to"] as? String ?? ""
      )
    }

    currentFrame = MermaidCompiledFrame(
      ae2d: ae2d, width: width, height: height, hits: parsedHits)
    scope.dispatch(
      "onRender", [("width", .number(Double(width))), ("height", .number(Double(height)))])
  }

  static func hitTest(_ hits: [MermaidHitItem], x: CGFloat, y: CGFloat) -> MermaidHitItem? {
    var best: MermaidHitItem?
    var bestRank = Int.max
    var bestArea = CGFloat.infinity
    for hit in hits {
      guard let area = hit.area(at: x, y) else { continue }
      // Nodes beat edges beat subgraphs.
      let rank = hit.kind == "edge" ? 1 : hit.kind == "subgraph" ? 2 : 0
      if rank < bestRank || (rank == bestRank && area <= bestArea) {
        best = hit
        bestRank = rank
        bestArea = area
      }
    }
    return best
  }

  static func mirrorDirection(_ code: String) -> String {
    func swap(_ word: String) -> String? {
      switch word.uppercased() {
      case "LR": return "RL"
      case "RL": return "LR"
      default: return nil
      }
    }
    let lines = code.components(separatedBy: "\n")
    var out: [String] = []
    out.reserveCapacity(lines.count)
    var seenHeader = false
    for line in lines {
      let trimmed = line.drop(while: { $0 == " " || $0 == "\t" })
      let indent = String(line.prefix(line.count - trimmed.count))
      let hasCr = trimmed.hasSuffix("\r")
      let body = hasCr ? String(trimmed.dropLast()) : String(trimmed)
      let cr = hasCr ? "\r" : ""
      let words = body.split(whereSeparator: { $0.isWhitespace }).map(String.init)
      let first = words.first ?? ""
      let second = words.count > 1 ? words[1] : ""
      let isHeader =
        !seenHeader && !body.isEmpty && !body.hasPrefix("%%")
        && (first == "flowchart" || first == "graph" || first == "flowchart-elk")
      let isDirection = first == "direction"
      if !body.isEmpty && !body.hasPrefix("%%") {
        seenHeader = true
      }
      let cleanSecond = second.hasSuffix(";") ? String(second.dropLast()) : second
      if isHeader || isDirection, let swapped = swap(cleanSecond),
        let range = body.range(of: second)
      {
        let prefix = String(body[..<range.lowerBound])
        let afterIdx = body.index(range.lowerBound, offsetBy: 2)
        let suffix = String(body[afterIdx...])
        out.append(indent + prefix + swapped + suffix + cr)
        continue
      }
      out.append(line)
    }
    return out.joined(separator: "\n")
  }
}

private struct MermaidLiveNativeView: View {
  let scope: NativeViewScope
  @StateObject private var model = MermaidLiveModel()
  @Environment(\.colorScheme) private var colorScheme
  @State private var editorText = ""
  @State private var didInitEditor = false
  @State private var activeTab = "diagram"
  @State private var zoom: CGFloat = 1.0
  @State private var baseZoom: CGFloat = 1.0
  @State private var pan: CGSize = .zero
  @State private var basePan: CGSize = .zero

  var body: some View {
    let props = scope.props
    let propCode = props.string("code") ?? ""
    let themeProp = (props.string("theme") ?? "auto").trimmingCharacters(in: .whitespaces)
      .lowercased()
    let editable = props.bool("editable") ?? false
    let streaming = props.bool("streaming") ?? false
    let panZoom = props.bool("panZoom") ?? false
    let showSource = props.bool("showSource") ?? false
    let rtl = props.bool("rtl") ?? false
    let isDark: Bool = {
      switch themeProp {
      case "dark": return true
      case "light": return false
      default: return colorScheme == .dark
      }
    }()
    let activeSource = editable ? (didInitEditor ? editorText : propCode) : propCode

    Group {
      if activeSource.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !editable {
        scope.fallback()
      } else if model.currentFrame == nil && !editable {
        scope.fallback()
      } else {
        VStack(alignment: .leading, spacing: 8) {
          if showSource {
            HStack(spacing: 6) {
              Button("Diagram") { activeTab = "diagram" }
                .buttonStyle(.bordered)
              Button("Source") { activeTab = "source" }
                .buttonStyle(.bordered)
            }
          }

          if editable {
            TextEditor(
              text: Binding(
                get: { didInitEditor ? editorText : propCode },
                set: { newVal in
                  didInitEditor = true
                  editorText = newVal
                  model.update(
                    scope: scope, source: newVal, isDark: isDark, streaming: streaming, rtl: rtl)
                }
              )
            )
            .font(.system(size: 13, design: .monospaced))
            .frame(minHeight: 88)

            if let err = model.diagnostics.first(where: { $0.severity == "error" }) {
              Text("Line \(err.line): \(err.message)")
                .font(.system(size: 12))
                .foregroundColor(.red)
            }
          }

          if showSource && activeTab == "source" {
            Text(activeSource.trimmingCharacters(in: .whitespacesAndNewlines))
              .font(.system(size: 13, design: .monospaced))
              .padding(12)
              .frame(maxWidth: .infinity, alignment: .leading)
          } else if let frame = model.currentFrame {
            diagramCanvas(frame: frame, panZoom: panZoom)
          }
        }
      }
    }
    .onAppear {
      if !didInitEditor {
        editorText = propCode
        didInitEditor = true
      }
      model.update(
        scope: scope, source: activeSource, isDark: isDark, streaming: streaming, rtl: rtl)
    }
    .onChange(of: props.raw) { _, newRaw in
      let nextCode = newRaw["code"] ?? ""
      if !editable {
        editorText = nextCode
      }
      let nextSource = editable ? editorText : nextCode
      let nextTheme = (newRaw["theme"] ?? "auto").trimmingCharacters(in: .whitespaces).lowercased()
      let nextDark =
        nextTheme == "dark" ? true : (nextTheme == "light" ? false : colorScheme == .dark)
      let nextStreaming = ["true", "1"].contains((newRaw["streaming"] ?? "").lowercased())
      let nextRtl = ["true", "1"].contains((newRaw["rtl"] ?? "").lowercased())
      model.update(
        scope: scope, source: nextSource, isDark: nextDark, streaming: nextStreaming, rtl: nextRtl)
    }
    .onChange(of: colorScheme) { _, newScheme in
      let nextDark =
        themeProp == "dark" ? true : (themeProp == "light" ? false : newScheme == .dark)
      model.update(
        scope: scope, source: activeSource, isDark: nextDark, streaming: streaming, rtl: rtl)
    }
  }

  @ViewBuilder
  private func diagramCanvas(frame: MermaidCompiledFrame, panZoom: Bool) -> some View {
    GeometryReader { geo in
      let w = max(geo.size.width, 1)
      let h = max(geo.size.height, 1)
      let diagW = max(frame.width, 1)
      let diagH = max(frame.height, 1)
      let fitScale = max(min(w / diagW, h / diagH), 0.001)
      let totalScale = fitScale * (panZoom ? zoom : 1.0)
      let fitTx = (w - diagW * fitScale) * 0.5
      let fitTy = (h - diagH * fitScale) * 0.5
      let tx = fitTx + (panZoom ? pan.width : 0)
      let ty = fitTy + (panZoom ? pan.height : 0)

      Canvas { ctx, _ in
        var layer = ctx
        layer.translateBy(x: tx, y: ty)
        layer.scaleBy(x: totalScale, y: totalScale)
        Ae2dCanvasPlayer.render(data: frame.ae2d, in: &layer)
      }
      .contentShape(Rectangle())
      .gesture(
        SpatialTapGesture()
          .onEnded { tap in
            let sx = (tap.location.x - tx) / totalScale
            let sy = (tap.location.y - ty) / totalScale
            if let hit = MermaidLiveModel.hitTest(frame.hits, x: sx, y: sy) {
              dispatchHit(hit)
            }
          }
      )
      .simultaneousGesture(
        panZoom
          ? DragGesture()
            .onChanged { value in
              pan = CGSize(
                width: basePan.width + value.translation.width,
                height: basePan.height + value.translation.height)
            }
            .onEnded { _ in basePan = pan }
          : nil
      )
      .simultaneousGesture(
        panZoom
          ? MagnificationGesture()
            .onChanged { scale in
              zoom = min(max(baseZoom * scale, 0.25), 8.0)
            }
            .onEnded { _ in baseZoom = zoom }
          : nil
      )
      .overlay {
        let onNode = scope.hasAction("onNodeClick")
        let onEdge = scope.hasAction("onEdgeClick")
        if onNode || onEdge {
          ZStack(alignment: .topLeading) {
            Color.clear
            // Accessibility buttons only for kinds with a handler.
            ForEach(
              Array(frame.hits.enumerated()).filter { $0.element.kind == "edge" ? onEdge : onNode },
              id: \.offset
            ) { _, hit in
              let rw = max(hit.width * totalScale, 1)
              let rh = max(hit.height * totalScale, 1)
              let edgeName =
                hit.kind == "edge" && !hit.from.isEmpty && !hit.to.isEmpty
                ? "\(hit.from) → \(hit.to)" : ""
              let desc =
                !hit.tooltip.isEmpty
                ? hit.tooltip
                : (!hit.label.isEmpty ? hit.label : (!edgeName.isEmpty ? edgeName : hit.id))
              Button(action: { dispatchHit(hit) }) {
                Color.clear.frame(width: rw, height: rh)
              }
              .buttonStyle(.plain)
              .accessibilityLabel(desc)
              .offset(x: tx + hit.x * totalScale, y: ty + hit.y * totalScale)
            }
          }
          .environment(\.layoutDirection, .leftToRight)
          .allowsHitTesting(false)
        }
      }
    }
    .frame(minWidth: max(frame.width, 1), minHeight: max(frame.height, 1))
    .clipped()
  }

  private func dispatchHit(_ hit: MermaidHitItem) {
    if hit.kind == "edge" {
      scope.dispatch(
        "onEdgeClick",
        [
          ("id", .string(hit.id)),
          ("kind", .string(hit.kind)),
          ("label", .string(hit.label)),
          ("from", .string(hit.from)),
          ("to", .string(hit.to)),
        ])
      return
    }
    scope.dispatch(
      "onNodeClick",
      [
        ("id", .string(hit.id)),
        ("kind", .string(hit.kind)),
        ("label", .string(hit.label)),
        ("callback", .string(hit.callback)),
        ("tooltip", .string(hit.tooltip)),
      ])
  }
}
