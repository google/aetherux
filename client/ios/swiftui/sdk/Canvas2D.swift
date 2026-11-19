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

import CoreGraphics
import CoreText
import Foundation
import QuartzCore
import SwiftUI

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// MARK: - AE2D Opcode Constants (Mirrored from `core/src/canvas2d.rs`)

private let AE2D_HEADER_BYTES = 12

private let OP_SAVE: UInt8 = 0x01
private let OP_RESTORE: UInt8 = 0x02
private let OP_TRANSFORM: UInt8 = 0x03
private let OP_TRANSLATE: UInt8 = 0x04
private let OP_ROTATE: UInt8 = 0x05
private let OP_SCALE: UInt8 = 0x06
private let OP_SET_GLOBAL_ALPHA: UInt8 = 0x07
private let OP_SET_BLEND_MODE: UInt8 = 0x08

private let OP_SET_FILL_COLOR: UInt8 = 0x10
private let OP_SET_STROKE_COLOR: UInt8 = 0x11
private let OP_SET_FILL_LINEAR_GRADIENT: UInt8 = 0x12
private let OP_SET_FILL_RADIAL_GRADIENT: UInt8 = 0x13
private let OP_SET_LINE_STYLE: UInt8 = 0x14
private let OP_SET_LINE_DASH: UInt8 = 0x15
private let OP_SET_SHADOW: UInt8 = 0x16

private let OP_BEGIN_PATH: UInt8 = 0x20
private let OP_MOVE_TO: UInt8 = 0x21
private let OP_LINE_TO: UInt8 = 0x22
private let OP_QUAD_TO: UInt8 = 0x23
private let OP_CUBIC_TO: UInt8 = 0x24
private let OP_ARC: UInt8 = 0x25
private let OP_CLOSE_PATH: UInt8 = 0x26
private let OP_FILL: UInt8 = 0x27
private let OP_STROKE: UInt8 = 0x28
private let OP_CLIP: UInt8 = 0x29

private let OP_CLEAR_RECT: UInt8 = 0x30
private let OP_FILL_RECT: UInt8 = 0x31
private let OP_STROKE_RECT: UInt8 = 0x32
private let OP_FILL_ROUND_RECT: UInt8 = 0x33
private let OP_FILL_TEXT: UInt8 = 0x34

// MARK: - CoreText MeasureText Callback Registration

private let iosMeasureTextCallback: CMeasureTextCallback = {
  textPtr, textLen, sizePx, weight, italic, familyPtr, familyLen, outPtr in
  guard let textPtr = textPtr, textLen > 0, let outPtr = outPtr else { return 0 }
  let textBuf = UnsafeBufferPointer(start: textPtr, count: textLen)
  guard let text = String(bytes: textBuf, encoding: .utf8) else { return 0 }

  let uiWeight: PlatformFont.Weight = {
    switch weight {
    case ..<350: return .light
    case 350..<450: return .regular
    case 450..<550: return .medium
    case 550..<650: return .semibold
    default: return .bold
    }
  }()

  let cgSize = CGFloat(max(sizePx, 1.0))
  var font = PlatformFont.systemFont(ofSize: cgSize, weight: uiWeight)
  if let familyPtr = familyPtr, familyLen > 0,
    let family = String(
      bytes: UnsafeBufferPointer(start: familyPtr, count: familyLen), encoding: .utf8),
    !family.isEmpty
  {
    let lower = family.lowercased()
    if lower.contains("mono") || lower.contains("courier") || lower.contains("menlo") {
      font = PlatformFont.monospacedSystemFont(ofSize: cgSize, weight: uiWeight)
    }
  }
  if italic != 0 {
    #if canImport(UIKit)
      if let desc = font.fontDescriptor.withSymbolicTraits(.traitItalic) {
        font = UIFont(descriptor: desc, size: cgSize)
      }
    #elseif canImport(AppKit)
      let desc = font.fontDescriptor.withSymbolicTraits(.italic)
      if let italicFont = NSFont(descriptor: desc, size: cgSize) {
        font = italicFont
      }
    #endif
  }

  let attrs: [NSAttributedString.Key: Any] = [.font: font]
  let measured = (text as NSString).size(withAttributes: attrs)
  outPtr[0] = Float(measured.width)
  outPtr[1] = Float(font.ascender)
  outPtr[2] = Float(-font.descender)
  return 1
}

private let registerMeasureTextOnce: Void = {
  c_upb_register_measure_text_callback(iosMeasureTextCallback)
}()

@inline(__always)
internal func ensureIosMeasureTextRegistered() {
  _ = registerMeasureTextOnce
}

// MARK: - AE2D Binary Display List Decoder & SwiftUI GraphicsContext Player

private enum Ae2dFillPaint {
  case solid(Color)
  case linearGradient(Gradient, CGPoint, CGPoint)
  case radialGradient(Gradient, CGPoint, CGFloat, CGFloat)

  func shading() -> GraphicsContext.Shading {
    switch self {
    case .solid(let color):
      return .color(color)
    case .linearGradient(let grad, let start, let end):
      return .linearGradient(grad, startPoint: start, endPoint: end)
    case .radialGradient(let grad, let center, let r0, let r1):
      return .radialGradient(grad, center: center, startRadius: r0, endRadius: r1)
    }
  }

