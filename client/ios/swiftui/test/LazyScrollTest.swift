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

/// Lazy-by-default scroll views (`PerfFlags.lazyScrollByDefault`): which wrapper STACKs
/// `planLazyScroll` unwraps, how `EACH` instances are spliced in, and -- rendered -- that the
/// unwrapped content realises lazily, stays reachable by `ScrollViewProxy.scrollTo`, follows
/// engine patches, keeps its identity across the threshold, and where it differs from the
/// wrapped rendering (column position, end reached).
@MainActor
final class LazyScrollTests: XCTestCase {

  override func tearDown() {
    PerfFlags.lazyScrollByDefault = true
    PerfFlags.lazyScrollMinItems = PerfFlags.defaultLazyScrollMinItems
    super.tearDown()
  }

  // MARK: - Fixtures

  private func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  private func pct(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.percentage = value
    return d
  }

  private func box(_ id: String, height: Float = 40, width: Float? = nil, argb: UInt32? = nil)
    -> Aetherux_Protocol_UINode
  {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .box
    n.layoutStyle.height = dp(height)
    if let width { n.layoutStyle.width = dp(width) }
    if let argb {
      var color = Aetherux_Protocol_ColorValue()
      color.argb = argb
      n.layoutStyle.backgroundColor = color
    }
    return n
  }

  private func boxes(_ count: Int, height: Float = 40) -> [Aetherux_Protocol_UINode] {
    return (0..<count).map { box("item_\($0)", height: height) }
  }

  /// The authored wrapper: a vertical STACK with a gap and uniform padding.
  private func wrapper(
    _ children: [Aetherux_Protocol_UINode], id: String = "wrapper", gap: Float = 16,
    padding: Float = 16
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .stack
    n.children = children
    n.layoutStyle.direction = .vertical
    n.layoutStyle.gap = dp(gap)
    var insets = Aetherux_Protocol_EdgeInsets()
    insets.top = dp(padding)
    insets.bottom = dp(padding)
    insets.left = dp(padding)
    insets.right = dp(padding)
    n.layoutStyle.padding = insets
    return n
  }

  /// A vertical, growing SCROLL_VIEW, as the JSX compiler emits for a page.
  private func scroll(
    _ children: [Aetherux_Protocol_UINode], id: String = "page", grows: Bool = true
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .scrollView
    n.children = children
    n.layoutStyle.direction = .vertical
    if grows { n.layoutStyle.flexGrow = 1 }
    return n
  }

  /// An EACH over `items` whose template is one TEXT bound to `item.title`.
  private func repeater(_ id: String = "list", gap: Float? = nil, itemsKey: String = "items")
    -> Aetherux_Protocol_UINode
  {
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = "item"
    var select = Google_Api_Expr_V1alpha1_Expr()
    select.selectExpr.operand = ident
    select.selectExpr.field = "title"
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = select
    var row = Aetherux_Protocol_UINode()
    row.id = "row"
    row.type = .text
    row.stateBindings = [binding]

    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = itemsKey
    info.itemVariableName = "item"
    info.indexVariableName = "i"
    var each = Aetherux_Protocol_UINode()
    each.id = id
    each.type = .each
    each.repeater = info
    each.children = [row]
    if let gap { each.layoutStyle.gap = dp(gap) }
    return each
  }

  private func itemsJSON(_ count: Int) -> String {
    let rows = (0..<count).map { "{\"title\":\"Item \($0)\"}" }.joined(separator: ",")
    return "[\(rows)]"
  }

  private func seedItems(_ count: Int, in stateStore: StateStore, key: String = "items") {
    stateStore.setState(key: key, value: itemsJSON(count))
  }

  private func apply(_ root: Aetherux_Protocol_UINode, stateStore: StateStore) throws
    -> AetherHostState
  {
    let viewport = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    return viewport
  }

