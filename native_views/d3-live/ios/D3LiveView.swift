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
import SwiftUI

#if canImport(D3LiveKernelsC)
  import D3LiveKernelsC
#endif

private let d3LiveModuleName = "@aether/d3-live"
private let d3LiveLimitsJSON =
  #"{"loopIterations":250000,"recursion":256,"stackSlots":262144,"callCeilingMs":1500,"loadCeilingMs":10000}"#
private let bundledIndexName = "aether_script_modules.json"
// The Boa-free native kernel extension (`d3-kernels`, C ABI v1 `d3_live_kernels.h`).
private let d3LiveKernelExtension = "d3-live"
// `core/src/script_modules.rs` `LOAD_CHUNKS_FUNCTION`.
private let d3LiveLoadChunks = "__aether_host__.loadChunks"
private let fallbackAssetNames = [
  "d3-live-engine.min.js",
  "d3_live_host_bridge.js",
]
private let fallbackChunkIDs = [
  "behaviors", "chromatic", "data", "delaunay", "force", "geo", "hierarchy",
]

private let d3LivePolicy = NativeViewPolicy(
  declaredCapabilities: ["scripts"],
  untrustedAllow: ["scripts"],
  untrustedBlocked: false,
  gatedProps: ["code": ["scripts"], "src": ["scripts"]]
)

/// Registers `@aether/d3-live` (`component: "D3Live"`).
public func registerD3Live() {
  NativeViews.register("D3Live", policy: d3LivePolicy) { scope in
    AnyView(D3LiveNativeView(scope: scope))
  }
}

private struct D3PickItem: Equatable {
  var id: String
  var kind: String
  var label: String
  var x: CGFloat
  var y: CGFloat
  var width: CGFloat
  var height: CGFloat
  var tooltip: String
  var datumJson: String
  var polygon: [CGFloat]
  var strokeSlop: CGFloat
  /// The engine node to target in dispatched events.
  var nodeId: String = ""
  /// An edge's endpoints (`kind == "edge"`), else empty.
  var from: String = ""
  var to: String = ""
  /// DOM event types the script listens for on this mark.
  var events: [String] = []

  /// Whether this is a target here: edges only with edge taps bound or script listeners.
  func interactive(edgeHits: Bool) -> Bool { kind != "edge" || edgeHits || !events.isEmpty }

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

private struct D3TooltipItem: Equatable {
  var visible: Bool
  var text: String
  var x: CGFloat
  var y: CGFloat
}

private struct D3CompiledFrame: Equatable {
  var ok: Bool
  var sceneId: String
  var ae2d: Data
  var width: CGFloat
  var height: CGFloat
  var picks: [D3PickItem]
  var hasZoomBehavior: Bool
  var hasBrushBehavior: Bool
  var activeTweenCount: Int
  var hasTimers: Bool
  var tooltip: D3TooltipItem?
  var hasDragBehavior = false
  var brushAxis = "x"
  var zoomTransform: (k: Double, x: Double, y: Double)?
  var brushSelectionJSON: String?

  static func == (a: D3CompiledFrame, b: D3CompiledFrame) -> Bool {
    a.ok == b.ok && a.sceneId == b.sceneId && a.ae2d == b.ae2d && a.picks == b.picks
      && a.activeTweenCount == b.activeTweenCount && a.hasTimers == b.hasTimers
      && a.tooltip == b.tooltip && a.brushSelectionJSON == b.brushSelectionJSON
  }
}

/// Parses `selectedMarks`: a JSON array or comma-separated ids.
func d3ParseSelectedMarks(_ raw: String?) -> [String] {
  let s = (raw ?? "").trimmingCharacters(in: .whitespaces)
  if s.isEmpty { return [] }
  if s.hasPrefix("["), let a = (try? JSONSerialization.jsonObject(with: Data(s.utf8))) as? [Any] {
    return a.compactMap { $0 as? String }.filter { !$0.isEmpty }
  }
  return s.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
}

/// The selection after activating `id`: toggles with `toggle` in multi-select, else replaces.
func d3SelectionAfter(_ current: [String], _ id: String, multi: Bool, toggle: Bool) -> [String] {
  guard multi && toggle else { return [id] }
  return current.contains(id) ? current.filter { $0 != id } : current + [id]
}

/// A brush selection for a drag from `a` to `b` (chart units) on `axis`.
func d3BrushSelection(_ axis: String, _ a: CGPoint, _ b: CGPoint) -> Any {
  let (x0, x1) = (Double(min(a.x, b.x)), Double(max(a.x, b.x)))
  let (y0, y1) = (Double(min(a.y, b.y)), Double(max(a.y, b.y)))
  switch axis {
  case "x": return [x0, x1]
  case "y": return [y0, y1]
  default: return [[x0, y0], [x1, y1]]
  }
}

private final class D3LiveHostedEngine: @unchecked Sendable {
  static let shared = D3LiveHostedEngine()

