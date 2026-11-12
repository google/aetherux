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

import Combine
import SwiftUI
import aether_client_core_shared

// When a LAZY_VIEW starts its first load (`conformance/STATE_SEMANTICS.md` "Lazy view loading"):
// at mount for `loading="eager"`, otherwise once its box comes within one viewport of the visible
// viewport. Under a pending SUSPENSE the content has no box of its own, so the FALLBACK on screen
// in its place decides. Android's `LazyViewLoading.kt`.

/// Whether a lazy view with this `loading_strategy` waits to come near the viewport.
func lazyViewWaitsForViewport(_ strategy: LoadingStrategy) -> Bool {
  strategy != .eager
}

/// Whether `frame` intersects `viewport` grown by one viewport on every side. Edges touching
/// count, as an IntersectionObserver's `isIntersecting` does, so a zero-size box on the margin is
/// near.
func isNearViewport(frame: CGRect, viewport: CGRect) -> Bool {
  let w = viewport.width
  let h = viewport.height
  return frame.maxX >= viewport.minX - w && frame.minX <= viewport.maxX + w
    && frame.maxY >= viewport.minY - h && frame.minY <= viewport.maxY + h
}

/// The ids of the `SUSPENSE`s whose content holds `node`, nearest first: each `SUSPENSE` ancestor
/// with a `FALLBACK`, reached through its content (a `FALLBACK`'s subtree shows while its suspense
/// is pending, so it is not hidden by it). A pending one hides `node`.
func hidingSuspenseCandidates(vp: Int64, node: UpbNode) -> [String] {
  var out: [String] = []
  var prev = node
  var parent = node.parent(vp: vp)
  var depth = 0
  while parent.isValid && depth < 256 {
    depth += 1
    if parent.nodeType(vp: vp) == .suspense && prev.nodeType(vp: vp) != .fallback {
      let hasFallback = parent.children(vp: vp).contains { $0.nodeType(vp: vp) == .fallback }
      let id = parent.id(vp: vp)
      if hasFallback && !id.isEmpty { out.append(id) }
    }
    prev = parent
    parent = parent.parent(vp: vp)
  }
  return out
}

/// The `SUSPENSE` whose `FALLBACK` stands in for a node with these `candidates`
/// (`hidingSuspenseCandidates`) while `pending` (the `aetherSuspensePendingKey` value) lists them:
/// the outermost pending one, as everything inside its content is hidden. Nil when none is.
func hidingSuspenseId(_ pending: String?, candidates: [String]) -> String? {
  candidates.last { isPendingSuspense(pending, id: $0) }
}

/// Whether each pending `SUSPENSE`'s shown `FALLBACK` is within a viewport of the screen, keyed
/// `"<viewport>:<suspense id>"`. A lazy view its content hides waits on this instead of its own
/// box. Android's `UiViewportState.suspenseFallbackNear`.
///
/// `@unchecked Sendable`: only the views' main-thread callbacks read or write it, so it is
/// main-thread-confined like the views that observe it (as `UntrustedDialogPresenter` is).
final class SuspenseFallbackNear: ObservableObject, @unchecked Sendable {
  static let shared = SuspenseFallbackNear()

  @Published private(set) var near: [String: Bool] = [:]

  static func key(vp: Int64, suspenseId: String) -> String { "\(vp):\(suspenseId)" }

  func set(_ key: String, near isNear: Bool) {
    if near[key] != isNear { near[key] = isNear }
  }

  func remove(_ key: String) {
    if near[key] != nil { near[key] = nil }
  }
}

/// The viewport lazy views measure against: the canvas's own coordinate space and size, so a
/// canvas that does not start at the window's origin (below a navigation bar, in a sheet or a
/// split pane) measures from its own top-left. Declared by `UiViewportCanvas`.
enum LazyViewport {
  static let space = "aether.lazy.viewport"
}

private struct LazyViewportSizeKey: EnvironmentKey {
  static let defaultValue: CGSize? = nil
}

extension EnvironmentValues {
  /// The size of the canvas lazy views measure against (`aetherLazyViewport(size:)`), or nil
  /// outside a canvas.
  var aetherLazyViewportSize: CGSize? {
    get { self[LazyViewportSizeKey.self] }
    set { self[LazyViewportSizeKey.self] = newValue }
  }
}

extension View {
  /// Makes this view the viewport its lazy views measure against (`LazyViewport`): its
  /// coordinate space, and its `size`. A new size re-checks every waiting lazy view.
  func aetherLazyViewport(size: CGSize) -> some View {
    self.coordinateSpace(name: LazyViewport.space)
      .environment(\.aetherLazyViewportSize, size)
  }
}

/// A probe measurement: the view's frame and the viewport it is measured against.
private struct NearViewportSample: Equatable {
  let frame: CGRect
  let viewport: CGRect
}

/// Reports whether the view is near the viewport (`isNearViewport`) on appear, on every layout
/// or scroll change, and when the viewport resizes, while `isEnabled`. Inside a canvas it
/// measures in the canvas's coordinate space against the canvas's size; elsewhere its global
/// frame against `aetherViewportBounds()`. The probe sits in a background, so turning it off
/// keeps the content's identity (and state).
struct NearViewportProbe: ViewModifier {
  let isEnabled: Bool
  let report: @MainActor (Bool) -> Void
  @Environment(\.aetherLazyViewportSize) private var viewportSize

  func body(content: Content) -> some View {
    content.background {
      if isEnabled {
        GeometryReader { geo in
          let sample = Self.sample(geo, viewportSize: viewportSize)
          Color.clear
            .onAppear { report(isNearViewport(frame: sample.frame, viewport: sample.viewport)) }
            .onValueChange(of: sample) {
              report(isNearViewport(frame: $0.frame, viewport: $0.viewport))
            }
        }
      }
    }
  }

  @MainActor
  private static func sample(_ geo: GeometryProxy, viewportSize: CGSize?)
    -> NearViewportSample
  {
    if let viewportSize, viewportSize.width > 0, viewportSize.height > 0 {
      return NearViewportSample(
        frame: geo.frame(in: .named(LazyViewport.space)),
        viewport: CGRect(origin: .zero, size: viewportSize))
    }
    return NearViewportSample(
      frame: geo.frame(in: .global), viewport: aetherViewportBounds())
  }
}

/// A `SUSPENSE`'s `FALLBACK`: reports whether it is near the viewport into
/// `SuspenseFallbackNear` under `key`, for the lazy views its suspense's content hides.
struct SuspenseFallbackProbe: ViewModifier {
  let key: String

  func body(content: Content) -> some View {
    content
      .modifier(
        NearViewportProbe(isEnabled: true) {
          SuspenseFallbackNear.shared.set(key, near: $0)
        }
      )
      .onDisappear { SuspenseFallbackNear.shared.remove(key) }
  }
}