  /// Applies `root` and plans the scroll view `scrollId` in it.
  private func plan(
    _ root: Aetherux_Protocol_UINode, scrollId: String = "page",
    stateStore: StateStore = StateStore(), isVirtualized: Bool = false, isNested: Bool = false,
    wasUnwrapped: Bool = false
  ) throws -> (outcome: LazyScrollOutcome, viewport: AetherHostState) {
    let viewport = try apply(root, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    let scrollNode = try XCTUnwrap(viewport.findNodeById(scrollId))
    let outcome = planLazyScroll(
      scroll: scrollNode, vp: vp, viewportState: viewport, stateStore: stateStore,
      isVirtualized: isVirtualized, isNested: isNested, wasUnwrapped: wasUnwrapped)
    return (outcome, viewport)
  }

  // MARK: - Unwrap predicate

  func testUnwrapsAPlainWrapperIntoItsChildren() throws {
    let (outcome, viewport) = try plan(scroll([wrapper(boxes(10))]))
    defer { withExtendedLifetime(viewport) {} }
    let vp = viewport.getRawPointerOrZero()
    let plan = try XCTUnwrap(outcome.plan, "kept: \(String(describing: outcome.keepReason))")

    XCTAssertEqual(plan.items.map(\.id), (0..<10).map { "item_\($0)" })
    XCTAssertEqual(plan.items.map(\.index), Array(0..<10))
    XCTAssertEqual(plan.items.map(\.siblingIndex), Array(0..<10))
    XCTAssertEqual(plan.stack.id(vp: vp), "wrapper")
    for item in plan.items {
      // Exactly the inputs the wrapper's own child loop gave each child.
      XCTAssertEqual(item.parentType, .stack)
      XCTAssertEqual(item.parentDirection, STACK_DIRECTION_VERTICAL)
      XCTAssertEqual(item.parent.handle, plan.stack.handle)
      XCTAssertEqual(item.topAdjustment, 0)
    }
    XCTAssertEqual(plan.spacing, 16)
    XCTAssertEqual(plan.padding, EdgeInsets(top: 16, leading: 16, bottom: 16, trailing: 16))
    // The scroll view grows, so its wrapper filled the width.
    XCTAssertTrue(plan.fillsWidth)
    XCTAssertTrue(plan.splicedRepeaterIds.isEmpty)
  }

  func testKeepsAWrapperThatDecoratesOrReacts() throws {
    var background = wrapper(boxes(10))
    var color = Aetherux_Protocol_ColorValue()
    color.argb = 0xFFFF_0000
    background.layoutStyle.backgroundColor = color

    var margin = wrapper(boxes(10))
    var insets = Aetherux_Protocol_EdgeInsets()
    insets.top = dp(8)
    margin.layoutStyle.margin = insets

    var labelled = wrapper(boxes(10))
    labelled.a11YLabel = "Page"

    // No class case: screens arrive linked, so a class reaches the client only as the style set
    // it resolves to (the background and margin cases).
    for (name, stack) in [("background", background), ("margin", margin), ("a11y", labelled)] {
      let (outcome, viewport) = try plan(scroll([stack]))
      XCTAssertEqual(outcome.keepReason, .notHoistableWrapper, name)
      withExtendedLifetime(viewport) {}
    }

    // Width 100% on the wrapper is allowed; fixed width/height or <100% width is
    // `.notHoistableWrapper`.
    var fullWidth = wrapper(boxes(10))
    fullWidth.layoutStyle.width = pct(1.0)
    let (fullWidthOutcome, fullWidthViewport) = try plan(scroll([fullWidth]))
    XCTAssertNotNil(fullWidthOutcome.plan)

    var fixedWidth = wrapper(boxes(10))
    fixedWidth.layoutStyle.width = dp(300)
    var fixedHeight = wrapper(boxes(10))
    fixedHeight.layoutStyle.height = dp(300)
    var halfWidth = wrapper(boxes(10))
    halfWidth.layoutStyle.width = pct(0.5)
    for (name, stack) in [
      ("fixedWidth", fixedWidth), ("fixedHeight", fixedHeight), ("halfWidth", halfWidth),
    ] {
      let (outcome, viewport) = try plan(scroll([stack]))
      XCTAssertEqual(outcome.keepReason, .notHoistableWrapper, name)
      withExtendedLifetime(viewport) {}
    }

    // Percentage padding on the wrapper is `.percentagePadding`; percentage gap is
    // `.notHoistableWrapper`.
    var pctPadding = wrapper(boxes(10))
    pctPadding.layoutStyle.padding.left = pct(0.1)
    let (pctPaddingOutcome, pctPaddingViewport) = try plan(scroll([pctPadding]))
    XCTAssertEqual(pctPaddingOutcome.keepReason, .percentagePadding, "pctPadding")

    var pctGap = wrapper(boxes(10))
    pctGap.layoutStyle.gap = pct(0.05)
    let (pctGapOutcome, pctGapViewport) = try plan(scroll([pctGap]))
    XCTAssertEqual(pctGapOutcome.keepReason, .notHoistableWrapper, "pctGap")
    withExtendedLifetime([fullWidthViewport, pctPaddingViewport, pctGapViewport]) {}
  }

  func testKeepsShortPagesUnlessVirtualized() throws {
    let minItems = PerfFlags.lazyScrollMinItems
    XCTAssertEqual(minItems, 8)
    let short = scroll([wrapper(boxes(minItems - 1))])
    let (kept, keptViewport) = try plan(short)
    XCTAssertEqual(kept.keepReason, .belowThreshold)
    let (forced, forcedViewport) = try plan(short, isVirtualized: true)
    XCTAssertEqual(forced.plan?.items.count, minItems - 1)
    let (atThreshold, thresholdViewport) = try plan(scroll([wrapper(boxes(minItems))]))
    XCTAssertEqual(atThreshold.plan?.items.count, minItems)
    let (empty, emptyViewport) = try plan(scroll([wrapper([])]), isVirtualized: true)
    XCTAssertEqual(empty.keepReason, .empty)
    // Once unwrapped, the threshold no longer applies (a shrinking filter must not swap the
    // content); every other reason still does.
    let (sticky, stickyViewport) = try plan(short, wasUnwrapped: true)
    XCTAssertEqual(sticky.plan?.items.count, minItems - 1)
    let (stickyEmpty, stickyEmptyViewport) = try plan(scroll([wrapper([])]), wasUnwrapped: true)
    XCTAssertEqual(stickyEmpty.keepReason, .empty)
    // The threshold is tunable (the benchmark's AETHER_BENCH_LAZY_MIN_ITEMS).
    PerfFlags.lazyScrollMinItems = 3
    let (tuned, tunedViewport) = try plan(scroll([wrapper(boxes(3))]))
    XCTAssertEqual(tuned.plan?.items.count, 3)
    withExtendedLifetime([
      keptViewport, forcedViewport, thresholdViewport, emptyViewport, stickyViewport,
      stickyEmptyViewport, tunedViewport,
    ]) {}
  }

  func testHonoursOptOutNestingAndShape() throws {
    var optedOut = scroll([wrapper(boxes(10))])
    optedOut.scrollVirtualized = false
    let (outcome, viewport) = try plan(optedOut, isVirtualized: true)
    XCTAssertEqual(outcome.keepReason, .optedOut)
    withExtendedLifetime(viewport) {}

    let (nested, nestedViewport) = try plan(scroll([wrapper(boxes(10))]), isNested: true)
    XCTAssertEqual(nested.keepReason, .nested)

    var boundedNested = scroll([wrapper(boxes(10))])
    boundedNested.layoutStyle.height = dp(200)
    let (boundedOutcome, boundedViewport) = try plan(boundedNested, isNested: true)
    XCTAssertNotNil(boundedOutcome.plan)

    var alignedScroll = scroll([wrapper(boxes(10))])
    alignedScroll.layoutStyle.alignItems = .center
    let (scrollAlignOutcome, scrollAlignViewport) = try plan(alignedScroll)
    XCTAssertEqual(scrollAlignOutcome.keepReason, .scrollAlignment)

    let (twoKids, twoViewport) = try plan(scroll([wrapper(boxes(10)), box("footer")]))
    XCTAssertEqual(twoKids.keepReason, .notSingleStack)
    withExtendedLifetime([nestedViewport, boundedViewport, scrollAlignViewport, twoViewport]) {}
  }

  func testKeepsLayoutsALazyStackCannotReproduce() throws {
    var horizontal = wrapper(boxes(10))
    horizontal.layoutStyle.direction = .horizontal
    var wrapping = wrapper(boxes(10))
    wrapping.layoutStyle.flexWrap = true
    var centredJustify = wrapper(boxes(10))
    centredJustify.layoutStyle.justifyContent = .center
    var spaced = wrapper(boxes(10))
    spaced.layoutStyle.justifyContent = .spaceBetween
    var trailing = wrapper(boxes(10))
    trailing.layoutStyle.alignItems = .end
    var centred = wrapper(boxes(10))
    centred.layoutStyle.alignItems = .center

    var flexChild = box("flex")
    flexChild.layoutStyle.flexGrow = 1
    let withFlexItem = wrapper(boxes(9) + [flexChild])

    let unsizedInnerScroll = scroll([box("inner")], id: "inner", grows: false)
    let withUnsizedScroll = wrapper(boxes(9) + [unsizedInnerScroll])

    var dialogChild = Aetherux_Protocol_UINode()
    dialogChild.id = "dlg"
    dialogChild.type = .dialog
    var nestedOverlay = box("parent_of_dlg")
    nestedOverlay.children = [dialogChild]
    let withOverlay = wrapper(boxes(9) + [nestedOverlay])

    let cases: [(String, Aetherux_Protocol_UINode, LazyScrollKeepReason)] = [
      ("horizontal", horizontal, .notHoistableWrapper),
      ("wrap", wrapping, .notHoistableWrapper),
      ("justify center", centredJustify, .notHoistableWrapper),
      ("justify space-between", spaced, .notHoistableWrapper),
      ("align end", trailing, .notHoistableWrapper),
      ("align center", centred, .notHoistableWrapper),
      ("flex item", withFlexItem, .childNeedsWeight),
      ("unsized nested scroll", withUnsizedScroll, .childNeedsWeight),
      ("overlay or lifecycle", withOverlay, .overlayOrLifecycle),
    ]
    for (name, stack, reason) in cases {
      let (outcome, viewport) = try plan(scroll([stack]))
      XCTAssertEqual(outcome.keepReason, reason, name)
      withExtendedLifetime(viewport) {}
    }

    // Under the unified parity predicate, `align-items: center` is kept as `.notHoistableWrapper`
    // whether or not the wrapper fills the width, while leading alignments (`stretch`, `start`,
    // `flex-start`) and start justifications (`start`, `flex-start`) unwrap.
    let (unfilledCentred, unfilledViewport) = try plan(scroll([centred], grows: false))
    XCTAssertEqual(unfilledCentred.keepReason, .notHoistableWrapper)
    withExtendedLifetime(unfilledViewport) {}

    for align: Aetherux_Protocol_CssAlign in [.stretch, .start, .flexStart] {
      var leading = wrapper(boxes(10))
      leading.layoutStyle.alignItems = align
      let (outcome, viewport) = try plan(scroll([leading]))
      XCTAssertNotNil(outcome.plan, "\(align)")
      withExtendedLifetime(viewport) {}
    }
    for justify: Aetherux_Protocol_CssJustifyContent in [.start, .flexStart] {
      var start = wrapper(boxes(10))
      start.layoutStyle.justifyContent = justify
      let (outcome, viewport) = try plan(scroll([start]))
      XCTAssertNotNil(outcome.plan, "\(justify)")
      withExtendedLifetime(viewport) {}
    }
  }

  // MARK: - EACH splicing

  func testSplicesRepeaterInstancesIntoItems() throws {
    let stateStore = StateStore()
    seedItems(12, in: stateStore)
    var header = Aetherux_Protocol_UINode()
    header.id = "header"
    header.type = .text
    header.textValue = "Feed"
    let (outcome, viewport) = try plan(
      scroll([wrapper([header, repeater(gap: 4), box("footer")])]), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    let vp = viewport.getRawPointerOrZero()
    let plan = try XCTUnwrap(outcome.plan, "kept: \(String(describing: outcome.keepReason))")

    XCTAssertEqual(plan.items.count, 14)
    XCTAssertEqual(plan.splicedRepeaterIds, ["list"])
    XCTAssertEqual(plan.items.first?.id, "header")
    XCTAssertEqual(plan.items.last?.id, "footer")
    let instances = Array(plan.items[1...12])
    XCTAssertEqual(instances.map(\.id), (0..<12).map { "list:\($0):row" })
    XCTAssertEqual(instances.map { $0.node.textValue(vp: vp) }, (0..<12).map { "Item \($0)" })
    for (i, item) in instances.enumerated() {
      // `RepeaterView`'s eager branch: the EACH as parent, no parent type, index among the
      // visible instances.
      XCTAssertEqual(item.parent.id(vp: vp), "list")
      XCTAssertNil(item.parentType)
      XCTAssertEqual(item.parentDirection, STACK_DIRECTION_UNSPECIFIED)
      XCTAssertEqual(item.siblingIndex, i)
      // The lazy stack spaces by the wrapper's gap (16), and so do consecutive instances: a
      // repeater has no box, so its own gap (4) plays no part.
      XCTAssertEqual(item.topAdjustment, 0)
    }
    XCTAssertEqual(plan.items.last?.topAdjustment, 0)
  }

  func testRepeaterSplicingCountsTowardsTheThreshold() throws {
    let stateStore = StateStore()
    seedItems(20, in: stateStore)
    let (outcome, viewport) = try plan(scroll([wrapper([repeater()])]), stateStore: stateStore)
    XCTAssertEqual(outcome.plan?.items.count, 20)
    withExtendedLifetime(viewport) {}
  }

  func testEmptyRepeaterStaysOnePlaceholderItemAndDoesNotCountTowardsThreshold() throws {
    let stateStore = StateStore()
    seedItems(0, in: stateStore)
    let (outcome, viewport) = try plan(
      scroll([wrapper(boxes(8) + [repeater()])]), stateStore: stateStore)
    let unwrappedPlan = try XCTUnwrap(outcome.plan)
    XCTAssertEqual(unwrappedPlan.items.count, 9)
    XCTAssertEqual(unwrappedPlan.items.last?.id, "list")
    XCTAssertEqual(unwrappedPlan.items.last?.parentType, .stack)
    XCTAssertTrue(unwrappedPlan.splicedRepeaterIds.isEmpty)

    // 7 real items + 1 empty repeater placeholder = 7 non-placeholder items < 8 -> belowThreshold.
    let (shortOutcome, shortViewport) = try plan(
      scroll([wrapper(boxes(7) + [repeater()])]), stateStore: stateStore)
    XCTAssertEqual(shortOutcome.keepReason, .belowThreshold)
    withExtendedLifetime([viewport, shortViewport]) {}
  }

  func testSplicesRepeaterWithBindingsAndFullWidthButKeepsScopedOrHorizontalAsOneItem() throws {
    let stateStore = StateStore()
    seedItems(10, in: stateStore)
    var boundEach = repeater("bound")
    boundEach.layoutStyle.width = pct(1.0)
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = "items"
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "items"
    binding.ast = ident
    boundEach.stateBindings = [binding]
    var propVal = Aetherux_Protocol_LiteralValue()
    propVal.stringValue = "note"
    boundEach.componentProps["customNote"] = propVal

    // A second vertical EACH in the same wrapper is spliced too.
    let scopedEach = repeater("scoped")

    let (splicedOutcome, splicedViewport) = try plan(
      scroll([wrapper([boundEach, scopedEach])]), stateStore: stateStore)
    let splicedPlan = try XCTUnwrap(splicedOutcome.plan)
    XCTAssertEqual(splicedPlan.items.count, 20)
    XCTAssertEqual(splicedPlan.splicedRepeaterIds, ["bound", "scoped"])

    // An EACH with a fixed width or horizontal layout is not spliced, and stays one item.
    var fixedWidthEach = repeater("fixed")
    fixedWidthEach.layoutStyle.width = dp(200)
    var horizontalEach = repeater("horiz")
    horizontalEach.layoutStyle.direction = .horizontal
    let (unsplicedOutcome, unsplicedViewport) = try plan(
      scroll([wrapper(boxes(8) + [fixedWidthEach, horizontalEach])]), stateStore: stateStore)
    let unsplicedPlan = try XCTUnwrap(unsplicedOutcome.plan)
    XCTAssertEqual(unsplicedPlan.items.count, 10)
    XCTAssertEqual(unsplicedPlan.items.suffix(2).map(\.id), ["fixed", "horiz"])
    XCTAssertTrue(unsplicedPlan.splicedRepeaterIds.isEmpty)
    withExtendedLifetime([splicedViewport, unsplicedViewport]) {}
  }

  // MARK: - Identity, watches and anchors

  /// Items without a usable authored id key on their position in the wrapper (or in their
  /// repeater), not in the flattened list, so a repeater growing before them does not rebuild
  /// them.
  func testFallbackIdsDoNotMoveWhenARepeaterBeforeThemChanges() throws {
    func ids(instances: Int) throws -> [String] {
      let stateStore = StateStore()
      seedItems(instances, in: stateStore)
      // Two repeaters with one id expand into the same instance ids; the second one's are
      // duplicates and fall back too.
      let (outcome, viewport) = try plan(
        scroll([wrapper([box(""), repeater(), box(""), repeater(), box("dup"), box("dup")])]),
        stateStore: stateStore)
      defer { withExtendedLifetime(viewport) {} }
      return try XCTUnwrap(outcome.plan).items.map(\.id)
    }
    let four = try ids(instances: 4)
    XCTAssertEqual(four.first, "\u{1}w0")
    XCTAssertEqual(four[1..<5], ["list:0:row", "list:1:row", "list:2:row", "list:3:row"])
    XCTAssertEqual(four[5], "\u{1}w2")
    XCTAssertEqual(four[6..<10], ["\u{1}3:0", "\u{1}3:1", "\u{1}3:2", "\u{1}3:3"])
    XCTAssertEqual(four.suffix(2), ["dup", "\u{1}w5"])

    let seven = try ids(instances: 7)
    XCTAssertEqual(seven.first, "\u{1}w0")
    XCTAssertEqual(seven[8], "\u{1}w2", "the same key after the repeater grew")
    XCTAssertEqual(seven.suffix(2), ["dup", "\u{1}w5"])
  }

  func testWatchesOnlyTheWrapperSpliceableRepeatersAndHiddenNodes() throws {
    let stateStore = StateStore()
    seedItems(12, in: stateStore)
    seedItems(0, in: stateStore, key: "none")
    var hiddenBox = box("hidden_child")
    hiddenBox.hidden = true
    var horizontalEach = repeater("unspliced")
    horizontalEach.layoutStyle.direction = .horizontal
    let children =
      boxes(8) + [
        hiddenBox, repeater(), repeater("empty", itemsKey: "none"), horizontalEach,
      ]
    let (outcome, viewport) = try plan(scroll([wrapper(children)]), stateStore: stateStore)
    let unwrappedPlan = try XCTUnwrap(outcome.plan)
    // Watches the wrapper, hidden children, and spliceable repeaters (spliced or empty), but not
    // an unspliced repeater that keeps its own `RenderSwiftUINode`.
    XCTAssertEqual(unwrappedPlan.watchIds, ["wrapper", "hidden_child", "list", "empty"])
    XCTAssertEqual(unwrappedPlan.splicedRepeaterIds, ["list"])
    XCTAssertEqual(unwrappedPlan.anchorIds, ["wrapper", "page"])
    withExtendedLifetime(viewport) {}
  }

  func testUnwrapsNestedSingleChildVerticalStacksAndAccumulatesPadding() throws {
    // Under the shared planner, a single outer wrapper is hoisted (`plan.stack == outer_wrapper`),
    // and an inner child STACK without padding is flattened as a section stack.
    var inner = Aetherux_Protocol_UINode()
    inner.id = "node_201"
    inner.type = .stack
    inner.layoutStyle.direction = .vertical
    inner.layoutStyle.gap = dp(6)
    inner.children = boxes(10)
    let outer = wrapper([inner], id: "outer_wrapper", gap: 16, padding: 8)

    let (outcome, viewport) = try plan(scroll([outer]))
    let unwrappedPlan = try XCTUnwrap(outcome.plan)
    XCTAssertEqual(unwrappedPlan.items.count, 10)
    XCTAssertEqual(unwrappedPlan.spacing, 16)
    XCTAssertEqual(
      unwrappedPlan.items.dropFirst().map(\.topAdjustment), Array(repeating: -10, count: 9))
    XCTAssertEqual(
      unwrappedPlan.padding,
      EdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 8)
    )
    XCTAssertEqual(unwrappedPlan.watchIds, ["outer_wrapper", "node_201"])
    XCTAssertEqual(unwrappedPlan.anchorIds, ["outer_wrapper", "page"])

    // A child STACK with padding is not flattened and remains a single item of the hoisted wrapper.
    let paddedInner = wrapper(boxes(10), id: "padded_inner", gap: 6, padding: 12)
    let paddedOuter = wrapper([paddedInner], id: "outer_wrapper", gap: 16, padding: 8)
    let (paddedOutcome, paddedViewport) = try plan(scroll([paddedOuter]), isVirtualized: true)
    let paddedPlan = try XCTUnwrap(paddedOutcome.plan)
    XCTAssertEqual(paddedPlan.items.count, 1)
    XCTAssertEqual(paddedPlan.items.first?.id, "padded_inner")
    withExtendedLifetime([viewport, paddedViewport]) {}
  }

  func testFlattensNestedMultiChildSectionStacksAndSplicesRepeaters() throws {
    let stateStore = StateStore()
    seedItems(4, in: stateStore)

    func plainStack(_ id: String, gap: Float, children: [Aetherux_Protocol_UINode])
      -> Aetherux_Protocol_UINode
    {
      var s = Aetherux_Protocol_UINode()
      s.id = id
      s.type = .stack
      s.layoutStyle.direction = .vertical
      s.layoutStyle.gap = dp(gap)
      s.children = children
      return s
    }

    var s1H2 = Aetherux_Protocol_UINode()
    s1H2.id = "s1_h2"
    s1H2.type = .text
    s1H2.textValue = "Section 1"
    let feed1Stack = plainStack("feed_1_stack", gap: 12, children: [repeater("list1", gap: 4)])
    let feed1OuterStack = plainStack("feed_1_outer_stack", gap: 12, children: [feed1Stack])
    let section1 = plainStack("section_1", gap: 8, children: [s1H2, feed1OuterStack])

    var s2H2 = Aetherux_Protocol_UINode()
    s2H2.id = "s2_h2"
    s2H2.type = .text
    s2H2.textValue = "Section 2"
    let feed2Stack = plainStack("feed_2_stack", gap: 12, children: [repeater("list2", gap: 6)])
    var footerStack = plainStack("footer_stack", gap: 8, children: [box("footer_box")])
    footerStack.layoutStyle.margin.top = dp(12)
    let section2 = plainStack("section_2", gap: 8, children: [s2H2, feed2Stack, footerStack])

    let root = scroll([
      wrapper([box("intro"), section1, section2], id: "wrapper", gap: 16, padding: 16)
    ])
    let (outcome, viewport) = try plan(root, stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    let unwrappedPlan = try XCTUnwrap(
      outcome.plan, "kept: \(String(describing: outcome.keepReason))")

    XCTAssertEqual(unwrappedPlan.items.count, 12)
    XCTAssertEqual(unwrappedPlan.splicedRepeaterIds, ["list1", "list2"])
    XCTAssertEqual(
      unwrappedPlan.watchIds,
      [
        "wrapper", "section_1", "section_2", "feed_1_outer_stack", "feed_2_stack", "feed_1_stack",
        "list2", "list1",
      ]
    )
    // Effective gaps = 16 + adjustment: [0, 16, 8, 12, 12, 12, 16, 8, 12, 12, 12, 8]. A
    // repeater's rows are spaced by the stack holding it (12), not its own gap (4 / 6).
    XCTAssertEqual(
      unwrappedPlan.items.map(\.topAdjustment),
      [0, 0, -8, -4, -4, -4, 0, -8, -4, -4, -4, -8]
    )
    XCTAssertEqual(unwrappedPlan.items.last?.id, "footer_stack")
  }

  private struct ConformanceLazyScrollEntry: Decodable {
    let scroll_view: String
    let lazy: Bool
    let items: Int?
    let placeholders: Int?
    let wrapper: String?
    let spliced_repeaters: [String]?
    let reason: String?
    let item_max_width: Double?
  }

  private func runfileURL(suffix: String) -> URL? {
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

  /// iOS's side of the cross-platform lazy-scroll contract: every vertical ScrollView of every
  /// golden route plans, through `planLazyScroll` (`upbPlanLazyScrollPacked` over the C ABI), what
  /// `conformance/testdata/lazy_scroll_plans.json` pins.
  func testLazyScrollPlansMatchTheConformanceGolden() throws {
    let goldenURL = try XCTUnwrap(
      runfileURL(suffix: "conformance/testdata/lazy_scroll_plans.json"),
      "conformance/testdata/lazy_scroll_plans.json missing from runfiles"
    )
    let golden = try JSONDecoder().decode(
      [String: [ConformanceLazyScrollEntry]].self,
      from: try Data(contentsOf: goldenURL)
    )
    var checked = 0
    for route in golden.keys.sorted() {
      guard let entries = golden[route] else { continue }
      // The linked twin native clients receive (`route_goldens_native`).
      guard
        let routeData =
          TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/\(route).pb")
          ?? TestLinker.goldenRoute("core/test/\(route).pb")
      else { continue }
      let stateStore = StateStore()
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: routeData, viewportState: viewport, stateStore: stateStore)
      let vp = viewport.getRawPointerOrZero()
      registerViewportGeneration(vp: vp)
      for entry in entries {
        let loc = "\(route)/\(entry.scroll_view)"
        let svNode = try XCTUnwrap(viewport.findNodeById(entry.scroll_view), loc)
        let outcome = planLazyScroll(
          scroll: svNode, vp: vp, viewportState: viewport, stateStore: stateStore,
          isVirtualized: false, isNested: false)
        if entry.lazy {
          let unwrappedPlan = try XCTUnwrap(
            outcome.plan, "\(loc) kept: \(String(describing: outcome.keepReason))")
          XCTAssertEqual(unwrappedPlan.items.count, entry.items, "\(loc) items")
          XCTAssertEqual(
            unwrappedPlan.placeholderCount, entry.placeholders, "\(loc) placeholders")
          XCTAssertEqual(unwrappedPlan.stack.id(vp: vp), entry.wrapper ?? "", "\(loc) wrapper")
          XCTAssertEqual(
            unwrappedPlan.splicedRepeaterIds, entry.spliced_repeaters ?? [],
            "\(loc) spliced_repeaters")
          XCTAssertEqual(
            unwrappedPlan.itemMaxWidth.map(Double.init), entry.item_max_width,
            "\(loc) item_max_width")
        } else {
          switch entry.reason {
          case "Disabled", "Horizontal", "NestedUnbounded", "OptedOut":
            continue
          case "BelowMinItems":
            XCTAssertNil(outcome.plan, "\(loc) stays below the minimum")
            XCTAssertTrue(
              outcome.keepReason == .belowThreshold || outcome.keepReason == .notSingleStack,
              "\(loc) unexpected keep reason: \(String(describing: outcome.keepReason))")
            let vpBounds = aetherViewportBounds()
            let packed = try XCTUnwrap(
              upbPlanLazyScrollPacked(
                vp: vp, scrollView: svNode.handle, isVirtualized: false, hostOverrides: 0,
                viewportWidthDp: Float(vpBounds.width),
                viewportHeightDp: Float(vpBounds.height)))
            XCTAssertGreaterThanOrEqual(packed.first ?? -1, 0, "\(loc) packed plans")
            XCTAssertLessThan(
              Int(packed.first ?? 0), PerfFlags.lazyScrollMinItems,
              "\(loc) packed stays below the minimum")
          default:
            XCTAssertNil(outcome.plan, "\(loc) stays eager")
          }
        }
        checked += 1
      }
    }
    XCTAssertGreaterThanOrEqual(checked, 18)
  }

  // MARK: - End reached and flags

  func testEndIndexFollowsTheScrollViewRule() {
    XCTAssertNil(lazyScrollEndIndex(itemCount: 0, isVirtualized: false, threshold: 0.8))
    XCTAssertEqual(lazyScrollEndIndex(itemCount: 10, isVirtualized: false, threshold: 0.8), 9)
    XCTAssertEqual(lazyScrollEndIndex(itemCount: 10, isVirtualized: true, threshold: 0.8), 8)
    XCTAssertEqual(lazyScrollEndIndex(itemCount: 10, isVirtualized: true, threshold: 1.5), 9)
  }

  func testPerfFlagsSetByName() {
    let initialFlatCanvasLists = PerfFlags.flatCanvasLists
    defer {
      PerfFlags.lazyScrollByDefault = true
      PerfFlags.flattenBoxStack = true
      PerfFlags.leanComposeNode = true
      PerfFlags.mergedModifiers = true
      PerfFlags.fusedBoxModelLayout = true
      PerfFlags.precomputedTreeAndAbi = true
      PerfFlags.optimizedUpdates = true
      PerfFlags.flatCanvasLists = initialFlatCanvasLists
      PerfFlags.weightedPrefetch = true
      PerfFlags.templateArchetypes = true
      PerfFlags.flexItemMemo = true
      PerfFlags.fastText = true
      PerfFlags.androidNativeTextParity = false
      PerfFlags.fastTextFontFallback = true
      PerfFlags.backgroundSceneBuild = true
    }
    let envFlat = ProcessInfo.processInfo.environment["AETHER_FLAT_CANVAS_LISTS"]
    let expectedInitialFlat = (envFlat == "1" || envFlat == "true")
    XCTAssertEqual(PerfFlags.flatCanvasLists, expectedInitialFlat)
    XCTAssertTrue(PerfFlags.weightedPrefetch, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.templateArchetypes, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.flexItemMemo, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.fastText, "defaults to the new behaviour")
    XCTAssertFalse(PerfFlags.androidNativeTextParity, "off by default")
    XCTAssertTrue(PerfFlags.fastTextFontFallback, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.backgroundSceneBuild, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.lazyScrollByDefault, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.flattenBoxStack, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.leanComposeNode, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.mergedModifiers, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.precomputedTreeAndAbi, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.optimizedUpdates, "defaults to the new behaviour")
    XCTAssertTrue(PerfFlags.set("lazyScrollByDefault", false))
    XCTAssertFalse(PerfFlags.lazyScrollByDefault)
    XCTAssertEqual(PerfFlags.get("lazyScrollByDefault"), false)
    XCTAssertTrue(PerfFlags.set("flattenBoxStack", false))
    XCTAssertFalse(PerfFlags.flattenBoxStack)
    XCTAssertEqual(PerfFlags.get("flattenBoxStack"), false)
    XCTAssertTrue(PerfFlags.set("leanComposeNode", false))
    XCTAssertFalse(PerfFlags.leanComposeNode)
    XCTAssertEqual(PerfFlags.get("leanComposeNode"), false)
    XCTAssertTrue(PerfFlags.set("mergedModifiers", false))
    XCTAssertFalse(PerfFlags.mergedModifiers)
    XCTAssertEqual(PerfFlags.get("mergedModifiers"), false)
    XCTAssertTrue(PerfFlags.set("fusedBoxModelLayout", false))
    XCTAssertFalse(PerfFlags.fusedBoxModelLayout)
    XCTAssertEqual(PerfFlags.get("fusedBoxModelLayout"), false)
    XCTAssertTrue(PerfFlags.set("precomputedTreeAndAbi", false))
    XCTAssertFalse(PerfFlags.precomputedTreeAndAbi)
    XCTAssertEqual(PerfFlags.get("precomputedTreeAndAbi"), false)
    XCTAssertTrue(PerfFlags.set("optimizedUpdates", false))
    XCTAssertFalse(PerfFlags.optimizedUpdates)
    XCTAssertEqual(PerfFlags.get("optimizedUpdates"), false)
    XCTAssertTrue(PerfFlags.set("flatCanvasLists", true))
    XCTAssertTrue(PerfFlags.flatCanvasLists)
    XCTAssertEqual(PerfFlags.get("flatCanvasLists"), true)
    XCTAssertTrue(PerfFlags.set("weightedPrefetch", false))
    XCTAssertFalse(PerfFlags.weightedPrefetch)
    XCTAssertEqual(PerfFlags.get("weightedPrefetch"), false)
    XCTAssertTrue(PerfFlags.set("templateArchetypes", false))
    XCTAssertFalse(PerfFlags.templateArchetypes)
    XCTAssertEqual(PerfFlags.get("templateArchetypes"), false)
    XCTAssertTrue(PerfFlags.set("flexItemMemo", false))
    XCTAssertFalse(PerfFlags.flexItemMemo)
    XCTAssertEqual(PerfFlags.get("flexItemMemo"), false)
    XCTAssertTrue(PerfFlags.set("fastText", false))
    XCTAssertFalse(PerfFlags.fastText)
    XCTAssertEqual(PerfFlags.get("fastText"), false)
    XCTAssertTrue(PerfFlags.set("androidNativeTextParity", true))
    XCTAssertTrue(PerfFlags.androidNativeTextParity)
    XCTAssertEqual(PerfFlags.get("androidNativeTextParity"), true)
    XCTAssertTrue(PerfFlags.set("fastTextFontFallback", false))
    XCTAssertFalse(PerfFlags.fastTextFontFallback)
    XCTAssertEqual(PerfFlags.get("fastTextFontFallback"), false)
    XCTAssertTrue(PerfFlags.set("backgroundSceneBuild", false))
    XCTAssertFalse(PerfFlags.backgroundSceneBuild)
    XCTAssertEqual(PerfFlags.get("backgroundSceneBuild"), false)
    XCTAssertFalse(PerfFlags.set("noSuchFlag", true))
    XCTAssertNil(PerfFlags.get("noSuchFlag"))
    XCTAssertEqual(
      PerfFlags.names,
      [
        "lazyScrollByDefault", "flattenBoxStack", "leanComposeNode", "mergedModifiers",
        "fusedBoxModelLayout", "precomputedTreeAndAbi", "optimizedUpdates", "captureLayoutBounds",
        "flatCanvasLists", "weightedPrefetch", "templateArchetypes", "flexItemMemo", "fastText",
        "androidNativeTextParity", "fastTextFontFallback", "backgroundSceneBuild",
      ]
    )
    // Every listed name round-trips through `get`, so a benchmark driver that validates against
    // `names` accepts exactly the flags `set` does.
    for name in PerfFlags.names {
      XCTAssertNotNil(PerfFlags.get(name), name)
    }
    // A tuning knob, not a switch.
    XCTAssertFalse(PerfFlags.set("lazyScrollMinItems", true))
    XCTAssertEqual(PerfFlags.lazyScrollMinItems, PerfFlags.defaultLazyScrollMinItems)
  }

  // MARK: - Rendered

  /// Hosts `root` in a 360x640 key window and brings it to a laid-out state.
  @MainActor
  private final class Host {
    #if canImport(UIKit)
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 360, height: 640))
      let controller: UIHostingController<AnyView>
    #elseif canImport(AppKit)
      let window: NSWindow
      let hostingView: NSHostingView<AnyView>
    #endif

    init(
      root: UpbNode, viewport: AetherHostState, stateStore: StateStore,
      tracker: NodeInvalidationTracker
    ) {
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

      var scrollView: UIScrollView? { first(UIScrollView.self, in: controller.view) }
      var textField: UITextField? { first(UITextField.self, in: controller.view) }

      func focusField(_ field: UITextField) -> Bool {
        field.becomeFirstResponder()
      }

      func isFieldFocused(_ field: UITextField) -> Bool {
        field.isFirstResponder
      }
    #elseif canImport(AppKit)
      private func first<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
        if let match = view as? T { return match }
        for sub in view.subviews {
          if let found = first(type, in: sub) { return found }
        }
        return nil
      }

      var scrollView: NSScrollView? { first(NSScrollView.self, in: hostingView) }
      var textField: NSTextField? { first(NSTextField.self, in: hostingView) }

      func focusField(_ field: NSTextField) -> Bool {
        window.makeFirstResponder(field)
      }

      func isFieldFocused(_ field: NSTextField) -> Bool {
        if window.firstResponder === field { return true }
        if let textView = window.firstResponder as? NSTextView,
          textView.delegate as AnyObject? === field
        {
          return true
        }
        return false
      }
    #endif

    /// Content offset measured from the resting top (the safe-area inset excluded).
    var offset: CGFloat {
      #if canImport(UIKit)
        guard let scrollView else { return .nan }
        return scrollView.contentOffset.y + scrollView.adjustedContentInset.top
      #elseif canImport(AppKit)
        guard let scrollView else { return .nan }
        return scrollView.contentView.bounds.origin.y + scrollView.contentInsets.top
      #endif
    }

    /// Smallest x of a dark pixel in a 1x snapshot, or nil when nothing dark is drawn.
    func darkMinX() -> Int? {
      #if canImport(UIKit)
        let bounds = window.bounds
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let image = UIGraphicsImageRenderer(size: bounds.size, format: format).image { context in
          UIColor.white.setFill()
          context.fill(bounds)
          controller.view.layer.render(in: context.cgContext)
        }
        guard let cgImage = image.cgImage else { return nil }
      #elseif canImport(AppKit)
        let bounds = hostingView.bounds
        guard let rep = hostingView.bitmapImageRepForCachingDisplay(in: bounds) else { return nil }
        hostingView.cacheDisplay(in: bounds, to: rep)
        guard let cgImage = rep.cgImage else { return nil }
      #endif
      let width = Int(bounds.width)
      let height = Int(bounds.height)
      var pixels = [UInt8](repeating: 255, count: width * height)
      pixels.withUnsafeMutableBytes { buffer in
        let context = CGContext(
          data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
          bitmapInfo: CGImageAlphaInfo.none.rawValue)
        context?.setFillColor(gray: 1.0, alpha: 1.0)
        context?.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context?.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
      }
      var minX: Int?
      for y in 0..<height {
        for x in 0..<(minX ?? width) where pixels[y * width + x] < 64 {
          minX = x
          break
        }
      }
      return minX
    }

    func tearDown() {
      #if canImport(UIKit)
        window.isHidden = true
        window.rootViewController = nil
      #elseif canImport(AppKit)
        window.orderOut(nil)
        window.contentView = nil
      #endif
    }
  }