  private let lock = NSLock()
  private var moduleRegistered = false
  private var kernelsRegistered = false
  private var nextSeq: UInt64 = 1

  /// Registers the statically linked native Delaunay / contours kernels once. Without them the
  /// engine runs upstream D3 unaccelerated.
  private func ensureKernelsRegisteredLocked() {
    guard !kernelsRegistered else { return }
    #if canImport(D3LiveKernelsC)
      var count = 0
      guard let table = d3_live_kernels_table(&count), count > 0 else { return }
      let freePtr = unsafeBitCast(
        d3_live_kernel_free as @convention(c) (UnsafeMutablePointer<UInt8>?, Int) -> Void,
        to: UnsafeRawPointer.self
      )
      if (try? ScriptModules.registerKernelTable(
        extension: d3LiveKernelExtension,
        table: UnsafeRawPointer(table),
        count: count,
        abiVersion: d3_live_kernels_abi_version(),
        free: freePtr
      )) != nil {
        kernelsRegistered = true
      }
    #endif
  }

  func allocateSceneId() -> String {
    lock.lock()
    defer { lock.unlock() }
    let id = "d3_ios_\(nextSeq)"
    nextSeq += 1
    return id
  }

  func ensureModuleRegistered(bundle: Bundle = .main) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if moduleRegistered { return true }
    ensureKernelsRegisteredLocked()
    if tryRegisterFromStagedIndex(bundle: bundle) {
      moduleRegistered = true
      return true
    }
    for candidate in Bundle.allBundles where candidate !== bundle {
      if tryRegisterFromStagedIndex(bundle: candidate) {
        moduleRegistered = true
        return true
      }
    }
    guard let sources = loadFallbackSources(primaryBundle: bundle) else {
      return false
    }
    let chunks = loadFallbackChunks(primaryBundle: bundle)
    if !chunks.isEmpty {
      let sortedChunks = chunks.sorted { $0.key < $1.key }
      let srcPaths = sources.indices.map { "aether_script_modules/d3/\($0).js" }
      var chunksMap: [String: [String]] = [:]
      var allContents = sources
      for (chunkID, chunkSrc) in sortedChunks {
        chunksMap[chunkID] = ["aether_script_modules/d3/chunks/\(chunkID).js"]
        allContents.append(chunkSrc)
      }
      let limitsObj =
        (try? JSONSerialization.jsonObject(with: Data(d3LiveLimitsJSON.utf8))) ?? [:]
      let indexObj: [String: Any] = [
        "version": 1,
        "modules": [
          [
            "name": d3LiveModuleName,
            "sources": srcPaths,
            "chunks": chunksMap,
            "limits": limitsObj,
            "kernel_extensions": [d3LiveKernelExtension],
          ]
        ],
      ]
      if let data = try? JSONSerialization.data(withJSONObject: indexObj),
        let indexJSON = String(data: data, encoding: .utf8),
        (try? ScriptModules.registerIndex(indexJSON: indexJSON, contents: allContents)) != nil
      {
        moduleRegistered = true
        return true
      }
      return false
    }
    if (try? ScriptModules.register(
      name: d3LiveModuleName,
      sources: sources,
      limitsJSON: d3LiveLimitsJSON,
      kernelExtensions: [d3LiveKernelExtension]
    )) != nil {
      moduleRegistered = true
      return true
    }
    return false
  }

