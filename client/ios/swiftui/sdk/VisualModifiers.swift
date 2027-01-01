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

// Box-model layout, paint/border facet caches, style modifiers, and accessibility modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

let zeroCornerShape = AnyShape(RoundedRectangle(cornerRadius: 0.0))

/// Percentage corner radii (top-left, top-right, bottom-right, bottom-left), each a fraction of
/// the box's shorter side added to the corner's length once the box is laid out. Compose's
/// `CornerSize(percent)` resolves the same way, so `border-radius: 50%` on a square is a circle.
struct CornerFractions: Equatable {
  var tl: CGFloat = 0
  var tr: CGFloat = 0
  var br: CGFloat = 0
  var bl: CGFloat = 0

  static let zero = CornerFractions()

  var isZero: Bool { tl <= 0 && tr <= 0 && br <= 0 && bl <= 0 }

  /// The corner lengths `tl`...`bl` plus these fractions of a `width` x `height` box.
  func resolve(
    tl dtl: CGFloat, tr dtr: CGFloat, br dbr: CGFloat, bl dbl: CGFloat, width: CGFloat,
    height: CGFloat
  ) -> (tl: CGFloat, tr: CGFloat, br: CGFloat, bl: CGFloat) {
    let side = max(0, min(width, height))
    return (
      dtl + max(0, tl) * side, dtr + max(0, tr) * side, dbr + max(0, br) * side,
      dbl + max(0, bl) * side
    )
  }
}

/// Paints a `NodeBackground` behind the content.
struct NodeBackgroundModifier: ViewModifier {
  let background: NodeBackground
  var shape: AnyShape? = nil
  var isEnabled: Bool = true
  var allowsHitTesting: Bool = true

  func body(content: Content) -> some View {
    content.background {
      if isEnabled {
        // Corners, gradient angles and image positions are physical: not mirrored again in RTL.
        NodeBackgroundView(background: background, shape: shape)
          .environment(\.layoutDirection, .leftToRight)
          .allowsHitTesting(allowsHitTesting)
      }
    }
  }
}

/// Applies platform-adaptive surface materials (Liquid Glass, system blur materials) or explicit
/// `backdrop-filter: blur(...)` behind a node.
struct SurfaceMaterialModifier: ViewModifier {
  let material: SurfaceMaterial
  let backdropBlur: CGFloat?
  let tintColor: Color?
  let shape: AnyShape
  let isInteractive: Bool
  let isPressedOrHovered: Bool
  var allowsHitTesting: Bool = true

  private var isActive: Bool {
    switch material {
    case .ultraThin, .thin, .regular, .thick, .chrome, .liquidGlass, .liquidGlassClear:
      return true
    default:
      return (backdropBlur ?? 0.0) > 0.0
    }
  }

  private var resolvedMaterial: Material {
    switch material {
    case .ultraThin, .liquidGlass, .liquidGlassClear:
      return .ultraThinMaterial
    case .thin:
      return .thinMaterial
    case .regular, .tonal:
      return .regularMaterial
    case .thick:
      return .thickMaterial
    case .chrome:
      return .bar
    case .unspecified, .none:
      let blur = backdropBlur ?? 0.0
      if blur <= 8.0 { return .ultraThinMaterial }
      if blur <= 14.0 { return .thinMaterial }
      if blur <= 20.0 { return .regularMaterial }
      return .thickMaterial
    }
  }

  private var isLiquidGlass: Bool {
    material == .liquidGlass || material == .liquidGlassClear
  }

  func body(content: Content) -> some View {
    content
      .background {
        if isActive {
          ZStack {
            shape.fill(resolvedMaterial)
              .opacity(material == .liquidGlassClear ? 0.78 : 1.0)
            if let tint = tintColor {
              if material == .unspecified || material == .none {
                shape.fill(tint)
              } else {
                shape.fill(tint.opacity(isLiquidGlass ? 0.22 : 0.18))
              }
            }
            if isLiquidGlass && isInteractive && isPressedOrHovered {
              shape.fill(Color.white.opacity(0.14))
            }
          }
          .allowsHitTesting(allowsHitTesting)
        }
      }
      .overlay {
        if isActive && isLiquidGlass {
          shape.stroke(
            LinearGradient(
              colors: [
                Color.white.opacity(material == .liquidGlass ? 0.55 : 0.35),
                Color.white.opacity(0.08),
              ],
              startPoint: .topLeading,
              endPoint: .bottomTrailing
            ),
            lineWidth: 0.75
          )
          .allowsHitTesting(false)
        }
      }
  }
}

/// Clips the content to the node's corner shape when corners are rounded.
struct NodeClipShapeModifier: ViewModifier {
  let shape: AnyShape?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let shape = shape {
      content.clipShape(PhysicalShape(shape))
    } else {
      content
    }
  }
}

/// Draws the node's CSS `outline` over the content.
struct NodeOutlineModifier: ViewModifier {
  let outline: NodeOutline?

  func body(content: Content) -> some View {
    content.overlay {
      if !PerfFlags.mergedModifiers || outline != nil {
        NodeOutlineView(outline: outline)
      }
    }
  }
}

/// CSS circular-arc rounded rectangle shape (with optional inward `insetBy` that also reduces
/// positive corner radii by `insetBy`, matching CSS `border` / `outline` inner/outer radii and
/// `FlatSceneReplayer.makeRoundedRectPath`).
///
/// `fractions` are percentage corners, resolved against the node's box: `rect` itself, or `rect`
/// inset by `grow` when the shape is drawn outset from the box (an outline), in which case a
/// percentage corner grows by `grow` as the caller grows the length corners.
/// A shape whose geometry is already physical (logical corners resolved against the node's
/// direction): SwiftUI must not mirror it again in a right-to-left layout.
internal struct PhysicalShape: Shape {
  let base: AnyShape
  init<S: Shape>(_ base: S) { self.base = AnyShape(base) }
  func path(in rect: CGRect) -> Path { base.path(in: rect) }
  var layoutDirectionBehavior: LayoutDirectionBehavior { .fixed }
}

