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

/// A color: `0xAARRGGBB`, with the theme token it came from (`mermaid-node-bg`), if any.
public struct ScenePaint: Equatable, Sendable {
  public var argb: UInt32
  public var token: String?
}

/// One absolute path segment; arcs are already cubics.
public enum SceneSegment: Equatable, Sendable {
  case move(Float, Float)
  case line(Float, Float)
  case quad(Float, Float, Float, Float)
  case cubic(Float, Float, Float, Float, Float, Float)
  case close
}

/// Horizontal text alignment around the anchor point.
public enum SceneTextAnchor: UInt8, Sendable {
  case start = 0
  case middle = 1
  case end = 2
}

/// A drawing primitive, in scene units.
public enum SceneItem: Equatable, Sendable {
  case rect(
    id: String, x: Float, y: Float, width: Float, height: Float, radius: Float,
    fill: ScenePaint?, stroke: ScenePaint?, strokeWidth: Float)
  case line(
    id: String, x1: Float, y1: Float, x2: Float, y2: Float, stroke: ScenePaint?, width: Float,
    dash: [Float])
  case circle(
    id: String, cx: Float, cy: Float, r: Float, fill: ScenePaint?, stroke: ScenePaint?,
    strokeWidth: Float)
  case path(
    id: String, fill: ScenePaint?, stroke: ScenePaint?, strokeWidth: Float, dash: [Float],
    roundCap: Bool, roundJoin: Bool, segments: [SceneSegment])
  case text(SceneText)
}

/// A text run. `y` is its vertical middle.
public struct SceneText: Equatable, Sendable {
  public var id: String
  public var x: Float
  public var y: Float
  public var size: Float
  public var weight: Int
  public var anchor: SceneTextAnchor
  public var italic: Bool
  public var underline: Bool
  /// Degrees clockwise around `(x, y)`, or nil.
  public var rotate: Float?
  public var fill: ScenePaint?
  public var text: String
  public var family: String
}

/// A tappable region: what the author called it and where it is, in scene units.
///
/// The bounds are always set (they are the accessibility frame). Non-rectangular targets (pie
/// slices, diamonds) also carry an exact outline, following `chart-scene/src/hit.rs`.
public struct HitTarget: Equatable, Sendable, Identifiable {
  /// `node`, `subgraph`, `participant`, `message`, `state`, `class`, `entity`, `slice`, ...
  public var kind: String
  /// The id the author wrote (`Client`).
  public var id: String
  public var label: String
  public var x: Float
  public var y: Float
  public var width: Float
  public var height: Float
  /// From `click Id callback`.
  public var callback: String?
  /// From `click Id "tooltip"`.
  public var tooltip: String?
  /// The exact outline as `[x0, y0, x1, y1, ...]`: a closed polygon (3+ vertices), or with a
  /// positive `strokeSlop` an open polyline (2+ vertices). Empty when the bounds are the shape.
  public var polygon: [Float]
  /// When positive, `polygon` is an open polyline that hits within this distance.
  public var strokeSlop: Float
  /// An edge's source node id (`[*]` for a state diagram's start or end); nil otherwise.
  public var from: String?
  /// An edge's target node id.
  public var to: String?

  public init(
    kind: String, id: String, label: String, x: Float, y: Float, width: Float, height: Float,
    callback: String? = nil, tooltip: String? = nil, polygon: [Float] = [], strokeSlop: Float = 0,
    from: String? = nil, to: String? = nil
  ) {
    self.kind = kind
    self.id = id
    self.label = label
    self.x = x
    self.y = y
    self.width = width
    self.height = height
    self.callback = callback
    self.tooltip = tooltip
    self.polygon = polygon
    self.strokeSlop = strokeSlop
    self.from = from
    self.to = to
  }

  private var isPolyline: Bool { strokeSlop > 0 && polygon.count >= 4 && polygon.count % 2 == 0 }
  private var isPolygon: Bool { !(strokeSlop > 0) && polygon.count >= 6 && polygon.count % 2 == 0 }

  /// Whether `(px, py)` hits: inside the bounds, then inside the outline if there is one.
  public func contains(_ px: Float, _ py: Float) -> Bool {
    guard px >= x && px <= x + width && py >= y && py <= y + height else { return false }
    if isPolyline { return nearPolyline(px, py) }
    if isPolygon { return inPolygon(px, py) }
    return true
  }

  /// Its size for choosing among overlapping targets: outline area, else `width * height`.
  public var area: Float {
    let a: Float
    if isPolyline {
      a = polylineLength() * 2 * strokeSlop
    } else if isPolygon {
      a = polygonArea()
    } else {
      a = 0
    }
    return a > 0 ? a : width * height
  }

