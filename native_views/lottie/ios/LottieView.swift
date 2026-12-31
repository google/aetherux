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
import Lottie
import SwiftUI

/// Payloads larger than this are not parsed (native_views/lottie/README.md, Security).
private let maxLottieBytes = 4 * 1024 * 1024

private let lottiePolicy = NativeViewPolicy(
  declaredCapabilities: ["network"],
  untrustedAllow: ["network"],
  untrustedBlocked: false,
  networkSchemes: ["https"],
  gatedProps: ["url": ["network"]]
)

/// Registers `@aether/lottie` (`component: "Lottie"`). Called by the generated registry.
public func registerLottie() {
  NativeViews.register("Lottie", policy: lottiePolicy) { scope in
    AnyView(LottiePlayerView(scope: scope))
  }
}

/// Loads the animation for one source and keeps the playback model between frames.
@MainActor
private final class LottieModel: ObservableObject {
  @Published var animation: LottieAnimation?
  @Published var failed = false
  private(set) var sourceKey = ""
  var playback = Playback()
  var lastLoops = -1
  var firedCompleted = false

  func load(_ scope: NativeViewScope) {
    let props = scope.props
    let src = props.string("src") ?? ""
    let url = props.string("url").flatMap { u in
      scope.isNetworkUrlAllowed(u) ? URL(string: u) : nil
    }
    let resource = props.string("resource") ?? ""
    let key = "\(src.utf8.count):\(src.hashValue)|\(url?.absoluteString ?? "")|\(resource)"
    guard key != sourceKey else { return }
    sourceKey = key
    animation = nil
    failed = false
    playback = Playback()
    lastLoops = -1
    firedCompleted = false

    if !src.isEmpty {
      guard src.utf8.count <= maxLottieBytes, let data = src.data(using: .utf8),
        let anim = try? LottieAnimation.from(data: data)
      else {
        fail(scope, "invalid Lottie JSON")
        return
      }
      succeed(scope, anim)
    } else if let url {
      Task { [weak self] in
        let isDotLottie = url.pathExtension.lowercased() == "lottie"
        let anim: LottieAnimation?
        if isDotLottie {
          anim = (try? await DotLottieFile.loadedFrom(url: url))?.animations.first?.animation
        } else if let jsonAnim = await LottieAnimation.loadedFrom(url: url) {
          anim = jsonAnim
        } else {
          anim = (try? await DotLottieFile.loadedFrom(url: url))?.animations.first?.animation
        }
        guard let self, self.sourceKey == key else { return }
        if let anim { self.succeed(scope, anim) } else { self.fail(scope, "load failed") }
      }
    } else if !resource.isEmpty {
      let jsonName =
        resource.lowercased().hasSuffix(".json")
        ? String(resource.dropLast(".json".count))
        : resource
      if !resource.lowercased().hasSuffix(".lottie"),
        let anim = LottieAnimation.named(resource) ?? LottieAnimation.named(jsonName)
      {
        succeed(scope, anim)
      } else {
        let baseName =
          resource.lowercased().hasSuffix(".lottie")
          ? String(resource.dropLast(".lottie".count))
          : jsonName
        Task { [weak self] in
          let anim: LottieAnimation?
          if let namedAnim = (try? await DotLottieFile.named(baseName))?.animations.first?.animation
          {
            anim = namedAnim
          } else {
            anim = (try? await DotLottieFile.asset(named: baseName))?.animations.first?.animation
          }
          guard let self, self.sourceKey == key else { return }
          if let anim { self.succeed(scope, anim) } else { self.fail(scope, "no source") }
        }
      }
    } else {
      fail(scope, "no source")
    }
  }

  private func succeed(_ scope: NativeViewScope, _ anim: LottieAnimation) {
    animation = anim
    scope.dispatch("onLoad")
  }

  private func fail(_ scope: NativeViewScope, _ message: String) {
    failed = true
    scope.dispatch("onLoadError", [("message", .string(message))])
  }

  /// Advances the playback to `date` (STATE_SEMANTICS.md §16) and reports completion edges.
  func frame(_ scope: NativeViewScope, at date: Date) -> Playback.Frame? {
    guard let animation else { return nil }
    let props = scope.props
    let startFrame = Double(animation.startFrame)
    let frameSpan = Double(animation.endFrame - animation.startFrame)
    let normFrame: (Double?) -> Double? = { f in
      guard let f else { return nil }
      return frameSpan > 0 ? min(max((f - startFrame) / frameSpan, 0), 1) : 0
    }
    let frame = playback.advance(
      Playback.Inputs(
        tMs: date.timeIntervalSinceReferenceDate * 1000,
        durationMs: animation.duration * 1000,
        progress: props.number("progress") ?? normFrame(props.number("frame")),
        progressStart: props.number("progressStart") ?? normFrame(props.number("frameStart")) ?? 0,
        progressEnd: props.number("progressEnd") ?? normFrame(props.number("frameEnd")) ?? 1,
        speed: props.number("playbackSpeed") ?? 1,
        state: Playback.State.parse(props.string("playbackState")),
        looping: props.bool("loop") ?? false))
    let loopEnded = lastLoops >= 0 && frame.loops != lastLoops && !frame.stopped
    lastLoops = frame.loops
    let completedEdge = frame.completed && !firedCompleted
    if !frame.completed { firedCompleted = false }
    if completedEdge || loopEnded {
      if frame.completed { firedCompleted = true }
      scope.dispatch(
        "onAnimationComplete",
        [("progress", .number(frame.progress)), ("playing", .bool(frame.playing))])
    }
    return frame
  }
}

