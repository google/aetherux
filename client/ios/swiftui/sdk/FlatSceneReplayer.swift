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
import SwiftUI

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// `OP_*` and enum values of `core/src/flat_ops.rs`.
internal enum FlatOps {
  static let OP_DRAW_RECT: Int32 = 1
  static let OP_DRAW_RRECT: Int32 = 2
  static let OP_DRAW_BORDER: Int32 = 3
  static let OP_DRAW_BOX_SHADOW: Int32 = 4
  static let OP_DRAW_GLYPH_RUN: Int32 = 5
  static let OP_DRAW_SVG_PATH: Int32 = 6
  static let OP_DRAW_IMAGE_SLOT: Int32 = 7
  static let OP_PUSH_CLIP_RRECT: Int32 = 8
  static let OP_POP_CLIP: Int32 = 9
  static let OP_PUSH_ALPHA: Int32 = 10
  static let OP_POP_ALPHA: Int32 = 11
  static let OP_DRAW_GRADIENT: Int32 = 12
  static let OP_PUSH_TRANSLATE: Int32 = 13
  static let OP_POP_TRANSLATE: Int32 = 14
  static let OP_DRAW_ICON_SLOT: Int32 = 15
  static let OP_PUSH_TEXT_SHADOW: Int32 = 16
  static let OP_POP_TEXT_SHADOW: Int32 = 17
  static let OP_PUSH_TRANSFORM_2D: Int32 = 18
  static let OP_POP_TRANSFORM_2D: Int32 = 19

  static let ICON_FLAG_DEFAULT_TINT: Int32 = 1 << 0
  static let ICON_FLAG_RTL: Int32 = 1 << 1
  static let ICON_FLAG_MIRROR_IN_RTL: Int32 = 1 << 2
  static let ICON_FLAG_FILL_FILLED: Int32 = 1 << 3
  static let ICON_FLAG_FILL_OUTLINE: Int32 = 1 << 4

  static let BORDER_SOLID: Int32 = 0
  static let BORDER_DASHED: Int32 = 1
  static let BORDER_DOTTED: Int32 = 2

  static let GRADIENT_LINEAR: Int32 = 0
  static let GRADIENT_RADIAL: Int32 = 1

  static let SCALE_FILL: Int32 = 0
  static let SCALE_CONTAIN: Int32 = 1
  static let SCALE_COVER: Int32 = 2
  static let SCALE_NONE: Int32 = 3
  static let SCALE_SCALE_DOWN: Int32 = 4

  /// `flat_paint.rs` `IMAGE_PLACEHOLDER`, the placeholder fill Rust writes into image slots.
  static let RUST_IMAGE_PLACEHOLDER: Int32 = Int32(bitPattern: 0xFFCC_CCCC)

  @inline(__always)
  static func opcode(_ header: Int32) -> Int32 {
    header & 0xFFFF
  }

  @inline(__always)
  static func wordCount(_ header: Int32) -> Int {
    Int(UInt32(bitPattern: header) >> 16)
  }
}

/// A decoded image for an `OP_DRAW_IMAGE_SLOT`.
internal final class FlatLoadedImage: @unchecked Sendable {
  let uiImage: PlatformImage

  init(uiImage: PlatformImage) {
    self.uiImage = uiImage
  }

  var width: CGFloat { uiImage.size.width }
  var height: CGFloat { uiImage.size.height }
}

/// Supplies the loaded image of an image slot, or nil to draw the placeholder.
internal protocol FlatImageSource: AnyObject {
  func image(url: String) -> FlatLoadedImage?
}

/// Cached gradient descriptor for `OP_DRAW_GRADIENT`.
private struct CachedGradient {
  let cgGradient: CGGradient?
  let kind: Int32
  let start: CGPoint
  let end: CGPoint
  let singleColor: CGColor?
}

private enum SavedContextKind {
  case gstate
  case transparencyLayer
}

/// Replays ``FlatScene/paintOps`` onto a `CGContext` (with +y downward, matching UIKit / SwiftUI).
/// One per flat item view; not thread-safe.
internal final class FlatSceneReplayer {
  private weak var cachedScene: FlatScene?
  private var cachedRevision: Int64 = -1
  private var paths: [Int: CGPath] = [:]
  private var gradients: [Int: CachedGradient] = [:]

  /// Ops drawn by the last ``draw(in:scene:images:)``, for tests.
  internal private(set) var lastOpCount: Int = 0

  private var clipBoundsStack = [CGFloat](repeating: 0, count: 32)
  private var savedStack: [SavedContextKind] = []

  /// The active `OP_PUSH_TEXT_SHADOW` layer: `OP_DRAW_GLYPH_RUN` draws only its glyphs' shadow.
  private var textShadow: (dx: CGFloat, dy: CGFloat, blur: CGFloat, argb: Int32)?

