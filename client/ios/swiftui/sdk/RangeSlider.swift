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
import SwiftUI

/// Dual-thumb range slider math (STATE_SEMANTICS.md §33), mirroring `common/src/range_slider.rs`
/// and pinned by `conformance/testdata/range_slider_vectors.json` (`RangeSliderTest`).
public enum RangeSliderMath {
  private static func quantize(_ v: Double, min lo: Double, max hi: Double, step: Double) -> Double {
    let clamped = v.isFinite ? Swift.min(Swift.max(v, lo), hi) : lo
    guard step.isFinite, step > 0 else { return clamped }
    let snapped = lo + ((clamped - lo) / step).rounded() * step
    return Swift.min(Swift.max(snapped, lo), hi)
  }

  public static func clampRange(
    start: Double, end: Double, min lo: Double, max hi: Double, step: Double,
    minDistance: Double, movedStart: Bool
  ) -> (Double, Double) {
    guard lo.isFinite, hi.isFinite, hi > lo else { return (lo, lo) }
    let span = hi - lo
    let dist = (minDistance.isFinite && minDistance > 0) ? Swift.min(minDistance, span) : 0
    var s = quantize(start, min: lo, max: hi, step: step)
    var e = quantize(end, min: lo, max: hi, step: step)
    if e - s < dist {
      if movedStart {
        s = quantize(e - dist, min: lo, max: hi, step: step)
        if e - s < dist { s = Swift.max(e - dist, lo) }
      } else {
        e = quantize(s + dist, min: lo, max: hi, step: step)
        if e - s < dist { e = Swift.min(s + dist, hi) }
      }
    }
    if e < s {
      if movedStart { s = e } else { e = s }
    }
    return (s, e)
  }

  public static func stepRange(
    start: Double, end: Double, min lo: Double, max hi: Double, step: Double,
    minDistance: Double, thumbStart: Bool, deltaSteps: Int
  ) -> (Double, Double) {
    guard lo.isFinite, hi.isFinite, hi > lo else { return (lo, lo) }
    let inc = (step.isFinite && step > 0) ? step : (hi - lo) / 10.0
    let delta = inc * Double(deltaSteps)
    if thumbStart {
      return clampRange(
        start: start + delta, end: end, min: lo, max: hi, step: step, minDistance: minDistance,
        movedStart: true)
    }
    return clampRange(
      start: start, end: end + delta, min: lo, max: hi, step: step, minDistance: minDistance,
      movedStart: false)
  }
}

/// Custom two-thumb range slider styled to match iOS `Slider` metrics (28 pt thumbs, 4 pt track),
/// with each thumb exposed as its own adjustable accessibility element ("minimum" / "maximum").
struct AetherRangeSlider: View {
  let startValue: Double
  let endValue: Double
  let minVal: Double
  let maxVal: Double
  let stepVal: Double
  let minDistance: Double
  let accentColor: Color
  let isDisabled: Bool
  let onInput: (Double, Double) -> Void
  let onChange: (Double, Double) -> Void

  @State private var latestStart: Double?
  @State private var latestEnd: Double?
  private let thumbSize: CGFloat = 28

  var body: some View {
    GeometryReader { geo in
      let trackWidth = max(geo.size.width - thumbSize, 1)
      let span = max(maxVal - minVal, 1e-6)
      let startFrac = CGFloat(min(max((startValue - minVal) / span, 0), 1))
      let endFrac = CGFloat(min(max((endValue - minVal) / span, 0), 1))
      let startX = thumbSize / 2 + startFrac * trackWidth
      let endX = thumbSize / 2 + endFrac * trackWidth

      ZStack(alignment: .leading) {
        Capsule()
          .fill(Color.secondary.opacity(0.25))
          .frame(height: 4)
          .padding(.horizontal, thumbSize / 2)

        Capsule()
          .fill(accentColor)
          .frame(width: max(endX - startX, 0), height: 4)
          .offset(x: startX)

        thumb(label: "minimum", value: startValue, x: startX, isStart: true, trackWidth: trackWidth)
        thumb(label: "maximum", value: endValue, x: endX, isStart: false, trackWidth: trackWidth)
      }
      .frame(height: max(geo.size.height, thumbSize))
    }
    .frame(minHeight: 44)
    .opacity(isDisabled ? 0.5 : 1.0)
    .allowsHitTesting(!isDisabled)
  }

  private func thumb(
    label: String, value: Double, x: CGFloat, isStart: Bool, trackWidth: CGFloat
  ) -> some View {
    Circle()
      .fill(Color.white)
      .frame(width: thumbSize, height: thumbSize)
      .shadow(color: Color.black.opacity(0.18), radius: 3, x: 0, y: 1.5)
      .position(x: x, y: thumbSize / 2 + 8)
      .gesture(
        DragGesture(minimumDistance: 0)
          .onChanged { drag in
            let frac = min(max((drag.location.x - thumbSize / 2) / trackWidth, 0), 1)
            let raw = minVal + Double(frac) * (maxVal - minVal)
            let (ns, ne) = RangeSliderMath.clampRange(
              start: isStart ? raw : startValue,
              end: isStart ? endValue : raw,
              min: minVal, max: maxVal, step: stepVal, minDistance: minDistance,
              movedStart: isStart)
            latestStart = ns
            latestEnd = ne
            onInput(ns, ne)
          }
          .onEnded { drag in
            let frac = min(max((drag.location.x - thumbSize / 2) / trackWidth, 0), 1)
            let raw = minVal + Double(frac) * (maxVal - minVal)
            let (ns, ne) = RangeSliderMath.clampRange(
              start: isStart ? raw : startValue,
              end: isStart ? endValue : raw,
              min: minVal, max: maxVal, step: stepVal, minDistance: minDistance,
              movedStart: isStart)
            if latestStart != ns || latestEnd != ne {
              onInput(ns, ne)
            }
            latestStart = nil
            latestEnd = nil
            onChange(ns, ne)
          }
      )
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(label)
      .accessibilityValue(String(format: "%.2f", value))
      .accessibilityAdjustableAction { direction in
        let delta = direction == .increment ? 1 : -1
        let (ns, ne) = RangeSliderMath.stepRange(
          start: startValue, end: endValue, min: minVal, max: maxVal, step: stepVal,
          minDistance: minDistance, thumbStart: isStart, deltaSteps: delta)
        onInput(ns, ne)
        onChange(ns, ne)
      }
  }
}
