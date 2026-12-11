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
import aether_client_core_shared

/// One authored resting height of a bottom sheet (STATE_SEMANTICS.md §32).
public enum SheetDetentSpec: Equatable, Sendable {
  case fraction(Double)
  case heightDp(Double)
  case fitContent
}

/// Bottom-sheet detent math (STATE_SEMANTICS.md §32), mirroring `common/src/sheet_detents.rs`
/// and pinned by `conformance/testdata/sheet_detent_vectors.json` (`SheetDetentsTest`).
public enum SheetDetentMath {
  public static func resolveDetents(
    _ detents: [SheetDetentSpec], peekFraction: Double?, viewportHeight: Double,
    contentHeight: Double
  ) -> [Double] {
    guard viewportHeight.isFinite, viewportHeight > 0 else { return [] }
    let content = (contentHeight.isFinite && contentHeight > 0) ? contentHeight : viewportHeight
    if detents.isEmpty {
      if let p = peekFraction, p.isFinite, p > 0, p < 1 {
        return [p * viewportHeight, viewportHeight]
      }
      return [viewportHeight]
    }
    var out: [Double] = []
    out.reserveCapacity(detents.count)
    for d in detents {
      let h: Double
      switch d {
      case .fraction(let f):
        h = (f.isFinite && f > 0) ? min(f, 1) * viewportHeight : 0
      case .heightDp(let dp):
        h = (dp.isFinite && dp > 0) ? min(dp, viewportHeight) : 0
      case .fitContent:
        h = min(content, viewportHeight)
      }
      if h > 0 { out.append(h) }
    }
    return out.isEmpty ? [viewportHeight] : out
  }

  public static func clampDetentIndex(_ index: Int, count: Int) -> Int {
    guard count > 0, index > 0 else { return 0 }
    return min(index, count - 1)
  }

  public static func nearestDetent(
    heights: [Double], currentHeight: Double, velocityY: Double, apple: Bool, dismissible: Bool
  ) -> Int? {
    guard !heights.isEmpty, currentHeight.isFinite else { return nil }
    let projected = currentHeight - GesturePhysics.flingDistance(velocityY, material: !apple)
    let minH = heights.min() ?? 0
    if dismissible && projected < minH * 0.5 { return nil }
    var bestIdx = 0
    var bestDist = Double.infinity
    for (i, h) in heights.enumerated() {
      let dist = abs(h - projected)
      if dist < bestDist - 1e-6 || (abs(dist - bestDist) <= 1e-6 && h > heights[bestIdx]) {
        bestDist = dist
        bestIdx = i
      }
    }
    return bestIdx
  }

  public static func showDragIndicator(
    explicit: Bool?, detentCount: Int, apple: Bool
  ) -> Bool {
    if let explicit { return explicit }
    return apple ? detentCount >= 2 : true
  }

  public static func allowsBackgroundInteraction(
    modal: Bool, activeIndex: Int, upTo: Int?
  ) -> Bool {
    if !modal { return true }
    guard let upTo, upTo >= 0 else { return false }
    return activeIndex <= upTo
  }

  @available(iOS 16.0, macOS 13.0, *)
  public static func presentationDetent(
    for spec: SheetDetentSpec, contentHeight: CGFloat
  ) -> PresentationDetent {
    switch spec {
    case .fraction(let f):
      if abs(f - 0.5) < 1e-4 { return .medium }
      if f >= 0.9999 { return .large }
      return .fraction(CGFloat(min(max(f, 0.01), 1.0)))
    case .heightDp(let h):
      return .height(CGFloat(max(h, 1)))
    case .fitContent:
      return contentHeight > 0 ? .height(contentHeight) : .medium
    }
  }
}

extension UpbNode {
  func dialogSheetDetentsVal(vp: Int64) -> [SheetDetentSpec] {
    guard isValid else { return [] }
    let count = dialogSheetDetentsCount(vp: vp)
    guard count > 0 else { return [] }
    var out: [SheetDetentSpec] = []
    out.reserveCapacity(Int(count))
    for i in 0..<count {
      if hasDialogSheetDetentsFraction(vp: vp, i) {
        out.append(.fraction(Double(dialogSheetDetentsFraction(vp: vp, i))))
      } else if hasDialogSheetDetentsHeightDp(vp: vp, i) {
        out.append(.heightDp(Double(dialogSheetDetentsHeightDp(vp: vp, i))))
      } else if hasDialogSheetDetentsFitContent(vp: vp, i)
        && dialogSheetDetentsFitContent(vp: vp, i)
      {
        out.append(.fitContent)
      }
    }
    return out
  }

  func dialogSheetDetentKeyVal(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = dialogSheetDetentKey(vp: vp)
    return s.isEmpty ? nil : s
  }

  func dialogSheetDragIndicatorVal(vp: Int64) -> Bool? {
    guard isValid, hasDialogSheetDragIndicator(vp: vp) else { return nil }
    return dialogSheetDragIndicator(vp: vp)
  }

  func dialogSheetBackgroundInteractionUpToVal(vp: Int64) -> Int? {
    guard isValid, hasDialogSheetBackgroundInteractionUpTo(vp: vp) else { return nil }
    return Int(dialogSheetBackgroundInteractionUpTo(vp: vp))
  }
}

@available(iOS 16.0, macOS 13.0, *)
struct AetherSheetDetentModifier: ViewModifier {
  let detents: [PresentationDetent]
  @Binding var selection: PresentationDetent
  let showIndicator: Bool
  let bgInteractionUpTo: Int?

  func body(content: Content) -> some View {
    let base =
      content
      .presentationDetents(Set(detents), selection: $selection)
      .presentationDragIndicator(showIndicator ? .visible : .hidden)
    if #available(iOS 16.4, macOS 13.3, *), let upTo = bgInteractionUpTo, upTo >= 0,
      upTo < detents.count
    {
      base.presentationBackgroundInteraction(.enabled(upThrough: detents[upTo]))
    } else {
      base
    }
  }
}