  func invoke(
    fnPath: String,
    args: [ScriptModules.Arg],
    scope: NativeViewScope,
    sceneId: String,
    reportErrors: Bool = true
  ) -> D3CompiledFrame? {
    guard ensureModuleRegistered() else { return nil }
    guard
      let value = try? ScriptModules.call(
        name: d3LiveModuleName,
        functionPath: fnPath,
        args: args
      ),
      case .bytes(let packet) = value,
      packet.count >= 4
    else {
      return nil
    }
    let b0 = Int(packet[packet.startIndex])
    let b1 = Int(packet[packet.startIndex + 1]) << 8
    let b2 = Int(packet[packet.startIndex + 2]) << 16
    let b3 = Int(packet[packet.startIndex + 3]) << 24
    let ae2dLen = b0 | b1 | b2 | b3
    guard ae2dLen >= 0, 4 + ae2dLen <= packet.count else { return nil }
    let ae2d = packet.subdata(in: (packet.startIndex + 4)..<(packet.startIndex + 4 + ae2dLen))
    let metaData = packet.subdata(in: (packet.startIndex + 4 + ae2dLen)..<packet.endIndex)
    guard let root = (try? JSONSerialization.jsonObject(with: metaData)) as? [String: Any] else {
      return nil
    }

    let diags = (root["diagnostics"] as? [[String: Any]]) ?? []
    for d in diags where reportErrors && (d["severity"] as? String ?? "error") == "error" {
      scope.dispatch(
        "onError",
        [
          ("code", .string(d["code"] as? String ?? "DL102")),
          ("message", .string(d["message"] as? String ?? "")),
          ("hint", .string(d["hint"] as? String ?? "")),
        ])
    }

    let emitted = (root["emitted"] as? [[String: Any]]) ?? []
    for e in emitted {
      let payloadStr: String
      if let rawP = e["payload"],
        JSONSerialization.isValidJSONObject(rawP),
        let pData = try? JSONSerialization.data(withJSONObject: rawP),
        let pText = String(data: pData, encoding: .utf8)
      {
        payloadStr = pText
      } else if let rawP = e["payload"] {
        payloadStr = "\(rawP)"
      } else {
        payloadStr = "null"
      }
      scope.dispatch(
        "onEmit",
        [
          ("name", .string(e["name"] as? String ?? "")),
          ("payload", .string(payloadStr)),
        ])
    }

    let ok = (root["ok"] as? Bool) ?? false
    guard ok, let scene = root["scene"] as? [String: Any] else { return nil }

    let rawPicks = (scene["picks"] as? [[String: Any]]) ?? []
    let picks: [D3PickItem] = rawPicks.map { p in
      let datumStr: String
      if let dVal = p["datum"],
        JSONSerialization.isValidJSONObject(dVal),
        let dData = try? JSONSerialization.data(withJSONObject: dVal),
        let dText = String(data: dData, encoding: .utf8)
      {
        datumStr = dText
      } else if let dVal = p["datum"], !(dVal is NSNull) {
        datumStr = "\(dVal)"
      } else {
        datumStr = ""
      }
      return D3PickItem(
        id: p["id"] as? String ?? "",
        kind: p["kind"] as? String ?? "mark",
        label: p["label"] as? String ?? "",
        x: CGFloat((p["x"] as? NSNumber)?.doubleValue ?? 0),
        y: CGFloat((p["y"] as? NSNumber)?.doubleValue ?? 0),
        width: CGFloat((p["width"] as? NSNumber)?.doubleValue ?? 0),
        height: CGFloat((p["height"] as? NSNumber)?.doubleValue ?? 0),
        tooltip: p["tooltip"] as? String ?? "",
        datumJson: datumStr,
        polygon: ((p["polygon"] as? [NSNumber]) ?? []).map { CGFloat($0.doubleValue) },
        strokeSlop: CGFloat((p["strokeSlop"] as? NSNumber)?.doubleValue ?? 0),
        nodeId: p["nodeId"] as? String ?? "",
        from: p["from"] as? String ?? "",
        to: p["to"] as? String ?? "",
        events: p["events"] as? [String] ?? []
      )
    }

    var hasZoom = false
    var hasBrush = false
    var hasDrag = false
    var brushAxis = "x"
    var zoom: (k: Double, x: Double, y: Double)?
    var brushJSON: String?
    let behaviors = (scene["behaviors"] as? [[String: Any]]) ?? []
    for b in behaviors {
      switch b["kind"] as? String ?? "" {
      case "zoom":
        hasZoom = true
        if let zt = b["zoomTransform"] as? [String: Any] {
          zoom = (
            (zt["k"] as? NSNumber)?.doubleValue ?? 1, (zt["x"] as? NSNumber)?.doubleValue ?? 0,
            (zt["y"] as? NSNumber)?.doubleValue ?? 0
          )
        }
      case "brush":
        hasBrush = true
        brushAxis = b["brushAxis"] as? String ?? "x"
        if let sel = b["selection"], !(sel is NSNull), JSONSerialization.isValidJSONObject(sel),
          let selData = try? JSONSerialization.data(withJSONObject: sel)
        {
          brushJSON = String(data: selData, encoding: .utf8)
        }
      case "drag":
        hasDrag = true
      default:
        break
      }
    }

    let tweensCount = ((scene["tweens"] as? [Any]) ?? []).count
    let hasTimers = (scene["hasTimers"] as? Bool) ?? false
    var tooltip: D3TooltipItem?
    if let tip = scene["tooltip"] as? [String: Any] {
      tooltip = D3TooltipItem(
        visible: (tip["visible"] as? Bool) ?? false,
        text: tip["text"] as? String ?? "",
        x: CGFloat((tip["x"] as? NSNumber)?.doubleValue ?? 0),
        y: CGFloat((tip["y"] as? NSNumber)?.doubleValue ?? 0)
      )
    }

    return D3CompiledFrame(
      ok: true,
      sceneId: sceneId,
      ae2d: ae2d,
      width: CGFloat((scene["width"] as? NSNumber)?.doubleValue ?? 640),
      height: CGFloat((scene["height"] as? NSNumber)?.doubleValue ?? 400),
      picks: picks,
      hasZoomBehavior: hasZoom,
      hasBrushBehavior: hasBrush,
      activeTweenCount: tweensCount,
      hasTimers: hasTimers,
      tooltip: tooltip,
      hasDragBehavior: hasDrag,
      brushAxis: brushAxis,
      zoomTransform: zoom,
      brushSelectionJSON: brushJSON
    )
  }