  /// Replays `scene` on `cgContext`, with images from `images` (placeholders when nil).
  func draw(in cgContext: CGContext, scene: FlatScene, images: FlatImageSource? = nil) {
    if cachedScene !== scene || cachedRevision != scene.revision {
      cachedScene = scene
      cachedRevision = scene.revision
      if !paths.isEmpty { paths.removeAll(keepingCapacity: true) }
      if !gradients.isEmpty { gradients.removeAll(keepingCapacity: true) }
    }

    let ops = scene.paintOps
    let opsSize = min(scene.paintOpsSize, ops.count)
    var clipTop: CGFloat = -.greatestFiniteMagnitude
    var clipBottom: CGFloat =
      scene.heightPx > 0 ? CGFloat(scene.heightPx) : .greatestFiniteMagnitude
    var clipDepth = 0
    var transformDepth = 0
    savedStack.removeAll(keepingCapacity: true)
    textShadow = nil

    var i = 0
    var count = 0
    scene.glyphRuns.withUnsafeBufferPointer { runsPtr in
      scene.glyphIds.withUnsafeBufferPointer { glyphsPtr in
        scene.glyphPositions.withUnsafeBufferPointer { posPtr in
          while i < opsSize {
            let header = ops[i]
            let words = FlatOps.wordCount(header)
            if words <= 0 || i + words > opsSize { break }
            let p = i + 1
            switch FlatOps.opcode(header) {
            case FlatOps.OP_DRAW_RECT:
              let top = Self.cg(ops, p + 1)
              let bottom = Self.cg(ops, p + 3)
              if transformDepth > 0 || (top < clipBottom && bottom > clipTop) {
                let left = Self.cg(ops, p)
                let right = Self.cg(ops, p + 2)
                let rect = CGRect(
                  x: left, y: top, width: max(0, right - left), height: max(0, bottom - top))
                cgContext.setFillColor(cgColorFromArgb(ops[p + 4]))
                cgContext.fill(rect)
              }

            case FlatOps.OP_DRAW_RRECT:
              let top = Self.cg(ops, p + 1)
              let bottom = Self.cg(ops, p + 3)
              if transformDepth > 0 || (top < clipBottom && bottom > clipTop) {
                cgContext.setFillColor(cgColorFromArgb(ops[p + 8]))
                fillRRect(cgContext: cgContext, ops: ops, p: p, key: i)
              }

            case FlatOps.OP_DRAW_BORDER:
              drawBorder(cgContext: cgContext, ops: ops, p: p, key: i)

            case FlatOps.OP_DRAW_BOX_SHADOW:
              drawBoxShadow(cgContext: cgContext, ops: ops, p: p, key: i)

            case FlatOps.OP_DRAW_GLYPH_RUN:
              let dy = Self.cg(ops, p + 2)
              if transformDepth > 0 || dy < clipBottom {
                let dx = Self.cg(ops, p + 1)
                cgContext.saveGState()
                cgContext.translateBy(x: dx, y: dy)
                if let shadow = textShadow {
                  Self.drawGlyphRunShadow(
                    cgContext: cgContext,
                    shadow: shadow,
                    runs: runsPtr,
                    runIndex: Int(ops[p]),
                    glyphs: glyphsPtr,
                    positions: posPtr
                  )
                } else {
                  drawFastTextRun(
                    cgContext: cgContext,
                    runs: runsPtr,
                    runIndex: Int(ops[p]),
                    glyphs: glyphsPtr,
                    positions: posPtr
                  )
                }
                cgContext.restoreGState()
              }

            case FlatOps.OP_DRAW_SVG_PATH:
              drawSvgPath(cgContext: cgContext, scene: scene, ops: ops, p: p)

            case FlatOps.OP_DRAW_IMAGE_SLOT:
              drawImageSlot(
                cgContext: cgContext, scene: scene, ops: ops, p: p, key: i, images: images)

            case FlatOps.OP_PUSH_CLIP_RRECT:
              cgContext.saveGState()
              savedStack.append(.gstate)
              let rect = Self.readRect(ops, p)
              if clipDepth * 2 + 1 < clipBoundsStack.count {
                clipBoundsStack[clipDepth * 2] = clipTop
                clipBoundsStack[clipDepth * 2 + 1] = clipBottom
                if transformDepth == 0 {
                  if rect.minY > clipTop { clipTop = rect.minY }
                  if rect.maxY < clipBottom { clipBottom = rect.maxY }
                }
              }
              clipDepth += 1
              let uRadius = Self.uniformRadius(ops, p + 4)
              if uRadius == 0 {
                cgContext.clip(to: rect)
              } else {
                cgContext.addPath(rrectPath(ops: ops, p: p, key: i))
                cgContext.clip()
              }

            case FlatOps.OP_PUSH_ALPHA:
              let rect = Self.readRect(ops, p)
              let alpha = min(max(Self.cg(ops, p + 4), 0), 1)
              cgContext.saveGState()
              cgContext.setAlpha(alpha)
              cgContext.beginTransparencyLayer(in: rect, auxiliaryInfo: nil)
              savedStack.append(.transparencyLayer)

            case FlatOps.OP_PUSH_TRANSLATE:
              cgContext.saveGState()
              savedStack.append(.gstate)
              cgContext.translateBy(x: Self.cg(ops, p), y: Self.cg(ops, p + 1))
              transformDepth += 1

            case FlatOps.OP_POP_CLIP:
              if clipDepth > 0 {
                clipDepth -= 1
                if clipDepth * 2 + 1 < clipBoundsStack.count {
                  clipTop = clipBoundsStack[clipDepth * 2]
                  clipBottom = clipBoundsStack[clipDepth * 2 + 1]
                }
              }
              popSavedState(cgContext)

            case FlatOps.OP_POP_ALPHA:
              popSavedState(cgContext)

            case FlatOps.OP_POP_TRANSLATE:
              if transformDepth > 0 { transformDepth -= 1 }
              popSavedState(cgContext)

            case FlatOps.OP_PUSH_TRANSFORM_2D:
              cgContext.saveGState()
              savedStack.append(.gstate)
              // `x' = a·x + c·y + e`, `y' = b·x + d·y + f`: `CGAffineTransform`'s own layout.
              cgContext.concatenate(
                CGAffineTransform(
                  a: Self.cg(ops, p), b: Self.cg(ops, p + 1), c: Self.cg(ops, p + 2),
                  d: Self.cg(ops, p + 3), tx: Self.cg(ops, p + 4), ty: Self.cg(ops, p + 5)))
              // Culling compares untransformed bounds: off while transformed.
              transformDepth += 1

            case FlatOps.OP_POP_TRANSFORM_2D:
              if transformDepth > 0 { transformDepth -= 1 }
              popSavedState(cgContext)

            case FlatOps.OP_DRAW_GRADIENT:
              drawGradient(cgContext: cgContext, ops: ops, p: p, key: i)

            case FlatOps.OP_DRAW_ICON_SLOT:
              drawIconSlot(cgContext: cgContext, scene: scene, ops: ops, p: p)

            case FlatOps.OP_PUSH_TEXT_SHADOW:
              textShadow = (
                dx: Self.cg(ops, p), dy: Self.cg(ops, p + 1), blur: max(0, Self.cg(ops, p + 2)),
                argb: ops[p + 3]
              )

            case FlatOps.OP_POP_TEXT_SHADOW:
              textShadow = nil

            default:
              break
            }
            count += 1
            i += words
          }
        }
      }
    }

    while !savedStack.isEmpty {
      popSavedState(cgContext)
    }
    lastOpCount = count
  }

