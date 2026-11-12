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

import AetherProtocol
import Foundation
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// `LAZY_VIEW` loading (`LazyView`): the fetch, the loaded layout in place of the view, the
/// nearest `ERROR_BOUNDARY` on a failed load, and the unloaded placeholder height. The iOS
/// counterpart of Android's `lazyView…` tests in `ComponentRegistryTest`.
@MainActor
final class LazyViewTests: XCTestCase {

  /// Requests the stubbed fetch received.
  private final class Requests: @unchecked Sendable {
    private let lock = NSLock()
    private var requests: [URLRequest] = []

    func append(_ request: URLRequest) {
      lock.lock()
      defer { lock.unlock() }
      requests.append(request)
    }

    var all: [URLRequest] {
      lock.lock()
      defer { lock.unlock() }
      return requests
    }
  }

  private var prevCapture = false

  override func setUp() {
    super.setUp()
    prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
  }

  override func tearDown() {
    LazyViewHttp.fetch = nil
    PerfFlags.captureLayoutBounds = prevCapture
    super.tearDown()
  }

  // MARK: - Fixtures

  private func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  private func node(
    _ id: String, _ type: Aetherux_Protocol_NodeType, width: Float? = nil, height: Float? = nil,
    children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = type
    if let width { n.layoutStyle.width = dp(width) }
    if let height { n.layoutStyle.height = dp(height) }
    n.children = children
    return n
  }

  private func text(_ id: String, _ value: String) -> Aetherux_Protocol_UINode {
    var n = node(id, .text)
    n.textValue = value
    return n
  }

  /// A LAZY_VIEW at an absolute URL, so `RuntimeEnv.resolve` needs no configured host.
  private func lazyView(
    _ id: String, url: String? = nil, children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var n = node(id, .lazyView, children: children)
    n.url = url ?? "http://127.0.0.1:1/\(id)_\(UUID().uuidString)"
    return n
  }

  /// The payload a lazy view's fetch receives: a screen whose root is `root`. No `screen_id`,
  /// which the header reads as an `lfh` and would leave in the process-wide `LfhCache`.
  private func payload(_ root: Aetherux_Protocol_UINode) throws -> Data {
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    return TestLinker.link(screen)
  }

  /// Serves every lazy-view fetch with `status` and `body`, or fails it when `status` is nil.
  private func stubFetch(status: Int?, body: Data = Data()) -> Requests {
    let requests = Requests()
    LazyViewHttp.fetch = { request in
      requests.append(request)
      guard let status else { throw URLError(.cannotConnectToHost) }
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
      return (body, response)
    }
    return requests
  }

  /// The size of a test canvas, changeable to resize it.
  @MainActor
  final class CanvasSize: ObservableObject {
    @Published var size: CGSize
    init(_ size: CGSize) { self.size = size }
  }

  /// Content laid out in a canvas of `canvas.size`, declared the lazy-view viewport as
  /// `UiViewportCanvas` does.
  private struct CanvasFrame: View {
    @ObservedObject var canvas: CanvasSize
    let content: AnyView

    var body: some View {
      content
        .frame(width: canvas.size.width, height: canvas.size.height, alignment: .topLeading)
        .coordinateSpace(name: "aether_viewport_root")
        .aetherLazyViewport(size: canvas.size)
    }
  }

  /// A rendered screen in a 360x640 window, or, with `canvas`, in a canvas of that size placed
  /// `canvasTop` points down a window `windowHeight` tall.
  @MainActor
  private final class Page {
    let host: TestWindowHost<AnyView>
    let viewport = UiViewportState()
    let stateStore: StateStore
    let tracker = NodeInvalidationTracker()