  func drop(_ sceneId: String) {
    guard moduleRegistered else { return }
    _ = try? ScriptModules.call(
      name: d3LiveModuleName,
      functionPath: "D3LiveHost.drop",
      args: [.string(sceneId)]
    )
  }

  /// Loads the specialist chunks `code` needs as top-level scripts with their own (load) budget
  /// (`D3LiveHost.missingChunks`, then `ScriptModules` `__aether_host__.loadChunks`).
  func prepare(code: String) {
    guard ensureModuleRegistered() else { return }
    guard
      case .json(let missing)? = try? ScriptModules.call(
        name: d3LiveModuleName,
        functionPath: "D3LiveHost.missingChunks",
        args: [.string(code)]
      ),
      missing != "[]"
    else { return }
    _ = try? ScriptModules.call(
      name: d3LiveModuleName,
      functionPath: d3LiveLoadChunks,
      args: [.json(missing)]
    )
  }

  private func tryRegisterFromStagedIndex(bundle: Bundle) -> Bool {
    guard
      let resourceURL = bundle.resourceURL,
      let indexData = try? Data(contentsOf: resourceURL.appendingPathComponent(bundledIndexName)),
      let indexText = String(data: indexData, encoding: .utf8),
      indexText.contains(d3LiveModuleName)
    else {
      return false
    }
    return (try? ScriptModules.registerBundled(bundle: bundle)) ?? false
  }

  private func loadFallbackSources(primaryBundle: Bundle) -> [String]? {
    let bundles = [primaryBundle] + Bundle.allBundles.filter { $0 !== primaryBundle }
    for bundle in bundles {
      guard let base = bundle.resourceURL else { continue }
      for subdir in ["aether_d3_live", ""] {
        let dir = subdir.isEmpty ? base : base.appendingPathComponent(subdir)
        var loaded: [String] = []
        for name in fallbackAssetNames {
          guard
            let data = try? Data(contentsOf: dir.appendingPathComponent(name)),
            let text = String(data: data, encoding: .utf8)
          else {
            loaded.removeAll()
            break
          }
          loaded.append(text)
        }
        if loaded.count == fallbackAssetNames.count {
          return loaded
        }
      }
    }
    return nil
  }

  private func loadFallbackChunks(primaryBundle: Bundle) -> [String: String] {
    let bundles = [primaryBundle] + Bundle.allBundles.filter { $0 !== primaryBundle }
    var out: [String: String] = [:]
    for bundle in bundles {
      guard let base = bundle.resourceURL else { continue }
      for subdir in ["aether_d3_live", ""] {
        let dir = subdir.isEmpty ? base : base.appendingPathComponent(subdir)
        for id in fallbackChunkIDs where out[id] == nil {
          let name = "d3-live-chunk-\(id).min.js"
          if let data = try? Data(contentsOf: dir.appendingPathComponent(name)),
            let text = String(data: data, encoding: .utf8)
          {
            out[id] = text
          }
        }
      }
    }
    return out
  }
}