  private func popSavedState(_ cgContext: CGContext) {
    guard let kind = savedStack.popLast() else { return }
    if kind == .transparencyLayer {
      cgContext.endTransparencyLayer()
    }
    cgContext.restoreGState()
  }

  @inline(__always)
  private static func f(_ ops: [Int32], _ i: Int) -> Float {
    Float(bitPattern: UInt32(bitPattern: ops[i]))
  }

  @inline(__always)
  private static func cg(_ ops: [Int32], _ i: Int) -> CGFloat {
    CGFloat(f(ops, i))
  }

  @inline(__always)
  private static func readRect(_ ops: [Int32], _ p: Int) -> CGRect {
    let l = cg(ops, p)
    let t = cg(ops, p + 1)
    let r = cg(ops, p + 2)
    let b = cg(ops, p + 3)
    return CGRect(x: l, y: t, width: max(0, r - l), height: max(0, b - t))
  }

  /// The common radius of the four radii at `r`, or -1 when they differ.
  @inline(__always)
  private static func uniformRadius(_ ops: [Int32], _ r: Int) -> CGFloat {
    let tl = ops[r]
    if ops[r + 1] == tl && ops[r + 2] == tl && ops[r + 3] == tl {
      return CGFloat(Float(bitPattern: UInt32(bitPattern: tl)))
    }
    return -1
  }

  private func fillRRect(cgContext: CGContext, ops: [Int32], p: Int, key: Int) {
    let rect = Self.readRect(ops, p)
    guard rect.width > 0 && rect.height > 0 else { return }
    let r = Self.uniformRadius(ops, p + 4)
    if r == 0 {
      cgContext.fill(rect)
    } else {
      cgContext.addPath(rrectPath(ops: ops, p: p, key: key))
      cgContext.fillPath()
    }
  }

