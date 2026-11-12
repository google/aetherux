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
import UIKit
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Shared fixtures and harness for tests that render the canonical golden routes end to end:
/// `ClientRenderBenchmarkTest` (latency) and `RenderParityTest` (pixel fingerprints).
///
/// Compiled into each test library that uses it rather than built as a module of its own: it
/// reaches internal SDK types (`NodeInvalidationTracker`, `RenderSwiftUINode`) through
/// `@testable import`, which a public API could not expose.
enum GoldenRoutes {
  /// Runfiles suffixes of every golden route, in the order results are reported.
  static let suffixes: [String] = [
    "core/test/search_dashboard.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/01_layout_fundamentals.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/03_design_tokens_theming.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/04_navigation_routing.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/06_gestures_animations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/07_vector_canvas.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/08_rich_third_party_views.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/10_device_integrations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/11_inpage_navigation.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/12_streaming_ssr.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/14_offline.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/15_async_resources.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/16_entities.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/style_effects_parity.pb",
  ]

  /// The viewport every golden route is rendered into.
  static let bounds = CGRect(x: 0, y: 0, width: 360, height: 640)

  /// The linked twin of the golden route `suffix` (see `TestLinker.goldenRoute`), as native
  /// clients receive it, with its base name (without extension). Loads the goldens' style table.
  /// Throws `XCTSkip` when the twin is not in `TEST_SRCDIR`.
  static func load(suffix: String) throws -> (name: String, data: Data) {
    let fileName = (suffix as NSString).lastPathComponent
    let routeName = (fileName as NSString).deletingPathExtension
    guard let data = TestLinker.goldenRoute(suffix) else {
      throw XCTSkip("Linked fixture for \(suffix) not found in TEST_SRCDIR")
    }
    return (routeName, data)
  }

  /// The runfiles URL of the first file whose path ends with `suffix`, if any.
  static func runfileURL(suffix: String) -> URL? {
    guard let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"],
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
    else { return nil }
    while let element = enumerator.nextObject() as? String {
      if element.hasSuffix(suffix) {
        return URL(fileURLWithPath: "\(srcDir)/\(element)")
      }
    }
    return nil
  }

  /// Calls `visit` for every node reachable from `node` in the arena, parents first.
  static func forEachArenaNode(vp: Int64, from node: UpbNode, _ visit: (UpbNode) -> Void) {
    guard node.resolves(vp: vp) else { return }
    visit(node)
    node.forEachChild(vp: vp) { child in
      forEachArenaNode(vp: vp, from: child, visit)
    }
  }

  /// Number of nodes reachable from `node` in the arena.
  static func countArenaNodes(vp: Int64, from node: UpbNode) -> Int {
    var count = 0
    forEachArenaNode(vp: vp, from: node) { _ in count += 1 }
    return count
  }

  /// The component a node dispatches to: its `ClientNodeType`, or `custom:<custom_type>` for
  /// custom nodes. Matches the grouping `renderRegistryBody` uses to pick a builder.
  static func componentKey(of node: UpbNode, vp: Int64) -> String {
    let type = ClientNodeType.fromProtoType(node.type(vp: vp))
    if type == .custom {
      return "custom:\(node.customTypeStr(vp: vp) ?? "")"
    }
    return String(describing: type)
  }

  /// Value at percentile `p` (0...1) of an ascending array; 0 when empty.
  static func percentile(_ sorted: [Int64], _ p: Double) -> Int64 {
    guard !sorted.isEmpty else { return 0 }
    let idx = min(max(Int(Double(sorted.count - 1) * p), 0), sorted.count - 1)
    return sorted[idx]
  }

  /// Runs the main run loop for `seconds` so `onAppear`, `onReceive` and queued main-thread work
  /// are delivered. Used only outside timed regions.
  @MainActor
  static func settle(_ seconds: TimeInterval = 0.05) {
    RunLoop.current.run(until: Date().addingTimeInterval(seconds))
  }
}

/// A key window hosting one `UIHostingController` at `GoldenRoutes.bounds`, kept alive for a
/// whole test so later mounts measure SwiftUI work rather than window setup.
@MainActor
final class GoldenRouteHost {
  let window: UIWindow
  let hostingController: UIHostingController<AnyView>

  init() {
    window = UIWindow(frame: GoldenRoutes.bounds)
    hostingController = UIHostingController(rootView: AnyView(EmptyView()))
    hostingController.view.frame = GoldenRoutes.bounds
    window.rootViewController = hostingController
    window.makeKeyAndVisible()
    layout()
  }

  /// Forces a synchronous layout pass, which flushes pending SwiftUI graph updates.
  func layout() {
    hostingController.view.setNeedsLayout()
    hostingController.view.layoutIfNeeded()
  }

