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
import SwiftUI

/// Draws a `CL2D` scene with SwiftUI `Canvas`, fitted and centered, with optional pinch-zoom and
/// pan, and reports taps on hit targets. Shared by Mermaid-Live and later D3-Live.
public struct ChartSceneCanvas: View {
  let scene: ChartScene
  let dark: Bool
  let panZoom: Bool
  let tokenOverrides: [String: UInt32]
  let onHit: ((HitTarget) -> Void)?

  @State private var zoom: CGFloat = 1
  @State private var pan: CGSize = .zero
  @GestureState private var pinch: CGFloat = 1
  @GestureState private var drag: CGSize = .zero

  public init(
    scene: ChartScene, dark: Bool = false, panZoom: Bool = false,
    tokenOverrides: [String: UInt32] = [:], onHit: ((HitTarget) -> Void)? = nil
  ) {
    self.scene = scene
    self.dark = dark
    self.panZoom = panZoom
    self.tokenOverrides = tokenOverrides
    self.onHit = onHit
  }

  private func viewport(_ size: CGSize) -> SceneViewport {
    let z = Float(zoom * pinch)
    return SceneViewport(
      viewWidth: Float(size.width), viewHeight: Float(size.height), viewBox: scene.viewBox,
      zoom: min(SceneViewport.maxZoom, max(SceneViewport.minZoom, z)),
      panX: Float(pan.width + drag.width), panY: Float(pan.height + drag.height))
  }

  public var body: some View {
    GeometryReader { geo in
      Canvas { ctx, size in
        drawChartScene(
          scene, in: &ctx, viewport: viewport(size), dark: dark, overrides: tokenOverrides)
      }
      .contentShape(Rectangle())
      .gesture(tap(geo.size), including: onHit == nil ? .none : .all)
      .gesture(panZoomGesture, including: panZoom ? .all : .none)
    }
  }

  private func tap(_ size: CGSize) -> some Gesture {
    SpatialTapGesture().onEnded { value in
      let (sx, sy) = viewport(size).toScene(Float(value.location.x), Float(value.location.y))
      if let hit = scene.hitTest(sx, sy) { onHit?(hit) }
    }
  }

  private var panZoomGesture: some Gesture {
    SimultaneousGesture(
      MagnificationGesture()
        .updating($pinch) { value, state, _ in state = value }
        .onEnded { value in
          zoom = CGFloat(
            min(SceneViewport.maxZoom, max(SceneViewport.minZoom, Float(zoom * value))))
        },
      DragGesture()
        .updating($drag) { value, state, _ in state = value.translation }
        .onEnded { value in
          pan.width += value.translation.width
          pan.height += value.translation.height
        })
  }
}