@MainActor
private final class D3LiveModel: ObservableObject {
  @Published var currentFrame: D3CompiledFrame?
  @Published var selected: [String] = []
  @Published var focusedId: String?
  @Published var hoveredId: String?
  let sceneId = D3LiveHostedEngine.shared.allocateSceneId()
  private var lastKey = ""
  private var lastSelectionProp: String?
  private var animating = false

  func update(scope: NativeViewScope, isDark: Bool) {
    let props = scope.props
    let selectionProp = props.string("selectedMarks")
    if selectionProp != lastSelectionProp {
      lastSelectionProp = selectionProp
      selected = d3ParseSelectedMarks(selectionProp)
    }
    let code = props.string("code") ?? ""
    guard !code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      scope.hasCapability("scripts")
    else {
      currentFrame = nil
      return
    }
    let dataRaw = props.string("data") ?? ""
    let stateRaw = props.string("state") ?? ""
    let width = props.number("width") ?? 640
    let height = props.number("height") ?? 400
    let theme = isDark ? "dark" : "light"
    let streaming = props.bool("streaming") == true
    let key = "\(code)|\(dataRaw)|\(stateRaw)|\(width)|\(height)|\(theme)|\(scope.isTrusted)"
    guard key != lastKey else { return }
    lastKey = key

    var payload: [String: Any] = [
      "sceneId": sceneId,
      "code": code,
      "width": width,
      "height": height,
      "theme": theme,
      "trusted": scope.isTrusted,
      "currentColor": isDark ? 0xFFFA_FAFA : 0xFF18_181B,
    ]
    if !dataRaw.isEmpty { payload["data"] = dataRaw }
    if !stateRaw.isEmpty { payload["state"] = stateRaw }
    guard
      let jsonData = try? JSONSerialization.data(withJSONObject: payload),
      let reqStr = String(data: jsonData, encoding: .utf8)
    else { return }

    // Load the chunks the script needs as top-level scripts with their own budget, so a cold
    // chunk load never runs inside, or eats into, the chart's call. Failures surface from
    // `compile` as a DL305 diagnostic.
    D3LiveHostedEngine.shared.prepare(code: code)
    // Atomic swap: a failed compile keeps the last good frame (and, while streaming, stays quiet).
    if let next = D3LiveHostedEngine.shared.invoke(
      fnPath: "D3LiveHost.compile",
      args: [.string(reqStr)],
      scope: scope,
      sceneId: sceneId,
      reportErrors: !streaming
    ) {
      currentFrame = next
      animate(scope: scope)
    }
  }

  @discardableResult
  func dispatchEvent(_ eventObj: [String: Any], scope: NativeViewScope) -> D3CompiledFrame? {
    guard
      let data = try? JSONSerialization.data(withJSONObject: eventObj),
      let text = String(data: data, encoding: .utf8)
    else { return nil }
    guard
      let next = D3LiveHostedEngine.shared.invoke(
        fnPath: "D3LiveHost.dispatch",
        args: [.string(sceneId), .string(text)],
        scope: scope,
        sceneId: sceneId
      )
    else { return nil }
    if !next.ae2d.isEmpty {
      currentFrame = next
    } else if var prev = currentFrame {
      prev.picks = next.picks
      prev.tooltip = next.tooltip
      prev.activeTweenCount = next.activeTweenCount
      prev.hasTimers = next.hasTimers
      prev.zoomTransform = next.zoomTransform ?? prev.zoomTransform
      prev.brushSelectionJSON = next.brushSelectionJSON ?? prev.brushSelectionJSON
      currentFrame = prev
    }
    animate(scope: scope)
    return next
  }

  /// Steps transitions and timers until they finish.
  func animate(scope: NativeViewScope) {
    guard !animating, let f = currentFrame, f.activeTweenCount > 0 || f.hasTimers else { return }
    animating = true
    Task { @MainActor in
      var last = Date()
      while let f = currentFrame, f.activeTweenCount > 0 || f.hasTimers {
        try? await Task.sleep(nanoseconds: 16_000_000)
        let now = Date()
        let dt = min(max(now.timeIntervalSince(last) * 1000, 1), 50)
        last = now
        guard
          let next = D3LiveHostedEngine.shared.invoke(
            fnPath: "D3LiveHost.step", args: [.string(sceneId), .number(dt)], scope: scope,
            sceneId: sceneId)
        else { break }
        if !next.ae2d.isEmpty {
          currentFrame = next
        } else if var prev = currentFrame {
          prev.activeTweenCount = next.activeTweenCount
          prev.hasTimers = next.hasTimers
          currentFrame = prev
        }
      }
      animating = false
    }
  }

