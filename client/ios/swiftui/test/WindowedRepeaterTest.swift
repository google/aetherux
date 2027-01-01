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
import CoreGraphics
import Foundation
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Windowed repeaters (`PerfFlags.repeaterWindow`): a repeater under a vertical scroll view
/// mounts only its first items in the core, the lazy renderings mount the rest as the list
/// scrolls, the eager ones mount it all at once, and `scroll_on_end_reached` waits for the end of
/// the whole list. The iOS counterpart of Android's `aLazyScrollMountsAWindowOfTheFeed…` tests.
@MainActor
final class WindowedRepeaterTests: XCTestCase {

  override func tearDown() {
    PerfFlags.lazyScrollByDefault = true
    PerfFlags.captureLayoutBounds = false
    PerfFlags.repeaterWindow = PerfFlags.defaultRepeaterWindow
    ScrollProxyRegistry.shared.clear()
    super.tearDown()
  }

  // MARK: - Fixtures

  private func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  /// A vertical, growing SCROLL_VIEW.
  private func scroll(_ children: [Aetherux_Protocol_UINode], horizontal: Bool = false)
    -> Aetherux_Protocol_UINode
  {
    var n = Aetherux_Protocol_UINode()
    n.id = "page"
    n.type = .scrollView
    n.children = children
    n.layoutStyle.direction = horizontal ? .horizontal : .vertical
    n.layoutStyle.flexGrow = 1
    return n
  }

  /// A plain vertical wrapper STACK, which `planLazyScroll` unwraps.
  private func wrapper(_ children: [Aetherux_Protocol_UINode], argb: UInt32? = nil)
    -> Aetherux_Protocol_UINode
  {
    var n = Aetherux_Protocol_UINode()
    n.id = "wrapper"
    n.type = .stack
    n.children = children
    n.layoutStyle.direction = .vertical
    if let argb {
      var color = Aetherux_Protocol_ColorValue()
      color.argb = argb
      n.layoutStyle.backgroundColor = color
    }
    return n
  }

  /// An EACH over `items` whose template is a 60pt BOX holding a TEXT bound to `item.title`.
  private func repeater() -> Aetherux_Protocol_UINode {
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = "item"
    var select = Google_Api_Expr_V1alpha1_Expr()
    select.selectExpr.operand = ident
    select.selectExpr.field = "title"
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = select
    var text = Aetherux_Protocol_UINode()
    text.id = "row"
    text.type = .text
    text.stateBindings = [binding]
    var cell = Aetherux_Protocol_UINode()
    cell.id = "cell"
    cell.type = .box
    cell.layoutStyle.height = dp(60)
    cell.children = [text]

    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = "items"
    info.itemVariableName = "item"
    info.indexVariableName = "i"
    var each = Aetherux_Protocol_UINode()
    each.id = "list"
    each.type = .each
    each.repeater = info
    each.children = [cell]
    return each
  }

  private func itemsJSON(_ count: Int) -> String {
    let rows = (0..<count).map { "{\"title\":\"Item \($0)\"}" }.joined(separator: ",")
    return "[\(rows)]"
  }

  /// Applies `root` the way the canvas does: the window first, then the layout.
  private func apply(_ root: Aetherux_Protocol_UINode, stateStore: StateStore) throws
    -> AetherHostState
  {
    let viewport = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    viewport.syncRepeaterWindow()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    return viewport
  }

  private func seeded(_ count: Int) -> StateStore {
    let stateStore = StateStore()
    stateStore.setState(key: "items", value: itemsJSON(count))
    return stateStore
  }

  /// The instance handles of `list`, in order.
  private func instanceHandles(_ viewport: AetherHostState) throws -> [Int64] {
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    return list.children(vp: viewport.getRawPointerOrZero()).map(\.handle)
  }

  // MARK: - Core window through the C ABI

  func testWindowMountsAPrefixOfAFeedUnderAVerticalScroll() throws {
    let viewport = try apply(scroll([repeater()]), stateStore: seeded(200))
    defer { withExtendedLifetime(viewport) {} }
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    XCTAssertEqual(try instanceHandles(viewport).count, 48)
    XCTAssertEqual(viewport.repeaterPending(list.handle), 200 - 48)
    // Not a repeater: nothing pending.
    let page = try XCTUnwrap(viewport.findNodeById("page"))
    XCTAssertEqual(viewport.repeaterPending(page.handle), 0)
  }