internal struct RoundedRectShape: Shape {
  let tl: CGFloat
  let tr: CGFloat
  let br: CGFloat
  let bl: CGFloat
  var insetBy: CGFloat = 0
  var fractions: CornerFractions = .zero
  var grow: CGFloat = 0

  /// The corners are physical (logical `start` / `end` corners were already resolved against the
  /// node's direction), so the shape must not be mirrored again in a right-to-left layout, which
  /// SwiftUI does to a `Shape` by default.
  var layoutDirectionBehavior: LayoutDirectionBehavior { .fixed }

  func path(in rect: CGRect) -> Path {
    let r = insetBy != 0 ? rect.insetBy(dx: insetBy, dy: insetBy) : rect
    guard r.width > 0 && r.height > 0 else { return Path() }
    var c = (tl: tl, tr: tr, br: br, bl: bl)
    if !fractions.isZero {
      let box = grow != 0 ? rect.insetBy(dx: grow, dy: grow) : rect
      let side = max(0, min(box.width, box.height))
      let pct = { (len: CGFloat, f: CGFloat) -> CGFloat in f > 0 ? len + f * side + grow : len }
      c = (
        pct(tl, fractions.tl), pct(tr, fractions.tr), pct(br, fractions.br),
        pct(bl, fractions.bl)
      )
    }
    let adj = { (rad: CGFloat) -> CGFloat in
      rad <= 0 ? 0 : max(0, rad - insetBy)
    }
    return Path(
      FlatSceneReplayer.makeRoundedRectPath(
        rect: r, tl: adj(c.tl), tr: adj(c.tr), br: adj(c.br), bl: adj(c.bl)))
  }
}

/// CSS `opacity` + `transform`; see `View.applyAetherTransform`.
struct TransformModifier: ViewModifier {
  let opacity: Double
  let scaleX: CGFloat
  let scaleY: CGFloat
  let rotationDeg: CGFloat
  let translationX: CGFloat
  let translationY: CGFloat
  var skewXDeg: CGFloat = 0.0
  var skewYDeg: CGFloat = 0.0
  var anchor: UnitPoint = .center
  var anchorOffset: CGSize = .zero
  var canElideIdentityTransform: Bool = false
  /// A percentage `translate`, as fractions of the view's own width and height.
  var translationFraction: CGSize = .zero

  @ViewBuilder
  func body(content: Content) -> some View {
    if PerfFlags.mergedModifiers && canElideIdentityTransform
      && scaleX == 1.0 && scaleY == 1.0 && rotationDeg == 0.0
      && translationX == 0.0 && translationY == 0.0 && translationFraction == .zero
      && skewXDeg == 0.0 && skewYDeg == 0.0
    {
      if opacity < 1.0 {
        content.compositingGroup().opacity(opacity)
      } else if opacity != 1.0 {
        content.opacity(opacity)
      } else {
        content
      }
    } else {
      content.applyAetherTransform(
        opacity: opacity, scaleX: scaleX, scaleY: scaleY, rotationDeg: rotationDeg,
        translationX: translationX, translationY: translationY, skewXDeg: skewXDeg,
        skewYDeg: skewYDeg, anchor: anchor, anchorOffset: anchorOffset,
        translationFraction: translationFraction)
    }
  }
}

/// What paints behind a node: a flat colour, a legacy two-stop vertical gradient from a bound
/// `linear-gradient(...)` string, or a typed `GradientInfo` (`LayoutStyle.background_gradient`)
/// optionally layered over a solid `baseColor`.
enum NodeBackground {
  case color(Color)
  case verticalGradient(Color, Color)
  case gradient(TypedGradient, baseColor: Color)
}

/// Renders a `NodeBackground`. A value-driven view rather than an `AnyView` chosen per body, so
/// switching between a colour and a gradient is a branch change SwiftUI can diff.
struct NodeBackgroundView: View {
  let background: NodeBackground
  var shape: AnyShape? = nil

  @ViewBuilder
  private func fillView<S: ShapeStyle>(_ style: S) -> some View {
    if let shape = shape {
      shape.fill(style)
    } else {
      Rectangle().fill(style)
    }
  }

  /// The gradient's CSS shading in `rect`: a `linear-gradient` line through the rect's centre
  /// long enough to reach its corners, or a `farthest-corner` circle centred in it.
  private static func gradientShading(
    _ grad: TypedGradient, _ gradient: Gradient, in rect: CGRect
  ) -> GraphicsContext.Shading {
    let center = CGPoint(x: rect.midX, y: rect.midY)
    if grad.isRadial {
      return .radialGradient(
        gradient, center: center, startRadius: 0,
        endRadius: max(hypot(rect.width, rect.height) / 2.0, 0.5))
    }
    let radians = grad.angleDeg * .pi / 180.0
    let dx = CGFloat(sin(radians))
    let dy = CGFloat(-cos(radians))
    let halfLength = (abs(rect.width * dx) + abs(rect.height * dy)) / 2.0
    return .linearGradient(
      gradient,
      startPoint: CGPoint(x: center.x - dx * halfLength, y: center.y - dy * halfLength),
      endPoint: CGPoint(x: center.x + dx * halfLength, y: center.y + dy * halfLength))
  }