  static func hitTest(_ picks: [D3PickItem], x: CGFloat, y: CGFloat) -> D3PickItem? {
    var best: D3PickItem?
    var bestRank = Int.max
    var bestArea = CGFloat.infinity
    for hit in picks {
      guard let area = hit.area(at: x, y) else { continue }
      let rank = hit.kind == "edge" ? 1 : (hit.kind == "subgraph" ? 2 : 0)
      if rank < bestRank || (rank == bestRank && area <= bestArea * 4) {
        best = hit
        bestRank = rank
        bestArea = area
      }
    }
    return best
  }
}

private struct D3LiveNativeView: View {
  let scope: NativeViewScope
  @StateObject private var model = D3LiveModel()
  @Environment(\.colorScheme) private var colorScheme
  @State private var viewZoom: CGFloat = 1
  @State private var viewPan: CGSize = .zero
  @State private var gestureStart: CGPoint?
  @State private var gestureLast: CGPoint?
  @State private var dragTarget: String?
  @State private var lastMagnification: CGFloat = 1

  private var edgeHits: Bool { scope.hasAction("onEdgeClick") }
  private var multiSelect: Bool { scope.props.bool("multiSelect") == true }
  private var selectable: Bool {
    scope.props.bool("selectable") == true || multiSelect || scope.hasAction("onSelect")
  }

  private func resolveDark(_ scheme: ColorScheme) -> Bool {
    let raw = (scope.props.string("theme") ?? "auto").trimmingCharacters(in: .whitespaces)
      .lowercased()
    switch raw {
    case "dark": return true
    case "light": return false
    default: return scheme == .dark
    }
  }

  var body: some View {
    let isDark = resolveDark(colorScheme)
    Group {
      if let frame = model.currentFrame, !frame.ae2d.isEmpty {
        chartCanvas(frame: frame, isDark: isDark)
      } else {
        scope.fallback()
      }
    }
    .onAppear { model.update(scope: scope, isDark: isDark) }
    .onChange(of: scope.props.raw) { _, _ in model.update(scope: scope, isDark: isDark) }
    .onChange(of: colorScheme) { _, next in model.update(scope: scope, isDark: resolveDark(next)) }
    .onDisappear { D3LiveHostedEngine.shared.drop(model.sceneId) }
  }

  private func pickEvent(_ hit: D3PickItem, datum: Bool = true) -> [(String, InteractionEvent.Value)] {
    var ev: [(String, InteractionEvent.Value)] = [
      ("id", .string(hit.id)), ("kind", .string(hit.kind)), ("label", .string(hit.label)),
      ("tooltip", .string(hit.tooltip)), ("from", .string(hit.from)), ("to", .string(hit.to)),
    ]
    if datum { ev.append(("datum", .string(hit.datumJson))) }
    return ev
  }

  private func setSelection(_ next: [String], source: String) {
    guard next != model.selected else { return }
    model.selected = next
    let ids =
      (try? JSONSerialization.data(withJSONObject: next)).flatMap { String(data: $0, encoding: .utf8) }
      ?? "[]"
    scope.dispatch(
      "onSelect",
      [("ids", .string(ids)), ("primaryId", .string(next.last ?? "")), ("source", .string(source))])
  }

  private func activate(_ hit: D3PickItem, toggle: Bool, source: String) {
    let edge = hit.kind == "edge" && edgeHits
    scope.dispatch(edge ? "onEdgeClick" : "onMarkClick", pickEvent(hit))
    if selectable {
      setSelection(d3SelectionAfter(model.selected, hit.id, multi: multiSelect, toggle: toggle), source: source)
    }
  }

  private func fireZoom(_ f: D3CompiledFrame?) {
    guard let z = f?.zoomTransform ?? model.currentFrame?.zoomTransform else { return }
    scope.dispatch("onZoom", [("k", .number(z.k)), ("x", .number(z.x)), ("y", .number(z.y))])
  }