  func testWideningAppendsInstancesAndKeepsMountedHandles() throws {
    let viewport = try apply(scroll([wrapper([repeater()])]), stateStore: seeded(200))
    defer { withExtendedLifetime(viewport) {} }
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    let first = try instanceHandles(viewport)
    XCTAssertEqual(first.count, 48)

    let changed = viewport.materializeRepeater(list.handle, more: 48)
    XCTAssertTrue(changed.contains(list.handle), "the repeater itself changed")
    let second = try instanceHandles(viewport)
    XCTAssertEqual(second.count, 96)
    XCTAssertEqual(Array(second.prefix(48)), first, "mounted instances keep their handles")
    XCTAssertEqual(viewport.repeaterPending(list.handle), 104)

    let all = viewport.materializeRepeater(list.handle, more: -1)
    XCTAssertTrue(all.contains(list.handle))
    let third = try instanceHandles(viewport)
    XCTAssertEqual(third.count, 200)
    XCTAssertEqual(Array(third.prefix(96)), second)
    XCTAssertEqual(viewport.repeaterPending(list.handle), 0)
    XCTAssertTrue(viewport.materializeRepeater(list.handle, more: -1).isEmpty, "idempotent")
  }

  func testOffSwitchesMountTheWholeFeed() throws {
    func pending(_ root: Aetherux_Protocol_UINode) throws -> Int {
      let viewport = try apply(root, stateStore: seeded(200))
      defer { withExtendedLifetime(viewport) {} }
      return viewport.repeaterPending(try XCTUnwrap(viewport.findNodeById("list")).handle)
    }
    XCTAssertEqual(try pending(scroll([repeater()])), 152)

    PerfFlags.repeaterWindow = 0
    XCTAssertEqual(try pending(scroll([repeater()])), 0, "window 0")
    PerfFlags.repeaterWindow = PerfFlags.defaultRepeaterWindow

    PerfFlags.lazyScrollByDefault = false
    XCTAssertEqual(try pending(scroll([repeater()])), 0, "lazyScrollByDefault off")
    PerfFlags.lazyScrollByDefault = true

    PerfFlags.captureLayoutBounds = true
    XCTAssertEqual(try pending(scroll([repeater()])), 0, "captureLayoutBounds on")
    PerfFlags.captureLayoutBounds = false

    XCTAssertEqual(try pending(scroll([repeater()], horizontal: true)), 0, "horizontal scroll")
  }