  /// A `background-size` tile of the gradient repeated across the box from its top-left corner,
  /// as CSS repeats a background image by default. Mirrors Android `GradientBrush`.
  @ViewBuilder
  private func tiledGradientLayer(
    _ grad: TypedGradient, _ gradient: Gradient, tile: BackgroundTile
  ) -> some View {
    let canvas = Canvas { context, size in
      let resolved = tile.resolve(in: size)
      guard resolved.width.isFinite, resolved.height.isFinite,
        resolved.width > 0, resolved.height > 0
      else { return }
      // At least 1/64 of the box (and 1pt) per step so sub-point tiles cannot spin the loop,
      // and at most one box step when the tile exceeds the box on that axis.
      let tw = max(resolved.width, 1)
      let th = max(resolved.height, 1)
      let stepW = min(max(tw, size.width / 64), max(size.width, 1))
      let stepH = min(max(th, size.height / 64), max(size.height, 1))
      var y: CGFloat = 0
      while y < size.height {
        var x: CGFloat = 0
        while x < size.width {
          let tileRect = CGRect(x: x, y: y, width: tw, height: th)
          let clipRect = CGRect(x: x, y: y, width: stepW, height: stepH)
          context.fill(Path(clipRect), with: Self.gradientShading(grad, gradient, in: tileRect))
          x += stepW
        }
        y += stepH
      }
    }
    if let shape = shape {
      canvas.clipShape(shape)
    } else {
      canvas
    }
  }

  @ViewBuilder
  private func gradientLayer(_ grad: TypedGradient) -> some View {
    if let tile = grad.tile {
      let swiftStops = grad.stops.map { Gradient.Stop(color: $0.color, location: $0.offset) }
      let swiftGradient = Gradient(stops: swiftStops)
      tiledGradientLayer(grad, swiftGradient, tile: tile)
    } else {
      let canvas = Canvas { context, size in
        guard size.width > 0, size.height > 0, !grad.stops.isEmpty else { return }
        context.withCGContext { cgContext in
          if grad.stops.count == 1 {
            cgContext.setFillColor(
              cgColorFromArgb(Int32(bitPattern: argbFromSwiftUIColor(grad.stops[0].color))))
            cgContext.fill(CGRect(origin: .zero, size: size))
            return
          }
          let colorSpace = CGColorSpaceCreateDeviceRGB()
          var cgColors: [CGColor] = []
          var locations: [CGFloat] = []
          cgColors.reserveCapacity(grad.stops.count)
          locations.reserveCapacity(grad.stops.count)
          for stop in grad.stops {
            locations.append(stop.offset)
            cgColors.append(
              cgColorFromArgb(Int32(bitPattern: argbFromSwiftUIColor(stop.color))))
          }
          guard
            let cgGradient = CGGradient(
              colorsSpace: colorSpace,
              colors: cgColors as CFArray,
              locations: locations
            )
          else { return }
          let cx = size.width * 0.5
          let cy = size.height * 0.5
          if grad.isRadial {
            let radius = max(hypot(size.width, size.height) * 0.5, 0.5)
            let center = CGPoint(x: cx, y: cy)
            cgContext.drawRadialGradient(
              cgGradient,
              startCenter: center,
              startRadius: 0,
              endCenter: center,
              endRadius: radius,
              options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
            )
          } else {
            let radians = grad.angleDeg * .pi / 180.0
            let dx = CGFloat(sin(radians))
            let dy = CGFloat(-cos(radians))
            let halfLength = (abs(size.width * dx) + abs(size.height * dy)) * 0.5
            let start = CGPoint(x: cx - dx * halfLength, y: cy - dy * halfLength)
            let end = CGPoint(x: cx + dx * halfLength, y: cy + dy * halfLength)
            cgContext.drawLinearGradient(
              cgGradient,
              start: start,
              end: end,
              options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
            )
          }
        }
      }
      if let shape = shape {
        canvas.clipShape(shape)
      } else {
        canvas
      }
    }
  }

  @ViewBuilder
  var body: some View {
    switch background {
    case .color(let color):
      if let shape = shape {
        shape.fill(color)
      } else {
        color
      }
    case .verticalGradient(let top, let bottom):
      let gradient = LinearGradient(
        gradient: Gradient(colors: [top, bottom]), startPoint: .top, endPoint: .bottom)
      if let shape = shape {
        shape.fill(gradient)
      } else {
        gradient
      }
    case .gradient(let grad, let baseColor):
      if baseColor != Color.clear {
        ZStack {
          if let shape = shape {
            shape.fill(baseColor)
          } else {
            baseColor
          }
          gradientLayer(grad)
        }
      } else {
        gradientLayer(grad)
      }
    }
  }
}

/// CSS `outline`: a stroke drawn `expand` points outside the node's corner shape.
struct NodeOutline {
  let shape: AnyShape
  let color: Color
  let strokeStyle: StrokeStyle
  let expand: CGFloat
}

/// Renders an optional `NodeOutline` as an overlay; nil draws nothing.
struct NodeOutlineView: View {
  let outline: NodeOutline?

  var body: some View {
    if let outline = outline {
      outline.shape
        .stroke(outline.color, style: outline.strokeStyle)
        .padding(-outline.expand)
        .allowsHitTesting(false)
        .environment(\.layoutDirection, .leftToRight)
    }
  }
}

/// Base paint values (corner radii, shadows, outline, background color) resolved once per paint
/// facet id (`UpbNode.styleRef(vp:).paint`) and shared by every node whose style links that facet,
/// the counterpart of Android's `leanPaintEntry`. A facet id names the same resolved paint until
/// the tree generation or the color scheme (`invalidate()`, called on a restyle) changes, and the
/// render-flag bits that gate each reader are part of the key. Border is not cached here: its
/// width and style are layout and only its color is paint, so `BorderFacetCache` keys it by
/// (layout id, paint id).
@MainActor
enum PaintFacetCache {
  /// A node's typed corner radii, before RTL mapping.
  struct Corners {
    var uniform: CGFloat?
    var topLeft: CGFloat?
    var topRight: CGFloat?
    var bottomLeft: CGFloat?
    var bottomRight: CGFloat?
    var topStart: CGFloat?
    var topEnd: CGFloat?
    var bottomStart: CGFloat?
    var bottomEnd: CGFloat?
    /// Percentage corners (`border-radius: 50%`), as fractions of the box's shorter side; a
    /// corner is a length (above) or a fraction, never both.
    var topLeftFraction: CGFloat?
    var topRightFraction: CGFloat?
    var bottomLeftFraction: CGFloat?
    var bottomRightFraction: CGFloat?
    var topStartFraction: CGFloat?
    var topEndFraction: CGFloat?
    var bottomStartFraction: CGFloat?
    var bottomEndFraction: CGFloat?