  /// The even-odd rule, casting a ray toward +x.
  private func inPolygon(_ px: Float, _ py: Float) -> Bool {
    let n = polygon.count / 2
    var inside = false
    var j = n - 1
    for i in 0..<n {
      let (xi, yi, xj, yj) = (
        polygon[2 * i], polygon[2 * i + 1], polygon[2 * j], polygon[2 * j + 1]
      )
      if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi { inside.toggle() }
      j = i
    }
    return inside
  }

  private func nearPolyline(_ px: Float, _ py: Float) -> Bool {
    let slop2 = strokeSlop * strokeSlop
    for i in 0..<(polygon.count / 2 - 1) {
      let (x1, y1) = (polygon[2 * i], polygon[2 * i + 1])
      let (dx, dy) = (polygon[2 * i + 2] - x1, polygon[2 * i + 3] - y1)
      let len2 = dx * dx + dy * dy
      let t = len2 > 0 ? min(max(((px - x1) * dx + (py - y1) * dy) / len2, 0), 1) : 0
      let (qx, qy) = (x1 + t * dx - px, y1 + t * dy - py)
      if qx * qx + qy * qy <= slop2 { return true }
    }
    return false
  }

  private func polygonArea() -> Float {
    let n = polygon.count / 2
    var twice: Float = 0
    var j = n - 1
    for i in 0..<n {
      twice += polygon[2 * j] * polygon[2 * i + 1] - polygon[2 * i] * polygon[2 * j + 1]
      j = i
    }
    return abs(twice / 2)
  }

  private func polylineLength() -> Float {
    var len: Float = 0
    for i in 0..<(polygon.count / 2 - 1) {
      let dx = polygon[2 * i + 2] - polygon[2 * i]
      let dy = polygon[2 * i + 3] - polygon[2 * i + 1]
      len += (dx * dx + dy * dy).squareRoot()
    }
    return len
  }

  /// Whether it groups other targets (taps prefer what is inside).
  public var isGroup: Bool { kind == "subgraph" }

  /// Tap priority: nodes (and everything else) 0, edges 1, groups 2; lower wins.
  public var rank: Int {
    switch kind {
    case "edge": return 1
    case "subgraph": return 2
    default: return 0
    }
  }
}

/// Why a `CL2D` buffer could not be read.
public enum CL2DError: Error, Equatable {
  case badMagic
  case unsupportedVersion(UInt16)
  case truncated
  case badString
  case badTag(UInt8)
}

/// A decoded `CL2D` scene (see `chart-scene/src/cl2d.rs`): size, viewBox, items and hit index.
public struct ChartScene: Equatable, Sendable {
  /// The `CL2D` version this decoder follows; it also reads versions 1 and 2.
  public static let version: UInt16 = 3

  public var width: Float
  public var height: Float
  /// `[minX, minY, width, height]`.
  public var viewBox: [Float]
  public var items: [SceneItem]
  public var hits: [HitTarget]

  /// Decodes `CL2D`.
  public init(cl2d data: Data) throws {
    var r = CL2DReader(bytes: [UInt8](data))
    self = try r.scene()
  }

  /// A scene from its parts (decoders and tests).
  public init(
    width: Float, height: Float, viewBox: [Float], items: [SceneItem], hits: [HitTarget]
  ) {
    self.width = width
    self.height = height
    self.viewBox = viewBox
    self.items = items
    self.hits = hits
  }

  /// The target at scene point `(x, y)`: nodes beat edges beat groups, then the smallest (by
  /// outline area), then the last (topmost in paint order).
  public func hitTest(_ x: Float, _ y: Float) -> HitTarget? {
    var best: HitTarget?
    for h in hits where h.contains(x, y) {
      if let b = best, b.rank < h.rank || (b.rank == h.rank && b.area < h.area) {
        continue
      }
      best = h
    }
    return best
  }
}

private struct CL2DReader {
  let bytes: [UInt8]
  var i = 0
  var strings: [String] = []

  init(bytes: [UInt8]) { self.bytes = bytes }

  mutating func take(_ n: Int) throws -> ArraySlice<UInt8> {
    guard n >= 0, bytes.count - i >= n else { throw CL2DError.truncated }
    defer { i += n }
    return bytes[i..<i + n]
  }

  mutating func u8() throws -> UInt8 { try take(1).first! }

  mutating func u16() throws -> UInt16 {
    let s = try take(2)
    return UInt16(s[s.startIndex]) | UInt16(s[s.startIndex + 1]) << 8
  }

  mutating func u32() throws -> UInt32 {
    let s = try take(4)
    var v: UInt32 = 0
    for (k, b) in s.enumerated() { v |= UInt32(b) << (8 * UInt32(k)) }
    return v
  }