    init(
      _ root: Aetherux_Protocol_UINode, stateStore: StateStore, canvas: CanvasSize? = nil,
      canvasTop: CGFloat = 0, windowHeight: CGFloat = 640, trust: RouteTrust = .hostOwned
    ) throws {
      self.stateStore = stateStore
      var screen = Aetherux_Protocol_UIScreen()
      screen.root = root
      // As the SDK applies layouts: the suspenses whose sources it loads start pending.
      try applyAetherLayout(
        bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
      stateStore.setState(key: "sys.viewportWidth", value: "360")
      stateStore.setState(key: "sys.viewportHeight", value: "640")
      let vp = viewport.getRawPointerOrZero()
      let viewport = self.viewport
      let tracker = self.tracker
      let screenView = AnyView(
        ZStack(alignment: .topLeading) {
          Color.clear
          RenderSwiftUINode(
            node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore)
        }
        .environment(\.nodeInvalidation, tracker)
        .environment(\.routeTrust, trust))
      let rootView: AnyView
      if let canvas {
        rootView = AnyView(
          VStack(spacing: 0) {
            Color.clear.frame(height: canvasTop)
            CanvasFrame(canvas: canvas, content: screenView)
          }
          .frame(width: 360, height: windowHeight, alignment: .topLeading)
          .ignoresSafeArea())
      } else {
        rootView = AnyView(
          screenView
            .frame(width: 360, height: 640, alignment: .topLeading)
            .coordinateSpace(name: "aether_viewport_root")
            .ignoresSafeArea())
      }
      host = TestWindowHost(
        frame: CGRect(x: 0, y: 0, width: 360, height: windowHeight), rootView: rootView)
      settle()
    }

    func settle(_ seconds: TimeInterval = 0.05) {
      host.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(seconds))
      host.layoutIfNeeded()
    }

    /// Polls `condition` while the run loop turns, for up to `seconds`.
    func wait(seconds: TimeInterval = 5, until condition: () -> Bool) -> Bool {
      let deadline = Date().addingTimeInterval(seconds)
      while Date() < deadline {
        if condition() { return true }
        settle()
      }
      return condition()
    }

    func tearDown() {
      host.teardown()
      withExtendedLifetime(viewport) {}
    }
  }

  private var bounds: [String: LayoutRect] { LayoutBoundsRegistry.snapshot() }

  // MARK: - Loading

