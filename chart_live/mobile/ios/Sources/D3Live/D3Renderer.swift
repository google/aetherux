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
import D3LiveC
import Foundation

/// Theme palette passed to standalone D3-Live chart scripts.
public enum D3Theme: Sendable {
  case light
  case dark
  case auto
}

/// Structured `DL*` diagnostic produced by D3-Live.
public struct D3Diagnostic: Equatable, Sendable, CustomStringConvertible {
  public enum Severity: String, Sendable {
    case error
    case warning
  }

  public var code: String
  public var severity: Severity
  public var message: String
  public var hint: String?

  public var description: String {
    "\(code) \(message)" + (hint.map { " (\($0))" } ?? "")
  }
}

/// Structured report accompanying a compiled D3-Live chart.
public struct D3Report: Equatable, Sendable {
  public var ok: Bool
  public var drawn: Bool
  public var sceneId: String
  public var width: Float
  public var height: Float
  public var itemCount: Int
  public var isStaticEligible: Bool
  public var diagnostics: [D3Diagnostic]
  public var hits: [HitTarget]

  public var errors: [D3Diagnostic] { diagnostics.filter { $0.severity == .error } }

  public init(json: Data) throws {
    let o = try JSONSerialization.jsonObject(with: json) as? [String: Any] ?? [:]
    func num(_ m: [String: Any], _ k: String) -> Double { (m[k] as? NSNumber)?.doubleValue ?? 0 }
    func list(_ k: String) -> [[String: Any]] { o[k] as? [[String: Any]] ?? [] }
    let okFlag = (o["ok"] as? Bool) ?? false
    ok = okFlag
    drawn = (o["drawn"] as? Bool) ?? okFlag
    sceneId = o["sceneId"] as? String ?? "default"
    width = Float(num(o, "width"))
    height = Float(num(o, "height"))
    itemCount = Int(num(o, "itemCount"))
    isStaticEligible = (o["isStaticEligible"] as? Bool) ?? false
    diagnostics = list("diagnostics").map {
      D3Diagnostic(
        code: $0["code"] as? String ?? "DL100",
        severity: D3Diagnostic.Severity(rawValue: $0["severity"] as? String ?? "") ?? .error,
        message: $0["message"] as? String ?? "",
        hint: $0["hint"] as? String)
    }
    hits = list("hits").map {
      HitTarget(
        kind: $0["kind"] as? String ?? "mark",
        id: $0["id"] as? String ?? "",
        label: $0["label"] as? String ?? "",
        x: Float(num($0, "x")),
        y: Float(num($0, "y")),
        width: Float(num($0, "width")),
        height: Float(num($0, "height")),
        callback: nil,
        tooltip: $0["tooltip"] as? String,
        polygon: ($0["polygon"] as? [NSNumber] ?? []).map(\.floatValue),
        strokeSlop: Float(num($0, "strokeSlop")),
        from: nil,
        to: nil)
    }
  }
}

/// Compiled D3-Live result pairing the decoded `ChartScene` (nil on failure) with `D3Report`.
public struct D3Render: Sendable {
  public var scene: ChartScene?
  public var report: D3Report
  public var svg: String?
}

/// Native FFI invocation error.
public struct D3LiveError: Error {}

/// Thread-safe standalone D3 v7 chart renderer over `d3-live-ffi`. Call off the main actor.
public enum D3Renderer {
  static func flags(_ theme: D3Theme) -> UInt32 {
    switch theme {
    case .light: return D3_LIVE_THEME_LIGHT
    case .dark: return D3_LIVE_THEME_DARK
    case .auto: return D3_LIVE_THEME_AUTO
    }
  }