  func testPaginationKeepsMountedHandlesAndLeavesNewItemsPending() throws {
    let stateStore = seeded(100)
    let viewport = try apply(scroll([repeater()]), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    // Scrolled to the end of page 1: the window is 100 items. (Mounting everything, `more: -1`,
    // lifts the window altogether, so later pages would mount at once, as an eager path wants.)
    viewport.materializeRepeater(list.handle, more: 52)
    let before = try instanceHandles(viewport)
    XCTAssertEqual(before.count, 100)
    XCTAssertEqual(viewport.repeaterPending(list.handle), 0)

    stateStore.setState(key: "items", value: itemsJSON(160))
    viewport.applyChangedKeysFast(["items"])
    XCTAssertEqual(try instanceHandles(viewport), before, "page 2 stays pending")
    XCTAssertEqual(viewport.repeaterPending(list.handle), 60)
    viewport.materializeRepeater(list.handle, more: 48)
    let after = try instanceHandles(viewport)
    XCTAssertEqual(after.count, 148)
    XCTAssertEqual(Array(after.prefix(100)), before)
  }

  /// A 1,000-row feed mounts 48 instances natively, and the native mount (layout parse plus
  /// repeater inflate) gets cheaper for it; the timings are printed, as the render benchmark's
  /// golden routes have no feed this long.
  func testThousandRowFeedMountsOnlyTheWindowNatively() throws {
    func medianApplyUs(window: Int) throws -> (us: Int64, instances: Int) {
      PerfFlags.repeaterWindow = window
      var samples: [Int64] = []
      var instances = 0
      for _ in 0..<7 {
        let stateStore = seeded(1_000)
        let start = DispatchTime.now().uptimeNanoseconds
        let viewport = try apply(scroll([repeater()]), stateStore: stateStore)
        samples.append(Int64(DispatchTime.now().uptimeNanoseconds - start) / 1_000)
        instances = try instanceHandles(viewport).count
        withExtendedLifetime(viewport) {}
      }
      return (samples.sorted()[samples.count / 2], instances)
    }
    let windowed = try medianApplyUs(window: PerfFlags.defaultRepeaterWindow)
    let unbounded = try medianApplyUs(window: 0)
    print(
      "1000-row feed native mount p50: window=48 \(windowed.us)us (\(windowed.instances) "
        + "instances), window=0 \(unbounded.us)us (\(unbounded.instances) instances)")
    XCTAssertEqual(windowed.instances, 48)
    XCTAssertEqual(unbounded.instances, 1_000)
  }

  func testRevealIdMountsUpToTheNamedRowOnly() throws {
    let viewport = try apply(scroll([repeater()]), stateStore: seeded(200))
    defer { withExtendedLifetime(viewport) {} }
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    let first = try instanceHandles(viewport)
    XCTAssertNil(viewport.findNodeById("list:150:row"))

    let changed = viewport.revealId("list:150:row", lookahead: 16)
    XCTAssertTrue(changed.contains(list.handle))
    let handles = try instanceHandles(viewport)
    XCTAssertEqual(handles.count, 167, "up to the row plus the lookahead, not the whole feed")
    XCTAssertEqual(Array(handles.prefix(48)), first, "mounted instances keep their handles")
    XCTAssertNotNil(viewport.findNodeById("list:150:row"))
    XCTAssertEqual(viewport.repeaterPending(list.handle), 200 - 167)

    XCTAssertTrue(viewport.revealId("list:150:row", lookahead: 16).isEmpty, "already mounted")
    XCTAssertTrue(viewport.revealId("list:150:cell", lookahead: 16).isEmpty, "the row's root")
    XCTAssertTrue(viewport.revealId("list:999:row", lookahead: 16).isEmpty, "past the feed")
    XCTAssertTrue(viewport.revealId("nope", lookahead: 16).isEmpty, "no repeater row")
    XCTAssertTrue(viewport.revealId("", lookahead: 16).isEmpty)
    XCTAssertEqual(try instanceHandles(viewport).count, 167)

    // The row's root (the template root, `cell`): mounts up to it.
    XCTAssertFalse(viewport.revealId("list:190:cell", lookahead: 0).isEmpty)
    XCTAssertEqual(try instanceHandles(viewport).count, 191)
  }

  // MARK: - Rendered

  /// Hosts the scroll view in a 360x640 key window.
  @MainActor
  private final class Page {
    #if canImport(UIKit)
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 360, height: 640))
      let controller: UIHostingController<AnyView>
    #elseif canImport(AppKit)
      let window: NSWindow
      let hostingView: NSHostingView<AnyView>
    #endif
    let viewport: AetherHostState
    let stateStore: StateStore
    let tracker = NodeInvalidationTracker()

    init(viewport: AetherHostState, stateStore: StateStore) throws {
      self.viewport = viewport
      self.stateStore = stateStore
      let root = try XCTUnwrap(viewport.findNodeById("page"))
      let rootView = AnyView(
        RenderSwiftUINode(node: root, viewportState: viewport, stateStore: stateStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: 360, height: 640))
      #if canImport(UIKit)
        controller = UIHostingController(rootView: rootView)
        controller.view.frame = window.bounds
        window.rootViewController = controller
        window.makeKeyAndVisible()
      #elseif canImport(AppKit)
        let rect = NSRect(x: 0, y: 0, width: 360, height: 640)
        window = NSWindow(
          contentRect: rect,
          styleMask: [.borderless],
          backing: .buffered,
          defer: false
        )
        hostingView = NSHostingView(rootView: rootView)
        hostingView.frame = rect
        window.contentView = hostingView
        window.makeKeyAndOrderFront(nil)
      #endif
      settle()
    }

    func settle(_ seconds: TimeInterval = 0.2) {
      #if canImport(UIKit)
        controller.view.setNeedsLayout()
        controller.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
        controller.view.layoutIfNeeded()
      #elseif canImport(AppKit)
        hostingView.needsLayout = true
        hostingView.layoutSubtreeIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
        hostingView.layoutSubtreeIfNeeded()
      #endif
    }