  var fallbackColor: Color {
    switch self {
    case .solid(let c): return c
    case .linearGradient(let g, _, _), .radialGradient(let g, _, _, _):
      return g.stops.first?.color ?? .black
    }
  }
}

private struct Ae2dSavedState {
  var ctx: GraphicsContext
  var fillPaint: Ae2dFillPaint
  var strokeColor: Color
  var lineWidth: CGFloat
  var lineCap: CGLineCap
  var lineJoin: CGLineJoin
  var miterLimit: CGFloat
  var lineDash: [CGFloat]
  var lineDashPhase: CGFloat
}

private let AE2S_HEADER_BYTES = 8
private let AE2S_MAX_CHUNKS = 64
private let AE2D_MAX_LIST_BYTES = 64 * 1024

/// Public player for `AE2D` display lists and `AE2S` retained multi-list scenes, mirroring
/// Android's `Ae2dCanvasPlayer` so native view packages in external modules can draw `AE2D`.
public enum Ae2dCanvasPlayer {
  public static func render(data: Data, in ctx: inout GraphicsContext) {
    Ae2dRenderer.render(data: data, in: &ctx)
  }
}

internal enum Ae2dRenderer {
  @inline(__always)
  private static func colorFromArgb(_ argb: UInt32) -> Color {
    let a = Double((argb >> 24) & 0xFF) / 255.0
    let r = Double((argb >> 16) & 0xFF) / 255.0
    let g = Double((argb >> 8) & 0xFF) / 255.0
    let b = Double(argb & 0xFF) / 255.0
    return Color(.sRGB, red: r, green: g, blue: b, opacity: a)
  }

  @inline(__always)
  private static func blendMode(from code: UInt8) -> GraphicsContext.BlendMode {
    switch code {
    case 1: return .multiply
    case 2: return .screen
    case 3: return .overlay
    case 4: return .darken
    case 5: return .lighten
    case 6: return .colorDodge
    case 7: return .colorBurn
    case 8: return .hardLight
    case 9: return .softLight
    case 10: return .difference
    case 11: return .exclusion
    case 12: return .plusLighter
    case 13: return .destinationOut
    case 14: return .sourceAtop
    default: return .normal
    }
  }

  @inline(__always)
  private static func fontWeight(from weight: UInt16) -> Font.Weight {
    switch weight {
    case ..<350: return .light
    case 350..<450: return .regular
    case 450..<550: return .medium
    case 550..<650: return .semibold
    default: return .bold
    }
  }

  /// Executes a binary `AE2D` display list (or an `AE2S` retained multi-list scene) into `ctx`,
  /// in a transparency layer of its own as a web `<canvas>` / `<svg>` is: `clearRect` (`.clear`)
  /// and blend modes then composite against the list's own pixels, not whatever was drawn behind
  /// the canvas.
  internal static func render(data: Data, in ctx: inout GraphicsContext) {
    if data.count >= AE2S_HEADER_BYTES {
      let s0 = data.startIndex
      if data[s0] == 0x41, data[s0 + 1] == 0x45, data[s0 + 2] == 0x32, data[s0 + 3] == 0x53 {
        let ver = UInt16(data[s0 + 4]) | (UInt16(data[s0 + 5]) << 8)
        let count = Int(UInt16(data[s0 + 6]) | (UInt16(data[s0 + 7]) << 8))
        guard ver == 1, count > 0, count <= AE2S_MAX_CHUNKS else { return }
        ctx.drawLayer { layer in
          var at = AE2S_HEADER_BYTES
          for _ in 0..<count {
            guard at + 4 <= data.count else { return }
            let len =
              Int(data[s0 + at])
              | (Int(data[s0 + at + 1]) << 8)
              | (Int(data[s0 + at + 2]) << 16)
              | (Int(data[s0 + at + 3]) << 24)
            at += 4
            guard len >= AE2D_HEADER_BYTES, len <= AE2D_MAX_LIST_BYTES, at + len <= data.count
            else { return }
            let slice = Data(data[(s0 + at)..<(s0 + at + len)])
            renderUnisolated(data: slice, in: &layer)
            at += len
          }
        }
        return
      }
    }
    guard data.count >= AE2D_HEADER_BYTES else { return }
    ctx.drawLayer { layer in
      renderUnisolated(data: data, in: &layer)
    }
  }