  func testLazyViewRendersTheLayoutItLoadsInPlaceOfItsChildren() throws {
    let body = try payload(node("lazy_root", .box, width: 100, height: 40))
    let requests = stubFetch(status: 200, body: body)
    let page = try Page(
      node("page", .stack, children: [lazyView("lv", children: [text("lv_child", "Loading")])]),
      stateStore: StateStore())
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { self.bounds["lazy_root"] != nil }, "the loaded layout never rendered")
    XCTAssertEqual(requests.all.count, 1)
  }

  func testLazyViewFetchesThePbOfItsUrlResolvedAgainstTheActiveRoute() throws {
    let requests = stubFetch(status: 404)
    let store = StateStore()
    store.setState(key: "sys.active_route", value: "/demo/tsx/hub")
    let page = try Page(lazyView("lv", url: "details/card"), stateStore: store)
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { !requests.all.isEmpty })
    let request = try XCTUnwrap(requests.all.first)
    XCTAssertEqual(request.url?.path, "/demo/tsx/details/card.pb")
    XCTAssertEqual(request.value(forHTTPHeaderField: "X-Aether-Client"), "native")
    XCTAssertEqual(
      request.value(forHTTPHeaderField: "Accept"),
      "application/x-protobuf, application/octet-stream")
    XCTAssertEqual(request.timeoutInterval, 3)
  }

  func testLazyViewPrefersRouteTrustCurrentRouteOverStaleInPageRouterState() throws {
    let requests = stubFetch(status: 404)
    let store = StateStore()
    // Simulate a leftover `sys.active_route` / `sys.initial_route` from an earlier screen's
    // in-page `<Router>` (such as Lesson 04 setting `/home`).
    store.setState(key: "sys.initial_route", value: "/home")
    store.setState(key: "sys.active_route", value: "/home")
    let page = try Page(
      lazyView("lv", url: "lazy_feed_item"),
      stateStore: store,
      trust: RouteTrust(isTrusted: true, currentRoute: "/jsx/05_scroll_repeating_feeds"))
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { !requests.all.isEmpty })
    let request = try XCTUnwrap(requests.all.first)
    XCTAssertEqual(request.url?.path, "/jsx/lazy_feed_item.pb")
  }

  func testRelativeRouteUrlsResolveLikeAndroid() {
    XCTAssertEqual(resolveRelativeRouteUrl("card", activeScreenPath: "/demo/a/b"), "/demo/a/card")
    XCTAssertEqual(resolveRelativeRouteUrl("../x", activeScreenPath: "/demo/a/b"), "/demo/x")
    XCTAssertEqual(resolveRelativeRouteUrl("/root/x", activeScreenPath: "/demo/a/b"), "/root/x")
    XCTAssertEqual(resolveRelativeRouteUrl("demo/x", activeScreenPath: "/other"), "/demo/x")
    XCTAssertEqual(resolveRelativeRouteUrl("card", activeScreenPath: nil), "/demo/tsx/card")
    XCTAssertEqual(
      resolveRelativeRouteUrl("https://h.example/x", activeScreenPath: "/a"), "https://h.example/x")
  }

  // MARK: - Error boundaries

  /// A boundary around a lazy view, with a FALLBACK `eb_fb` and the view's own placeholder.
  private func boundaryScreen() -> Aetherux_Protocol_UINode {
    let fallback = node("eb_fb", .fallback, children: [text("eb_fb_text", "Oops")])
    let boundary = node(
      "eb", .errorBoundary,
      children: [fallback, lazyView("eb_lv", children: [text("eb_lv_text", "Loading")])])
    return node("eb_root", .stack, children: [boundary])
  }

  private func checkLoadFailureShowsTheFallback(status: Int?) throws {
    _ = stubFetch(status: status)
    let page = try Page(boundaryScreen(), stateStore: StateStore())
    defer { page.tearDown() }
    XCTAssertTrue(
      page.wait { page.stateStore.getState(key: "sys.error_boundaries") == "eb" },
      "the failed load never marked its boundary")
    XCTAssertNil(bounds["eb_fb_text"], "a healthy boundary hides its FALLBACK")
    // What the canvas does on a state write: invalidate the scopes that read the key.
    _ = page.tracker.invalidate(stateKeys: [aetherErrorBoundariesKey])
    XCTAssertTrue(page.wait { self.bounds["eb_fb_text"] != nil }, "the FALLBACK never showed")
  }

  func testLazyViewLoadFailureShowsTheErrorBoundaryFallback() throws {
    try checkLoadFailureShowsTheFallback(status: 500)
  }

  func testLazyViewFetchErrorShowsTheErrorBoundaryFallback() throws {
    try checkLoadFailureShowsTheFallback(status: nil)
  }

  func testLazyViewLoadClearsItsBoundaryMark() throws {
    let body = try payload(node("lazy_root", .box, width: 10, height: 10))
    _ = stubFetch(status: 200, body: body)
    let store = StateStore()
    // Another boundary's mark survives; this view's own (left by an earlier failure) goes.
    store.setState(key: "sys.error_boundaries", value: "other")
    let boundary = node("eb", .errorBoundary, children: [lazyView("eb_lv")])
    let page = try Page(node("eb_root", .stack, children: [boundary]), stateStore: store)
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { self.bounds["lazy_root"] != nil })
    XCTAssertEqual(store.getState(key: "sys.error_boundaries"), "other")
    markErrorBoundary(store, id: "eb", errored: true)
    XCTAssertEqual(store.getState(key: "sys.error_boundaries"), "other eb")
    markErrorBoundary(store, id: "eb", errored: false)
    XCTAssertEqual(store.getState(key: "sys.error_boundaries"), "other")
  }

  // MARK: - Suspense

  /// A lazy view's first load holds its nearest SUSPENSE pending (README §7 rule 4d): the FALLBACK
  /// is laid out while the content (whose fetch runs) has no box, and the content replaces it once
  /// the load settles.
  func testLazyViewFirstLoadHoldsTheNearestSuspensePending() throws {
    let body = try payload(node("lazy_root", .box, width: 10, height: 10))
    _ = stubFetch(status: 200, body: body)
    let store = StateStore()
    let fallback = node("sus_fb", .fallback, children: [node("spinner", .box, width: 8, height: 8)])
    let suspense = node("sus", .suspense, children: [fallback, lazyView("sus_lv")])
    let page = try Page(node("sus_root", .stack, children: [suspense]), stateStore: store)
    defer { page.tearDown() }
    // What the canvas does on each state write: invalidate the scopes that read the key. The
    // FALLBACK shows, and, near the window, starts the hidden view's load.
    XCTAssertTrue(
      page.wait {
        _ = page.tracker.invalidate(stateKeys: [aetherSuspensePendingKey])
        return self.bounds["lazy_root"] != nil
      })
    XCTAssertEqual(store.getState(key: "sys.suspense_pending") ?? "", "")
    XCTAssertEqual(store.getState(key: "sys.suspense_sources") ?? "", "")
  }

  /// The source registry behind `sys.suspense_pending`: one token per (suspense, source), a
  /// suspense pending while any of its sources is, settled sources removed everywhere.
  func testSuspenseSourceRegistry() {
    var tokens = nextSuspenseSources(nil, suspenseId: "s1", sourceId: "lv:1")
    tokens = nextSuspenseSources(tokens.joined(separator: " "), suspenseId: "s1", sourceId: "lv:1")
    XCTAssertEqual(tokens, ["s1|lv:1"])
    tokens = nextSuspenseSources(tokens.joined(separator: " "), suspenseId: "s2", sourceId: "mcp:2")
    tokens = nextSuspenseSources(tokens.joined(separator: " "), suspenseId: "s1", sourceId: "lv:3")
    XCTAssertEqual(pendingSuspenseIds(tokens), "s1 s2")
    tokens = nextSuspenseSources(tokens.joined(separator: " "), suspenseId: nil, sourceId: "lv:1")
    XCTAssertEqual(pendingSuspenseIds(tokens), "s2 s1")
    tokens = nextSuspenseSources(tokens.joined(separator: " "), suspenseId: nil, sourceId: "lv:3")
    XCTAssertEqual(pendingSuspenseIds(tokens), "s2")
    XCTAssertTrue(isPendingSuspense(" s2 \n", id: "s2"))
    XCTAssertFalse(isPendingSuspense("s2", id: ""))
    XCTAssertFalse(isPendingSuspense(nil, id: "s2"))
  }

  // MARK: - No first-frame flash (STATE_SEMANTICS.md §27 rule 5)

  /// A SUSPENSE whose content holds a lazy view is pending from the layout apply, before its
  /// first frame; the view's own registration then replaces the core's seed.
  func testASuspenseHoldingALazyViewIsPendingFromTheLayoutApply() throws {
    let gate = Gate()
    let body = try payload(node("lazy_root", .box, width: 10, height: 10))
    let requests = Requests()
    LazyViewHttp.fetch = { request in
      requests.append(request)
      await gate.wait()
      return (
        body,
        HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      )
    }
    let store = StateStore()
    let fallback = node(
      "seed_fb", .fallback, children: [node("seed_spin", .box, width: 8, height: 8)])
    let suspense = node("seed_sus", .suspense, children: [fallback, lazyView("seed_lv")])
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = node("seed_root", .stack, children: [suspense])
    let viewport = UiViewportState()
    try applyAetherLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: store)
    XCTAssertEqual(store.getState(key: "sys.suspense_pending"), "seed_sus")
    XCTAssertEqual(
      store.getState(key: "sys.suspense_sources"),
      "seed_sus|seed:\(aetherSuspenseSeedOwner(viewport))")
    withExtendedLifetime(viewport) {}

    let page = try Page(node("seed_root", .stack, children: [suspense]), stateStore: store)
    defer {
      gate.open()
      page.tearDown()
    }
    XCTAssertTrue(page.wait { !requests.all.isEmpty })
    let sources = store.getState(key: "sys.suspense_sources") ?? ""
    XCTAssertTrue(sources.hasPrefix("seed_sus|lv:"), sources)
    XCTAssertFalse(sources.contains("|seed"), sources)
  }

  /// A seed no source claims (its lazy view never mounts) is dropped once the first frames are
  /// past.
  func testASeedNoSourceClaimsIsDroppedAfterTheFirstFrames() throws {
    _ = stubFetch(status: 404)
    let store = StateStore()
    let fallback = node(
      "unc_fb", .fallback, children: [node("unc_spin", .box, width: 8, height: 8)])
    var hiddenBox = node("unc_box", .box, children: [lazyView("unc_lv")])
    hiddenBox.hidden = true
    let suspense = node("unc_sus", .suspense, children: [fallback, hiddenBox])
    let page = try Page(node("unc_root", .stack, children: [suspense]), stateStore: store)
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { (store.getState(key: "sys.suspense_pending") ?? "").isEmpty })
    XCTAssertEqual(store.getState(key: "sys.suspense_sources") ?? "", "")
  }

  /// A real source replaces its suspense's seed, whichever viewport seeded it; a viewport drops
  /// only its own seeds, so a nested lazy view's seeds survive its owner's settle.
  func testARealSourceReplacesItsSuspensesSeedAndViewportsDropOnlyTheirOwn() {
    XCTAssertEqual(
      nextSuspenseSources("a|seed:1 b|seed:1 a|seed:2", suspenseId: "a", sourceId: "lv:1"),
      ["b|seed:1", "a|lv:1"])
    XCTAssertEqual(
      unseededSuspenseSources("b|seed:1 a|lv:1 c|seed:2 d|seed", owner: "1"),
      ["a|lv:1", "c|seed:2"])
  }

  // MARK: - When a lazy view loads (STATE_SEMANTICS.md "Lazy view loading")

  /// A box this tall puts whatever follows it far more than a viewport below the window.
  private func farSpacer(_ id: String) -> Aetherux_Protocol_UINode {
    var n = node(id, .box, height: 20_000)
    n.layoutStyle.flexShrink = 0
    return n
  }

  /// A lazy view far below the window waits; an `eager` one beside it loads at mount.
  func testOffscreenLazyViewWaitsWhileAnEagerOneLoadsAtOnce() throws {
    let requests = stubFetch(status: 404)
    var eager = lazyView("near_eager", url: "http://127.0.0.1:1/near_eager")
    eager.loadingStrategy = .eager
    let lazy = lazyView("near_lazy", url: "http://127.0.0.1:1/near_lazy")
    let page = try Page(
      node("page", .stack, children: [farSpacer("near_spacer"), eager, lazy]),
      stateStore: StateStore())
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { requests.all.contains { $0.url?.path == "/near_eager.pb" } })
    page.settle(0.2)
    XCTAssertFalse(
      requests.all.contains { $0.url?.path == "/near_lazy.pb" },
      "a lazy view far below the window loaded")
  }

  /// In a pending SUSPENSE's hidden content a lazy view has no box: the FALLBACK's position
  /// decides. Far below the window, the view does not load, and its first load still holds the
  /// SUSPENSE pending from mount.
  func testLazyViewUnderAFarPendingSuspenseWaitsAndHoldsItsFallback() throws {
    let requests = stubFetch(status: 404)
    let store = StateStore()
    let fallback = node(
      "far_fb", .fallback, children: [node("far_spin", .box, width: 8, height: 8)])
    let suspense = node("far_sus", .suspense, children: [fallback, lazyView("far_lv")])
    let page = try Page(
      node("far_root", .stack, children: [farSpacer("far_spacer"), suspense]), stateStore: store)
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { store.getState(key: "sys.suspense_pending") == "far_sus" })
    // What the canvas does on the state write: the FALLBACK shows, far below the window.
    _ = page.tracker.invalidate(stateKeys: [aetherSuspensePendingKey])
    page.settle(0.2)
    XCTAssertNotNil(bounds["far_spin"], "the pending SUSPENSE never showed its FALLBACK")
    XCTAssertTrue(requests.all.isEmpty, "a lazy view under a far FALLBACK loaded")
    XCTAssertEqual(store.getState(key: "sys.suspense_pending"), "far_sus")
  }

  /// A spacer `height` tall that its stack does not shrink.
  private func spacer(_ id: String, height: Float) -> Aetherux_Protocol_UINode {
    var n = node(id, .box, height: height)
    n.layoutStyle.flexShrink = 0
    return n
  }

  /// A canvas that does not start at the window's origin measures from its own top-left: a
  /// view 900pt down a 640pt canvas is near, though the canvas sits 1300pt down the window.
  func testACanvasBelowTheWindowOriginMeasuresFromItsOwnTopLeft() throws {
    let requests = stubFetch(status: 404)
    let previous = CanvasViewport.size
    CanvasViewport.size = CGSize(width: 360, height: 640)
    defer { CanvasViewport.size = previous }
    let lazy = lazyView("off_lv", url: "http://127.0.0.1:1/off_lv")
    let page = try Page(
      node("off_root", .stack, children: [spacer("off_spacer", height: 900), lazy]),
      stateStore: StateStore(), canvas: CanvasSize(CGSize(width: 360, height: 640)),
      canvasTop: 1300, windowHeight: 2000)
    defer { page.tearDown() }
    XCTAssertTrue(
      page.wait { requests.all.contains { $0.url?.path == "/off_lv.pb" } },
      "a lazy view within a viewport of its canvas never loaded")
  }

  /// A viewport resize alone re-checks a waiting lazy view: nothing moved but the size.
  func testAViewportResizeAloneBringsAWaitingLazyViewNear() throws {
    let requests = stubFetch(status: 404)
    let canvas = CanvasSize(CGSize(width: 360, height: 300))
    let lazy = lazyView("rs_lv", url: "http://127.0.0.1:1/rs_lv")
    let page = try Page(
      node("rs_root", .stack, children: [spacer("rs_spacer", height: 700), lazy]),
      stateStore: StateStore(), canvas: canvas)
    defer { page.tearDown() }
    // 700pt down: beyond a 300pt-tall viewport's 600pt margin.
    page.settle(0.2)
    XCTAssertFalse(requests.all.contains { $0.url?.path == "/rs_lv.pb" })
    canvas.size = CGSize(width: 360, height: 400)
    XCTAssertTrue(
      page.wait { requests.all.contains { $0.url?.path == "/rs_lv.pb" } },
      "the resize never brought the lazy view near")
  }

  /// The near test itself: one viewport of margin on every side, edges touching included.
  func testNearMeansWithinOneViewportOfTheWindow() {
    let viewport = CGRect(x: 0, y: 0, width: 100, height: 200)
    func near(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat = 5, _ h: CGFloat = 5) -> Bool {
      isNearViewport(frame: CGRect(x: x, y: y, width: w, height: h), viewport: viewport)
    }
    XCTAssertTrue(near(10, 10))
    XCTAssertTrue(near(0, 400))
    XCTAssertFalse(near(0, 401))
    XCTAssertFalse(near(201, 0))
    XCTAssertTrue(near(0, -205))
    XCTAssertFalse(near(0, -206))
    XCTAssertTrue(near(-105, 0))
    XCTAssertTrue(near(0, 400, 0, 0))
  }

  /// The outermost pending SUSPENSE hides the view: its FALLBACK is the one on screen.
  func testTheOutermostPendingSuspenseStandsInForAHiddenLazyView() {
    let nearestFirst = ["inner", "middle", "outer"]
    XCTAssertEqual(hidingSuspenseId("inner middle", candidates: nearestFirst), "middle")
    XCTAssertEqual(hidingSuspenseId("inner", candidates: nearestFirst), "inner")
    XCTAssertEqual(hidingSuspenseId("outer inner", candidates: nearestFirst), "outer")
    XCTAssertNil(hidingSuspenseId("other", candidates: nearestFirst))
    XCTAssertNil(hidingSuspenseId(nil, candidates: nearestFirst))
    XCTAssertTrue(lazyViewWaitsForViewport(.unspecified))
    XCTAssertTrue(lazyViewWaitsForViewport(.lazy))
    XCTAssertFalse(lazyViewWaitsForViewport(.eager))
  }

  // MARK: - Layout

  /// Unloaded, the view keeps Android's 140pt placeholder height.
  func testUnloadedLazyViewPlaceholderHeight() throws {
    let requests = stubFetch(status: nil)
    let page = try Page(
      node("page", .stack, width: 360, children: [lazyView("lv")]), stateStore: StateStore())
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { !requests.all.isEmpty })
    page.settle(0.1)
    XCTAssertEqual(Double(try XCTUnwrap(bounds["lv"]).height), 140, accuracy: 0.5)
  }

  // MARK: - Bound url (a dynamic `src`)

  /// Holds a stubbed response until the test opens it.
  private final class Gate: @unchecked Sendable {
    private let lock = NSLock()
    private var isOpen = false

    func open() {
      lock.lock()
      defer { lock.unlock() }
      isOpen = true
    }

    private var opened: Bool {
      lock.lock()
      defer { lock.unlock() }
      return isOpen
    }

    func wait() async {
      while !opened {
        try? await Task.sleep(nanoseconds: 5_000_000)
      }
    }
  }

  /// A LAZY_VIEW whose `url` is bound to state `key`, as `<LazyView src={expr} />` lowers.
  private func boundLazyView(_ id: String, key: String) -> Aetherux_Protocol_UINode {
    var n = node(id, .lazyView)
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = key
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "url"
    binding.ast = ident
    n.stateBindings = [binding]
    return n
  }

  /// A new value of the bound `url` loads the new layout; the old one stays on screen until the
  /// new one is published, and the subtree is then the new layout's (keyed on its url).
  func testBoundUrlChangeReloadsAndKeepsTheOldLayoutUntilTheNewOneLands() throws {
    let base = "http://127.0.0.1:1/lv_bound_\(UUID().uuidString)"
    let bodyA = try payload(node("lazy_a", .box, width: 100, height: 40))
    let bodyB = try payload(node("lazy_b", .box, width: 100, height: 60))
    let gate = Gate()
    let requests = Requests()
    LazyViewHttp.fetch = { request in
      requests.append(request)
      let isB = request.url?.path.hasSuffix("_b.pb") ?? false
      if isB { await gate.wait() }
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (isB ? bodyB : bodyA, response)
    }
    let store = StateStore()
    store.setState(key: "lv_url", value: base + "_a")
    let page = try Page(
      node("page", .stack, children: [boundLazyView("lv", key: "lv_url")]), stateStore: store)
    defer {
      gate.open()
      page.tearDown()
    }
    XCTAssertTrue(page.wait { self.bounds["lazy_a"] != nil }, "the first target never rendered")
    XCTAssertEqual(requests.all.count, 1)

    // What the canvas does on a state write: the core rewrites the node's `url`, and the
    // changed node re-renders.
    store.setState(key: "lv_url", value: base + "_b")
    let changed = page.viewport.applyChangedKeysFast(["lv_url"])
    XCTAssertFalse(changed.isEmpty, "the core did not rewrite the bound url")
    _ = page.tracker.invalidate(stateKeys: ["lv_url"], nodeIds: ["lv"])

    XCTAssertTrue(page.wait { requests.all.count == 2 }, "the new target was never requested")
    XCTAssertEqual(requests.all.last?.url?.path.hasSuffix("_b.pb"), true)
    page.settle(0.1)
    let shown = try XCTUnwrap(bounds["lv"])
    XCTAssertEqual(Double(shown.height), 40, accuracy: 0.5, "the old layout stays while loading")

    gate.open()
    XCTAssertTrue(
      page.wait {
        self.bounds["lazy_b"] != nil && abs((self.bounds["lv"]?.height ?? 0) - 60) < 0.5
      },
      "the new layout never replaced the old one")
  }

  /// An empty bound `url` unloads the view back to its own children.
  func testBoundUrlClearedUnloadsTheView() throws {
    let body = try payload(node("lazy_root", .box, width: 100, height: 40))
    _ = stubFetch(status: 200, body: body)
    let store = StateStore()
    store.setState(key: "lv_url", value: "http://127.0.0.1:1/lv_clear_\(UUID().uuidString)")
    let page = try Page(
      node("page", .stack, width: 360, children: [boundLazyView("lv", key: "lv_url")]),
      stateStore: store)
    defer { page.tearDown() }
    XCTAssertTrue(page.wait { self.bounds["lazy_root"] != nil })

    store.setState(key: "lv_url", value: "")
    _ = page.viewport.applyChangedKeysFast(["lv_url"])
    _ = page.tracker.invalidate(stateKeys: ["lv_url"], nodeIds: ["lv"])
    XCTAssertTrue(
      page.wait { abs((self.bounds["lv"]?.height ?? 0) - 140) < 0.5 },
      "the unloaded placeholder never came back")
  }
}