  /// A mounted page whose engine changes reach `tracker` as they reach the canvas: the changed
  /// handles the reconcile returns plus the readers of the written keys, in the same turn.
  @MainActor
  private struct Mounted {
    let viewport: AetherHostState
    let stateStore: StateStore
    let tracker: NodeInvalidationTracker
    let host: Host

    /// Writes `count` items the way a drained batch arrives, and lets the re-render land.
    func setItems(_ json: String) throws {
      stateStore.setState(key: "items", value: json)
      let changed = viewport.applyChangedKeysFast(["items"])
      _ = tracker.invalidate(
        stateKeys: ["items", "items.length"], nodeIds: viewport.nodeIds(forHandles: changed))
      host.settle(0.3)
    }

    var mounted: Set<String> { tracker.mountedNodeIds }

    func tearDown() {
      host.tearDown()
      withExtendedLifetime(viewport) {}
    }
  }

  private func mount(_ root: Aetherux_Protocol_UINode, stateStore: StateStore = StateStore())
    throws -> Mounted
  {
    let tracker = NodeInvalidationTracker()
    let viewport = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    let host = Host(
      root: try XCTUnwrap(viewport.findNodeById("page")), viewport: viewport,
      stateStore: stateStore, tracker: tracker)
    return Mounted(viewport: viewport, stateStore: stateStore, tracker: tracker, host: host)
  }