    init(node: UpbNode, vp: Int64, viewportState: AetherHostState) {
      uniform = node.cornerRadiusCgFloat(vp: vp, viewportState: viewportState)
      topLeft = node.borderTopLeftRadiusCgFloat(vp: vp, viewportState: viewportState)
      topRight = node.borderTopRightRadiusCgFloat(vp: vp, viewportState: viewportState)
      bottomLeft = node.borderBottomLeftRadiusCgFloat(vp: vp, viewportState: viewportState)
      bottomRight = node.borderBottomRightRadiusCgFloat(vp: vp, viewportState: viewportState)
      topStart = node.borderTopStartRadiusCgFloat(vp: vp, viewportState: viewportState)
      topEnd = node.borderTopEndRadiusCgFloat(vp: vp, viewportState: viewportState)
      bottomStart = node.borderBottomStartRadiusCgFloat(vp: vp, viewportState: viewportState)
      bottomEnd = node.borderBottomEndRadiusCgFloat(vp: vp, viewportState: viewportState)
      topLeftFraction = node.borderTopLeftRadiusFraction(vp: vp)
      topRightFraction = node.borderTopRightRadiusFraction(vp: vp)
      bottomLeftFraction = node.borderBottomLeftRadiusFraction(vp: vp)
      bottomRightFraction = node.borderBottomRightRadiusFraction(vp: vp)
      topStartFraction = node.borderTopStartRadiusFraction(vp: vp)
      topEndFraction = node.borderTopEndRadiusFraction(vp: vp)
      bottomStartFraction = node.borderBottomStartRadiusFraction(vp: vp)
      bottomEndFraction = node.borderBottomEndRadiusFraction(vp: vp)
    }
  }

  struct Key: Equatable {
    var vp: Int64
    var generation: Int32
    var epoch: UInt32
    var isDark: Bool
    var highContrast: Bool
    var tokensGeneration: UInt64
    var paintId: UInt32
    var flags: UInt64
  }

  struct Entry {
    let key: Key
    let corners: Corners?
    let boxShadows: [TypedBoxShadow]
    let outline: TypedOutline?
    let background: Color?
    let backgroundGradient: TypedGradient?
    let surfaceMaterial: SurfaceMaterial
    let backdropBlur: CGFloat?
  }

  private static let flagMask: UInt64 =
    STYLE_MASK_RADIUS | STYLE_MASK_BOX_SHADOWS | STYLE_MASK_OUTLINE
    | RENDER_FLAG_HAS_BACKGROUND_COLOR | STYLE_MASK_BACKGROUND_GRADIENT
  private static var epoch: UInt32 = 0
  private static var slots = [Entry?](repeating: nil, count: 1024)

  /// Forgets every entry: what a facet id resolves to changed (a color scheme restyle).
  static func invalidate() {
    epoch &+= 1
    slots = [Entry?](repeating: nil, count: 1024)
  }

  /// `node`'s base paint values, from the cache or built from the node on a miss; nil when the
  /// node's style has no paint facet id (its overrides replace it, no style, a stale handle).
  static func entry(
    node: UpbNode, vp: Int64, flags: UInt64, viewportState: AetherHostState
  ) -> Entry? {
    guard vp != 0, let paintId = node.styleRef(vp: vp)?.paint, paintId > 0,
      paintId != STYLE_FACET_OWN
    else { return nil }
    let key = Key(
      vp: vp, generation: c_upb_tree_generation(vp), epoch: epoch,
      isDark: upbColorSchemeIsDark(), highContrast: upbHighContrastIsOn(),
      tokensGeneration: TokenResolver.shared.cacheGeneration,
      paintId: paintId, flags: flags & flagMask)
    let idx = Int(paintId & UInt32(slots.count - 1))
    if let cached = slots[idx], cached.key == key { return cached }
    let hasBg = (flags & RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0
    let entry = Entry(
      key: key,
      corners: (flags & STYLE_MASK_RADIUS) != 0
        ? Corners(node: node, vp: vp, viewportState: viewportState) : nil,
      boxShadows: (flags & STYLE_MASK_BOX_SHADOWS) != 0
        ? node.boxShadowsList(vp: vp, viewportState: viewportState) : [],
      outline: (flags & STYLE_MASK_OUTLINE) != 0
        ? node.outlineVal(vp: vp, viewportState: viewportState) : nil,
      background: hasBg
        ? node.backgroundColorVal(vp: vp, viewportState: viewportState) : nil,
      backgroundGradient: (flags & STYLE_MASK_BACKGROUND_GRADIENT) != 0
        ? node.backgroundGradientVal(vp: vp, viewportState: viewportState) : nil,
      surfaceMaterial: hasBg
        ? node.surfaceMaterialVal(vp: vp, viewportState: viewportState) : .unspecified,
      backdropBlur: hasBg
        ? node.backdropBlurCgFloat(vp: vp, viewportState: viewportState) : nil)
    slots[idx] = entry
    return entry
  }
}

/// A node's typed border and border sides resolved once per (layout facet id, paint facet id):
/// border width and style live in the layout facet, its color in the paint facet. The
/// counterpart of Android's `leanBorderEntry`; invalidated with `PaintFacetCache`.
@MainActor
enum BorderFacetCache {
  struct Key: Equatable {
    var vp: Int64
    var generation: Int32
    var epoch: UInt32
    var isDark: Bool
    var highContrast: Bool
    var tokensGeneration: UInt64
    var layoutId: UInt32
    var paintId: UInt32
    var flags: UInt64
  }