  private static func renderUnisolated(data: Data, in ctx: inout GraphicsContext) {
    guard data.count >= AE2D_HEADER_BYTES else { return }
    data.withUnsafeBytes { raw in
      guard let base = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return }
      let len = raw.count
      // Verify "AE2D" magic header (`0x41, 0x45, 0x32, 0x44`).
      guard base[0] == 0x41, base[1] == 0x45, base[2] == 0x32, base[3] == 0x44 else { return }

      var pos = AE2D_HEADER_BYTES

      @inline(__always)
      func readU8() -> UInt8? {
        guard pos + 1 <= len else { return nil }
        let v = base[pos]
        pos += 1
        return v
      }

      @inline(__always)
      func readU16() -> UInt16? {
        guard pos + 2 <= len else { return nil }
        let b0 = UInt16(base[pos])
        let b1 = UInt16(base[pos + 1]) << 8
        pos += 2
        return b0 | b1
      }

      @inline(__always)
      func readU32() -> UInt32? {
        guard pos + 4 <= len else { return nil }
        let b0 = UInt32(base[pos])
        let b1 = UInt32(base[pos + 1]) << 8
        let b2 = UInt32(base[pos + 2]) << 16
        let b3 = UInt32(base[pos + 3]) << 24
        pos += 4
        return b0 | b1 | b2 | b3
      }

      @inline(__always)
      func readF32() -> Float? {
        guard let bits = readU32() else { return nil }
        return Float(bitPattern: bits)
      }

      var drawCtx = ctx
      var fillPaint: Ae2dFillPaint = .solid(.black)
      var strokeColor: Color = .black
      var lineWidth: CGFloat = 1.0
      var lineCap: CGLineCap = .butt
      var lineJoin: CGLineJoin = .miter
      var miterLimit: CGFloat = 10.0
      var lineDash: [CGFloat] = []
      var lineDashPhase: CGFloat = 0.0
      var stateStack: [Ae2dSavedState] = []
      var currentPath = Path()

      @inline(__always)
      func makeStrokeStyle() -> StrokeStyle {
        StrokeStyle(
          lineWidth: lineWidth,
          lineCap: lineCap,
          lineJoin: lineJoin,
          miterLimit: miterLimit,
          dash: lineDash,
          dashPhase: lineDashPhase
        )
      }

      while let op = readU8() {
        switch op {
        case OP_SAVE:
          if stateStack.count < 64 {
            stateStack.append(
              Ae2dSavedState(
                ctx: drawCtx,
                fillPaint: fillPaint,
                strokeColor: strokeColor,
                lineWidth: lineWidth,
                lineCap: lineCap,
                lineJoin: lineJoin,
                miterLimit: miterLimit,
                lineDash: lineDash,
                lineDashPhase: lineDashPhase
              )
            )
          }

        case OP_RESTORE:
          if let saved = stateStack.popLast() {
            drawCtx = saved.ctx
            fillPaint = saved.fillPaint
            strokeColor = saved.strokeColor
            lineWidth = saved.lineWidth
            lineCap = saved.lineCap
            lineJoin = saved.lineJoin
            miterLimit = saved.miterLimit
            lineDash = saved.lineDash
            lineDashPhase = saved.lineDashPhase
          }

        case OP_TRANSFORM:
          guard let a = readF32(), let b = readF32(), let c = readF32(),
            let d = readF32(), let e = readF32(), let f = readF32()
          else { return }
          drawCtx.concatenate(
            CGAffineTransform(
              a: CGFloat(a), b: CGFloat(b), c: CGFloat(c),
              d: CGFloat(d), tx: CGFloat(e), ty: CGFloat(f)
            )
          )

        case OP_TRANSLATE:
          guard let tx = readF32(), let ty = readF32() else { return }
          drawCtx.translateBy(x: CGFloat(tx), y: CGFloat(ty))

        case OP_ROTATE:
          guard let rad = readF32() else { return }
          drawCtx.rotate(by: .radians(Double(rad)))

        case OP_SCALE:
          guard let sx = readF32(), let sy = readF32() else { return }
          drawCtx.scaleBy(x: CGFloat(sx), y: CGFloat(sy))

        case OP_SET_GLOBAL_ALPHA:
          guard let alpha = readF32() else { return }
          drawCtx.opacity = Double(alpha)

        case OP_SET_BLEND_MODE:
          guard let mode = readU8() else { return }
          drawCtx.blendMode = blendMode(from: mode)

        case OP_SET_FILL_COLOR:
          guard let argb = readU32() else { return }
          fillPaint = .solid(colorFromArgb(argb))

        case OP_SET_STROKE_COLOR:
          guard let argb = readU32() else { return }
          strokeColor = colorFromArgb(argb)

        case OP_SET_FILL_LINEAR_GRADIENT:
          guard let x0 = readF32(), let y0 = readF32(),
            let x1 = readF32(), let y1 = readF32(),
            let count = readU8()
          else { return }
          var stops: [Gradient.Stop] = []
          stops.reserveCapacity(Int(count))
          for _ in 0..<count {
            guard let offset = readF32(), let argb = readU32() else { return }
            stops.append(Gradient.Stop(color: colorFromArgb(argb), location: CGFloat(offset)))
          }
          fillPaint = .linearGradient(
            Gradient(stops: stops),
            CGPoint(x: CGFloat(x0), y: CGFloat(y0)),
            CGPoint(x: CGFloat(x1), y: CGFloat(y1))
          )

        case OP_SET_FILL_RADIAL_GRADIENT:
          guard readF32() != nil, readF32() != nil, let r0 = readF32(),
            let x1 = readF32(), let y1 = readF32(), let r1 = readF32(),
            let count = readU8()
          else { return }
          var stops: [Gradient.Stop] = []
          stops.reserveCapacity(Int(count))
          for _ in 0..<count {
            guard let offset = readF32(), let argb = readU32() else { return }
            stops.append(Gradient.Stop(color: colorFromArgb(argb), location: CGFloat(offset)))
          }
          fillPaint = .radialGradient(
            Gradient(stops: stops),
            CGPoint(x: CGFloat(x1), y: CGFloat(y1)),
            CGFloat(r0),
            CGFloat(r1)
          )

        case OP_SET_LINE_STYLE:
          guard let w = readF32(), let cap = readU8(), let join = readU8(), let miter = readF32()
          else { return }
          lineWidth = CGFloat(max(w, 0.0))
          lineCap = cap == 1 ? .round : (cap == 2 ? .square : .butt)
          lineJoin = join == 1 ? .round : (join == 2 ? .bevel : .miter)
          miterLimit = CGFloat(max(miter, 0.0))

        case OP_SET_LINE_DASH:
          guard let phase = readF32(), let count = readU8() else { return }
          lineDashPhase = CGFloat(phase)
          var dash: [CGFloat] = []
          dash.reserveCapacity(Int(count))
          for _ in 0..<count {
            guard let iv = readF32() else { return }
            dash.append(CGFloat(iv))
          }
          lineDash = dash

        case OP_SET_SHADOW:
          guard let blur = readF32(), let dx = readF32(), let dy = readF32(), let argb = readU32()
          else { return }
          if (argb >> 24) > 0 && (blur > 0 || dx != 0 || dy != 0) {
            drawCtx.addFilter(
              .shadow(
                color: colorFromArgb(argb),
                radius: CGFloat(blur * 0.5),
                x: CGFloat(dx),
                y: CGFloat(dy)
              )
            )
          }

        case OP_BEGIN_PATH:
          currentPath = Path()

        case OP_MOVE_TO:
          guard let x = readF32(), let y = readF32() else { return }
          currentPath.move(to: CGPoint(x: CGFloat(x), y: CGFloat(y)))

        case OP_LINE_TO:
          guard let x = readF32(), let y = readF32() else { return }
          currentPath.addLine(to: CGPoint(x: CGFloat(x), y: CGFloat(y)))

        case OP_QUAD_TO:
          guard let cpx = readF32(), let cpy = readF32(), let x = readF32(), let y = readF32()
          else { return }
          currentPath.addQuadCurve(
            to: CGPoint(x: CGFloat(x), y: CGFloat(y)),
            control: CGPoint(x: CGFloat(cpx), y: CGFloat(cpy))
          )

        case OP_CUBIC_TO:
          guard let cp1x = readF32(), let cp1y = readF32(),
            let cp2x = readF32(), let cp2y = readF32(),
            let x = readF32(), let y = readF32()
          else { return }
          currentPath.addCurve(
            to: CGPoint(x: CGFloat(x), y: CGFloat(y)),
            control1: CGPoint(x: CGFloat(cp1x), y: CGFloat(cp1y)),
            control2: CGPoint(x: CGFloat(cp2x), y: CGFloat(cp2y))
          )

        case OP_ARC:
          guard let cx = readF32(), let cy = readF32(), let r = readF32(),
            let startAngle = readF32(), let endAngle = readF32(), let ccw = readU8()
          else { return }
          let delta = abs(endAngle - startAngle)
          if delta >= Float.pi * 2.0 - 1e-4 {
            currentPath.addEllipse(
              in: CGRect(
                x: CGFloat(cx - r), y: CGFloat(cy - r),
                width: CGFloat(r * 2.0), height: CGFloat(r * 2.0)
              )
            )
          } else {
            currentPath.addArc(
              center: CGPoint(x: CGFloat(cx), y: CGFloat(cy)),
              radius: CGFloat(r),
              startAngle: .radians(Double(startAngle)),
              endAngle: .radians(Double(endAngle)),
              clockwise: ccw != 0
            )
          }

        case OP_CLOSE_PATH:
          currentPath.closeSubpath()

        case OP_FILL:
          guard let evenodd = readU8() else { return }
          drawCtx.fill(
            currentPath,
            with: fillPaint.shading(),
            style: FillStyle(eoFill: evenodd != 0)
          )

        case OP_STROKE:
          drawCtx.stroke(
            currentPath,
            with: .color(strokeColor),
            style: makeStrokeStyle()
          )

        case OP_CLIP:
          guard let evenodd = readU8() else { return }
          drawCtx.clip(
            to: currentPath,
            style: FillStyle(eoFill: evenodd != 0)
          )

        case OP_CLEAR_RECT:
          guard let x = readF32(), let y = readF32(), let w = readF32(), let h = readF32() else {
            return
          }
          var clearCtx = drawCtx
          clearCtx.blendMode = .clear
          clearCtx.fill(
            Path(CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h))),
            with: .color(.black)
          )

        case OP_FILL_RECT:
          guard let x = readF32(), let y = readF32(), let w = readF32(), let h = readF32() else {
            return
          }
          drawCtx.fill(
            Path(CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h))),
            with: fillPaint.shading()
          )

        case OP_STROKE_RECT:
          guard let x = readF32(), let y = readF32(), let w = readF32(), let h = readF32() else {
            return
          }
          drawCtx.stroke(
            Path(CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h))),
            with: .color(strokeColor),
            style: makeStrokeStyle()
          )

        case OP_FILL_ROUND_RECT:
          guard let x = readF32(), let y = readF32(), let w = readF32(), let h = readF32(),
            let rx = readF32(), let ry = readF32()
          else { return }
          drawCtx.fill(
            Path(
              roundedRect: CGRect(
                x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h)),
              cornerSize: CGSize(width: CGFloat(rx), height: CGFloat(ry))
            ),
            with: fillPaint.shading()
          )

        case OP_FILL_TEXT:
          guard let x = readF32(), let y = readF32(), let fontSize = readF32(),
            let weight = readU16(), let align = readU8(), let byteLen = readU16()
          else { return }
          let n = Int(byteLen)
          guard pos + n <= len else { return }
          let strBuf = UnsafeBufferPointer(start: base.advanced(by: pos), count: n)
          pos += n
          if let text = String(bytes: strBuf, encoding: .utf8), !text.isEmpty {
            let anchorX: CGFloat = align == 1 ? 0.5 : (align == 2 ? 1.0 : 0.0)
            let resolved = drawCtx.resolve(
              Text(text)
                .font(.system(size: CGFloat(fontSize), weight: fontWeight(from: weight)))
                .foregroundColor(fillPaint.fallbackColor)
            )
            drawCtx.draw(
              resolved,
              at: CGPoint(x: CGFloat(x), y: CGFloat(y)),
              anchor: UnitPoint(x: anchorX, y: 0.8)
            )
          }

        default:
          return
        }
      }
    }
  }
}