  func testUnwrappedPageRealisesOnlyWhatIsOnScreen() throws {
    let lazy = try mount(scroll([wrapper(boxes(60, height: 100))]))
    let lazyIds = lazy.mounted
    lazy.tearDown()
    XCTAssertTrue(lazyIds.contains("item_0"))
    XCTAssertFalse(lazyIds.contains("item_59"), "the last item mounted with the page")
    // `LazyScrollContent` keeps the wrapper's invalidation channel mounted on its behalf.
    XCTAssertTrue(lazyIds.contains("wrapper"), "the wrapper's patches are still listened for")

    // Kill switch: the wrapper is one item again, and every child mounts with it.
    PerfFlags.lazyScrollByDefault = false
    let eager = try mount(scroll([wrapper(boxes(60, height: 100))]))
    let eagerIds = eager.mounted
    eager.tearDown()
    XCTAssertTrue(eagerIds.contains("wrapper"))
    XCTAssertTrue(eagerIds.contains("item_59"))
  }

  /// Both the unwrapped lazy-scroll rendering and the wrapped `FlexStackLayout` rendering
  /// place a leading-aligned column at the leading padding edge, matching CSS block/flex layout
  /// and Android's `Column`.
  func testLeadingColumnSitsAtThePaddingEdgeInsteadOfCentred() throws {
    func columnX(lazy: Bool) throws -> Int? {
      PerfFlags.lazyScrollByDefault = lazy
      let page = try mount(
        scroll([wrapper((0..<10).map { box("b\($0)", width: 100, argb: 0xFF00_0000) })]))
      defer { page.tearDown() }
      return page.host.darkMinX()
    }
    let flagOn = try XCTUnwrap(columnX(lazy: true))
    let flagOff = try XCTUnwrap(columnX(lazy: false))
    XCTAssertEqual(flagOn, 16, accuracy: 1, "flush with the 16pt leading padding")
    XCTAssertEqual(
      flagOff, 16, accuracy: 1,
      "the wrapped rendering also sits flush with the 16pt leading padding")
  }