  mutating func count() throws -> Int {
    let n = Int(try u32())
    // Every counted thing takes at least one byte: a larger count is corrupt.
    guard n <= bytes.count - i else { throw CL2DError.truncated }
    return n
  }

  mutating func f32() throws -> Float { Float(bitPattern: try u32()) }

  mutating func str() throws -> String {
    let k = Int(try u32())
    guard k < strings.count else { throw CL2DError.badString }
    return strings[k]
  }

  mutating func optStr() throws -> String? {
    let k = try u32()
    if k == UInt32.max { return nil }
    guard Int(k) < strings.count else { throw CL2DError.badString }
    return strings[Int(k)]
  }

  mutating func paint() throws -> ScenePaint? {
    guard try u8() != 0 else { return nil }
    let argb = try u32()
    return ScenePaint(argb: argb, token: try optStr())
  }

  mutating func dash() throws -> [Float] {
    let n = Int(try u8())
    return try (0..<n).map { _ in try f32() }
  }

  mutating func scene() throws -> ChartScene {
    guard Array(try take(4)) == Array("CL2D".utf8) else { throw CL2DError.badMagic }
    let version = try u16()
    guard (1...ChartScene.version).contains(version) else {
      throw CL2DError.unsupportedVersion(version)
    }
    _ = try u16()  // flags
    let width = try f32()
    let height = try f32()
    let viewBox = [try f32(), try f32(), try f32(), try f32()]
    let nStrings = try count()
    strings.reserveCapacity(nStrings)
    for _ in 0..<nStrings {
      let len = try count()
      guard let s = String(bytes: try take(len), encoding: .utf8) else {
        throw CL2DError.badString
      }
      strings.append(s)
    }
    let items = try (0..<(try count())).map { _ in try item() }
    let hits = try (0..<(try count())).map { _ -> HitTarget in
      let kind = try str()
      let id = try str()
      let label = try str()
      var hit = HitTarget(
        kind: kind, id: id, label: label, x: try f32(), y: try f32(), width: try f32(),
        height: try f32(), callback: try optStr(), tooltip: try optStr())
      if version >= 2 {
        hit.strokeSlop = try f32()
        let n = Int(try u16())
        // Each float takes four bytes: a larger count is corrupt.
        guard 4 * n <= bytes.count - i else { throw CL2DError.truncated }
        hit.polygon = try (0..<n).map { _ in try f32() }
      }
      if version >= 3 {
        hit.from = try optStr()
        hit.to = try optStr()
      }
      return hit
    }
    return ChartScene(width: width, height: height, viewBox: viewBox, items: items, hits: hits)
  }

  mutating func item() throws -> SceneItem {
    let tag = try u8()
    let id = try str()
    switch tag {
    case 1:
      return .rect(
        id: id, x: try f32(), y: try f32(), width: try f32(), height: try f32(),
        radius: try f32(), fill: try paint(), stroke: try paint(), strokeWidth: try f32())
    case 2:
      return .line(
        id: id, x1: try f32(), y1: try f32(), x2: try f32(), y2: try f32(), stroke: try paint(),
        width: try f32(), dash: try dash())
    case 3:
      return .circle(
        id: id, cx: try f32(), cy: try f32(), r: try f32(), fill: try paint(),
        stroke: try paint(), strokeWidth: try f32())
    case 4:
      let fill = try paint()
      let stroke = try paint()
      let width = try f32()
      let dash = try dash()
      let caps = try u8()
      let segments = try (0..<(try count())).map { _ in try segment() }
      return .path(
        id: id, fill: fill, stroke: stroke, strokeWidth: width, dash: dash,
        roundCap: caps & 1 != 0, roundJoin: caps & 2 != 0, segments: segments)
    case 5:
      let x = try f32()
      let y = try f32()
      let size = try f32()
      let weight = Int(try u16())
      let anchor = SceneTextAnchor(rawValue: try u8()) ?? .start
      let style = try u8()
      let rotate = try f32()
      let fill = try paint()
      return .text(
        SceneText(
          id: id, x: x, y: y, size: size, weight: weight, anchor: anchor,
          italic: style & 1 != 0, underline: style & 2 != 0,
          rotate: style & 4 != 0 ? rotate : nil, fill: fill, text: try str(),
          family: try str()))
    default:
      throw CL2DError.badTag(tag)
    }
  }

  mutating func segment() throws -> SceneSegment {
    switch try u8() {
    case 1: return .move(try f32(), try f32())
    case 2: return .line(try f32(), try f32())
    case 3: return .quad(try f32(), try f32(), try f32(), try f32())
    case 4: return .cubic(try f32(), try f32(), try f32(), try f32(), try f32(), try f32())
    case 5: return .close
    case let op: throw CL2DError.badTag(op)
    }
  }
}