// MARK: - Static vs. AE2D SVG Detection

internal func svgElementNeedsAe2d(
  _ el: ClientSvgElement,
  isAnimated: Bool
) -> Bool {
  if isAnimated || el.animate { return true }
  if !el.hitRegions.isEmpty && !el.viewBox.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
    return true
  }

  func isDynamicExpr(_ expr: ClientExpr?) -> Bool {
    guard let kind = expr?.exprKind else { return false }
    if case .constExpr = kind { return false }
    return true
  }

  func walk(_ node: ClientSvgElement) -> Bool {
    switch node.type {
    case .defs, .linearGradient, .radialGradient, .stop, .clipPath,
      .text, .tspan, .animate, .animateTransform, .g:
      return true
    default:
      break
    }
    // Transforms, opacities, dashes, clip paths and non-default caps / joins, folded into one
    // flag by the core (`write_static_svg_element` in proto_cursor.rs).
    if node.needsAe2dAttributes {
      return true
    }
    if case .constExpr(let c)? = node.fill?.exprKind,
      case .stringValue(let s)? = c.constantKind, s.contains("url(")
    {
      return true
    }
    for expr in node.expressions where isDynamicExpr(expr) {
      return true
    }
    for child in node.children where walk(child) {
      return true
    }
    return false
  }

  return walk(el)
}