  /// Brings the hosted hierarchy to a laid-out, committed state and returns the number of passes
  /// it took. This is the "render" boundary every timed region in the benchmarks ends on.
  ///
  /// Each pass is: a forced `layoutIfNeeded()` on the hosting view (which runs the pending SwiftUI
  /// graph update, view materialization, UIKit representable creation and layout), then
  /// `CATransaction.flush()` (the app-side Core Animation commit: layer property encoding,
  /// image decode/prepare, and the send to the render server; not the render server's own
  /// rasterization or GPU work), then one non-blocking run-loop turn so main-queue work the pass
  /// enqueued (layout-listener callbacks, deferred SwiftUI updates) is delivered. At least
  /// `minPasses` run, so work delivered by the first turn is laid out and committed; more run
  /// while the hosting view still needs layout, up to `maxPasses` (a continuously animating
  /// route would otherwise never settle).
  @discardableResult
  func renderUntilStable(minPasses: Int = 2, maxPasses: Int = 4) -> Int {
    let view: UIView = hostingController.view
    var passes = 0
    repeat {
      view.setNeedsLayout()
      view.layoutIfNeeded()
      CATransaction.flush()
      passes += 1
      _ = CFRunLoopRunInMode(CFRunLoopMode.defaultMode, 0, true)
    } while passes < minPasses || (view.layer.needsLayout() && passes < maxPasses)
    return passes
  }

  /// Mounts `root` rendered from `viewport`, with `tracker` as the canvas's invalidation tracker,
  /// and renders it to a stable, committed state (see `renderUntilStable`). The root view's type
  /// is the same for every call, so SwiftUI diffs a new root against the previous one exactly as
  /// `UiViewportCanvas` does when it swaps routes in place.
  ///
  /// `ignoresSafeArea` lays the canvas out from the window's top-left corner instead of below the
  /// simulator's safe-area inset, as `FlexLayoutBoundsTest` does, so rasters line up with the
  /// Android canvas (`RenderParityTest`).
  @discardableResult
  func mount(
    root: UpbNode,
    viewport: UiViewportState,
    stateStore: StateStore,
    tracker: NodeInvalidationTracker,
    ignoresSafeArea: Bool = false
  ) -> Int {
    let rootLayoutDirection: LayoutDirection =
      stateStore.getState(key: "sys.dir") == "rtl" ? .rightToLeft : .leftToRight
    hostingController.rootView = AnyView(
      RenderSwiftUINode(node: root, viewportState: viewport, stateStore: stateStore)
        .environment(\.nodeInvalidation, tracker)
        .environment(\.layoutDirection, rootLayoutDirection)
        // Animated canvases and SVGs (route 07) draw a still t = 0 frame, so a route renders the
        // same every time and the hosting view can settle.
        .environment(\.aetherReduceMotion, true)
        .frame(width: GoldenRoutes.bounds.width, height: GoldenRoutes.bounds.height)
        .ignoresSafeArea(ignoresSafeArea ? .all : [])
    )
    return renderUntilStable()
  }

  /// The empty-mount baseline: swaps in a trivial root of the same frame through the same
  /// `rootView` assignment and render boundary as `mount`, so its time is the fixed hosting,
  /// layout and commit overhead that every route pays regardless of content.
  func mountEmptyBaseline() {
    hostingController.rootView = AnyView(
      Color.clear.frame(width: GoldenRoutes.bounds.width, height: GoldenRoutes.bounds.height))
    renderUntilStable()
  }

  /// Replaces the hosted tree with an empty view, tearing every node down.
  func unmount() {
    hostingController.rootView = AnyView(EmptyView())
    renderUntilStable()
  }

  /// Number of `CALayer`s in the hosting view's layer tree, the hosting layer included.
  func layerCount() -> Int {
    func count(_ layer: CALayer) -> Int {
      return 1 + (layer.sublayers ?? []).reduce(0) { $0 + count($1) }
    }
    return count(hostingController.view.layer)
  }

  /// Number of `UIView`s in the hosting view's hierarchy, the hosting view included.
  func viewCount() -> Int {
    func count(_ view: UIView) -> Int {
      return 1 + view.subviews.reduce(0) { $0 + count($1) }
    }
    return count(hostingController.view)
  }

  /// Renders the hosted layer tree into a bitmap at `scale` (1 = one pixel per point).
  func rasterize(scale: CGFloat = 1) -> UIImage {
    let format = UIGraphicsImageRendererFormat()
    format.scale = scale
    format.opaque = true
    let renderer = UIGraphicsImageRenderer(size: GoldenRoutes.bounds.size, format: format)
    return renderer.image { context in
      UIColor.white.setFill()
      context.fill(GoldenRoutes.bounds)
      hostingController.view.layer.render(in: context.cgContext)
    }
  }
}