private struct LottiePlayerView: View {
  let scope: NativeViewScope
  @StateObject private var model = LottieModel()
  @Environment(\.layoutDirection) private var layoutDirection

  var body: some View {
    let props = scope.props
    let flip = layoutDirection == .rightToLeft && (props.bool("flipForRtl") ?? false)
    let playing = Playback.State.parse(props.string("playbackState")) == .playing
    Group {
      if let animation = model.animation {
        TimelineView(.animation(paused: !playing)) { timeline in
          let progress = model.frame(scope, at: timeline.date)?.progress ?? 0
          applyOverrides(
            LottieView(animation: animation)
              .resizable()
              .currentProgress(progress),
            props: props
          )
          .aspectRatio(contentMode: props.string("contentMode") == "fill" ? .fill : .fit)
          .scaleEffect(x: flip ? -1 : 1, y: 1)
        }
      } else {
        scope.fallback()
      }
    }
    .onAppear { model.load(scope) }
    .onChange(of: props.raw) { _, _ in model.load(scope) }
  }

  /// `valueOverrides` ([{keyPath, property, value}]) as Lottie value providers. Colors are
  /// `#RRGGBB` / `#AARRGGBB` strings; opacities are 0...100; points/scales are `[x, y]`.
  private func applyOverrides(_ view: LottieView<EmptyView>, props: NativeViewProps)
    -> LottieView<EmptyView>
  {
    guard let list = props.list("valueOverrides") else { return view }
    var out = view
    for item in list {
      guard let o = item as? [String: Any], let property = o["property"] as? String else {
        continue
      }
      let keys = (o["keyPath"] as? [Any])?.map { "\($0)" } ?? ["**"]
      let value = o["value"]
      let number = (value as? NSNumber)?.doubleValue ?? Double("\(value ?? "")")
      switch property {
      case "color", "stroke_color":
        if let c = Self.color(value) {
          let suffix = property == "color" ? "Color" : "Stroke Color"
          out = out.valueProvider(
            ColorValueProvider(c), for: AnimationKeypath(keys: keys + [suffix]))
        }
      case "opacity", "transform_opacity":
        if let n = number {
          out = out.valueProvider(
            FloatValueProvider(CGFloat(n)), for: AnimationKeypath(keys: keys + ["Opacity"]))
        }
      case "stroke_width":
        if let n = number {
          out = out.valueProvider(
            FloatValueProvider(CGFloat(n)), for: AnimationKeypath(keys: keys + ["Stroke Width"]))
        }
      case "transform_rotation":
        if let n = number {
          out = out.valueProvider(
            FloatValueProvider(CGFloat(n)), for: AnimationKeypath(keys: keys + ["Rotation"]))
        }
      case "transform_position":
        if let pt = Self.point(value) {
          out = out.valueProvider(
            PointValueProvider(pt), for: AnimationKeypath(keys: keys + ["Position"]))
        }
      case "transform_anchor":
        if let pt = Self.point(value) {
          out = out.valueProvider(
            PointValueProvider(pt), for: AnimationKeypath(keys: keys + ["Anchor Point"]))
        }
      case "transform_scale":
        if let pt = Self.point(value) {
          out = out.valueProvider(
            SizeValueProvider(CGSize(width: pt.x, height: pt.y)),
            for: AnimationKeypath(keys: keys + ["Scale"]))
        }
      default:
        continue
      }
    }
    return out
  }

  private static func color(_ value: Any?) -> LottieColor? {
    if let num = value as? NSNumber {
      let v = UInt32(truncatingIfNeeded: num.int64Value)
      return LottieColor(
        r: Double((v >> 16) & 0xFF) / 255, g: Double((v >> 8) & 0xFF) / 255,
        b: Double(v & 0xFF) / 255, a: Double((v >> 24) & 0xFF) / 255)
    }
    guard var hex = (value as? String)?.trimmingCharacters(in: .whitespaces),
      hex.hasPrefix("#")
    else { return nil }
    hex.removeFirst()
    guard hex.count == 6 || hex.count == 8, let v = UInt64(hex, radix: 16) else { return nil }
    let a = hex.count == 8 ? Double((v >> 24) & 0xFF) / 255 : 1
    return LottieColor(
      r: Double((v >> 16) & 0xFF) / 255, g: Double((v >> 8) & 0xFF) / 255,
      b: Double(v & 0xFF) / 255, a: a)
  }

  private static func point(_ value: Any?) -> CGPoint? {
    guard let arr = value as? [Any], arr.count >= 2 else { return nil }
    let x = (arr[0] as? NSNumber)?.doubleValue ?? Double("\(arr[0])")
    let y = (arr[1] as? NSNumber)?.doubleValue ?? Double("\(arr[1])")
    guard let x, let y else { return nil }
    return CGPoint(x: x, y: y)
  }
}