// MARK: - Reduced motion

private struct ReduceMotionKey: EnvironmentKey {
  static let defaultValue: Bool? = nil
}

extension EnvironmentValues {
  /// Overrides the system Reduce Motion setting for Aether canvases and SVGs; `nil` (the default)
  /// follows `accessibilityReduceMotion`. Hosts and tests that need a still, deterministic frame
  /// (raster fingerprints, layout bounds) set it to `true`.
  var aetherReduceMotion: Bool? {
    get { self[ReduceMotionKey.self] }
    set { self[ReduceMotionKey.self] = newValue }
  }
}

// MARK: - Frame pacing

/// Frame pacing and redraw rules of a `<canvas>` (`Canvas2DConfig.animate` / `target_fps` /
/// `watch_keys`), as the web runtime applies them (`client/web/runtime/src/plugins/canvas2d.ts`).
/// Mirrors Android `Canvas2DFramePacing` (Canvas2D.kt).
enum Canvas2DFramePacing {
  /// The `TimelineView` minimum interval of an animating canvas capped at `targetFps`; nil (every
  /// display refresh, up to ProMotion's 120 Hz) when `targetFps` is 0, the platform default.
  static func minimumInterval(targetFps: Int32) -> Double? {
    targetFps > 0 ? 1.0 / Double(targetFps) : nil
  }

  /// `key` without the `state.` / `props.` scope prefix an expression path may carry.
  static func normalizeKey(_ key: String) -> String {
    for prefix in ["state.", "props."] where key.hasPrefix(prefix) {
      return String(key.dropFirst(prefix.count))
    }
    return key
  }

  /// Whether a write to state `changedKey` redraws a canvas that does not animate and watches
  /// `watchKeys`: a watched key, a path into one, or a key containing one. A canvas with no watch
  /// keys redraws on every write, as on the web.
  static func watchesKey(_ watchKeys: [String], changedKey: String) -> Bool {
    if watchKeys.isEmpty { return true }
    let key = normalizeKey(changedKey)
    return watchKeys.contains { raw in
      let watched = normalizeKey(raw)
      return watched == key || key.hasPrefix(watched + ".") || watched.hasPrefix(key + ".")
    }
  }
}

// MARK: - 120Hz Immediate-Mode `<canvas>` View