  struct Entry {
    let key: Key
    let border: (width: CGFloat, styleCode: Int32, color: Color)?
    let borderSides: TypedBorderSides?
  }

  private static let flagMask: UInt64 = STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES
  private static var epoch: UInt32 = 0
  private static var slots = [Entry?](repeating: nil, count: 256)

  /// Forgets every entry: what a facet id resolves to changed (a color scheme restyle).
  static func invalidate() {
    epoch &+= 1
    slots = [Entry?](repeating: nil, count: 256)
  }

  /// `node`'s border values, from the cache or built from the node on a miss; nil when the node
  /// has no border or no shared facet ids (its overrides replace one, no style, a stale handle).
  static func entry(
    node: UpbNode, vp: Int64, flags: UInt64, viewportState: AetherHostState
  ) -> Entry? {
    let borderFlags = flags & flagMask
    guard vp != 0, borderFlags != 0, let ids = node.styleRef(vp: vp), ids.layout > 0,
      ids.layout != STYLE_FACET_OWN, ids.paint != STYLE_FACET_OWN
    else {
      return nil
    }
    let key = Key(
      vp: vp, generation: c_upb_tree_generation(vp), epoch: epoch,
      isDark: upbColorSchemeIsDark(), highContrast: upbHighContrastIsOn(),
      tokensGeneration: TokenResolver.shared.cacheGeneration,
      layoutId: ids.layout, paintId: ids.paint, flags: borderFlags)
    let idx = Int((ids.layout &* 31 &+ ids.paint) & UInt32(slots.count - 1))
    if let cached = slots[idx], cached.key == key { return cached }
    let entry = Entry(
      key: key,
      border: (borderFlags & STYLE_MASK_BORDER) != 0
        ? node.borderVal(vp: vp, viewportState: viewportState) : nil,
      borderSides: (borderFlags & STYLE_MASK_BORDER_SIDES) != 0
        ? node.borderSidesVal(vp: vp, viewportState: viewportState) : nil)
    slots[idx] = entry
    return entry
  }
}

// MARK: - CSS border-style / outline-style

/// `BorderStyle` wire numbers (layout.proto): NONE=0, SOLID=1, DASHED=2, DOTTED=3.
internal let borderStyleSolid: Int32 = 1
internal let borderStyleDashed: Int32 = 2
internal let borderStyleDotted: Int32 = 3

internal func cssStrokeStyle(width: CGFloat, styleCode: Int32) -> StrokeStyle {
  switch styleCode {
  case borderStyleDashed:
    return StrokeStyle(lineWidth: width, lineCap: .butt, dash: [3.0 * width, 3.0 * width])
  case borderStyleDotted:
    return StrokeStyle(lineWidth: width, lineCap: .round, dash: [0.01, 2.0 * width])
  default:
    return StrokeStyle(lineWidth: width)
  }
}

extension View {
  /// CSS `border: {width} {style} {color}` on [shape].
  public func applyTypedBorder(
    borderInfo: (width: CGFloat, styleCode: Int32, color: Color)?,
    shape: AnyShape
  ) -> some View {
    modifier(
      TypedBorderModifier(
        border: borderInfo.map {
          TypedBorderModifier.Border(width: $0.width, styleCode: $0.styleCode, color: $0.color)
        },
        shape: shape))
  }

  /// CSS `border-top` / `border-bottom` / `border-left` / `border-right` / `border-inline-start` /
  /// `border-inline-end` from `LayoutStyle.border_sides`.
  public func applyTypedBorderSides(
    borderSides: TypedBorderSides?,
    layoutDirection: LayoutDirection = .leftToRight
  ) -> some View {
    modifier(TypedBorderSidesModifier(borderSides: borderSides, layoutDirection: layoutDirection))
  }

  /// Paints every typed `box_shadow` behind the node, in proto order, on the
  /// node's own corner shape.
  ///
  /// The common case - one shadow with no `spread_radius` - is SwiftUI's own `.shadow`, a Core
  /// Animation layer shadow that costs no extra render pass. SwiftUI's `.shadow` cannot express
  /// `spread_radius` and only ever draws one shadow, so anything else is painted by hand: the
  /// shape is grown by the spread on every side, filled with the shadow colour (whose alpha
  /// **is** the shadow opacity), offset and blurred. That path is an offscreen Gaussian pass per
  /// shadow, which is why it is reserved for the cases that need it. Both match web
  /// `format_box_shadows` and Android's `Modifier.aetherShadow`; CSS blur radius `b` is a
  /// Gaussian with standard deviation `b / 2`, which is what `.shadow(radius:)` and
  /// `.blur(radius:)` take.
  public func applyAetherShadows(_ shadows: [TypedBoxShadow], shape: AnyShape) -> some View {
    modifier(ShadowsModifier(shadows: shadows, shape: shape))
  }