    #if canImport(UIKit)
      private func first<T: UIView>(_ type: T.Type, in view: UIView) -> T? {
        if let match = view as? T { return match }
        for sub in view.subviews {
          if let found = first(type, in: sub) { return found }
        }
        return nil
      }
    #elseif canImport(AppKit)
      private func first<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
        if let match = view as? T { return match }
        for sub in view.subviews {
          if let found = first(type, in: sub) { return found }
        }
        return nil
      }
    #endif

    /// Scrolls to the bottom of the current content.
    func scrollToBottom() {
      #if canImport(UIKit)
        guard let scrollView = first(UIScrollView.self, in: controller.view) else { return }
        let maxY =
          scrollView.contentSize.height - scrollView.bounds.height
          + scrollView.adjustedContentInset.bottom
        scrollView.setContentOffset(CGPoint(x: 0, y: max(maxY, 0)), animated: false)
        settle(0.15)
      #elseif canImport(AppKit)
        guard let scrollView = first(NSScrollView.self, in: hostingView) else { return }
        let docHeight = scrollView.documentView?.frame.height ?? 0
        let maxY = max(docHeight - scrollView.contentView.bounds.height, 0)
        scrollView.contentView.scroll(to: CGPoint(x: 0, y: maxY))
        scrollView.reflectScrolledClipView(scrollView.contentView)
        settle(0.15)
      #endif
    }

    /// The vertical offset of the scroll view.
    var scrollOffset: CGFloat {
      #if canImport(UIKit)
        first(UIScrollView.self, in: controller.view)?.contentOffset.y ?? -1
      #elseif canImport(AppKit)
        first(NSScrollView.self, in: hostingView)?.contentView.bounds.origin.y ?? -1
      #endif
    }

    var pending: Int {
      guard let list = viewport.findNodeById("list") else { return -1 }
      return viewport.repeaterPending(list.handle)
    }

    var mounted: Set<String> { tracker.mountedNodeIds }

    /// Polls `condition` while the run loop turns, for up to `seconds`.
    func wait(seconds: TimeInterval, until condition: () -> Bool) -> Bool {
      let deadline = Date().addingTimeInterval(seconds)
      while Date() < deadline {
        if condition() { return true }
        settle(0.05)
      }
      return condition()
    }

    func tearDown() {
      #if canImport(UIKit)
        window.isHidden = true
        window.rootViewController = nil
      #elseif canImport(AppKit)
        window.orderOut(nil)
        window.contentView = nil
      #endif
      withExtendedLifetime(viewport) {}
    }
  }

  private func mount(_ root: Aetherux_Protocol_UINode, items: Int) throws -> Page {
    let stateStore = seeded(items)
    return try Page(viewport: try apply(root, stateStore: stateStore), stateStore: stateStore)
  }

  /// Scrolls to the bottom until every item is mounted, and returns how many scrolls it took.
  private func scrollUntilFullyMounted(_ page: Page, maxScrolls: Int = 80) -> Int? {
    for attempt in 0..<maxScrolls {
      if page.pending == 0 { return attempt }
      page.scrollToBottom()
    }
    return page.pending == 0 ? maxScrolls : nil
  }

  /// Scrolls to the bottom until the node `id` is mounted. One scroll is not enough: the content
  /// keeps growing as the rows mounted by the last chunk are laid out, so the bottom one scroll
  /// lands on can be above the real end, and on a loaded runner that layout can take longer than
  /// any fixed wait after it. The question is whether the row can be reached by scrolling, so keep
  /// scrolling to the current bottom.
  private func scrollUntilMounted(_ page: Page, _ id: String, maxScrolls: Int = 40) -> Bool {
    for _ in 0..<maxScrolls {
      if page.mounted.contains(id) { return true }
      page.scrollToBottom()
    }
    return page.mounted.contains(id)
  }

  func testLazyRepeaterUnderAScrollMountsMoreAsItScrolls() throws {
    let page = try mount(scroll([repeater()]), items: 200)
    defer { page.tearDown() }
    XCTAssertEqual(page.pending, 152, "nothing is mounted past the window before scrolling")
    let firstHandles = try instanceHandles(page.viewport)
    XCTAssertNotNil(scrollUntilFullyMounted(page), "the feed never mounted fully")
    let handles = try instanceHandles(page.viewport)
    XCTAssertEqual(handles.count, 200)
    XCTAssertEqual(Array(handles.prefix(48)), firstHandles)
    XCTAssertTrue(scrollUntilMounted(page, "list:199:row"), "the last row is reachable")
  }

  func testUnwrappedRepeaterMountsMoreAsItScrolls() throws {
    let page = try mount(scroll([wrapper([repeater()])]), items: 200)
    defer { page.tearDown() }
    XCTAssertEqual(page.pending, 152)
    XCTAssertTrue(page.mounted.contains("list"), "the lazy scroll watches the spliced repeater")
    XCTAssertNotNil(scrollUntilFullyMounted(page), "the feed never mounted fully")
    XCTAssertTrue(scrollUntilMounted(page, "list:199:row"), "the last row is reachable")
  }

  func testEagerRenderingsMountTheWholeFeedWithoutScrolling() throws {
    // A decorated wrapper is kept, so its repeater renders eagerly inside one lazy item.
    let kept = try mount(scroll([wrapper([repeater()], argb: 0xFFEE_EEEE)]), items: 200)
    XCTAssertTrue(kept.wait(seconds: 3) { kept.pending == 0 }, "kept wrapper: \(kept.pending)")
    kept.tearDown()

    // Mounted with a window, then rendered with layout bounds captured (eager VStacks).
    let stateStore = seeded(200)
    let viewport = try apply(scroll([repeater()]), stateStore: stateStore)
    XCTAssertEqual(
      viewport.repeaterPending(try XCTUnwrap(viewport.findNodeById("list")).handle), 152)
    PerfFlags.captureLayoutBounds = true
    let captured = try Page(viewport: viewport, stateStore: stateStore)
    defer { captured.tearDown() }
    XCTAssertTrue(captured.wait(seconds: 3) { captured.pending == 0 }, "captureLayoutBounds")
  }

  func testEndReachedWaitsForTheWholeFeed() throws {
    for (name, content) in [
      ("direct", [repeater()]), ("unwrapped", [wrapper([repeater()])]),
    ] {
      var root = scroll(content)
      root.scrollOnEndReached = "Aether.write('ended', 'yes');"
      let page = try mount(root, items: 200)
      let ended = { page.stateStore.getState(key: "ended") == "yes" }
      XCTAssertFalse(page.wait(seconds: 0.5, until: ended), "\(name): fired at mount")
      var firedWhilePending = false
      for _ in 0..<80 where !ended() {
        page.scrollToBottom()
        if ended() && page.pending > 0 { firedWhilePending = true }
      }
      XCTAssertFalse(firedWhilePending, "\(name): fired before the feed was mounted")
      XCTAssertTrue(page.wait(seconds: 3, until: ended), "\(name): never fired at the end")
      XCTAssertEqual(page.pending, 0, name)
      page.tearDown()
    }
  }

  func testFlagOffEndReachedIsUnchanged() throws {
    PerfFlags.repeaterWindow = 0
    var root = scroll([repeater()])
    root.scrollOnEndReached = "Aether.write('ended', 'yes');"
    let page = try mount(root, items: 200)
    defer { page.tearDown() }
    XCTAssertEqual(page.pending, 0)
    // The repeater is the scroll view's only, and so last, item: it fires when it appears.
    XCTAssertTrue(page.wait(seconds: 3) { page.stateStore.getState(key: "ended") == "yes" })
  }

  /// Nodes of row 150 `scrollTo` should land on, past the 48-row window so not mounted when the
  /// scroll starts: the row's root (the template's `cell`, the lazy item) and a node inside it.
  private let farRows = ["list:150:row", "list:150:cell"]

  func testScrollToARowPastTheWindowMountsItAndLandsOnIt() throws {
    for (name, content) in [("direct", [repeater()]), ("unwrapped", [wrapper([repeater()])])] {
      for target in farRows {
        let page = try mount(scroll(content), items: 200)
        let first = try instanceHandles(page.viewport)
        XCTAssertEqual(page.pending, 152)

        XCTAssertNotNil(ScrollProxyRegistry.shared.proxy(for: "page"), "\(name): no proxy")
        ScrollProxyRegistry.shared.scrollTo(targetNodeID: target, animated: false)
        XCTAssertLessThan(page.pending, 152, "\(name) \(target): nothing was mounted")
        XCTAssertTrue(
          page.wait(seconds: 3) { page.mounted.contains("list:150:row") },
          "\(name) \(target): the row never rendered")
        // Row 150 at the top of the scroll view: 150 rows of 60pt above it.
        XCTAssertGreaterThan(page.scrollOffset, 140 * 60, "\(name) \(target): did not scroll")
        let handles = try instanceHandles(page.viewport)
        XCTAssertLessThan(handles.count, 200, "\(name) \(target): mounted the whole feed")
        XCTAssertEqual(Array(handles.prefix(48)), first, "\(name) \(target)")
        page.tearDown()
        ScrollProxyRegistry.shared.clear()
      }
    }
  }

  func testAnchorNavigationToARowPastTheWindowLandsOnIt() throws {
    let page = try mount(scroll([repeater()]), items: 200)
    defer { page.tearDown() }
    let viewportId = String(describing: ObjectIdentifier(page.stateStore))
    ScrollRegistry.shared.scrollToAnchor(viewportId: viewportId, anchorId: "list:150:row")
    XCTAssertTrue(page.wait(seconds: 3) { page.mounted.contains("list:150:row") })
    XCTAssertGreaterThan(page.scrollOffset, 140 * 60)
    ScrollRegistry.shared.clear(viewportId: viewportId)
  }

  func testScrollToAnUnknownIdMountsNothing() throws {
    let page = try mount(scroll([repeater()]), items: 200)
    defer { page.tearDown() }
    let offset = page.scrollOffset
    ScrollProxyRegistry.shared.scrollTo(targetNodeID: "list:999:row", animated: false)
    ScrollProxyRegistry.shared.scrollTo(targetNodeID: "nope", animated: false)
    page.settle(0.2)
    XCTAssertEqual(page.pending, 152)
    XCTAssertEqual(page.scrollOffset, offset, accuracy: 1)
  }

  /// An EACH inside a horizontal STACK participates directly in the parent flex layout
  /// (`display: contents`, matching Web and Android `LayoutComponents.kt`): its rows lay out
  /// horizontally alongside static siblings instead of stacking in a vertical column that
  /// stretches cross-axis siblings, and dynamic list updates (`[] -> [items] -> []`) re-render
  /// the flattened stack.
  func testHorizontalStackFlattensRepeaterWithStaticSiblingAndUpdatesDynamically() throws {
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
    defer {
      PerfFlags.captureLayoutBounds = false
      LayoutBoundsRegistry.clear()
    }

    var createTile = Aetherux_Protocol_UINode()
    createTile.id = "create_tile"
    createTile.type = .box
    createTile.layoutStyle.width = dp(80)
    createTile.layoutStyle.height = dp(60)
    createTile.layoutStyle.flexShrink = 0

    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = "item"
    var select = Google_Api_Expr_V1alpha1_Expr()
    select.selectExpr.operand = ident
    select.selectExpr.field = "title"
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = select
    var rowText = Aetherux_Protocol_UINode()
    rowText.id = "row"
    rowText.type = .text
    rowText.stateBindings = [binding]

    var cell = Aetherux_Protocol_UINode()
    cell.id = "cell"
    cell.type = .box
    cell.layoutStyle.width = dp(80)
    cell.layoutStyle.height = dp(60)
    cell.layoutStyle.flexShrink = 0
    cell.children = [rowText]

    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = "items"
    info.itemVariableName = "item"
    info.indexVariableName = "i"
    var each = Aetherux_Protocol_UINode()
    each.id = "list"
    each.type = .each
    each.repeater = info
    each.children = [cell]

    var strip = Aetherux_Protocol_UINode()
    strip.id = "strip"
    strip.type = .stack
    strip.layoutStyle.direction = .horizontal
    strip.layoutStyle.gap = dp(10)
    strip.layoutStyle.alignItems = .stretch
    strip.layoutStyle.width = dp(360)
    strip.children = [createTile, each]

    var root = Aetherux_Protocol_UINode()
    root.id = "page"
    root.type = .stack
    root.layoutStyle.direction = .vertical
    root.layoutStyle.width = dp(360)
    root.layoutStyle.height = dp(640)
    root.children = [strip]

    let stateStore = seeded(0)
    let viewport = try apply(root, stateStore: stateStore)
    let hostView = AnyView(
      AetherHost(
        viewportState: viewport,
        stateStore: stateStore,
        trust: .hostOwned
      )
      .frame(width: 360, height: 640)
      .coordinateSpace(name: "aether_viewport_root")
    )

    #if canImport(UIKit)
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 360, height: 640))
      let controller = UIHostingController(rootView: hostView)
      controller.view.frame = window.bounds
      window.rootViewController = controller
      window.makeKeyAndVisible()
      defer {
        window.isHidden = true
        window.rootViewController = nil
        withExtendedLifetime(viewport) {}
      }
      func settle(_ seconds: TimeInterval = 0.2) {
        controller.view.setNeedsLayout()
        controller.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
        controller.view.layoutIfNeeded()
      }
    #elseif canImport(AppKit)
      let rect = NSRect(x: 0, y: 0, width: 360, height: 640)
      let window = NSWindow(
        contentRect: rect,
        styleMask: [.borderless],
        backing: .buffered,
        defer: false
      )
      let hostingView = NSHostingView(rootView: hostView)
      hostingView.frame = rect
      window.contentView = hostingView
      window.makeKeyAndOrderFront(nil)
      defer {
        window.orderOut(nil)
        window.contentView = nil
        withExtendedLifetime(viewport) {}
      }
      func settle(_ seconds: TimeInterval = 0.2) {
        hostingView.needsLayout = true
        hostingView.layoutSubtreeIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
        hostingView.layoutSubtreeIfNeeded()
      }
    #endif

    settle(0.25)
    let initialBounds = LayoutBoundsRegistry.snapshot()
    let initialCreate = try XCTUnwrap(initialBounds["create_tile"], "missing initial create_tile")
    XCTAssertEqual(initialCreate.width, 80, accuracy: 2)
    XCTAssertEqual(initialCreate.height, 60, accuracy: 2)
    XCTAssertNil(initialBounds["list:0:cell"])

    // Populate `items` dynamically (as Studio's `demoScenes` does after boot). Do not clear
    // `LayoutBoundsRegistry` here: `create_tile` keeps its SwiftUI identity and only re-records
    // its bounds if its geometry actually changes (for example, if a regression stretches it).
    stateStore.setState(key: "items", value: itemsJSON(3))
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    let deadline = Date().addingTimeInterval(3.0)
    while Date() < deadline {
      settle(0.05)
      let snap = LayoutBoundsRegistry.snapshot()
      if snap["list:2:cell"] != nil { break }
    }
    settle(0.05)

    let bounds = LayoutBoundsRegistry.snapshot()
    let createRect = try XCTUnwrap(bounds["create_tile"], "missing create_tile after update")
    let c0 = try XCTUnwrap(bounds["list:0:cell"], "missing list:0:cell")
    let c1 = try XCTUnwrap(bounds["list:1:cell"], "missing list:1:cell")
    let c2 = try XCTUnwrap(bounds["list:2:cell"], "missing list:2:cell")

    // Static sibling stays 60pt tall (not stretched to a 3-row vertical column).
    XCTAssertEqual(createRect.height, 60, accuracy: 2)
    XCTAssertEqual(c0.height, 60, accuracy: 2)
    XCTAssertEqual(c1.height, 60, accuracy: 2)
    XCTAssertEqual(c2.height, 60, accuracy: 2)

    // All four items lie on the same horizontal row, spaced by width (80) + gap (10) = 90pt.
    XCTAssertEqual(c0.y, createRect.y, accuracy: 1.5)
    XCTAssertEqual(c1.y, createRect.y, accuracy: 1.5)
    XCTAssertEqual(c2.y, createRect.y, accuracy: 1.5)
    XCTAssertEqual(c0.x - createRect.x, 90, accuracy: 2)
    XCTAssertEqual(c1.x - c0.x, 90, accuracy: 2)
    XCTAssertEqual(c2.x - c1.x, 90, accuracy: 2)
  }
}