/// `canvas_2d.draw_fn` names the script function the core runs for each frame; a canvas without one
/// draws nothing and runs no `TimelineView`. With `animate` the canvas redraws on every display
/// refresh, at most `target_fps` times a second (`Canvas2DFramePacing.minimumInterval`); without
/// it, it redraws only when a state key in `watch_keys` changes (`Canvas2DFramePacing.watchesKey`)
/// or the pointer moves. Mirrors Android `Canvas2D`.
internal struct Canvas2DView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @Environment(\.displayScale) private var displayScale
  @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
  @Environment(\.aetherReduceMotion) private var reduceMotionOverride

  @State private var pointerX: Double = -1.0
  @State private var pointerY: Double = -1.0
  @State private var pointerDown: Bool = false
  /// The canvas clock's origin: `t` is the time since the animated canvas appeared.
  @State private var startDate = Date()
  /// Bumped when a watched state key changes, to redraw a canvas that does not animate.
  @State private var stateRedrawTick: UInt = 0

  var body: some View {
    let _ = ensureIosMeasureTextRegistered()
    let vp = context.vp
    let info = node.canvas2DInfo(vp: vp)
    let intrinsicW = CGFloat(info.width > 0 ? info.width : 300.0)
    let intrinsicH = CGFloat(info.height > 0 ? info.height : 150.0)
    let drawFn = node.canvas2dDrawFn(vp: vp)
    let hasDrawFn = !drawFn.isEmpty
    // Under Reduce Motion an animated canvas draws one still frame at t = 0, as on the web and
    // Android, and runs no TimelineView.
    let isAnimated =
      hasDrawFn && node.canvas2dAnimate(vp: vp) && !(reduceMotionOverride ?? systemReduceMotion)
    let minInterval = Canvas2DFramePacing.minimumInterval(
      targetFps: node.canvas2dTargetFps(vp: vp))
    let trust = context.resolvedTrust
    let isTrusted = trust.isTrusted
    let watchKeys = Self.watchKeys(of: node, vp: vp, trust: trust)
    let redrawTick = stateRedrawTick

    Group {
      if isAnimated {
        TimelineView(.animation(minimumInterval: minInterval, paused: false)) { timeline in
          let tSec = max(0.0, timeline.date.timeIntervalSince(startDate))
          let dtSec = minInterval ?? (1.0 / 120.0)
          Canvas { ctx, size in
            let w = size.width > 0 ? Double(size.width) : Double(intrinsicW)
            let h = size.height > 0 ? Double(size.height) : Double(intrinsicH)
            if let ae2d = node.evalCanvasDisplayList(
              vp: vp,
              width: w,
              height: h,
              dpr: Double(displayScale),
              tSec: tSec,
              dtSec: dtSec,
              pointerX: pointerX,
              pointerY: pointerY,
              pointerDown: pointerDown,
              isTrusted: isTrusted
            ) {
              var drawCtx = ctx
              Ae2dRenderer.render(data: ae2d, in: &drawCtx)
            }
          }
        }
        .onAppear {
          startDate = Date()
          c_upb_set_canvas_animating(1)
        }
        .onDisappear {
          c_upb_set_canvas_animating(0)
        }
        // Switching the draw function restarts the canvas clock at t = 0, as on Android.
        .id(drawFn)
      } else if hasDrawFn {
        Canvas { ctx, size in
          let w = size.width > 0 ? Double(size.width) : Double(intrinsicW)
          let h = size.height > 0 ? Double(size.height) : Double(intrinsicH)
          if let ae2d = node.evalCanvasDisplayList(
            vp: vp,
            width: w,
            height: h,
            dpr: Double(displayScale),
            tSec: 0.0,
            dtSec: 0.0,
            pointerX: pointerX,
            pointerY: pointerY,
            pointerDown: pointerDown,
            isTrusted: isTrusted
          ) {
            var drawCtx = ctx
            Ae2dRenderer.render(data: ae2d, in: &drawCtx)
          }
        }
        // A watched state change bumps `stateRedrawTick`; the new identity re-runs the draw.
        .id(redrawTick)
        // A still canvas redraws when a state key it watches changes; the drain delivers each
        // batch of writes once, on the main thread.
        .onReceive(StateChangeDrain.drain(for: context.stateStore).events) { event in
          if event.changes.contains(where: {
            Canvas2DFramePacing.watchesKey(watchKeys, changedKey: $0.key)
          }) {
            stateRedrawTick &+= 1
          }
        }
      } else {
        // No draw function: nothing to draw, but the canvas keeps its box.
        Color.clear
      }
    }
    .frame(idealWidth: intrinsicW, idealHeight: intrinsicH)
    .simultaneousGesture(
      DragGesture(minimumDistance: 0)
        .onChanged { value in
          pointerX = Double(value.location.x)
          pointerY = Double(value.location.y)
          pointerDown = true
        }
        .onEnded { value in
          pointerX = Double(value.location.x)
          pointerY = Double(value.location.y)
          pointerDown = false
        }
    )
  }

  /// The state-store keys `node`'s draw function reads (`canvas_2d.watch_keys`), as `trust` maps
  /// them (`controlReadKey`).
  private static func watchKeys(of node: UpbNode, vp: Int64, trust: RouteTrust) -> [String] {
    var keys: [String] = []
    node.forEachCanvas2dWatchKeys(vp: vp) { i in
      let raw = node.canvas2dWatchKeys(vp: vp, i)
      if !raw.isEmpty { keys.append(controlReadKey(raw, trust: trust)) }
    }
    return keys
  }
}