  /// CSS `opacity` + `transform` for the whole decorated box.
  ///
  /// The order matters and mirrors the canonical CSS
  /// `translate() rotate() scale() skew()` (M = T·R·S·K about `anchor`, default `.center`):
  /// the element is skewed, then scaled, then rotated, then translated, and
  /// the opacity applies to the composited result.
  @ViewBuilder
  public func applyAetherTransform(
    opacity: Double,
    scaleX: CGFloat,
    scaleY: CGFloat,
    rotationDeg: CGFloat,
    translationX: CGFloat,
    translationY: CGFloat,
    skewXDeg: CGFloat = 0.0,
    skewYDeg: CGFloat = 0.0,
    anchor: UnitPoint = .center,
    anchorOffset: CGSize = .zero,
    translationFraction: CGSize = .zero
  ) -> some View {
    // SwiftUI anchors are fractions of the box. An absolute `transform-origin`
    // component is folded in as T(d)·M·T(-d): shift the content by -d so the
    // origin sits on the fractional anchor, transform about it, shift back.
    // The layout frame is untouched, as CSS transforms leave layout alone.
    if anchorOffset == .zero {
      let transformed =
        self.aetherAnchoredTransform(
          scaleX: scaleX, scaleY: scaleY, rotationDeg: rotationDeg, skewXDeg: skewXDeg,
          skewYDeg: skewYDeg, anchor: anchor
        )
        .modifier(FractionalOffsetEffect(fraction: translationFraction))
        .offset(x: translationX, y: translationY)
      if opacity < 1.0 {
        transformed.compositingGroup().opacity(opacity)
      } else {
        transformed.opacity(opacity)
      }
    } else {
      let transformed =
        self
        .offset(x: -anchorOffset.width, y: -anchorOffset.height)
        .aetherAnchoredTransform(
          scaleX: scaleX, scaleY: scaleY, rotationDeg: rotationDeg, skewXDeg: skewXDeg,
          skewYDeg: skewYDeg, anchor: anchor
        )
        .modifier(FractionalOffsetEffect(fraction: translationFraction))
        .offset(x: anchorOffset.width + translationX, y: anchorOffset.height + translationY)
      if opacity < 1.0 {
        transformed.compositingGroup().opacity(opacity)
      } else {
        transformed.opacity(opacity)
      }
    }
  }

  /// `skew()`, then `scale()`, then `rotate()`, all about `anchor`.
  @ViewBuilder
  fileprivate func aetherAnchoredTransform(
    scaleX: CGFloat,
    scaleY: CGFloat,
    rotationDeg: CGFloat,
    skewXDeg: CGFloat,
    skewYDeg: CGFloat,
    anchor: UnitPoint
  ) -> some View {
    if skewXDeg != 0.0 || skewYDeg != 0.0 {
      self
        .modifier(SkewEffect(skewXDeg: skewXDeg, skewYDeg: skewYDeg, anchor: anchor))
        .scaleEffect(x: scaleX, y: scaleY, anchor: anchor)
        .rotationEffect(.degrees(Double(rotationDeg)), anchor: anchor)
    } else {
      self
        .scaleEffect(x: scaleX, y: scaleY, anchor: anchor)
        .rotationEffect(.degrees(Double(rotationDeg)), anchor: anchor)
    }
  }
}

/// A percentage CSS `translate` (`translate(-50%, -50%)`): moves the view by fractions of its own
/// size. A `GeometryEffect`, like `.offset`, so the view's hit area moves with what is drawn.
struct FractionalOffsetEffect: GeometryEffect {
  var fraction: CGSize

  var animatableData: AnimatablePair<CGFloat, CGFloat> {
    get { AnimatablePair(fraction.width, fraction.height) }
    set { fraction = CGSize(width: newValue.first, height: newValue.second) }
  }

  func effectValue(size: CGSize) -> ProjectionTransform {
    ProjectionTransform(
      CGAffineTransform(
        translationX: fraction.width * size.width, y: fraction.height * size.height))
  }
}

/// CSS `skew(x, y)` about `anchor` (the view's centre by default, matching
/// CSS `transform-origin: 50% 50%` and Android's `canvas.skew` about the layer pivot).
struct SkewEffect: GeometryEffect {
  let skewXDeg: CGFloat
  let skewYDeg: CGFloat
  var anchor: UnitPoint = .center

  func effectValue(size: CGSize) -> ProjectionTransform {
    let px = size.width * anchor.x
    let py = size.height * anchor.y
    let shear = CGAffineTransform(
      a: 1.0,
      b: tan(skewYDeg * .pi / 180.0),
      c: tan(skewXDeg * .pi / 180.0),
      d: 1.0,
      tx: 0.0,
      ty: 0.0
    )
    let t = CGAffineTransform(translationX: -px, y: -py)
      .concatenating(shear)
      .concatenating(CGAffineTransform(translationX: px, y: py))
    return ProjectionTransform(t)
  }
}

struct TypedBorderModifier: ViewModifier {
  struct Border {
    let width: CGFloat
    let styleCode: Int32
    let color: Color
  }

  let border: Border?
  let shape: AnyShape

  func body(content: Content) -> some View {
    content.overlay {
      if let info = border, info.width > 0.0 {
        shape.stroke(
          info.color, style: cssStrokeStyle(width: info.width, styleCode: info.styleCode)
        )
        .allowsHitTesting(false)
        .environment(\.layoutDirection, .leftToRight)
      }
    }
  }
}

struct TypedBorderSidesModifier: ViewModifier {
  let borderSides: TypedBorderSides?
  var layoutDirection: LayoutDirection = .leftToRight