  /// `ScrollViewProxy.scrollTo(id)` (what `SCROLL_INTO_VIEW` and `#anchor` navigation drive)
  /// reaches an unrealised child of the unwrapped wrapper, and the wrapper's and scroll view's
  /// own ids still scroll to the top of the content, matching the flag-off control offsets.
  func testScrollToReachesUnrealisedItemsAndTheWrapper() throws {
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }
    let page = try mount(scroll([wrapper(boxes(60, height: 100))]))
    XCTAssertEqual(page.host.offset, 0, accuracy: 0.5)
    XCTAssertFalse(page.mounted.contains("item_40"), "item_40 is unrealised before scrollTo")

    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "item_40", anchor: .top))
    page.host.settle(0.5)
    let lazyOffset = page.host.offset
    XCTAssertGreaterThan(lazyOffset, 1_000, "did not scroll to item_40")
    XCTAssertTrue(page.mounted.contains("item_40"), "scrollTo realised item_40")

    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "wrapper", anchor: .top))
    page.host.settle(0.5)
    XCTAssertEqual(page.host.offset, 0, accuracy: 1, "scrollTo(wrapper) is the top again")

    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "item_40", anchor: .top))
    page.host.settle(0.5)
    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "page", anchor: .top))
    page.host.settle(0.5)
    XCTAssertEqual(page.host.offset, 0, accuracy: 1, "scrollTo(scroll view) is the top")
    page.tearDown()

    // Flag-off control: all 60 items mount eagerly and `scrollTo("item_40")` /
    // `scrollTo("wrapper")` land at the same offsets as the unwrapped rendering.
    ScrollProxyRegistry.shared.clear()
    PerfFlags.lazyScrollByDefault = false
    let eager = try mount(scroll([wrapper(boxes(60, height: 100))]))
    defer { eager.tearDown() }
    XCTAssertTrue(eager.mounted.contains("item_40"), "flag off mounts item_40 eagerly")
    let eagerProxy = try XCTUnwrap(ScrollProxyRegistry.shared.proxy(for: "page"))
    eagerProxy.scrollTo("item_40", anchor: .top)
    eager.host.settle(0.5)
    // SwiftUI places a jump to a `LazyVStack` row it has not measured from its size estimates:
    // on UIKit as on AppKit, item_40 can land one spacing (16pt) past where the eager stack puts
    // it (item_10 / 39 / 41 land exactly), and a later jump may or may not correct it.
    XCTAssertEqual(eager.host.offset, lazyOffset, accuracy: 16)
    eagerProxy.scrollTo("wrapper", anchor: .top)
    eager.host.settle(0.5)
    XCTAssertEqual(eager.host.offset, 0, accuracy: 1)
  }

  /// A search field above a filtered repeater: the unwrapped page follows the repeater's rebuilds
  /// and, once unwrapped, stays unwrapped below the threshold, so the field (and its focus) is
  /// never rebuilt by a keystroke that shrinks the list.
  func testUnwrappedPageFollowsRebuildsAndStaysUnwrappedBelowTheThreshold() throws {
    let stateStore = StateStore()
    seedItems(60, in: stateStore)
    var search = Aetherux_Protocol_UINode()
    search.id = "search"
    search.type = .input
    search.inputStateKey = "query"
    let page = try mount(
      scroll([wrapper([search, repeater()], gap: 0)]), stateStore: stateStore)
    defer { page.tearDown() }
    XCTAssertTrue(page.mounted.contains("list:0:row"))
    XCTAssertFalse(page.mounted.contains("list:59:row"), "unwrapped: only the screenful mounts")
    // Patches to the wrapper and the spliced repeater reach a subscriber, not the full-redraw
    // fallback.
    XCTAssertTrue(page.tracker.invalidate(nodeIds: ["wrapper"]))
    XCTAssertTrue(page.tracker.invalidate(nodeIds: ["list"]))
    page.host.settle()

    let field = try XCTUnwrap(page.host.textField)
    XCTAssertTrue(page.host.focusField(field))
    page.host.settle()

    try page.setItems(itemsJSON(10))
    XCTAssertTrue(page.mounted.contains("list:9:row"))
    XCTAssertFalse(page.mounted.contains("list:20:row"), "the rebuild re-planned the items")

    try page.setItems(itemsJSON(3))
    XCTAssertTrue(page.mounted.contains("list:2:row"))
    XCTAssertFalse(page.mounted.contains("list:5:row"))
    XCTAssertTrue(page.host.textField === field, "4 items: still unwrapped, same field")
    XCTAssertTrue(page.host.isFieldFocused(field), "focus survived the shrink below the threshold")

    try page.setItems(itemsJSON(20))
    XCTAssertTrue(page.mounted.contains("list:15:row"))
    XCTAssertTrue(page.host.textField === field)
    XCTAssertTrue(page.host.isFieldFocused(field))
  }

  /// A short page stays wrapped, and unwraps once its repeater grows past the threshold.
  func testKeptPageUnwrapsWhenItsRepeaterGrows() throws {
    let stateStore = StateStore()
    seedItems(3, in: stateStore)
    let page = try mount(scroll([wrapper([repeater()], gap: 0)]), stateStore: stateStore)
    defer { page.tearDown() }
    XCTAssertTrue(page.mounted.contains("list:2:row"))

    try page.setItems(itemsJSON(80))
    XCTAssertTrue(page.mounted.contains("list:0:row"))
    XCTAssertFalse(page.mounted.contains("list:79:row"), "grown past the threshold: unwrapped")
  }

  /// `scroll_on_end_reached` fires when the last unwrapped item is realised, where the wrapped
  /// rendering (the wrapper being the scroll view's only, and so last, item) fired it at mount.
  func testEndReachedFiresAtTheRealEndOfAnUnwrappedPage() throws {
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }
    func endPage(stateStore: StateStore) throws -> Mounted {
      var root = scroll([wrapper(boxes(60, height: 100))])
      root.scrollOnEndReached = "Aether.write('ended', 'yes');"
      return try mount(root, stateStore: stateStore)
    }
    func waitForEnd(_ stateStore: StateStore, _ host: Host, seconds: TimeInterval) -> Bool {
      let deadline = Date().addingTimeInterval(seconds)
      while Date() < deadline {
        if stateStore.getState(key: "ended") == "yes" { return true }
        host.settle(0.05)
      }
      return stateStore.getState(key: "ended") == "yes"
    }

    let lazyStore = StateStore()
    let lazy = try endPage(stateStore: lazyStore)
    defer { lazy.tearDown() }
    XCTAssertFalse(waitForEnd(lazyStore, lazy.host, seconds: 1), "fired before the end")
    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "item_59", anchor: .bottom))
    XCTAssertTrue(waitForEnd(lazyStore, lazy.host, seconds: 3), "did not fire at the end")

    PerfFlags.lazyScrollByDefault = false
    let eagerStore = StateStore()
    let eager = try endPage(stateStore: eagerStore)
    defer { eager.tearDown() }
    XCTAssertTrue(waitForEnd(eagerStore, eager.host, seconds: 3), "flag off fires at mount")
  }

  /// The typed `onEndReached` action, which is what the compilers and the core emit (the
  /// `scroll_on_end_reached` string is deprecated and no longer written), fires at the end too.
  func testTypedEndReachedActionFiresAtTheEnd() throws {
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }
    var root = scroll([wrapper(boxes(60, height: 100))])
    var action = Aetherux_Protocol_Action()
    action.trigger = "onEndReached"
    action.scriptPayload = "Aether.write('ended', 'yes');"
    root.actions = [action]
    let stateStore = StateStore()
    let page = try mount(root, stateStore: stateStore)
    defer { page.tearDown() }
    let early = Date().addingTimeInterval(1)
    while Date() < early, stateStore.getState(key: "ended") != "yes" {
      page.host.settle(0.05)
    }
    XCTAssertNil(stateStore.getState(key: "ended"), "fired before the end")
    XCTAssertTrue(ScrollProxyRegistry.shared.scroll(for: "page", to: "item_59", anchor: .bottom))
    let deadline = Date().addingTimeInterval(3)
    while Date() < deadline, stateStore.getState(key: "ended") != "yes" {
      page.host.settle(0.05)
    }
    XCTAssertEqual(stateStore.getState(key: "ended"), "yes", "the typed action did not fire")
  }

  /// Scroll-linked state of an RTL horizontal scroll view (STATE_SEMANTICS.md §13): 0 at rest on
  /// the leading edge, the extent at the far end and half of it halfway, however SwiftUI orients
  /// the underlying scroll view's `contentOffset`.
  func testRtlHorizontalScrollLinkReportsTheLogicalOffset() throws {
    #if canImport(UIKit)
      var root = scroll(
        (0..<10).map { box("item_\($0)", height: 50, width: 100) }, grows: false)
      root.layoutStyle.direction = .horizontal
      root.layoutStyle.layoutDirection = .rtl
      root.layoutStyle.width = dp(300)
      root.layoutStyle.height = dp(50)
      root.scrollOffsetKey = "x"
      root.scrollProgressKey = "p"
      let stateStore = StateStore()
      let page = try mount(root, stateStore: stateStore)
      defer { page.tearDown() }
      func value(_ key: String) -> Double {
        stateStore.getState(key: key).flatMap { Double($0) } ?? .nan
      }
      /// Settles until `x` is within half a point of `want`, or two seconds pass.
      func settle(toward want: Double) {
        let deadline = Date().addingTimeInterval(2)
        while Date() < deadline, !(abs(value("x") - want) < 0.5) { page.host.settle(0.05) }
      }
      settle(toward: 0)
      XCTAssertEqual(value("x"), 0, accuracy: 0.5)
      XCTAssertEqual(value("p"), 0, accuracy: 1e-4)

      let sv = try XCTUnwrap(page.host.scrollView)
      let minX = -sv.adjustedContentInset.left
      let maxX = sv.contentSize.width - sv.bounds.width + sv.adjustedContentInset.right
      let extent = Double(maxX - minX)
      XCTAssertGreaterThan(extent, 600, "the 1000pt row scrolls in its 300pt viewport")
      let rest = sv.contentOffset.x
      let far = abs(rest - minX) < abs(rest - maxX) ? maxX : minX

      sv.setContentOffset(CGPoint(x: (rest + far) / 2, y: sv.contentOffset.y), animated: false)
      settle(toward: extent / 2)
      XCTAssertEqual(value("x"), extent / 2, accuracy: 1, "halfway toward the logical end")
      XCTAssertEqual(value("p"), 0.5, accuracy: 0.01)

      sv.setContentOffset(CGPoint(x: far, y: sv.contentOffset.y), animated: false)
      settle(toward: extent)
      XCTAssertEqual(value("x"), extent, accuracy: 1, "the logical end")
      XCTAssertEqual(value("p"), 1, accuracy: 1e-3)

      sv.setContentOffset(CGPoint(x: rest, y: sv.contentOffset.y), animated: false)
      settle(toward: 0)
      XCTAssertEqual(value("x"), 0, accuracy: 0.5, "back on the leading edge")
    #endif
  }

  /// An `overflow-y: auto` vertical stack with `max-height` and no explicit `height` (including
  /// `position: fixed` overlays inside a full-height `Box`, such as Studio's zero-state panel)
  /// must shrink-wrap short content instead of expanding greedily to `max-height`, clamp tall
  /// content to `max-height`, and still let `flex-grow: 1` stacks expand to fill remaining space.
  func testAutoHeightVerticalScrollStackShrinkWraps() throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    LayoutBoundsRegistry.clear()
    PerfFlags.captureLayoutBounds = true
    defer {
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
    }

    func measure(_ root: Aetherux_Protocol_UINode) throws -> [String: LayoutRect] {
      LayoutBoundsRegistry.clear()
      let stateStore = StateStore()
      let viewport = try apply(root, stateStore: stateStore)
      let hostView = AnyView(
        AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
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
        controller.view.setNeedsLayout()
        controller.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        controller.view.layoutIfNeeded()
      #elseif canImport(AppKit)
        let rect = NSRect(x: 0, y: 0, width: 360, height: 640)
        let window = NSWindow(
          contentRect: rect, styleMask: [.borderless], backing: .buffered, defer: false)
        let hostingView = NSHostingView(rootView: hostView)
        hostingView.frame = rect
        window.contentView = hostingView
        window.makeKeyAndOrderFront(nil)
        defer {
          window.orderOut(nil)
          window.contentView = nil
          withExtendedLifetime(viewport) {}
        }
        hostingView.needsLayout = true
        hostingView.layoutSubtreeIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        hostingView.layoutSubtreeIfNeeded()
      #endif
      return LayoutBoundsRegistry.snapshot()
    }

    // 1. Short `position: fixed` panel with `overflow-y: auto; max-height: 500` inside a 640pt Box.
    var shortPanel = Aetherux_Protocol_UINode()
    shortPanel.id = "short_panel"
    shortPanel.type = .stack
    shortPanel.layoutStyle.direction = .vertical
    shortPanel.layoutStyle.overflowY = .auto
    shortPanel.layoutStyle.position = .fixed
    shortPanel.layoutStyle.width = dp(300)
    shortPanel.layoutStyle.maxHeight = dp(500)
    shortPanel.children = [box("s1", height: 60), box("s2", height: 60)]

    var overlay = Aetherux_Protocol_UINode()
    overlay.id = "overlay"
    overlay.type = .box
    overlay.layoutStyle.width = dp(360)
    overlay.layoutStyle.height = dp(640)
    overlay.children = [shortPanel]

    let shortBounds = try measure(overlay)
    let shortRect = try XCTUnwrap(shortBounds["short_panel"], "missing short_panel")
    XCTAssertEqual(shortRect.height, 120, accuracy: 4, "short auto-height scroll stack should shrink-wrap")

    // 2. Tall panel clamps to `max-height: 200`.
    var tallPanel = shortPanel
    tallPanel.id = "tall_panel"
    tallPanel.layoutStyle.maxHeight = dp(200)
    tallPanel.children = (0..<10).map { box("t\($0)", height: 50) }
    overlay.children = [tallPanel]

    let tallBounds = try measure(overlay)
    let tallRect = try XCTUnwrap(tallBounds["tall_panel"], "missing tall_panel")
    XCTAssertEqual(tallRect.height, 200, accuracy: 4, "tall auto-height scroll stack should clamp to max-height")

    // 3. `flex-grow: 1` scroll stack in a column still expands to fill the parent.
    var growScroll = Aetherux_Protocol_UINode()
    growScroll.id = "grow_scroll"
    growScroll.type = .stack
    growScroll.layoutStyle.direction = .vertical
    growScroll.layoutStyle.overflowY = .auto
    growScroll.layoutStyle.flexGrow = 1
    growScroll.children = [box("g1", height: 40)]

    var col = Aetherux_Protocol_UINode()
    col.id = "col"
    col.type = .stack
    col.layoutStyle.direction = .vertical
    col.layoutStyle.width = dp(360)
    col.layoutStyle.height = dp(400)
    col.children = [box("hdr", height: 100), growScroll]

    let growBounds = try measure(col)
    let growRect = try XCTUnwrap(growBounds["grow_scroll"], "missing grow_scroll")
    XCTAssertEqual(growRect.height, 300, accuracy: 4, "flex-grow: 1 scroll stack should keep expanding")
  }

  /// A `position: fixed` or `position: absolute` `<Box>` with `inset: 0; display: flex;
  /// align-items: center; justify-content: center` and no explicit `height` (such as Studio's
  /// `#studio_loading_curtain` inside a `min-height: 100vh` root) has a definite size along both
  /// inset-stretched axes and must center its child instead of pinning it to the top edge.
  func testInsetStretchedFixedFlexBoxCentersChild() throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    LayoutBoundsRegistry.clear()
    PerfFlags.captureLayoutBounds = true
    defer {
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
    }

    var pill = box("loading_pill", height: 40, width: 120)
    pill.layoutStyle.display = .flex

    var curtain = Aetherux_Protocol_UINode()
    curtain.id = "loading_curtain"
    curtain.type = .box
    curtain.layoutStyle.position = .fixed
    var inset = Aetherux_Protocol_EdgeInsets()
    inset.top = dp(0)
    inset.bottom = dp(0)
    inset.left = dp(0)
    inset.right = dp(0)
    curtain.layoutStyle.inset = inset
    curtain.layoutStyle.display = .flex
    curtain.layoutStyle.alignItems = .center
    curtain.layoutStyle.justifyContent = .center
    curtain.children = [pill]

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    root.layoutStyle.width = pct(100)
    root.layoutStyle.minHeight = dp(640)
    root.children = [curtain]

    let stateStore = StateStore()
    let viewport = try apply(root, stateStore: stateStore)
    let hostView = AnyView(
      AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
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
      controller.view.setNeedsLayout()
      controller.view.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.25))
      controller.view.layoutIfNeeded()
    #elseif canImport(AppKit)
      let rect = NSRect(x: 0, y: 0, width: 360, height: 640)
      let window = NSWindow(
        contentRect: rect, styleMask: [.borderless], backing: .buffered, defer: false)
      let hostingView = NSHostingView(rootView: hostView)
      hostingView.frame = rect
      window.contentView = hostingView
      window.makeKeyAndOrderFront(nil)
      defer {
        window.orderOut(nil)
        window.contentView = nil
        withExtendedLifetime(viewport) {}
      }
      hostingView.needsLayout = true
      hostingView.layoutSubtreeIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.25))
      hostingView.layoutSubtreeIfNeeded()
    #endif

    let bounds = LayoutBoundsRegistry.snapshot()
    let curtainRect = try XCTUnwrap(bounds["loading_curtain"], "missing loading_curtain")
    let pillRect = try XCTUnwrap(bounds["loading_pill"], "missing loading_pill")
    XCTAssertGreaterThan(curtainRect.height, 200, "curtain should stretch vertically via inset: 0")
    XCTAssertEqual(
      pillRect.y + pillRect.height / 2,
      curtainRect.y + curtainRect.height / 2,
      accuracy: 4,
      "pill should be vertically centered inside inset-stretched fixed flex box"
    )
    XCTAssertEqual(
      pillRect.x + pillRect.width / 2,
      curtainRect.x + curtainRect.width / 2,
      accuracy: 4,
      "pill should be horizontally centered inside inset-stretched fixed flex box"
    )
  }
}