// MARK: - 120Hz / Enhanced `<svg>` View

/// Per-SVG playback bookkeeping across frames (STATE_SEMANTICS.md §16).
///
/// The playback clock only advances while the SVG actively plays: pausing (or going offscreen)
/// freezes it, so `"paused"` holds the current frame, and the core's STOPPED header bit resets it,
/// so a later `"playing"` starts from the beginning. `fired` tracks the `onAnimationComplete` edge.
private final class SvgPlaybackTracker: @unchecked Sendable {
  var fired = false
  var stopped = false
  /// The header's loop counter at the last frame; -1 before the first one.
  var loops = -1
  private var baseSec: Double = 0
  private var runStart: Date?

  /// The playback time for `now`, advancing only while `running`.
  func time(now: Date, running: Bool) -> Double {
    if stopped {
      stopped = false
      baseSec = 0
      runStart = nil
    }
    if running {
      if runStart == nil { runStart = now }
      return baseSec + max(0, now.timeIntervalSince(runStart!))
    }
    if let start = runStart {
      baseSec += max(0, now.timeIntervalSince(start))
      runStart = nil
    }
    return baseSec
  }
}

/// Returns true when `node`'s `<svg>` subtree references `pointer` (`pointer.x`, `pointer.y`,
/// `pointer.down`) in any SVG attribute expression. Static icons routed through `AnimatedSvgView`
/// solely for AE2D stroke caps/joins/transforms must not attach a zero-distance `DragGesture` or
/// intercept parent button/header taps.
internal func svgNodeUsesPointer(node: UpbNode, vp: Int64) -> Bool {
  func exprReadsPointer(_ expr: ClientExpr?) -> Bool {
    guard let expr = expr else { return false }
    var uses = false
    expr.walkReads(
      ident: { name in
        if name == "pointer" || name.hasPrefix("pointer.") {
          uses = true
        }
      },
      selectPath: { root, path in
        if root == "pointer" || path.hasPrefix("pointer.") {
          uses = true
        }
      },
      call: { _ in }
    )
    return uses
  }

  func elementReadsPointer(_ el: ClientSvgElement, hasOpaqueAe2dAttrs: inout Bool) -> Bool {
    if el.needsAe2dAttributes {
      hasOpaqueAe2dAttrs = true
    }
    for expr in el.expressions where exprReadsPointer(expr) {
      return true
    }
    for child in el.children
    where elementReadsPointer(child, hasOpaqueAe2dAttrs: &hasOpaqueAe2dAttrs) {
      return true
    }
    return false
  }

  // `ClientSvgElement` decodes geometry/paint expressions, whereas AE2D-only attributes such as
  // `transform`, `opacity`, or `stroke-dasharray` live on the serialized `UINode`. When
  // `needsAe2dAttributes` is set, also scan the raw proto bytes for any `Ident` spelling `pointer`
  // (`0x0A 0x07 "pointer"`) or `pointer.<field>` (`"pointer."`).
  let pointerExactWire = Data([0x0A, 0x07] + Array("pointer".utf8))
  let pointerDotWire = Data("pointer.".utf8)
  func nodeBytesMentionPointer(_ target: UpbNode) -> Bool {
    let bytes = target.protoData(vp: vp)
    if bytes.range(of: pointerExactWire) != nil || bytes.range(of: pointerDotWire) != nil {
      return true
    }
    for child in target.children(vp: vp) where nodeBytesMentionPointer(child) {
      return true
    }
    return false
  }

  var hasOpaqueAe2dAttrs = false
  if let scene = node.svgScene(vp: vp) {
    if let rootEl = scene.svgElement,
      elementReadsPointer(rootEl, hasOpaqueAe2dAttrs: &hasOpaqueAe2dAttrs)
    {
      return true
    }
    for childEl in scene.children {
      if let el = childEl, elementReadsPointer(el, hasOpaqueAe2dAttrs: &hasOpaqueAe2dAttrs) {
        return true
      }
    }
    if !hasOpaqueAe2dAttrs {
      return false
    }
  }
  return nodeBytesMentionPointer(node)
}