/// Draws `scene` through `viewport` into a SwiftUI graphics context.
public func drawChartScene(
  _ scene: ChartScene, in ctx: inout GraphicsContext, viewport: SceneViewport, dark: Bool = false,
  overrides: [String: UInt32] = [:]
) {
  func color(_ p: ScenePaint?) -> Color? {
    guard let p else { return nil }
    let v = DarkTokens.resolve(p, dark: dark, overrides: overrides)
    return Color(
      .sRGB, red: Double((v >> 16) & 0xFF) / 255, green: Double((v >> 8) & 0xFF) / 255,
      blue: Double(v & 0xFF) / 255, opacity: Double(v >> 24) / 255)
  }
  func style(_ width: Float, _ dash: [Float] = [], round: (Bool, Bool) = (false, false))
    -> StrokeStyle
  {
    StrokeStyle(
      lineWidth: CGFloat(width), lineCap: round.0 ? .round : .butt,
      lineJoin: round.1 ? .round : .miter, dash: dash.map { CGFloat($0) })
  }
  var c = ctx
  c.translateBy(x: CGFloat(viewport.originX), y: CGFloat(viewport.originY))
  c.scaleBy(x: CGFloat(viewport.scale), y: CGFloat(viewport.scale))
  c.translateBy(x: CGFloat(-scene.viewBox[0]), y: CGFloat(-scene.viewBox[1]))
  for item in scene.items {
    switch item {
    case .rect(_, let x, let y, let w, let h, let r, let fill, let stroke, let sw):
      let path = Path(
        roundedRect: CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h)),
        cornerRadius: CGFloat(r))
      if let f = color(fill) { c.fill(path, with: .color(f)) }
      if sw > 0, let s = color(stroke) { c.stroke(path, with: .color(s), style: style(sw)) }
    case .line(_, let x1, let y1, let x2, let y2, let stroke, let w, let dash):
      guard let s = color(stroke) else { continue }
      var path = Path()
      path.move(to: CGPoint(x: CGFloat(x1), y: CGFloat(y1)))
      path.addLine(to: CGPoint(x: CGFloat(x2), y: CGFloat(y2)))
      c.stroke(path, with: .color(s), style: style(w, dash))
    case .circle(_, let cx, let cy, let r, let fill, let stroke, let sw):
      let path = Path(
        ellipseIn: CGRect(
          x: CGFloat(cx - r), y: CGFloat(cy - r), width: CGFloat(2 * r), height: CGFloat(2 * r)))
      if let f = color(fill) { c.fill(path, with: .color(f)) }
      if sw > 0, let s = color(stroke) { c.stroke(path, with: .color(s), style: style(sw)) }
    case .path(_, let fill, let stroke, let sw, let dash, let roundCap, let roundJoin, let segments):
      var path = Path()
      for seg in segments {
        switch seg {
        case .move(let x, let y): path.move(to: CGPoint(x: CGFloat(x), y: CGFloat(y)))
        case .line(let x, let y): path.addLine(to: CGPoint(x: CGFloat(x), y: CGFloat(y)))
        case .quad(let x1, let y1, let x, let y):
          path.addQuadCurve(
            to: CGPoint(x: CGFloat(x), y: CGFloat(y)),
            control: CGPoint(x: CGFloat(x1), y: CGFloat(y1)))
        case .cubic(let x1, let y1, let x2, let y2, let x, let y):
          path.addCurve(
            to: CGPoint(x: CGFloat(x), y: CGFloat(y)),
            control1: CGPoint(x: CGFloat(x1), y: CGFloat(y1)),
            control2: CGPoint(x: CGFloat(x2), y: CGFloat(y2)))
        case .close: path.closeSubpath()
        }
      }
      if let f = color(fill) { c.fill(path, with: .color(f)) }
      if sw > 0, let s = color(stroke) {
        c.stroke(path, with: .color(s), style: style(sw, dash, round: (roundCap, roundJoin)))
      }
    case .text(let t):
      guard !t.text.isEmpty else { continue }
      var font = Font.system(
        size: CGFloat(t.size), weight: weight(t.weight),
        design: t.family.lowercased().contains("mono") ? .monospaced : .default)
      if t.italic { font = font.italic() }
      var text = Text(t.text).font(font).foregroundColor(color(t.fill) ?? .black)
      if t.underline { text = text.underline() }
      let anchor: UnitPoint =
        switch t.anchor {
        case .start: .leading
        case .middle: .center
        case .end: .trailing
        }
      var tc = c
      if let deg = t.rotate {
        tc.translateBy(x: CGFloat(t.x), y: CGFloat(t.y))
        tc.rotate(by: .degrees(Double(deg)))
        tc.draw(text, at: .zero, anchor: anchor)
      } else {
        // `y` is the text's vertical middle (SVG `dominant-baseline="middle"`).
        tc.draw(text, at: CGPoint(x: CGFloat(t.x), y: CGFloat(t.y)), anchor: anchor)
      }
    }
  }
}

private func weight(_ w: Int) -> Font.Weight {
  switch w {
  case ..<150: return .ultraLight
  case ..<250: return .thin
  case ..<350: return .light
  case ..<450: return .regular
  case ..<550: return .medium
  case ..<650: return .semibold
  case ..<750: return .bold
  case ..<850: return .heavy
  default: return .black
  }
}