  @ViewBuilder
  private func chartCanvas(frame: D3CompiledFrame, isDark: Bool) -> some View {
    GeometryReader { geo in
      let w = max(geo.size.width, 1)
      let h = max(geo.size.height, 1)
      let cw = max(frame.width, 1)
      let ch = max(frame.height, 1)
      let fit = max(min(w / cw, h / ch), 0.001)
      let scale = fit * viewZoom
      let tx = (w - cw * fit) * 0.5 + viewPan.width
      let ty = (h - ch * fit) * 0.5 + viewPan.height
      let toChart = { (p: CGPoint) in CGPoint(x: (p.x - tx) / scale, y: (p.y - ty) / scale) }
      let ringColor = isDark ? Color(red: 0.38, green: 0.65, blue: 0.98) : Color(red: 0.15, green: 0.39, blue: 0.92)

      ZStack(alignment: .topLeading) {
        Canvas { ctx, _ in
          var layer = ctx
          layer.translateBy(x: tx, y: ty)
          layer.scaleBy(x: scale, y: scale)
          Ae2dCanvasPlayer.render(data: frame.ae2d, in: &layer)
          drawRings(&layer, frame: frame, scale: scale, color: ringColor)
        }
        .contentShape(Rectangle())
        .gesture(
          SpatialTapGesture()
            .onEnded { tap in
              let p = toChart(tap.location)
              model.dispatchEvent(["type": "click", "x": p.x, "y": p.y], scope: scope)
              if let hit = D3LiveModel.hitTest(frame.picks, x: p.x, y: p.y),
                hit.interactive(edgeHits: edgeHits)
              {
                model.focusedId = hit.id
                activate(hit, toggle: false, source: "pointer")
              } else if selectable && !model.selected.isEmpty {
                setSelection([], source: "pointer")
              }
            }
        )
        .simultaneousGesture(dragGesture(frame: frame, scale: scale, toChart: toChart))
        .simultaneousGesture(magnifyGesture(frame: frame, scale: scale))
        .onContinuousHover { phase in
          switch phase {
          case .active(let loc):
            let p = toChart(loc)
            let hit = D3LiveModel.hitTest(frame.picks, x: p.x, y: p.y).flatMap {
              $0.interactive(edgeHits: edgeHits) ? $0 : nil
            }
            guard hit?.id != model.hoveredId else { return }
            model.hoveredId = hit?.id
            if let hit {
              model.dispatchEvent(["type": "pointermove", "x": p.x, "y": p.y], scope: scope)
              scope.dispatch("onMarkHover", pickEvent(hit, datum: false))
            } else {
              scope.dispatch(
                "onMarkHover",
                [("id", .string("")), ("kind", .string("")), ("label", .string("")), ("tooltip", .string("")),
                 ("from", .string("")), ("to", .string(""))])
            }
          case .ended:
            if model.hoveredId != nil {
              model.hoveredId = nil
            }
          }
        }

        // VoiceOver: one element per target, where it is drawn.
        if scope.hasAction("onMarkClick") || edgeHits || selectable {
          ForEach(frame.picks.filter { $0.interactive(edgeHits: edgeHits) }, id: \.id) { hit in
            let base = !hit.tooltip.isEmpty ? hit.tooltip : (!hit.label.isEmpty ? hit.label : hit.id)
            let desc = hit.kind == "edge" && !hit.from.isEmpty ? "\(base), \(hit.from) to \(hit.to)" : base
            Color.clear
              .frame(width: max(hit.width * scale, 1), height: max(hit.height * scale, 1))
              .accessibilityElement()
              .accessibilityLabel(desc)
              .accessibilityAddTraits(model.selected.contains(hit.id) ? [.isButton, .isSelected] : .isButton)
              .accessibilityAction {
                model.focusedId = hit.id
                model.dispatchEvent(["type": "click", "targetId": hit.nodeId], scope: scope)
                activate(hit, toggle: multiSelect, source: "keyboard")
              }
              .offset(x: tx + hit.x * scale, y: ty + hit.y * scale)
              .allowsHitTesting(false)
          }
        }

        if let tip = frame.tooltip, tip.visible, !tip.text.isEmpty {
          Text(tip.text)
            .font(.system(size: 11))
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(isDark ? Color.black.opacity(0.88) : Color.white.opacity(0.94))
            .cornerRadius(6)
            .offset(
              x: min(max(tx + tip.x * scale, 4), max(4, w - 140)),
              y: min(max(ty + tip.y * scale, 4), max(4, h - 32))
            )
            .allowsHitTesting(false)
        }
      }
    }
    .frame(minWidth: max(frame.width, 1), minHeight: max(frame.height, 1))
    .clipped()
  }