/// Maps between a view and a scene drawn into it: fit-to-view (centered) times the user's zoom,
/// plus the user's pan in view points.
public struct SceneViewport: Equatable, Sendable {
  public static let minZoom: Float = 0.5
  public static let maxZoom: Float = 8

  public var viewWidth: Float
  public var viewHeight: Float
  public var viewBox: [Float]
  public var zoom: Float = 1
  public var panX: Float = 0
  public var panY: Float = 0

  public init(
    viewWidth: Float, viewHeight: Float, viewBox: [Float], zoom: Float = 1, panX: Float = 0,
    panY: Float = 0
  ) {
    self.viewWidth = viewWidth
    self.viewHeight = viewHeight
    self.viewBox = viewBox
    self.zoom = zoom
    self.panX = panX
    self.panY = panY
  }

  /// View points per scene unit.
  public var scale: Float {
    let fit = min(viewWidth / viewBox[2], viewHeight / viewBox[3])
    return fit.isFinite && fit > 0 ? fit * zoom : zoom
  }

  public var originX: Float { (viewWidth - viewBox[2] * scale) / 2 + panX }
  public var originY: Float { (viewHeight - viewBox[3] * scale) / 2 + panY }

  public func toScene(_ vx: Float, _ vy: Float) -> (Float, Float) {
    (viewBox[0] + (vx - originX) / scale, viewBox[1] + (vy - originY) / scale)
  }

  public func toView(_ sx: Float, _ sy: Float) -> (Float, Float) {
    (originX + (sx - viewBox[0]) * scale, originY + (sy - viewBox[1]) * scale)
  }

  /// Zooms by `factor` around view point `(fx, fy)`, which stays put.
  public func zoomed(by factor: Float, around fx: Float, _ fy: Float) -> SceneViewport {
    let (sx, sy) = toScene(fx, fy)
    var next = self
    next.zoom = min(Self.maxZoom, max(Self.minZoom, zoom * factor))
    let (nx, ny) = next.toView(sx, sy)
    next.panX += fx - nx
    next.panY += fy - ny
    return next
  }
}

/// Dark values of the `mermaid-*` and `chart-*` tokens, for scenes rendered with CSS variables.
public enum DarkTokens {
  public static let argb: [String: UInt32] = [
    "mermaid-card-bg": 0xFF18_181B,
    "mermaid-card-border": 0xFF3F_3F46,
    "mermaid-header-text": 0xFFD8_D8DB,
    "mermaid-subgraph-bg": 0xFF23_2326,
    "mermaid-subgraph-border": 0xFF45_4548,
    "mermaid-subgraph-text": 0xFF9F_9FA2,
    "mermaid-node-bg": 0xFF1F_1F22,
    "mermaid-node-border": 0xFF45_4548,
    "mermaid-participant-border": 0xFF52_525B,
    "mermaid-lifeline": 0xFF3F_3F46,
    "mermaid-node-text": 0xFFFA_FAFA,
    "mermaid-edge-stroke": 0xFF89_898B,
    "mermaid-edge-label-text": 0xFF9F_9FA2,
    "mermaid-message-label-text": 0xFF9F_9FA2,
    "mermaid-fallback-text": 0xFF9F_9FA2,
    "mermaid-inner-stroke": 0xFF33_3336,
    "mermaid-faint-text": 0xFF51_5153,
    "mermaid-key-badge-bg": 0xFF2E_2E31,
    // D3-Live `theme` tokens (`theme="auto"` / `css-vars`; see `packages/d3-live/src/theme.ts`).
    "chart-bg": 0xFF18_181B,
    "chart-text": 0xFFFA_FAFA,
    "chart-muted": 0xFFA1_A1AA,
    "chart-grid": 0xFF3F_3F46,
    "chart-axis": 0xFFA1_A1AA,
    "chart-accent": 0xFF60_A5FA,
    "chart-palette-0": 0xFF60_A5FA,
    "chart-palette-1": 0xFFFB_923C,
    "chart-palette-2": 0xFF4A_DE80,
    "chart-palette-3": 0xFFF8_7171,
    "chart-palette-4": 0xFFC0_84FC,
    "chart-palette-5": 0xFFFA_CC15,
    "chart-palette-6": 0xFFF4_72B6,
    "chart-palette-7": 0xFF9C_A3AF,
    "chart-palette-8": 0xFFA3_E635,
    "chart-palette-9": 0xFF22_D3EE,
  ]

  /// `paint`'s color under a theme: its dark token value when `dark`, else its own.
  public static func resolve(
    _ paint: ScenePaint, dark: Bool, overrides: [String: UInt32] = [:]
  ) -> UInt32 {
    guard let token = paint.token else { return paint.argb }
    if let o = overrides[token] { return o }
    return dark ? argb[token] ?? paint.argb : paint.argb
  }
}
