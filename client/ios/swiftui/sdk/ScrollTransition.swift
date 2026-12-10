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

/// One edge of a scroll transition (STATE_SEMANTICS.md §13): its value of each property at
/// |phase| 1, nil where it keeps the identity.
public struct ScrollTransitionEdge: Sendable, Equatable {
  public var opacity: Double?
  public var scale: Double?
  public var offsetX: Double?
  public var offsetY: Double?
  public var rotation: Double?

  public init(
    opacity: Double? = nil, scale: Double? = nil, offsetX: Double? = nil, offsetY: Double? = nil,
    rotation: Double? = nil
  ) {
    self.opacity = opacity
    self.scale = scale
    self.offsetX = offsetX
    self.offsetY = offsetY
    self.rotation = rotation
  }
}

/// A node's scroll transition: each property's value at a phase
/// (`ScrollPrimitives.scrollTransitionValue`).
public struct ScrollTransitionSpec: Sendable, Equatable {
  public let leading: ScrollTransitionEdge
  public let trailing: ScrollTransitionEdge

  /// No effect at either edge.
  public static let identity = ScrollTransitionSpec(
    leading: ScrollTransitionEdge(), trailing: ScrollTransitionEdge())

  public init(leading: ScrollTransitionEdge, trailing: ScrollTransitionEdge) {
    self.leading = leading
    self.trailing = trailing
  }

  private func value(
    _ phase: Double, _ identity: Double, _ key: KeyPath<ScrollTransitionEdge, Double?>
  ) -> Double {
    ScrollPrimitives.scrollTransitionValue(
      phase: phase, identity: identity, leading: leading[keyPath: key],
      trailing: trailing[keyPath: key])
  }

  public func opacity(_ phase: Double) -> Double { min(max(value(phase, 1, \.opacity), 0), 1) }
  public func scale(_ phase: Double) -> Double { value(phase, 1, \.scale) }
  public func offsetX(_ phase: Double) -> Double { value(phase, 0, \.offsetX) }
  public func offsetY(_ phase: Double) -> Double { value(phase, 0, \.offsetY) }
  public func rotation(_ phase: Double) -> Double { value(phase, 0, \.rotation) }
}

extension UpbNode {
  /// This node's scroll transition, or nil.
  func scrollTransitionSpec(vp: Int64) -> ScrollTransitionSpec? {
    guard isValid, hasScrollTransition(vp: vp) else { return nil }
    func opt(_ has: Bool, _ v: Float) -> Double? { has && v.isFinite ? Double(v) : nil }
    let leading = ScrollTransitionEdge(
      opacity: opt(
        hasScrollTransitionLeadingOpacity(vp: vp), scrollTransitionLeadingOpacity(vp: vp)),
      scale: opt(hasScrollTransitionLeadingScale(vp: vp), scrollTransitionLeadingScale(vp: vp)),
      offsetX: opt(
        hasScrollTransitionLeadingOffsetX(vp: vp), scrollTransitionLeadingOffsetX(vp: vp)),
      offsetY: opt(
        hasScrollTransitionLeadingOffsetY(vp: vp), scrollTransitionLeadingOffsetY(vp: vp)),
      rotation: opt(
        hasScrollTransitionLeadingRotationDeg(vp: vp), scrollTransitionLeadingRotationDeg(vp: vp)))
    let trailing = ScrollTransitionEdge(
      opacity: opt(
        hasScrollTransitionTrailingOpacity(vp: vp), scrollTransitionTrailingOpacity(vp: vp)),
      scale: opt(hasScrollTransitionTrailingScale(vp: vp), scrollTransitionTrailingScale(vp: vp)),
      offsetX: opt(
        hasScrollTransitionTrailingOffsetX(vp: vp), scrollTransitionTrailingOffsetX(vp: vp)),
      offsetY: opt(
        hasScrollTransitionTrailingOffsetY(vp: vp), scrollTransitionTrailingOffsetY(vp: vp)),
      rotation: opt(
        hasScrollTransitionTrailingRotationDeg(vp: vp),
        scrollTransitionTrailingRotationDeg(vp: vp)))
    return ScrollTransitionSpec(leading: leading, trailing: trailing)
  }
}

/// A node's scroll transition (STATE_SEMANTICS.md §13) through SwiftUI's own
/// `.scrollTransition(.interactive)`, whose phase runs from -1 (past the leading edge) through 0
/// (fully visible) to 1 (past the trailing edge) against the enclosing `ScrollView`. iOS 16 and
/// macOS 13 draw the identity. With reduced motion only opacity applies.
struct ScrollTransitionModifier: ViewModifier {
  let spec: ScrollTransitionSpec
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  func body(content: Content) -> some View {
    if #available(iOS 17.0, macOS 14.0, *) {
      let spec = spec
      let motion = !reduceMotion
      content.scrollTransition(.interactive) { effect, phase in
        let v = phase.value
        return
          effect
          .opacity(spec.opacity(v))
          .scaleEffect(motion ? spec.scale(v) : 1)
          .rotationEffect(.degrees(motion ? spec.rotation(v) : 0))
          .offset(x: motion ? spec.offsetX(v) : 0, y: motion ? spec.offsetY(v) : 0)
      }
    } else {
      content
    }
  }
}