internal struct AnimatedSvgView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
  @Environment(\.aetherReduceMotion) private var reduceMotionOverride
  @Environment(\.nodeInvalidation) private var nodeInvalidation

  @State private var pointerX: Double = -1.0
  @State private var pointerY: Double = -1.0
  @State private var pointerDown: Bool = false
  @State private var invalidationTick: UInt = 0
  @State private var playback = SvgPlaybackTracker()

  private func renderAndCheckCompletion(
    ae2d: Data,
    in drawCtx: inout GraphicsContext,
    vp: Int64
  ) {
    Ae2dRenderer.render(data: ae2d, in: &drawCtx)
    guard ae2d.count >= AE2D_HEADER_BYTES else { return }
    let s0 = ae2d.startIndex
    let flagsOffset =
      (ae2d[s0] == 0x41 && ae2d[s0 + 1] == 0x45 && ae2d[s0 + 2] == 0x32 && ae2d[s0 + 3] == 0x53)
      ? (12 + 6) : 6
    guard flagsOffset + 1 < ae2d.count else { return }
    let flagsLo = ae2d[s0 + flagsOffset]
    let flagsHi = ae2d[s0 + flagsOffset + 1]
    let completed = (flagsLo & 0x02) != 0
    let playing = (flagsLo & 0x04) != 0
    let stoppedNow = (flagsLo & 0x08) != 0
    if stoppedNow { playback.stopped = true }
    // A finished pass of a looping animation bumps the header's loop counter (bits 4...7); a
    // finite one raises COMPLETED once (STATE_SEMANTICS.md §16).
    let loops = Int((flagsLo >> 4) & 0x0F)
    let loopEnded = playback.loops >= 0 && loops != playback.loops && !stoppedNow
    playback.loops = loops
    let completedEdge = completed && !playback.fired
    if !completed { playback.fired = false }
    if completedEdge || loopEnded {
      if completed { playback.fired = true }
      if let protoAct = node.protoAction(forTrigger: "onAnimationComplete", vp: vp) {
        let progress = min(max(Double(flagsHi) / 200.0, 0.0), 1.0)
        let nodeId = node.id(vp: vp)
        let stateStore = context.stateStore
        let navigationListener = context.navigationListener
        let layoutCache = context.layoutCache
        let activeNamespace = context.activeNamespace
        let resolvedTrust = context.resolvedTrust
        let scheduler = context.scheduler
        DispatchQueue.main.async {
          handleProtoAction(
            protoAct,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: activeNamespace,
            trust: resolvedTrust,
            actionKey: "\(nodeId):onAnimationComplete",
            scheduler: scheduler,
            userInitiated: false,
            event: InteractionEvent([
              ("progress", .number(progress)),
              ("playing", .bool(playing)),
            ])
          )
          StateChangeDrain.drainAfterUserInteraction(on: stateStore)
        }
      }
    }
  }

  var body: some View {
    let vp = context.vp
    let _ = invalidationTick
    let animInfo = node.svgAnimationInfo(vp: vp)
    // Under Reduce Motion an animated SVG draws one still frame at t = 0.
    let reduceMotion = reduceMotionOverride ?? systemReduceMotion
    let isAnimated = animInfo.isAnimated && !reduceMotion
    let minInterval: Double? = animInfo.targetFps > 0 ? (1.0 / Double(animInfo.targetFps)) : nil
    let nodeId = node.id(vp: vp)
    let usesPointer = svgNodeUsesPointer(node: node, vp: vp)
    let isTrusted = context.resolvedTrust.isTrusted
    let flags = node.renderFlags(vp: vp)
    let hasOwnInteraction =
      usesPointer
      || (flags
        & (RENDER_FLAG_HAS_ACTIONS | RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_GESTURES_OR_DRAG))
        != 0

    let canvasGroup = Group {
      if isAnimated {
        TimelineView(.animation(minimumInterval: minInterval, paused: false)) { timeline in
          let tSec = playback.time(now: timeline.date, running: true)
          let dtSec = minInterval ?? (1.0 / 120.0)
          Canvas { ctx, size in
            let _ = invalidationTick
            let w = Float(size.width > 0 ? size.width : 100.0)
            let h = Float(size.height > 0 ? size.height : 100.0)
            if let ae2d = node.evalSvgDisplayList(
              vp: vp,
              targetWidth: w,
              targetHeight: h,
              tSec: tSec,
              dtSec: dtSec,
              pointerX: pointerX,
              pointerY: pointerY,
              pointerDown: pointerDown,
              isTrusted: isTrusted
            ) {
              var drawCtx = ctx
              renderAndCheckCompletion(ae2d: ae2d, in: &drawCtx, vp: vp)
            }
          }
        }
      } else {
        // Paused / scrubbed / stopped: the frozen playback position (0 under Reduce Motion).
        let frozenSec = reduceMotion ? 0.0 : playback.time(now: Date(), running: false)
        Canvas { ctx, size in
          let _ = invalidationTick
          let w = Float(size.width > 0 ? size.width : 100.0)
          let h = Float(size.height > 0 ? size.height : 100.0)
          if let ae2d = node.evalSvgDisplayList(
            vp: vp,
            targetWidth: w,
            targetHeight: h,
            tSec: frozenSec,
            dtSec: 0.0,
            pointerX: pointerX,
            pointerY: pointerY,
            pointerDown: pointerDown,
            isTrusted: isTrusted
          ) {
            var drawCtx = ctx
            renderAndCheckCompletion(ae2d: ae2d, in: &drawCtx, vp: vp)
          }
        }
      }
    }
    .onReceive(nodeInvalidation.publisher(for: nodeId)) { _ in
      invalidationTick &+= 1
    }

    if usesPointer {
      canvasGroup
        .simultaneousGesture(
          DragGesture(minimumDistance: 0)
            .onChanged { value in
              pointerX = Double(value.location.x)
              pointerY = Double(value.location.y)
              pointerDown = true
            }
            .onEnded { value in
              pointerX = Double(value.location.x)
              pointerY = Double(value.location.y)
              pointerDown = false
            }
        )
    } else if hasOwnInteraction {
      canvasGroup
    } else {
      canvasGroup.allowsHitTesting(false)
    }
  }
}
