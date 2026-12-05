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
import MermaidLiveC

/// How a diagram is colored.
public enum MermaidTheme: Sendable {
  case light
  case dark
  /// Follows the system: drawn with theme tokens, resolved light or dark at draw time.
  case auto
}

/// One finding: a stable `ML` code, where it is (1-based) and, where obvious, a fix.
public struct MermaidDiagnostic: Equatable, Sendable, CustomStringConvertible {
  public enum Severity: String, Sendable {
    case error
    case warning
    case info
  }

  public var code: String
  public var severity: Severity
  public var line: Int
  public var column: Int
  public var message: String
  public var suggestedFix: String?

  public var description: String {
    "\(line):\(column) \(code) \(message)" + (suggestedFix.map { " (\($0))" } ?? "")
  }
}

/// What the compiler found: kind, size, counts, diagnostics and hit targets.
public struct MermaidReport: Equatable, Sendable {
  public var kind: String
  public var drawn: Bool
  public var width: Float
  public var height: Float
  public var nodeCount: Int
  public var edgeCount: Int
  public var diagnostics: [MermaidDiagnostic]
  public var hits: [HitTarget]

  public var errors: [MermaidDiagnostic] { diagnostics.filter { $0.severity == .error } }

  /// Parses `mermaid-live`'s report JSON.
  public init(json: Data) throws {
    let o = try JSONSerialization.jsonObject(with: json) as? [String: Any] ?? [:]
    func num(_ m: [String: Any], _ k: String) -> Double { (m[k] as? NSNumber)?.doubleValue ?? 0 }
    func list(_ k: String) -> [[String: Any]] { o[k] as? [[String: Any]] ?? [] }
    kind = o["kind"] as? String ?? "unknown"
    drawn = (o["drawn"] as? Bool) ?? false
    width = Float(num(o, "width"))
    height = Float(num(o, "height"))
    nodeCount = Int(num(o, "nodeCount"))
    edgeCount = Int(num(o, "edgeCount"))
    diagnostics = list("diagnostics").map {
      MermaidDiagnostic(
        code: $0["code"] as? String ?? "",
        severity: MermaidDiagnostic.Severity(rawValue: $0["severity"] as? String ?? "") ?? .info,
        line: Int(num($0, "line")), column: Int(num($0, "column")),
        message: $0["message"] as? String ?? "", suggestedFix: $0["suggestedFix"] as? String)
    }
    hits = list("hits").map {
      HitTarget(
        kind: $0["kind"] as? String ?? "", id: $0["id"] as? String ?? "",
        label: $0["label"] as? String ?? "", x: Float(num($0, "x")), y: Float(num($0, "y")),
        width: Float(num($0, "width")), height: Float(num($0, "height")),
        callback: $0["callback"] as? String, tooltip: $0["tooltip"] as? String,
        polygon: ($0["polygon"] as? [NSNumber] ?? []).map(\.floatValue),
        strokeSlop: Float(num($0, "strokeSlop")),
        from: $0["from"] as? String, to: $0["to"] as? String)
    }
  }
}

/// A rendered diagram: the scene to draw (nil when nothing was drawn) and the report.
public struct MermaidRender: Sendable {
  public var scene: ChartScene?
  public var report: MermaidReport
  /// The standalone SVG, when asked for.
  public var svg: String?
}

/// The native compiler failed internally (it never crashes the app).
public struct MermaidLiveError: Error {}

/// Renders Mermaid source with the native compiler (the `mermaid-live-ffi` C ABI). Thread-safe;
/// call it off the main thread.
public enum MermaidRenderer {
  static func flags(_ theme: MermaidTheme, streaming: Bool, edgeHits: Bool = false) -> UInt32 {
    let t: UInt32
    switch theme {
    case .light: t = MERMAID_LIVE_THEME_LIGHT
    case .dark: t = MERMAID_LIVE_THEME_DARK
    case .auto: t = MERMAID_LIVE_THEME_CSS_VARS
    }
    return t | (streaming ? MERMAID_LIVE_STREAMING : 0) | (edgeHits ? MERMAID_LIVE_EDGE_HITS : 0)
  }

  /// Renders `code` to a scene and report (about 50 µs for a typical diagram). With `edgeHits`,
  /// edges are hit targets too (`kind == "edge"`).
  public static func render(
    _ code: String, theme: MermaidTheme = .auto, streaming: Bool = false, svg: Bool = false,
    edgeHits: Bool = false
  ) throws -> MermaidRender {
    var bytes = Array(code.utf8)
    if bytes.isEmpty { bytes = [0] }  // A valid pointer; the length below stays 0.
    let len = code.utf8.count
    guard
      let result = bytes.withUnsafeBufferPointer({
        mermaid_live_render(
          $0.baseAddress, len, flags(theme, streaming: streaming, edgeHits: edgeHits))
      })
    else { throw MermaidLiveError() }
    defer { mermaid_live_result_free(result) }
    func data(_ output: UInt32) -> Data? {
      var n = 0
      guard let p = mermaid_live_result_data(result, output, &n) else { return nil }
      return Data(bytes: p, count: n)
    }
    guard let json = data(MERMAID_LIVE_OUTPUT_REPORT_JSON) else { throw MermaidLiveError() }
    let report = try MermaidReport(json: json)
    var scene: ChartScene?
    if report.drawn, let cl2d = data(MERMAID_LIVE_OUTPUT_CL2D) {
      scene = try ChartScene(cl2d: cl2d)
    }
    let svgText =
      svg ? data(MERMAID_LIVE_OUTPUT_SVG).map { String(decoding: $0, as: UTF8.self) } : nil
    return MermaidRender(scene: scene, report: report, svg: svgText)
  }

  /// Checks `code` without keeping a drawing.
  public static func validate(_ code: String, streaming: Bool = false) throws -> MermaidReport {
    try render(code, theme: .light, streaming: streaming).report
  }

  /// The library version.
  public static var version: String { String(cString: mermaid_live_version()) }
}