  /// Selection (solid) and focus (dashed) rings that follow each target's outline.
  private func drawRings(_ ctx: inout GraphicsContext, frame: D3CompiledFrame, scale: CGFloat, color: Color) {
    let w = 2 / scale
    func ring(_ hit: D3PickItem, focus: Bool) {
      let v = hit.polygon
      let n = v.count - v.count % 2
      let open = hit.strokeSlop > 0
      let style = StrokeStyle(
        lineWidth: open && !focus ? w * 2 : w, lineCap: .round, lineJoin: .round,
        dash: focus ? [4 * w, 3 * w] : [])
      if n >= (open ? 4 : 6) {
        var path = Path()
        path.move(to: CGPoint(x: v[0], y: v[1]))
        for i in stride(from: 2, to: n, by: 2) { path.addLine(to: CGPoint(x: v[i], y: v[i + 1])) }
        if !open {
          path.closeSubpath()
          if !focus { ctx.fill(path, with: .color(color.opacity(0.12))) }
        }
        ctx.stroke(path, with: .color(open && !focus ? color.opacity(0.7) : color), style: style)
      } else {
        let pad = 2 / scale
        let r = CGRect(x: hit.x - pad, y: hit.y - pad, width: hit.width + 2 * pad, height: hit.height + 2 * pad)
        if !focus { ctx.fill(Path(r), with: .color(color.opacity(0.12))) }
        ctx.stroke(Path(r), with: .color(color), style: style)
      }
    }
    for id in model.selected {
      if let hit = frame.picks.first(where: { $0.id == id }) { ring(hit, focus: false) }
    }
    if let id = model.focusedId, let hit = frame.picks.first(where: { $0.id == id }) { ring(hit, focus: true) }
  }

  private func dragGesture(frame: D3CompiledFrame, scale: CGFloat, toChart: @escaping (CGPoint) -> CGPoint)
    -> some Gesture
  {
    DragGesture(minimumDistance: 4)
      .onChanged { value in
        let p = toChart(value.location)
        if gestureStart == nil {
          let s = toChart(value.startLocation)
          gestureStart = s
          gestureLast = s
          if frame.hasDragBehavior {
            dragTarget = D3LiveModel.hitTest(frame.picks, x: s.x, y: s.y)?.nodeId
            var ev: [String: Any] = ["type": "dragstart", "x": s.x, "y": s.y]
            if let t = dragTarget { ev["targetId"] = t }
            model.dispatchEvent(ev, scope: scope)
          }
        }
        let last = gestureLast ?? p
        if frame.hasDragBehavior {
          var ev: [String: Any] = ["type": "drag", "x": p.x, "y": p.y, "dx": p.x - last.x, "dy": p.y - last.y]
          if let t = dragTarget { ev["targetId"] = t }
          model.dispatchEvent(ev, scope: scope)
        } else if frame.hasBrushBehavior, let s = gestureStart {
          let sel = d3BrushSelection(frame.brushAxis, s, p)
          if model.dispatchEvent(["type": "brush", "selection": sel], scope: scope) != nil,
            let data = try? JSONSerialization.data(withJSONObject: sel),
            let text = String(data: data, encoding: .utf8)
          {
            scope.dispatch("onBrush", [("selection", .string(text))])
          }
        } else if frame.hasZoomBehavior {
          let next = model.dispatchEvent(
            ["type": "zoom", "dk": 1, "dx": p.x - last.x, "dy": p.y - last.y], scope: scope)
          fireZoom(next)
        } else if scope.props.bool("panZoom") == true {
          viewPan.width += (p.x - last.x) * scale
          viewPan.height += (p.y - last.y) * scale
        }
        gestureLast = p
      }
      .onEnded { value in
        if frame.hasDragBehavior, let last = gestureLast {
          var ev: [String: Any] = ["type": "dragend", "x": last.x, "y": last.y]
          if let t = dragTarget { ev["targetId"] = t }
          model.dispatchEvent(ev, scope: scope)
        }
        gestureStart = nil
        gestureLast = nil
        dragTarget = nil
      }
  }

  private func magnifyGesture(frame: D3CompiledFrame, scale: CGFloat) -> some Gesture {
    MagnificationGesture()
      .onChanged { m in
        let dk = m / lastMagnification
        lastMagnification = m
        if frame.hasZoomBehavior {
          fireZoom(model.dispatchEvent(["type": "zoom", "dk": dk], scope: scope))
        } else if scope.props.bool("panZoom") == true {
          viewZoom = min(max(viewZoom * dk, 1), 8)
        }
      }
      .onEnded { _ in lastMagnification = 1 }
  }
}