  func body(content: Content) -> some View {
    content.overlay {
      if let sides = borderSides {
        let resolvedLeft = sides.effectiveLeft(layoutDirection: layoutDirection)
        let resolvedRight = sides.effectiveRight(layoutDirection: layoutDirection)
        GeometryReader { geo in
          let w = geo.size.width
          let h = geo.size.height
          ZStack {
            if let top = sides.top, top.width > 0 {
              Path { p in
                p.move(to: CGPoint(x: 0, y: top.width / 2.0))
                p.addLine(to: CGPoint(x: w, y: top.width / 2.0))
              }
              .stroke(top.color, style: cssStrokeStyle(width: top.width, styleCode: top.styleCode))
            }
            if let bottom = sides.bottom, bottom.width > 0 {
              Path { p in
                p.move(to: CGPoint(x: 0, y: h - bottom.width / 2.0))
                p.addLine(to: CGPoint(x: w, y: h - bottom.width / 2.0))
              }
              .stroke(
                bottom.color,
                style: cssStrokeStyle(width: bottom.width, styleCode: bottom.styleCode))
            }
            if let left = resolvedLeft, left.width > 0 {
              Path { p in
                p.move(to: CGPoint(x: left.width / 2.0, y: 0))
                p.addLine(to: CGPoint(x: left.width / 2.0, y: h))
              }
              .stroke(
                left.color, style: cssStrokeStyle(width: left.width, styleCode: left.styleCode))
            }
            if let right = resolvedRight, right.width > 0 {
              Path { p in
                p.move(to: CGPoint(x: w - right.width / 2.0, y: 0))
                p.addLine(to: CGPoint(x: w - right.width / 2.0, y: h))
              }
              .stroke(
                right.color, style: cssStrokeStyle(width: right.width, styleCode: right.styleCode))
            }
          }
        }
        // The edges are physical (start / end resolved above), so they are not mirrored again.
        .environment(\.layoutDirection, .leftToRight)
        .allowsHitTesting(false)
      }
    }
  }
}

#if canImport(UIKit)
  internal final class ShadowCanvasView: UIView {
    var shadows: [TypedBoxShadow] = []
    var tl: CGFloat = 0
    var tr: CGFloat = 0
    var br: CGFloat = 0
    var bl: CGFloat = 0
    var fractions: CornerFractions = .zero
    var reach: CGFloat = 0

    override init(frame: CGRect) {
      super.init(frame: frame)
      isOpaque = false
      backgroundColor = .clear
      contentMode = .redraw
      isUserInteractionEnabled = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    override func draw(_ rect: CGRect) {
      guard let cgContext = UIGraphicsGetCurrentContext() else { return }
      drawAetherBoxShadows(
        cgContext: cgContext, bounds: bounds, shadows: shadows,
        tl: tl, tr: tr, br: br, bl: bl, fractions: fractions, reach: reach)
    }
  }

  private struct ShadowCanvasRepresentable: UIViewRepresentable {
    let shadows: [TypedBoxShadow]
    let tl: CGFloat
    let tr: CGFloat
    let br: CGFloat
    let bl: CGFloat
    let fractions: CornerFractions
    let reach: CGFloat

    func makeUIView(context: Context) -> ShadowCanvasView {
      let view = ShadowCanvasView(frame: .zero)
      configure(view)
      return view
    }

    func updateUIView(_ uiView: ShadowCanvasView, context: Context) {
      configure(uiView)
      uiView.setNeedsDisplay()
    }

    private func configure(_ view: ShadowCanvasView) {
      view.shadows = shadows
      view.tl = tl
      view.tr = tr
      view.br = br
      view.bl = bl
      view.fractions = fractions
      view.reach = reach
    }
  }
#elseif canImport(AppKit)
  internal final class ShadowCanvasView: NSView {
    var shadows: [TypedBoxShadow] = []
    var tl: CGFloat = 0
    var tr: CGFloat = 0
    var br: CGFloat = 0
    var bl: CGFloat = 0
    var fractions: CornerFractions = .zero
    var reach: CGFloat = 0

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
      guard let cgContext = NSGraphicsContext.current?.cgContext else { return }
      drawAetherBoxShadows(
        cgContext: cgContext, bounds: bounds, shadows: shadows,
        tl: tl, tr: tr, br: br, bl: bl, fractions: fractions, reach: reach)
    }
  }

  private struct ShadowCanvasRepresentable: NSViewRepresentable {
    let shadows: [TypedBoxShadow]
    let tl: CGFloat
    let tr: CGFloat
    let br: CGFloat
    let bl: CGFloat
    let fractions: CornerFractions
    let reach: CGFloat

    func makeNSView(context: Context) -> ShadowCanvasView {
      let view = ShadowCanvasView(frame: .zero)
      configure(view)
      return view
    }

    func updateNSView(_ nsView: ShadowCanvasView, context: Context) {
      configure(nsView)
      nsView.needsDisplay = true
    }

    private func configure(_ view: ShadowCanvasView) {
      view.shadows = shadows
      view.tl = tl
      view.tr = tr
      view.br = br
      view.bl = bl
      view.fractions = fractions
      view.reach = reach
    }
  }
#endif

private func drawAetherBoxShadows(
  cgContext: CGContext,
  bounds: CGRect,
  shadows: [TypedBoxShadow],
  tl: CGFloat,
  tr: CGFloat,
  br: CGFloat,
  bl: CGFloat,
  fractions: CornerFractions,
  reach: CGFloat
) {
  let bw = max(0, bounds.width - reach * 2)
  let bh = max(0, bounds.height - reach * 2)
  guard bw > 0 && bh > 0 else { return }
  // Percentage corners resolve against the border box, before the spread (CSS).
  let corners = fractions.resolve(tl: tl, tr: tr, br: br, bl: bl, width: bw, height: bh)
  let bb = CGRect(x: reach, y: reach, width: bw, height: bh)
  for shadow in shadows {
    let argb = Int32(bitPattern: argbFromSwiftUIColor(shadow.color))
    guard (UInt32(bitPattern: argb) >> 24) != 0 else { continue }
    let spread = shadow.spreadRadius
    let sw = max(0, bw + 2 * spread)
    let sh = max(0, bh + 2 * spread)
    guard sw > 0 && sh > 0 else { continue }
    let shapeRect = CGRect(
      x: bb.minX - spread, y: bb.minY - spread, width: sw, height: sh)
    let maxR = min(sw, sh) * 0.5
    let rtl = min(max(0, corners.tl), maxR)
    let rtr = min(max(0, corners.tr), maxR)
    let rbr = min(max(0, corners.br), maxR)
    let rbl = min(max(0, corners.bl), maxR)
    FlatSceneReplayer.drawBoxShadow(
      cgContext: cgContext,
      shape: shapeRect,
      tl: rtl,
      tr: rtr,
      br: rbr,
      bl: rbl,
      dx: shadow.offsetX,
      dy: shadow.offsetY,
      blur: max(0, shadow.blurRadius),
      spread: spread,
      color: cgColorFromArgb(argb)
    )
  }
}

/// CSS inset box shadows: inside the box, everything outside the "hole" (the box offset by the
/// shadow offset and shrunk by its spread) is shadow colour, its edge blurred by a Gaussian of
/// σ = blur / 2. Drawn as a blurred even-odd frame clipped to the box, behind the node's content
/// and in front of its background (the background modifier adds its layer behind this one).
struct InsetShadowsModifier: ViewModifier {
  let shadows: [TypedBoxShadow]
  var tl: CGFloat = 0
  var tr: CGFloat = 0
  var br: CGFloat = 0
  var bl: CGFloat = 0
  var fractions: CornerFractions = .zero