  private func rrectPath(ops: [Int32], p: Int, key: Int) -> CGPath {
    if let cached = paths[key] {
      return cached
    }
    let rect = Self.readRect(ops, p)
    let tl = max(0, Self.cg(ops, p + 4))
    let tr = max(0, Self.cg(ops, p + 5))
    let br = max(0, Self.cg(ops, p + 6))
    let bl = max(0, Self.cg(ops, p + 7))
    let built = Self.makeRoundedRectPath(rect: rect, tl: tl, tr: tr, br: br, bl: bl)
    paths[key] = built
    return built
  }

  internal static func makeRoundedRectPath(
    rect: CGRect,
    tl: CGFloat,
    tr: CGFloat,
    br: CGFloat,
    bl: CGFloat
  ) -> CGPath {
    guard rect.width > 0 && rect.height > 0 else {
      return CGPath(rect: rect, transform: nil)
    }
    if tl == tr && tr == br && br == bl {
      if tl <= 0 {
        return CGPath(rect: rect, transform: nil)
      }
      let cr = min(tl, min(rect.width, rect.height) * 0.5)
      return CGPath(roundedRect: rect, cornerWidth: cr, cornerHeight: cr, transform: nil)
    }
    let maxR = min(rect.width, rect.height) * 0.5
    let rtl = min(tl, maxR)
    let rtr = min(tr, maxR)
    let rbr = min(br, maxR)
    let rbl = min(bl, maxR)

    let path = CGMutablePath()
    path.move(to: CGPoint(x: rect.minX + rtl, y: rect.minY))
    path.addLine(to: CGPoint(x: rect.maxX - rtr, y: rect.minY))
    if rtr > 0 {
      path.addArc(
        center: CGPoint(x: rect.maxX - rtr, y: rect.minY + rtr),
        radius: rtr,
        startAngle: -.pi / 2,
        endAngle: 0,
        clockwise: false
      )
    }
    path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY - rbr))
    if rbr > 0 {
      path.addArc(
        center: CGPoint(x: rect.maxX - rbr, y: rect.maxY - rbr),
        radius: rbr,
        startAngle: 0,
        endAngle: .pi / 2,
        clockwise: false
      )
    }
    path.addLine(to: CGPoint(x: rect.minX + rbl, y: rect.maxY))
    if rbl > 0 {
      path.addArc(
        center: CGPoint(x: rect.minX + rbl, y: rect.maxY - rbl),
        radius: rbl,
        startAngle: .pi / 2,
        endAngle: .pi,
        clockwise: false
      )
    }
    path.addLine(to: CGPoint(x: rect.minX, y: rect.minY + rtl))
    if rtl > 0 {
      path.addArc(
        center: CGPoint(x: rect.minX + rtl, y: rect.minY + rtl),
        radius: rtl,
        startAngle: .pi,
        endAngle: 1.5 * .pi,
        clockwise: false
      )
    }
    path.closeSubpath()
    return path
  }

  private func drawBorder(cgContext: CGContext, ops: [Int32], p: Int, key: Int) {
    let sw = Self.cg(ops, p + 8)
    guard sw > 0 else { return }
    let l = Self.cg(ops, p)
    let t = Self.cg(ops, p + 1)
    let w = Self.cg(ops, p + 2) - l
    let h = Self.cg(ops, p + 3) - t
    guard w > 0 && h > 0 else { return }
    let half = sw / 2
    let insetRect = CGRect(
      x: l + half,
      y: t + half,
      width: max(0, w - sw),
      height: max(0, h - sw)
    )
    let path: CGPath = {
      if let cached = paths[key] { return cached }
      let tl = max(0, Self.cg(ops, p + 4) - half)
      let tr = max(0, Self.cg(ops, p + 5) - half)
      let br = max(0, Self.cg(ops, p + 6) - half)
      let bl = max(0, Self.cg(ops, p + 7) - half)
      let built = Self.makeRoundedRectPath(rect: insetRect, tl: tl, tr: tr, br: br, bl: bl)
      paths[key] = built
      return built
    }()

    cgContext.saveGState()
    cgContext.setStrokeColor(cgColorFromArgb(ops[p + 9]))
    cgContext.setLineWidth(sw)
    switch ops[p + 10] {
    case FlatOps.BORDER_DASHED:
      cgContext.setLineCap(.butt)
      cgContext.setLineDash(phase: 0, lengths: [3 * sw, 3 * sw])
    case FlatOps.BORDER_DOTTED:
      cgContext.setLineCap(.round)
      cgContext.setLineDash(phase: 0, lengths: [0.01, 2 * sw])
    default:
      cgContext.setLineCap(.butt)
    }
    cgContext.addPath(path)
    cgContext.strokePath()
    cgContext.restoreGState()
  }

  /// An outer box shadow, drawn only outside the box (the op's shape inset by its spread), as CSS
  /// draws it: under a translucent background, the shadow fill must not show.
  /// The shadow of glyph run `runIndex` for one `OP_PUSH_TEXT_SHADOW` layer: its glyphs drawn off
  /// to the side with a `CGContext` shadow cast back by `dx + off` (so only the shadow lands), with
  /// the blur mapping of ``drawBoxShadow(cgContext:shape:tl:tr:br:bl:dx:dy:blur:spread:color:shapePath:)``
  /// for an unspread shadow. Without blur, the glyphs in the shadow color, offset. Glyphs only.
  internal static func drawGlyphRunShadow(
    cgContext: CGContext,
    shadow: (dx: CGFloat, dy: CGFloat, blur: CGFloat, argb: Int32),
    runs: UnsafeBufferPointer<Int32>,
    runIndex: Int,
    glyphs: UnsafeBufferPointer<Int32>,
    positions: UnsafeBufferPointer<Float>
  ) {
    let base = runIndex * FAST_TEXT_INTS_PER_RUN
    guard base + FAST_TEXT_INTS_PER_RUN <= runs.count else { return }
    let sizePx = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[base + 1])))
    let startGlyph = Int(runs[base + 5])
    let glyphCount = Int(runs[base + 6])
    guard glyphCount > 0, startGlyph >= 0, startGlyph + glyphCount <= glyphs.count,
      (startGlyph + glyphCount) * 2 <= positions.count,
      let ctFont = FastTextFontRegistry.getFont(fontId: runs[base], sizePt: sizePx)
    else { return }
    var minX = CGFloat.greatestFiniteMagnitude
    var maxX = -CGFloat.greatestFiniteMagnitude
    for i in 0..<glyphCount {
      let x = CGFloat(positions[(startGlyph + i) * 2])
      minX = min(minX, x)
      maxX = max(maxX, x)
    }
    cgContext.saveGState()
    let color = cgColorFromArgb(shadow.argb)
    if shadow.blur > 0 {
      let off = (maxX - minX) + sizePx * 2 + shadow.blur * 3 + abs(shadow.dx) + 256
      cgContext.setShadow(
        offset: CGSize(width: shadow.dx + off, height: shadow.dy), blur: shadow.blur * 2.0,
        color: color)
      cgContext.translateBy(x: -off, y: 0)
      cgContext.setFillColor(PlatformColor.black.cgColor)
    } else {
      cgContext.translateBy(x: shadow.dx, y: shadow.dy)
      cgContext.setFillColor(color)
    }
    cgContext.textMatrix = .identity
    cgContext.scaleBy(x: 1.0, y: -1.0)
    withUnsafeTemporaryAllocation(of: CGGlyph.self, capacity: glyphCount) { cgGlyphs in
      withUnsafeTemporaryAllocation(of: CGPoint.self, capacity: glyphCount) { cgPoints in
        for i in 0..<glyphCount {
          cgGlyphs[i] = CGGlyph(truncatingIfNeeded: glyphs[startGlyph + i])
          let posIdx = (startGlyph + i) * 2
          cgPoints[i] = CGPoint(x: CGFloat(positions[posIdx]), y: CGFloat(-positions[posIdx + 1]))
        }
        CTFontDrawGlyphs(
          ctFont, cgGlyphs.baseAddress!, cgPoints.baseAddress!, glyphCount, cgContext)
      }
    }
    cgContext.restoreGState()
  }

  private func drawBoxShadow(cgContext: CGContext, ops: [Int32], p: Int, key: Int) {
    let argb = ops[p + 12]
    let dx = Self.cg(ops, p + 8)
    let dy = Self.cg(ops, p + 9)
    let blur = max(0, Self.cg(ops, p + 10))
    let spread = Self.cg(ops, p + 11)
    let color = cgColorFromArgb(argb)
    let shape = Self.readRect(ops, p)
    let tl = max(0, Self.cg(ops, p + 4))
    let tr = max(0, Self.cg(ops, p + 5))
    let br = max(0, Self.cg(ops, p + 6))
    let bl = max(0, Self.cg(ops, p + 7))
    let uRadius = Self.uniformRadius(ops, p + 4)
    let shapePath: CGPath? = uRadius == 0 ? nil : rrectPath(ops: ops, p: p, key: key)
    Self.drawBoxShadow(
      cgContext: cgContext,
      shape: shape,
      tl: tl,
      tr: tr,
      br: br,
      bl: bl,
      dx: dx,
      dy: dy,
      blur: blur,
      spread: spread,
      color: color,
      shapePath: shapePath
    )
  }

  internal static func drawBoxShadow(
    cgContext: CGContext,
    shape: CGRect,
    tl: CGFloat,
    tr: CGFloat,
    br: CGFloat,
    bl: CGFloat,
    dx: CGFloat,
    dy: CGFloat,
    blur: CGFloat,
    spread: CGFloat,
    color: CGColor,
    shapePath: CGPath? = nil
  ) {
    guard shape.width > 0 && shape.height > 0 else { return }
    cgContext.saveGState()
    let box = shape.insetBy(dx: spread, dy: spread)
    let reach = blur * 3 + abs(dx) + abs(dy) + 1
    if box.width > 0 && box.height > 0 {
      let boxPath = makeRoundedRectPath(rect: box, tl: tl, tr: tr, br: br, bl: bl)
      // Everything the shadow can reach, less the box (even-odd).
      cgContext.addRect(shape.insetBy(dx: -reach, dy: -reach))
      cgContext.addPath(boxPath)
      cgContext.clip(using: .evenOdd)
    }
    if blur > 0 {
      let off: CGFloat = spread > 0 ? (shape.width + reach * 2 + 256) : 0
      cgContext.setShadow(
        offset: CGSize(width: dx + off, height: dy),
        blur: spread != 0 ? blur : blur * 2.0,
        color: color
      )
      if off != 0 {
        cgContext.translateBy(x: -off, y: 0)
      }
      cgContext.setFillColor(PlatformColor.black.cgColor)
    } else {
      cgContext.translateBy(x: dx, y: dy)
      cgContext.setFillColor(color)
    }
    if tl == 0 && tr == 0 && br == 0 && bl == 0 {
      cgContext.fill(shape)
    } else {
      let path = shapePath ?? makeRoundedRectPath(rect: shape, tl: tl, tr: tr, br: br, bl: bl)
      cgContext.addPath(path)
      cgContext.fillPath()
    }
    cgContext.restoreGState()
  }

  private func drawSvgPath(cgContext: CGContext, scene: FlatScene, ops: [Int32], p: Int) {
    guard let d = scene.string(ops[p + 8]), !d.isEmpty else { return }
    let swiftPath = SvgPathCache.getOrParseSvgPath(d)
    guard !swiftPath.isEmpty else { return }
    let cgPath = swiftPath.cgPath

    let l = Self.cg(ops, p)
    let t = Self.cg(ops, p + 1)
    let w = Self.cg(ops, p + 2)
    let h = Self.cg(ops, p + 3)
    let vbx = Self.cg(ops, p + 4)
    let vby = Self.cg(ops, p + 5)
    let vbw = Self.cg(ops, p + 6)
    let vbh = Self.cg(ops, p + 7)
    let sx: CGFloat = vbw > 0 ? (w / vbw) : 1
    let sy: CGFloat = vbh > 0 ? (h / vbh) : 1
    let fillArgb = ops[p + 9]
    let strokeArgb = ops[p + 10]

    cgContext.saveGState()
    cgContext.translateBy(x: l - vbx * sx, y: t - vby * sy)
    if sx != 1 || sy != 1 {
      cgContext.scaleBy(x: sx, y: sy)
    }
    if (UInt32(bitPattern: fillArgb) >> 24) != 0 {
      cgContext.setFillColor(cgColorFromArgb(fillArgb))
      cgContext.addPath(cgPath)
      cgContext.fillPath()
    }
    if (UInt32(bitPattern: strokeArgb) >> 24) != 0 {
      cgContext.setStrokeColor(cgColorFromArgb(strokeArgb))
      cgContext.setLineWidth(Self.cg(ops, p + 11))
      cgContext.setLineCap(.butt)
      cgContext.addPath(cgPath)
      cgContext.strokePath()
    }
    cgContext.restoreGState()
  }

  private func drawImageSlot(
    cgContext: CGContext,
    scene: FlatScene,
    ops: [Int32],
    p: Int,
    key: Int,
    images: FlatImageSource?
  ) {
    let url = scene.string(ops[p + 8])
    let loaded = (url != nil && images != nil) ? images?.image(url: url!) : nil
    let iw = loaded?.width ?? -1
    let ih = loaded?.height ?? -1
    guard let image = loaded, iw > 0, ih > 0 else {
      let ph = ops[p + 10]
      cgContext.setFillColor(cgColorFromArgb(ph))
      fillRRect(cgContext: cgContext, ops: ops, p: p, key: key)
      return
    }
    let rect = Self.readRect(ops, p)
    let l = rect.minX
    let t = rect.minY
    let w = rect.width
    let h = rect.height
    guard w > 0 && h > 0 else { return }

    cgContext.saveGState()
    let r = Self.uniformRadius(ops, p + 4)
    if r == 0 {
      cgContext.clip(to: rect)
    } else {
      cgContext.addPath(rrectPath(ops: ops, p: p, key: key))
      cgContext.clip()
    }

    let fw = w / iw
    let fh = h / ih
    let sx: CGFloat
    let sy: CGFloat
    switch ops[p + 9] {
    case FlatOps.SCALE_CONTAIN:
      sx = min(fw, fh)
      sy = sx
    case FlatOps.SCALE_COVER:
      sx = max(fw, fh)
      sy = sx
    case FlatOps.SCALE_NONE:
      sx = 1
      sy = 1
    case FlatOps.SCALE_SCALE_DOWN:
      sx = min(1, min(fw, fh))
      sy = sx
    default:
      sx = fw
      sy = fh
    }
    let dw = iw * sx
    let dh = ih * sy
    let dl = l + (w - dw) / 2
    let dt = t + (h - dh) / 2
    let dstRect = CGRect(x: dl, y: dt, width: dw, height: dh)

    #if canImport(UIKit)
      UIGraphicsPushContext(cgContext)
      image.uiImage.draw(in: dstRect)
      UIGraphicsPopContext()
    #elseif canImport(AppKit)
      NSGraphicsContext.saveGraphicsState()
      NSGraphicsContext.current = NSGraphicsContext(cgContext: cgContext, flipped: true)
      image.uiImage.draw(in: dstRect)
      NSGraphicsContext.restoreGraphicsState()
    #endif
    cgContext.restoreGState()
  }

  /// An `ICON` drawn as `IconNodeView` (MediaComponents.swift) draws it: the SF Symbol of
  /// its resolved name at the op's point size and weight, in the fill variant the node or an
  /// outline alias asks for, tinted (`UIColor.label` for the SDK default, as `Color.primary`), and
  /// flipped in RTL when the node's `mirror_in_rtl` asks for a symbol that does not localize itself.
  /// The content box is the symbol's own frame (`register_icon_symbol_metrics`); the glyph is
  /// centered in it. A name with no SF Symbol draws nothing.
  private func drawIconSlot(cgContext: CGContext, scene: FlatScene, ops: [Int32], p: Int) {
    #if canImport(UIKit)
      guard let name = scene.string(ops[p + 4]) else { return }
      let rect = Self.readRect(ops, p)
      guard rect.width > 0, rect.height > 0 else { return }
      let flags = ops[p + 6]
      let cssWeight = ops[p + 7]
      let iconFill: IconFill =
        (flags & FlatOps.ICON_FLAG_FILL_OUTLINE) != 0
        ? .outline
        : ((flags & FlatOps.ICON_FLAG_FILL_FILLED) != 0 ? .filled : .unspecified)
      if let bundleGlyph = SemanticIcons.resolveBundleGlyph(
        name, fill: iconFill, cssWeight: cssWeight)
      {
        let tintColor: CGColor =
          (flags & FlatOps.ICON_FLAG_DEFAULT_TINT) != 0
          ? UIColor.label.cgColor : cgColorFromArgb(ops[p + 5])
        let flip =
          (flags & FlatOps.ICON_FLAG_RTL) != 0
          && ((flags & FlatOps.ICON_FLAG_MIRROR_IN_RTL) != 0 || bundleGlyph.mirrorRtl)
        cgContext.saveGState()
        if flip {
          cgContext.translateBy(x: rect.maxX, y: rect.minY)
          cgContext.scaleBy(
            x: -rect.width / bundleGlyph.viewBoxW, y: rect.height / bundleGlyph.viewBoxH)
        } else {
          cgContext.translateBy(x: rect.minX, y: rect.minY)
          cgContext.scaleBy(
            x: rect.width / bundleGlyph.viewBoxW, y: rect.height / bundleGlyph.viewBoxH)
        }
        if bundleGlyph.viewBoxMinX != 0 || bundleGlyph.viewBoxMinY != 0 {
          cgContext.translateBy(x: -bundleGlyph.viewBoxMinX, y: -bundleGlyph.viewBoxMinY)
        }
        for bp in bundleGlyph.paths {
          let baseCg = bp.argb != 0 ? cgColorFromArgb(Int32(bitPattern: bp.argb)) : tintColor
          let finalCg =
            bp.opacity < 1.0
            ? (baseCg.copy(alpha: baseCg.alpha * bp.opacity) ?? baseCg) : baseCg
          cgContext.beginPath()
          cgContext.addPath(bp.path.cgPath)
          cgContext.setFillColor(finalCg)
          cgContext.fillPath(using: bp.evenOdd ? .evenOdd : .winding)
        }
        cgContext.restoreGState()
        return
      }
      let resolved = SemanticIcons.resolve(name)
      guard !resolved.symbol.isEmpty else { return }
      let pointSize = max(1, Self.cg(ops, p + 8))
      let weight = IconSpec.symbolWeight(cssWeight: ops[p + 7])
      let config = UIImage.SymbolConfiguration(
        pointSize: pointSize, weight: IconSpec.uiSymbolWeight(weight))
      let filled = (flags & FlatOps.ICON_FLAG_FILL_FILLED) != 0
      var image: UIImage?
      if filled {
        image = UIImage(systemName: resolved.symbol + ".fill", withConfiguration: config)
      }
      if image == nil {
        image = UIImage(systemName: resolved.symbol, withConfiguration: config)
      }
      guard let symbol = image else { return }
      let tint: UIColor =
        (flags & FlatOps.ICON_FLAG_DEFAULT_TINT) != 0
        ? UIColor.label : UIColor(cgColor: cgColorFromArgb(ops[p + 5]))
      let tinted = symbol.withTintColor(tint, renderingMode: .alwaysOriginal)
      let size = tinted.size
      let dst = CGRect(
        x: rect.midX - size.width / 2, y: rect.midY - size.height / 2,
        width: size.width, height: size.height)
      let flip =
        (flags & FlatOps.ICON_FLAG_RTL) != 0
        && IconSpec.flipsInRtl(
          mirrorInRtl: (flags & FlatOps.ICON_FLAG_MIRROR_IN_RTL) != 0, flags: resolved.flags)
      cgContext.saveGState()
      if flip {
        cgContext.translateBy(x: rect.midX * 2, y: 0)
        cgContext.scaleBy(x: -1, y: 1)
      }
      UIGraphicsPushContext(cgContext)
      tinted.draw(in: dst)
      UIGraphicsPopContext()
      cgContext.restoreGState()
    #endif
  }

  private func drawGradient(cgContext: CGContext, ops: [Int32], p: Int, key: Int) {
    let cached: CachedGradient
    if let hit = gradients[key] {
      cached = hit
    } else {
      let n = max(0, Int(ops[p + 13]))
      guard n > 0 else { return }
      let x0 = Self.cg(ops, p + 9)
      let y0 = Self.cg(ops, p + 10)
      let x1 = Self.cg(ops, p + 11)
      let y1 = Self.cg(ops, p + 12)
      let kind = ops[p + 8]
      if n == 1 {
        let single = cgColorFromArgb(ops[p + 15])
        let entry = CachedGradient(
          cgGradient: nil,
          kind: kind,
          start: CGPoint(x: x0, y: y0),
          end: CGPoint(x: x1, y: y1),
          singleColor: single
        )
        gradients[key] = entry
        cached = entry
      } else {
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        var cgColors: [CGColor] = []
        var locations: [CGFloat] = []
        cgColors.reserveCapacity(n)
        locations.reserveCapacity(n)
        for idx in 0..<n {
          locations.append(Self.cg(ops, p + 14 + idx * 2))
          cgColors.append(cgColorFromArgb(ops[p + 15 + idx * 2]))
        }
        guard
          let grad = CGGradient(
            colorsSpace: colorSpace,
            colors: cgColors as CFArray,
            locations: locations
          )
        else { return }
        let entry = CachedGradient(
          cgGradient: grad,
          kind: kind,
          start: CGPoint(x: x0, y: y0),
          end: CGPoint(x: x1, y: y1),
          singleColor: nil
        )
        gradients[key] = entry
        cached = entry
      }
    }

    if let single = cached.singleColor {
      cgContext.setFillColor(single)
      fillRRect(cgContext: cgContext, ops: ops, p: p, key: key)
      return
    }
    guard let cgGradient = cached.cgGradient else { return }

    let rect = Self.readRect(ops, p)
    guard rect.width > 0 && rect.height > 0 else { return }
    cgContext.saveGState()
    let r = Self.uniformRadius(ops, p + 4)
    if r == 0 {
      cgContext.clip(to: rect)
    } else {
      cgContext.addPath(rrectPath(ops: ops, p: p, key: key))
      cgContext.clip()
    }
    let options: CGGradientDrawingOptions = [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    if cached.kind == FlatOps.GRADIENT_RADIAL {
      let radius = max(cached.end.x, 0.001)
      cgContext.drawRadialGradient(
        cgGradient,
        startCenter: cached.start,
        startRadius: 0,
        endCenter: cached.start,
        endRadius: radius,
        options: options
      )
    } else {
      cgContext.drawLinearGradient(
        cgGradient,
        start: cached.start,
        end: cached.end,
        options: options
      )
    }
    cgContext.restoreGState()
  }
}