  /// Renders `code` with optional UTF-8 JSON `dataJson` into a `ChartScene` and `D3Report`.
  public static func render(
    _ code: String,
    dataJson: String = "[]",
    width: UInt32 = 640,
    height: UInt32 = 400,
    theme: D3Theme = .auto,
    svg: Bool = false
  ) throws -> D3Render {
    var codeBytes = Array(code.utf8)
    if codeBytes.isEmpty { codeBytes = [0] }
    let codeLen = code.utf8.count
    var dataBytes = Array(dataJson.utf8)
    if dataBytes.isEmpty { dataBytes = [0] }
    let dataLen = dataJson.utf8.count

    let resultPtr = codeBytes.withUnsafeBufferPointer { cBuf in
      dataBytes.withUnsafeBufferPointer { dBuf in
        d3_live_render(
          cBuf.baseAddress, codeLen, dBuf.baseAddress, dataLen, width, height, flags(theme))
      }
    }
    guard let result = resultPtr else { throw D3LiveError() }
    defer { d3_live_result_free(result) }

    func readOutput(_ output: UInt32) -> Data? {
      var n = 0
      guard let p = d3_live_result_data(result, output, &n) else { return nil }
      return Data(bytes: p, count: n)
    }

    guard let reportBytes = readOutput(D3_LIVE_OUTPUT_REPORT_JSON) else { throw D3LiveError() }
    let report = try D3Report(json: reportBytes)
    var scene: ChartScene?
    if report.drawn, let cl2d = readOutput(D3_LIVE_OUTPUT_CL2D), !cl2d.isEmpty {
      scene = try ChartScene(cl2d: cl2d)
    }
    let svgText =
      svg ? readOutput(D3_LIVE_OUTPUT_SVG).map { String(decoding: $0, as: UTF8.self) } : nil
    return D3Render(scene: scene, report: report, svg: svgText)
  }

  /// Validates `code` and returns its `D3Report`.
  public static func validate(
    _ code: String, dataJson: String = "[]", width: UInt32 = 640, height: UInt32 = 400
  ) throws -> D3Report {
    try render(code, dataJson: dataJson, width: width, height: height, theme: .light).report
  }

  /// Runs a chart-live AI helper (`chart_live_ai::ffi_call`): JSON in, JSON out, no network.
  /// Ops: `select`, `edit_messages`, `repair_message`, `extract_code`, `check_constraints`,
  /// `build_request`, `parse_response`, `voice_setup`, `tool_action`.
  public static func aiCall(_ requestJson: String) -> String {
    var bytes = Array(requestJson.utf8)
    let len = bytes.count
    if bytes.isEmpty { bytes = [0] }
    var outLen = 0
    let ptr = bytes.withUnsafeBufferPointer { d3_live_ai_call($0.baseAddress, len, &outLen) }
    guard let ptr else { return #"{"error":"ai call failed"}"# }
    defer { d3_live_bytes_free(ptr, outLen) }
    return String(decoding: UnsafeBufferPointer(start: ptr, count: outLen), as: UTF8.self)
  }

  /// The report JSON (`ok`, `diagnostics`, `hits` with `datum`, `from`, `to`) for `code`.
  public static func reportJSON(
    _ code: String, dataJson: String = "[]", width: UInt32 = 640, height: UInt32 = 400
  ) -> String {
    var codeBytes = Array(code.utf8)
    let codeLen = codeBytes.count
    if codeBytes.isEmpty { codeBytes = [0] }
    var dataBytes = Array(dataJson.utf8)
    let dataLen = dataBytes.count
    if dataBytes.isEmpty { dataBytes = [0] }
    let resultPtr = codeBytes.withUnsafeBufferPointer { c in
      dataBytes.withUnsafeBufferPointer { d in
        d3_live_render(c.baseAddress, codeLen, d.baseAddress, dataLen, width, height, D3_LIVE_THEME_LIGHT)
      }
    }
    guard let result = resultPtr else { return #"{"ok":false}"# }
    defer { d3_live_result_free(result) }
    var n = 0
    guard let p = d3_live_result_data(result, D3_LIVE_OUTPUT_REPORT_JSON, &n) else { return #"{"ok":false}"# }
    return String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
  }

  /// Native library version string.
  public static var version: String { String(cString: d3_live_version()) }
}