  func body(content: Content) -> some View {
    content.background {
      if !shadows.isEmpty {
        Canvas { context, size in
          let box = CGRect(origin: .zero, size: size)
          let c = fractions.resolve(
            tl: tl, tr: tr, br: br, bl: bl, width: size.width, height: size.height)
          context.clip(to: aetherRoundedRectPath(box, tl: c.tl, tr: c.tr, br: c.br, bl: c.bl))
          for s in shadows {
            var layer = context
            let reach =
              max(0, s.blurRadius) * 3 + abs(s.offsetX) + abs(s.offsetY)
              + abs(s.spreadRadius) + 2
            var frame = Path(box.insetBy(dx: -reach, dy: -reach))
            let hole = CGRect(
              x: s.spreadRadius + s.offsetX, y: s.spreadRadius + s.offsetY,
              width: size.width - 2 * s.spreadRadius, height: size.height - 2 * s.spreadRadius)
            if hole.width > 0, hole.height > 0 {
              frame.addPath(
                aetherRoundedRectPath(
                  hole, tl: max(0, c.tl - s.spreadRadius), tr: max(0, c.tr - s.spreadRadius),
                  br: max(0, c.br - s.spreadRadius), bl: max(0, c.bl - s.spreadRadius)))
            }
            if s.blurRadius > 0 {
              layer.addFilter(.blur(radius: s.blurRadius / 2))
            }
            layer.fill(frame, with: .color(s.color), style: FillStyle(eoFill: true))
          }
        }
        .allowsHitTesting(false)
      }
    }
  }
}

/// A rectangle with per-corner radii (each clamped to half the shorter side).
internal func aetherRoundedRectPath(
  _ r: CGRect, tl: CGFloat, tr: CGFloat, br: CGFloat, bl: CGFloat
) -> Path {
  let m = min(r.width, r.height) / 2
  let tl = min(max(0, tl), m)
  let tr = min(max(0, tr), m)
  let br = min(max(0, br), m)
  let bl = min(max(0, bl), m)
  var p = Path()
  p.move(to: CGPoint(x: r.minX + tl, y: r.minY))
  p.addLine(to: CGPoint(x: r.maxX - tr, y: r.minY))
  p.addArc(
    center: CGPoint(x: r.maxX - tr, y: r.minY + tr), radius: tr, startAngle: .degrees(-90),
    endAngle: .degrees(0), clockwise: false)
  p.addLine(to: CGPoint(x: r.maxX, y: r.maxY - br))
  p.addArc(
    center: CGPoint(x: r.maxX - br, y: r.maxY - br), radius: br, startAngle: .degrees(0),
    endAngle: .degrees(90), clockwise: false)
  p.addLine(to: CGPoint(x: r.minX + bl, y: r.maxY))
  p.addArc(
    center: CGPoint(x: r.minX + bl, y: r.maxY - bl), radius: bl, startAngle: .degrees(90),
    endAngle: .degrees(180), clockwise: false)
  p.addLine(to: CGPoint(x: r.minX, y: r.minY + tl))
  p.addArc(
    center: CGPoint(x: r.minX + tl, y: r.minY + tl), radius: tl, startAngle: .degrees(180),
    endAngle: .degrees(270), clockwise: false)
  p.closeSubpath()
  return p
}

struct ShadowsModifier: ViewModifier {
  let shadows: [TypedBoxShadow]
  let shape: AnyShape
  var tl: CGFloat = 0
  var tr: CGFloat = 0
  var br: CGFloat = 0
  var bl: CGFloat = 0
  var fractions: CornerFractions = .zero
  var keepMountedWhenEmpty: Bool = false

  /// How far past the box any of the shadows can paint.
  private var shadowReach: CGFloat {
    ceil(
      shadows.map {
        abs($0.offsetX) + abs($0.offsetY) + max(0, $0.blurRadius) * 3 + max(0, $0.spreadRadius) + 2
      }
      .max() ?? 0
    )
  }

  func body(content: Content) -> some View {
    content.background {
      if !shadows.isEmpty || keepMountedWhenEmpty {
        let reach = shadows.isEmpty ? 0 : shadowReach
        ShadowCanvasRepresentable(
          shadows: shadows,
          tl: tl,
          tr: tr,
          br: br,
          bl: bl,
          fractions: fractions,
          reach: reach
        )
        .padding(-reach)
        .allowsHitTesting(false)
        // The shadow shapes are physical: not mirrored again in RTL.
        .environment(\.layoutDirection, .leftToRight)
      }
    }
  }
}
