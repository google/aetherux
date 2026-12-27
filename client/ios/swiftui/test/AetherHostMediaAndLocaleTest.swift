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

import AVFoundation
import AetherProtocol
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// Media start-up, rich text, locale and direction, canvas 2D and native views.
extension AetherHostTests {

  // MARK: - Media start-up

  /// Poster until play: autoplay never waits; a poster or `preload=none` does. Android pins the
  /// same table (`videoShowsPosterUntilPlay`).
  func testVideoShowsPosterUntilPlayRule() {
    typealias V = SwiftUIVideoPlayer
    XCTAssertFalse(V.showsPosterUntilPlay(poster: "", autoPlay: false, preloadNone: false))
    XCTAssertTrue(V.showsPosterUntilPlay(poster: "", autoPlay: false, preloadNone: true))
    XCTAssertTrue(V.showsPosterUntilPlay(poster: "p.jpg", autoPlay: false, preloadNone: false))
    XCTAssertTrue(V.showsPosterUntilPlay(poster: "p.jpg", autoPlay: false, preloadNone: true))
    XCTAssertFalse(V.showsPosterUntilPlay(poster: "", autoPlay: true, preloadNone: false))
    XCTAssertFalse(V.showsPosterUntilPlay(poster: "", autoPlay: true, preloadNone: true))
    XCTAssertFalse(V.showsPosterUntilPlay(poster: "p.jpg", autoPlay: true, preloadNone: false))
    XCTAssertFalse(V.showsPosterUntilPlay(poster: "p.jpg", autoPlay: true, preloadNone: true))
  }

  func testAudioPlayerFormattingHandlesIndefiniteAndInvalidCMTimeWithoutTrapping() {
    // CMTime.indefinite.seconds and CMTime.invalid.seconds are NaN;
    // CMTime.positiveInfinity.seconds is +Double.infinity.
    let indefiniteDur = CMTime.indefinite.seconds
    XCTAssertFalse(indefiniteDur.isFinite)
    let posInfDur = CMTime.positiveInfinity.seconds
    XCTAssertTrue(posInfDur.isInfinite)
    let invalidTime = CMTime.invalid.seconds
    XCTAssertTrue(invalidTime.isNaN)

    let fromIndefinite = aetherFormatAudioProgressAndTime(
      currentSec: invalidTime, durationSec: indefiniteDur)
    XCTAssertEqual(fromIndefinite.progress, 0.0, accuracy: 1e-9)
    XCTAssertEqual(fromIndefinite.formatted, "00:00 / 00:00")

    let fromBothInfinite = aetherFormatAudioProgressAndTime(
      currentSec: posInfDur, durationSec: posInfDur)
    XCTAssertEqual(fromBothInfinite.progress, 0.0, accuracy: 1e-9)
    XCTAssertEqual(fromBothInfinite.formatted, "00:00 / 00:00")

    let fromNegative = aetherFormatAudioProgressAndTime(
      currentSec: -5.0, durationSec: -10.0)
    XCTAssertEqual(fromNegative.progress, 0.0, accuracy: 1e-9)
    XCTAssertEqual(fromNegative.formatted, "00:00 / 00:00")

    let normal = aetherFormatAudioProgressAndTime(
      currentSec: 75.4, durationSec: 300.9)
    XCTAssertEqual(normal.progress, 75.4 / 300.9, accuracy: 1e-6)
    XCTAssertEqual(normal.formatted, "01:15 / 05:00")
  }

  @MainActor
  func testAudioPlayerKvoObserversDoNotTrapWhenSignalledFromBackgroundQueue() {
    let player = AVPlayer()
    let participant = AVPlayerSessionParticipant(
      nodeId: "audio_08", stateStore: StateStore(), onTrigger: nil)
    participant.attach(player: player, allowsRemote: true)
    let obs = aetherObservePlayerTimeControlStatus(player) { _, _ in }
    defer { obs.invalidate() }

    let exp = expectation(description: "Background KVO mutation completes without MainActor trap")
    let box = UncheckedSendableBox(value: player)
    DispatchQueue.global(qos: .userInitiated).async {
      // Trigger KVO change notifications on a non-main queue, mirroring FigFilePlayer.
      box.value.willChangeValue(forKey: "timeControlStatus")
      box.value.didChangeValue(forKey: "timeControlStatus")
      box.value.willChangeValue(forKey: "externalPlaybackActive")
      box.value.didChangeValue(forKey: "externalPlaybackActive")
      exp.fulfill()
    }
    wait(for: [exp], timeout: 2.0)
  }

  /// Applies a screen with `children` under a box root and returns the kinds found in it.
  private func prewarmKinds(
    _ children: [Aetherux_Protocol_UINode], lookingFor wanted: MediaPrewarm.Kinds = .all
  ) throws -> MediaPrewarm.Kinds {
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    root.children = children
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    let viewport = AetherHostState()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: StateStore())
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    return MediaPrewarm.kinds(inTreeAt: vp, lookingFor: wanted)
  }

  private func mediaTestNode(
    _ id: String, _ type: Aetherux_Protocol_NodeType, custom: String = ""
  ) -> Aetherux_Protocol_UINode {
    var node = Aetherux_Protocol_UINode()
    node.id = id
    node.type = type
    node.customType = custom
    return node
  }

  func testMediaPrewarmFindsWebAndMediaNodesInTheTree() throws {
    var nested = mediaTestNode("stack", .stack)
    nested.children = [mediaTestNode("clip", .video)]
    XCTAssertEqual(try prewarmKinds([mediaTestNode("page", .html), nested]), .all)
    XCTAssertEqual(try prewarmKinds([mediaTestNode("t", .text)]), [])
    XCTAssertEqual(try prewarmKinds([mediaTestNode("a", .audio)]), .media)
    // A host component's name is not a node type: CUSTOM "Audio" is not media.
    XCTAssertEqual(try prewarmKinds([mediaTestNode("c", .custom, custom: "Audio")]), [])
    XCTAssertEqual(
      try prewarmKinds([mediaTestNode("page", .html), nested], lookingFor: .media), .media,
      "only the kinds asked for are reported")
  }

  func testMediaPrewarmStartsEachKindOnce() {
    let prewarm = MediaPrewarm.shared
    prewarm.resetForTesting()
    defer { prewarm.resetForTesting() }
    XCTAssertEqual(prewarm.claim(.media), .media)
    XCTAssertEqual(prewarm.claim(.all), .web)
    XCTAssertEqual(prewarm.claim(.all), [])
    XCTAssertEqual(prewarm.startedKinds, .all)
  }

  /// Applies a screen whose root stack holds [text]; returns the viewport and the text node.
  private func richTextScreen(_ text: Aetherux_Protocol_UINode) throws -> (
    AetherHostState, Int64, UpbNode
  ) {
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [text]
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "rich_text_screen"
    screen.root = root
    let viewport = AetherHostState()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: StateStore())
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    return (viewport, vp, upbFindById(vp: vp, id: text.id))
  }

  @MainActor
  func testRichTextIndicatorCutsTheTextAndKeepsItsRunAction() throws {
    var more = Aetherux_Protocol_StyledRun()
    more.startIndex = 1
    more.length = 4
    var expand = Aetherux_Protocol_Action()
    expand.trigger = "onTap"
    more.actions = [expand]
    var text = Aetherux_Protocol_UINode()
    text.id = "desc"
    text.type = .text
    text.textValue = String(repeating: "Lorem ipsum dolor sit amet ", count: 30)
    text.layoutStyle.textStyle.maxLines = 2
    text.truncationIndicator.text = "\u{2026}more"
    text.truncationIndicator.styledRuns = [more]
    let (viewport, vp, node) = try richTextScreen(text)
    XCTAssertTrue(isRichText(node: node, vp: vp))

    let model = RichTextModel.build(
      node: node, vp: vp, viewportState: viewport, layoutDirection: .leftToRight)
    #if canImport(UIKit)
      let view = RichTextUIView(frame: .zero)
    #elseif canImport(AppKit)
      let view = RichTextNSView(frame: .zero)
    #endif
    view.setModel(model)
    var dispatched: [(UInt32, [String])] = []
    view.dispatch = { ref, triggers in
      dispatched.append((ref, triggers))
      return true
    }
    let size = view.fit(width: 240)
    XCTAssertGreaterThan(size.height, 0)
    XCTAssertTrue(view.storage.string.hasSuffix("\u{2026}more"), view.storage.string)
    XCTAssertLessThan(view.storage.string.count, text.textValue.count)

    #if canImport(UIKit)
      let action = try XCTUnwrap(view.accessibilityCustomActions?.first { $0.name == "more" })
      XCTAssertTrue(action.actionHandler?(action) ?? false)
    #elseif canImport(AppKit)
      let action = try XCTUnwrap(view.accessibilityCustomActions()?.first { $0.name == "more" })
      XCTAssertTrue(action.handler?() ?? false)
    #endif
    XCTAssertEqual(dispatched.first?.0, PACKED_TEXT_SPAN_RUN_REF_INDICATOR | 0)
    XCTAssertEqual(
      node.runActions(vp: vp, runRef: PACKED_TEXT_SPAN_RUN_REF_INDICATOR).map(\.trigger), ["onTap"])
  }

  @MainActor
  func testRichTextRunAttributesAndAutoSize() throws {
    var tap = Aetherux_Protocol_StyledRun()
    tap.startIndex = 9
    tap.length = 4
    tap.backgroundColor = 0xFFFF_EE00
    tap.backgroundRadius = 4
    tap.underline = "solid"
    tap.decorationStyle = .wavy
    var onTap = Aetherux_Protocol_Action()
    onTap.trigger = "onTap"
    tap.actions = [onTap]
    var text = Aetherux_Protocol_UINode()
    text.id = "doc"
    text.type = .text
    text.textValue = "Read the docs"
    text.styledRuns = [tap]
    text.layoutStyle.textStyle.maxLines = 1
    text.layoutStyle.textStyle.autoSize.minFontSize.dp = 10
    text.layoutStyle.textStyle.autoSize.maxFontSize.dp = 13
    let (viewport, vp, node) = try richTextScreen(text)
    XCTAssertTrue(isRichText(node: node, vp: vp))
    XCTAssertEqual(aetherAutoSizeCandidates(node: node, vp: vp), [13, 12, 11, 10])

    let model = RichTextModel.build(
      node: node, vp: vp, viewportState: viewport, layoutDirection: .leftToRight)
    let attrs = model.text.attributes(at: 10, effectiveRange: nil)
    XCTAssertEqual((attrs[.aetherRunRef] as? NSNumber)?.uint32Value, 0)
    XCTAssertEqual(attrs[.aetherBackgroundRadius] as? CGFloat, 4)
    XCTAssertNotNil(attrs[.aetherWavy])
    XCTAssertNil(model.text.attributes(at: 2, effectiveRange: nil)[.aetherRunRef])

    #if canImport(UIKit)
      let view = RichTextUIView(frame: .zero)
    #elseif canImport(AppKit)
      let view = RichTextNSView(frame: .zero)
    #endif
    view.setModel(model)
    _ = view.fit(width: 400)
    let font = view.storage.attribute(.font, at: 0, effectiveRange: nil) as? PlatformFont
    XCTAssertEqual(font?.pointSize, 13, "the largest size fits one wide line")
  }

  func testStyledRunsAndCoalescedInlineTextChildrenExposePackedSpansAndAttributedString() throws {
    var codeRun = Aetherux_Protocol_StyledRun()
    codeRun.startIndex = 4
    codeRun.length = 10
    codeRun.monospace = true
    codeRun.semanticTag = .code

    var pRuns = Aetherux_Protocol_UINode()
    pRuns.id = "p_runs"
    pRuns.type = .text
    pRuns.semanticTag = .p
    pRuns.textValue = "Run git status now"
    pRuns.styledRuns = [codeRun]

    var cPrefix = Aetherux_Protocol_UINode()
    cPrefix.id = "c_prefix"
    cPrefix.type = .text
    cPrefix.textValue = "Status: "

    var cStrong = Aetherux_Protocol_UINode()
    cStrong.id = "c_strong"
    cStrong.type = .text
    cStrong.semanticTag = .strong
    cStrong.textValue = "Online"

    var pCoalesced = Aetherux_Protocol_UINode()
    pCoalesced.id = "p_coalesced"
    pCoalesced.type = .text
    pCoalesced.semanticTag = .p
    pCoalesced.children = [cPrefix, cStrong]

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [pRuns, pCoalesced]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "styled_runs_screen"
    screen.root = root

    let viewport = AetherHostState()
    let stateStore = StateStore()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let pRunsNode = upbFindById(vp: vp, id: "p_runs")
    XCTAssertNotEqual(pRunsNode.renderFlags(vp: vp) & RENDER_FLAG_TEXT_HAS_EXTRAS, 0)
    let pRunsSpans = pRunsNode.packedTextSpans(vp: vp)
    XCTAssertEqual(pRunsSpans.count, 1)
    XCTAssertEqual(pRunsSpans[0].startUtf16, 4)
    XCTAssertEqual(pRunsSpans[0].endUtf16, 14)
    XCTAssertNotEqual(
      pRunsSpans[0].styleFlags
        & (PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL),
      0)
    // ABI v2: the core packs 8 words per span, and `runRef` indexes `styled_runs`.
    XCTAssertEqual(PACKED_TEXT_SPAN_INTS, 8)
    XCTAssertEqual(pRunsSpans[0].runRef, 0)

    let attrRuns = buildAetherAttributedString(
      text: "Run git status now",
      spans: pRunsSpans,
      baseFontSize: 17.0,
      baseWeight: .regular,
      baseDesign: .default,
      baseItalic: false
    )
    XCTAssertEqual(String(attrRuns.characters), "Run git status now")
    XCTAssertEqual(attrRuns.runs.count, 3)

    let pCoalescedNode = upbFindById(vp: vp, id: "p_coalesced")
    XCTAssertNotEqual(pCoalescedNode.renderFlags(vp: vp) & RENDER_FLAG_TEXT_HAS_EXTRAS, 0)
    XCTAssertEqual(pCoalescedNode.coalescedText(vp: vp), "Status: Online")
    let pCoalescedSpans = pCoalescedNode.packedTextSpans(vp: vp)
    XCTAssertEqual(pCoalescedSpans.count, 1)
    XCTAssertEqual(pCoalescedSpans[0].startUtf16, 8)
    XCTAssertEqual(pCoalescedSpans[0].endUtf16, 14)
    XCTAssertNotEqual(pCoalescedSpans[0].styleFlags & PACKED_TEXT_SPAN_FLAG_BOLD, 0)
    XCTAssertEqual(pCoalescedSpans[0].runRef, PACKED_TEXT_SPAN_RUN_REF_NONE)
  }

  @MainActor
  func testM18AcceptLanguageAndRootDirectionAndDeviceLocale() throws {
    let origOverride = preferredLanguagesOverrideForTesting
    defer { preferredLanguagesOverrideForTesting = origOverride }

    // 1. Accept-Language header and deviceLocale canonicalize POSIX identifiers to BCP 47.
    preferredLanguagesOverrideForTesting = ["ar_EG", "en_US"]
    XCTAssertEqual(resolveDeviceLocaleTag(), "ar-EG")
    XCTAssertEqual(resolveAcceptLanguageHeader(), "ar-EG,en-US")

    var req = URLRequest(url: URL(string: "https://example.com/layout")!)
    LfhCache.shared.applyHeaders(to: &req)
    XCTAssertEqual(req.value(forHTTPHeaderField: "Accept-Language"), "ar-EG,en-US")

    let probeBox = M18EnvProbeBox()
    LegacyComponentRegistry.register(type: "m18_env_probe") { _, _, _ in
      AnyView(M18EnvProbeView(box: probeBox))
    }

    var probeNode = Aetherux_Protocol_UINode()
    probeNode.id = "probe"
    probeNode.type = .custom
    probeNode.customType = "m18_env_probe"

    var rootNode = Aetherux_Protocol_UINode()
    rootNode.id = "root"
    rootNode.type = .stack
    rootNode.children = [probeNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "m18_screen"
    screen.root = rootNode
    let screenBytes = TestLinker.link(screen)

    let vp = AetherHostState()
    let store = StateStore()

    // 2a. Legacy server response (no locale field): sys.locale falls back to sys.deviceLocale
    // in canonical BCP 47 ("ar-EG", never "ar_EG").
    var legacyResp = Aetherux_Protocol_LayoutResponse()
    legacyResp.visualTree = screenBytes
    try applySerializedLayout(
      bytes: try legacyResp.serializedData(), viewportState: vp, stateStore: store)

    // Host outer view in RTL (simulating an ar-EG host bundle) to verify AetherHost
    // overrides EnvironmentValues.layoutDirection from sys.dir rather than inheriting the host's.
    let canvasView = AetherHost(
      viewportState: vp,
      stateStore: store,
      trust: .hostOwned
    )
    .environment(\.layoutDirection, .rightToLeft)
    .frame(width: 360, height: 640)

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 360, height: 640),
      rootView: canvasView
    )
    defer { host.teardown() }
    host.layoutIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))

    XCTAssertEqual(store.getState(key: "sys.deviceLocale"), "ar-EG")
    XCTAssertEqual(store.getState(key: "sys.locale"), "ar-EG")

    // 2b. English-only app on an ar-EG device: server negotiates locale="en", dir=LTR.
    var englishResp = Aetherux_Protocol_LayoutResponse()
    englishResp.visualTree = screenBytes
    englishResp.locale = "en"
    englishResp.layoutDirection = .ltr
    try applySerializedLayout(
      bytes: try englishResp.serializedData(), viewportState: vp, stateStore: store)
    StateChangeDrain.drain(for: store).drainNow()
    host.layoutIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))

    XCTAssertEqual(store.getState(key: "sys.locale"), "en")
    XCTAssertEqual(store.getState(key: "sys.deviceLocale"), "ar-EG")
    XCTAssertEqual(store.getState(key: "sys.dir"), "ltr")
    XCTAssertEqual(probeBox.layoutDirection, .leftToRight)
    XCTAssertEqual(probeBox.localeIdentifier, "en")

    // 3. Arabic preference gives an RTL root.
    var arabicResp = Aetherux_Protocol_LayoutResponse()
    arabicResp.visualTree = screenBytes
    arabicResp.locale = "ar"
    arabicResp.layoutDirection = .rtl
    try applySerializedLayout(
      bytes: try arabicResp.serializedData(), viewportState: vp, stateStore: store)
    StateChangeDrain.drain(for: store).drainNow()
    host.layoutIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))

    XCTAssertEqual(store.getState(key: "sys.locale"), "ar")
    XCTAssertEqual(store.getState(key: "sys.deviceLocale"), "ar-EG")
    XCTAssertEqual(store.getState(key: "sys.dir"), "rtl")
    XCTAssertEqual(probeBox.layoutDirection, .rightToLeft)
    XCTAssertEqual(probeBox.localeIdentifier, "ar")
  }

  /// M2.3: Logical (`start`/`end`) and physical (`left`/`right`) padding, margin, inset, border
  /// sides, corner radius, text alignment, `LAYOUT_DIRECTION_AUTO`, and `mirror_in_rtl` resolve
  /// with CSS Logical Properties parity under both `.leftToRight` and `.rightToLeft`.
  @MainActor
  func testM23LogicalAndPhysicalBoxModelBorderCornerInsetTextAlignAutoDirAndMirrorInRtl() throws {
    func dp(_ v: Float) -> Aetherux_Protocol_DimensionValue {
      var d = Aetherux_Protocol_DimensionValue()
      d.dp = v
      return d
    }

    // 1. Logical padding & margin (`start` / `end`) keep `.leading` = `start`, `.trailing` = `end`
    // in both LTR and RTL because SwiftUI flips `.leading`/`.trailing` in RTL; physical `left` /
    // `right` swap `.leading` and `.trailing` in RTL so `left` stays on the physical left edge.
    var logicalBox = Aetherux_Protocol_UINode()
    logicalBox.id = "logical_box"
    logicalBox.type = .box
    logicalBox.layoutStyle.padding.start = dp(12)
    logicalBox.layoutStyle.padding.end = dp(28)
    logicalBox.layoutStyle.padding.top = dp(4)
    logicalBox.layoutStyle.padding.bottom = dp(8)
    logicalBox.layoutStyle.margin.start = dp(10)
    logicalBox.layoutStyle.margin.end = dp(20)
    logicalBox.layoutStyle.inset.start = dp(15)
    logicalBox.layoutStyle.inset.end = dp(35)
    logicalBox.layoutStyle.radius.topStart = dp(6)
    logicalBox.layoutStyle.radius.topEnd = dp(14)
    logicalBox.layoutStyle.radius.bottomStart = dp(18)
    logicalBox.layoutStyle.radius.bottomEnd = dp(22)
    var startBorder = Aetherux_Protocol_BorderSide()
    startBorder.widthDim = dp(3)
    startBorder.style = .solid
    startBorder.color.argb = 0xFFFF_0000
    var endBorder = Aetherux_Protocol_BorderSide()
    endBorder.widthDim = dp(5)
    endBorder.style = .dashed
    endBorder.color.argb = 0xFF00_FF00
    logicalBox.layoutStyle.borderSides.start = startBorder
    logicalBox.layoutStyle.borderSides.end = endBorder

    var physicalBox = Aetherux_Protocol_UINode()
    physicalBox.id = "physical_box"
    physicalBox.type = .box
    physicalBox.layoutStyle.padding.left = dp(12)
    physicalBox.layoutStyle.padding.right = dp(28)
    physicalBox.layoutStyle.margin.left = dp(10)
    physicalBox.layoutStyle.margin.right = dp(20)
    physicalBox.layoutStyle.inset.left = dp(15)
    physicalBox.layoutStyle.inset.right = dp(35)
    var leftBorder = Aetherux_Protocol_BorderSide()
    leftBorder.widthDim = dp(7)
    leftBorder.style = .solid
    leftBorder.color.argb = 0xFF00_00FF
    physicalBox.layoutStyle.borderSides.left = leftBorder

    // Uniform logical corner radius must be recognized as uniform by `cornerRadiusCgFloat`.
    var uniformLogicalRadiusBox = Aetherux_Protocol_UINode()
    uniformLogicalRadiusBox.id = "uniform_logical_radius"
    uniformLogicalRadiusBox.type = .box
    uniformLogicalRadiusBox.layoutStyle.radius.topLeft = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.topRight = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.bottomLeft = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.bottomRight = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.topStart = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.topEnd = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.bottomStart = dp(10)
    uniformLogicalRadiusBox.layoutStyle.radius.bottomEnd = dp(10)

    var nonUniformLogicalRadiusBox = uniformLogicalRadiusBox
    nonUniformLogicalRadiusBox.id = "non_uniform_logical_radius"
    nonUniformLogicalRadiusBox.layoutStyle.radius.topStart = dp(16)

    // 2. `LAYOUT_DIRECTION_AUTO` (code 3): first strong RTL character (Arabic/Hebrew) vs LTR
    // character, skipping children with explicit `dir="ltr"` / `dir="rtl"`.
    var autoArabicNode = Aetherux_Protocol_UINode()
    autoArabicNode.id = "auto_arabic"
    autoArabicNode.type = .text
    autoArabicNode.layoutStyle.layoutDirection = .auto
    autoArabicNode.textValue = "123 مرحبا World"

    var explicitRtlBadge = Aetherux_Protocol_UINode()
    explicitRtlBadge.id = "explicit_rtl_badge"
    explicitRtlBadge.type = .text
    explicitRtlBadge.layoutStyle.layoutDirection = .rtl
    explicitRtlBadge.textValue = "مرحبا"

    var englishBody = Aetherux_Protocol_UINode()
    englishBody.id = "english_body"
    englishBody.type = .text
    englishBody.textValue = "Hello after isolated RTL badge"

    var autoContainerSkippingExplicitChild = Aetherux_Protocol_UINode()
    autoContainerSkippingExplicitChild.id = "auto_skip_explicit"
    autoContainerSkippingExplicitChild.type = .stack
    autoContainerSkippingExplicitChild.layoutStyle.layoutDirection = .auto
    autoContainerSkippingExplicitChild.children = [explicitRtlBadge, englishBody]

    // 3. `mirror_in_rtl` image node.
    var mirroredIcon = Aetherux_Protocol_UINode()
    mirroredIcon.id = "mirrored_icon"
    mirroredIcon.type = .image
    mirroredIcon.mirrorInRtl = true
    mirroredIcon.layoutStyle.width = dp(24)
    mirroredIcon.layoutStyle.height = dp(24)

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.layoutStyle.layoutDirection = .rtl
    root.children = [
      logicalBox,
      physicalBox,
      uniformLogicalRadiusBox,
      nonUniformLogicalRadiusBox,
      autoArabicNode,
      autoContainerSkippingExplicitChild,
      mirroredIcon,
    ]

    try withArenaViewport(root) { viewportState, vp, stateStore in
      let logical = try XCTUnwrap(viewportState.findNodeById("logical_box"))
      let physical = try XCTUnwrap(viewportState.findNodeById("physical_box"))
      let uniformRad = try XCTUnwrap(viewportState.findNodeById("uniform_logical_radius"))
      let nonUniformRad = try XCTUnwrap(viewportState.findNodeById("non_uniform_logical_radius"))
      let autoArabic = try XCTUnwrap(viewportState.findNodeById("auto_arabic"))
      let autoSkip = try XCTUnwrap(viewportState.findNodeById("auto_skip_explicit"))
      let icon = try XCTUnwrap(viewportState.findNodeById("mirrored_icon"))

      // Logical padding & margin keep leading=start, trailing=end in both LTR and RTL.
      let logPadLtr = resolveNodeInsets(
        node: logical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false,
        layoutDirection: .leftToRight)
      let logPadRtl = resolveNodeInsets(
        node: logical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false,
        layoutDirection: .rightToLeft)
      XCTAssertEqual(logPadLtr.leading, 12)
      XCTAssertEqual(logPadLtr.trailing, 28)
      XCTAssertEqual(logPadRtl.leading, 12)
      XCTAssertEqual(logPadRtl.trailing, 28)

      let logMarginRtl = resolveNodeInsets(
        node: logical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: true,
        layoutDirection: .rightToLeft)
      XCTAssertEqual(logMarginRtl.leading, 10)
      XCTAssertEqual(logMarginRtl.trailing, 20)

      // Physical padding & margin flip leading/trailing in RTL so physical left stays on the left.
      let physPadLtr = resolveNodeInsets(
        node: physical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false,
        layoutDirection: .leftToRight)
      let physPadRtl = resolveNodeInsets(
        node: physical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false,
        layoutDirection: .rightToLeft)
      XCTAssertEqual(physPadLtr.leading, 12)
      XCTAssertEqual(physPadLtr.trailing, 28)
      XCTAssertEqual(physPadRtl.leading, 28)
      XCTAssertEqual(physPadRtl.trailing, 12)

      let physMarginRtl = resolveNodeInsets(
        node: physical, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: true,
        layoutDirection: .rightToLeft)
      XCTAssertEqual(physMarginRtl.leading, 20)
      XCTAssertEqual(physMarginRtl.trailing, 10)

      // Logical inset vs physical inset resolution in LTR and RTL.
      XCTAssertEqual(
        logical.effectiveInsetLeftCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .leftToRight), 15)
      XCTAssertEqual(
        logical.effectiveInsetRightCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .leftToRight), 35)
      XCTAssertEqual(
        logical.effectiveInsetLeftCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 35)
      XCTAssertEqual(
        logical.effectiveInsetRightCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 15)
      XCTAssertEqual(
        logical.effectiveInsetLeadingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 15)
      XCTAssertEqual(
        logical.effectiveInsetTrailingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 35)

      XCTAssertEqual(
        physical.effectiveInsetLeftCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 15)
      XCTAssertEqual(
        physical.effectiveInsetRightCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 35)
      XCTAssertEqual(
        physical.effectiveInsetLeadingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 35)
      XCTAssertEqual(
        physical.effectiveInsetTrailingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: .rightToLeft), 15)

      // Logical border sides flip physical left/right under RTL, while physical border sides stay put.
      let logSides = try XCTUnwrap(logical.borderSidesVal(vp: vp, viewportState: viewportState))
      XCTAssertEqual(logSides.effectiveLeft(layoutDirection: .leftToRight)?.width, 3)
      XCTAssertEqual(logSides.effectiveRight(layoutDirection: .leftToRight)?.width, 5)
      XCTAssertEqual(logSides.effectiveLeft(layoutDirection: .rightToLeft)?.width, 5)
      XCTAssertEqual(logSides.effectiveRight(layoutDirection: .rightToLeft)?.width, 3)

      let physSides = try XCTUnwrap(physical.borderSidesVal(vp: vp, viewportState: viewportState))
      XCTAssertEqual(physSides.effectiveLeft(layoutDirection: .leftToRight)?.width, 7)
      XCTAssertEqual(physSides.effectiveLeft(layoutDirection: .rightToLeft)?.width, 7)
      XCTAssertNil(physSides.effectiveRight(layoutDirection: .rightToLeft))

      // Corner radius: logical start/end corners and uniform vs non-uniform detection.
      XCTAssertEqual(logical.borderTopStartRadiusCgFloat(vp: vp, viewportState: viewportState), 6)
      XCTAssertEqual(logical.borderTopEndRadiusCgFloat(vp: vp, viewportState: viewportState), 14)
      XCTAssertEqual(
        logical.borderBottomStartRadiusCgFloat(vp: vp, viewportState: viewportState), 18)
      XCTAssertEqual(
        logical.borderBottomEndRadiusCgFloat(vp: vp, viewportState: viewportState), 22)
      XCTAssertEqual(uniformRad.cornerRadiusCgFloat(vp: vp, viewportState: viewportState), 10)
      XCTAssertNil(nonUniformRad.cornerRadiusCgFloat(vp: vp, viewportState: viewportState))

      // LAYOUT_DIRECTION_AUTO: Arabic first strong resolves to `.rightToLeft`; child with explicit
      // `dir="rtl"` is skipped so the container resolves from `"Hello..."` to `.leftToRight`.
      XCTAssertTrue(autoArabic.isAutoLayoutDirectionVal(vp: vp))
      XCTAssertEqual(autoArabic.layoutDirectionVal(vp: vp), .rightToLeft)
      XCTAssertTrue(autoSkip.isAutoLayoutDirectionVal(vp: vp))
      XCTAssertEqual(autoSkip.layoutDirectionVal(vp: vp), .leftToRight)

      // mirror_in_rtl accessor.
      XCTAssertTrue(icon.mirrorInRtlVal(vp: vp))
      XCTAssertFalse(logical.mirrorInRtlVal(vp: vp))

      // Host the full RTL screen in UIHostingController to verify the modifier chain & layout pass
      // execute cleanly in RTL.
      stateStore.setState(key: "sys.dir", value: "rtl")
      stateStore.setState(key: "sys.locale", value: "ar")
      let canvasView = AetherHost(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned
      )
      .frame(width: 360, height: 640)
      let host = TestWindowHost(
        frame: CGRect(x: 0, y: 0, width: 360, height: 640),
        rootView: canvasView
      )
      defer { host.teardown() }
      host.layoutIfNeeded()
    }

    // 4. Text alignment: logical `.start` / `.end` map to `.leading` / `.trailing` in both LTR and
    // RTL, whereas physical `.left` / `.right` flip in RTL so `.left` remains physically left.
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.start, layoutDirection: .leftToRight), .leading)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.start, layoutDirection: .rightToLeft), .leading)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.end, layoutDirection: .leftToRight), .trailing)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.end, layoutDirection: .rightToLeft), .trailing)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.left, layoutDirection: .leftToRight), .leading)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.left, layoutDirection: .rightToLeft), .trailing)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.right, layoutDirection: .leftToRight), .trailing)
    XCTAssertEqual(
      resolveSwiftUITextAlignment(.right, layoutDirection: .rightToLeft), .leading)

    // Packed typography `taCode`: 1=start, 2=end, 3=left, 4=right, 5=center.
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(1, layoutDirection: .rightToLeft), .leading)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(2, layoutDirection: .rightToLeft), .trailing)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(3, layoutDirection: .leftToRight), .leading)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(3, layoutDirection: .rightToLeft), .trailing)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(4, layoutDirection: .leftToRight), .trailing)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(4, layoutDirection: .rightToLeft), .leading)
    XCTAssertEqual(resolveSwiftUITextAlignmentCode(5, layoutDirection: .rightToLeft), .center)

    // 5. Box `alignSelf`: logical `start`/`end` remain `.topLeading`/`.topTrailing` in RTL,
    // whereas physical `left`/`right` flip so `left` stays on physical left in RTL.
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("top-start", layoutDirection: .rightToLeft), .topLeading)
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("top-end", layoutDirection: .rightToLeft), .topTrailing)
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("top-left", layoutDirection: .leftToRight), .topLeading)
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("top-left", layoutDirection: .rightToLeft), .topTrailing)
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("bottom-right", layoutDirection: .leftToRight),
      .bottomTrailing)
    XCTAssertEqual(
      AlignSelfModifier.boxAlignment("bottom-right", layoutDirection: .rightToLeft), .bottomLeading)
  }

  func testM32FoundationLocaleFormatterAndStateStoreNumberFormatting() throws {
    let formatter = FoundationLocaleFormatter.shared

    let enOpts = NumberFormatOptions(
      style: "decimal",
      currency: nil,
      currencyDisplay: nil,
      unit: nil,
      unitDisplay: nil,
      notation: nil,
      compactDisplay: nil,
      signDisplay: nil,
      useGrouping: nil,
      minimumIntegerDigits: nil,
      minimumFractionDigits: nil,
      maximumFractionDigits: nil,
      minimumSignificantDigits: nil,
      maximumSignificantDigits: nil,
      locale: "en-US"
    )
    XCTAssertEqual(formatter.formatNumber(value: 1_234_567.89, options: enOpts), "1,234,567.89")

    var usdOpts = enOpts
    usdOpts.style = "currency"
    usdOpts.currency = "USD"
    XCTAssertEqual(formatter.formatNumber(value: 42.5, options: usdOpts), "$42.50")

    var pctOpts = enOpts
    pctOpts.style = "percent"
    XCTAssertEqual(formatter.formatNumber(value: 0.42, options: pctOpts), "42%")

    var compactOpts = enOpts
    compactOpts.notation = "compact"
    XCTAssertEqual(formatter.formatNumber(value: 1500.0, options: compactOpts), "1.5K")

    var halfUpOpts = enOpts
    halfUpOpts.maximumFractionDigits = 1
    XCTAssertEqual(formatter.formatNumber(value: 1.25, options: halfUpOpts), "1.3")

    var deOpts = enOpts
    deOpts.locale = "de-DE"
    XCTAssertEqual(formatter.formatNumber(value: 1_234_567.89, options: deOpts), "1.234.567,89")

    var eurOpts = deOpts
    eurOpts.style = "currency"
    eurOpts.currency = "EUR"
    let eurFormatted = formatter.formatNumber(value: 42.5, options: eurOpts)
    XCTAssertTrue(eurFormatted.contains("42,50"))
    XCTAssertTrue(eurFormatted.contains("€"))

    var jaOpts = enOpts
    jaOpts.locale = "ja-JP"
    jaOpts.style = "currency"
    jaOpts.currency = "JPY"
    let jaFormatted = formatter.formatNumber(value: 1234.0, options: jaOpts)
    XCTAssertTrue(jaFormatted.contains("1,234"))

    var arOpts = enOpts
    arOpts.locale = "ar-EG"
    XCTAssertFalse(formatter.formatNumber(value: 1234.56, options: arOpts).isEmpty)

    // M3.5: Direct FoundationLocaleFormatter.formatDateTime across de-DE, ar, and ja
    let sampleTs = 1_711_542_600_000.0  // 2024-03-27T12:30:00Z
    let baseDateOpts = DateTimeFormatOptions(
      preset: "long_date",
      dateStyle: nil,
      timeStyle: nil,
      year: nil,
      month: nil,
      day: nil,
      weekday: nil,
      hour: nil,
      minute: nil,
      second: nil,
      hour12: nil,
      timeZone: nil,
      locale: "de-DE"
    )
    let deLongDate = formatter.formatDateTime(epochMs: sampleTs, options: baseDateOpts)
    XCTAssertTrue(deLongDate.contains("März"))
    XCTAssertTrue(deLongDate.contains("2024"))

    var jaDateOpts = baseDateOpts
    jaDateOpts.preset = "date"
    jaDateOpts.locale = "ja-JP"
    let jaDate = formatter.formatDateTime(epochMs: sampleTs, options: jaDateOpts)
    XCTAssertTrue(jaDate.contains("2024"))
    XCTAssertTrue(jaDate.contains("27"))

    var arDateOpts = baseDateOpts
    arDateOpts.preset = "date"
    arDateOpts.locale = "ar-EG"
    XCTAssertFalse(formatter.formatDateTime(epochMs: sampleTs, options: arDateOpts).isEmpty)

    var isoDateOpts = baseDateOpts
    isoDateOpts.preset = "iso"
    XCTAssertEqual(
      formatter.formatDateTime(epochMs: sampleTs, options: isoDateOpts),
      "2024-03-27T12:30:00.000Z"
    )

    var relOpts = baseDateOpts
    relOpts.preset = "relative"
    let deRel = formatter.formatDateTime(
      epochMs: Date().timeIntervalSince1970 * 1000.0 - 7_200_000.0,
      options: relOpts
    )
    XCTAssertTrue(deRel.contains("2"))

    // Verify StateStore + AotEngine Boa integration + bumpLocaleGeneration
    let store = StateStore()
    let engine = getOrCreateAotEngine(for: store)
    XCTAssertTrue(store.hasLocaleFormatter())
    store.setState(key: "sys.deviceLocale", value: "de-DE")
    try engine.loadJsBundle(
      bundleJs: """
        globalThis.runFormatProbe = function() {
          Aether.state.deFormatted = Aether.formatNumber(1234567.89);
          Aether.state.enCurrency = formatNumber(42.5, "currency:USD", { locale: "en-US" });
          Aether.state.fixedVal = toFixed(1.25, 1);
          Aether.state.deDate = Aether.formatDateTime(1711542600000, "long_date");
          Aether.state.jaDate = formatDateTime(1711542600000, "date", { locale: "ja-JP" });
          Aether.state.isoDate = formatDateTime(1711542600000, "iso");
        };
        """
    )
    _ = engine.evaluateScriptSandboxed(
      script: "runFormatProbe()",
      namespaceId: "default",
      isTrusted: true,
      allowedRpc: []
    )
    XCTAssertEqual(store.getState(key: "deFormatted"), "1.234.567,89")
    XCTAssertEqual(store.getState(key: "enCurrency"), "$42.50")
    XCTAssertEqual(store.getState(key: "fixedVal"), "1.3")
    XCTAssertTrue((store.getState(key: "deDate") ?? "").contains("März"))
    XCTAssertTrue((store.getState(key: "jaDate") ?? "").contains("2024"))
    XCTAssertEqual(store.getState(key: "isoDate"), "2024-03-27T12:30:00.000Z")

    _ = store.pollStateChanges()
    let gen1 = store.bumpLocaleGeneration()
    let gen2 = store.bumpLocaleGeneration()
    XCTAssertEqual(gen2, gen1 + 1)
    let changes = store.pollStateChanges()
    XCTAssertTrue(changes.contains(where: { $0.key == "sys.deviceLocale" }))
  }

  /// M4.4 — `COMMAND_TYPE_SET_LOCALE` and the `set_locale` `PluginCall` persist the chosen locale
  /// in `UserDefaults`, place it first in `resolveAcceptLanguageHeader()`, leave
  /// `resolveDeviceLocaleTag()` (`sys.deviceLocale`) as the OS device locale, clear
  /// `ResourceCacheManager`, and trigger a refetch of the current route; an empty locale clears
  /// the saved override.
  func testM44SetLocaleCommandAndPluginCallUpdateSavedLocaleAndRefetch() throws {
    let prevOverride = preferredLanguagesOverrideForTesting
    let prevSaved = UserDefaults.standard.string(forKey: kAetherSavedLocaleDefaultsKey)
    ResourceCacheManager.shared.clear()
    defer {
      preferredLanguagesOverrideForTesting = prevOverride
      setSavedAppLocale(prevSaved)
      ResourceCacheManager.shared.clear()
    }

    preferredLanguagesOverrideForTesting = ["en_US", "fr_FR"]
    setSavedAppLocale(nil)
    XCTAssertNil(savedAppLocale())
    XCTAssertEqual(resolveAcceptLanguageHeader(), "en-US,fr-FR")
    XCTAssertEqual(resolveDeviceLocaleTag(), "en-US")

    final class NavSpy: NavigationListener, @unchecked Sendable {
      var navigations: [(url: String, replace: Bool)] = []
      func onNavigate(url: String, replace: Bool) {
        navigations.append((url: url, replace: replace))
      }
      func onPop() {}
      func onTitleChanged(title: String) {}
    }

    let store = StateStore()
    store.setState(key: "sys.current_route", value: "/settings")
    store.setState(key: "chosenLang", value: "ja-JP")
    ResourceCacheManager.shared.set(
      resourceId: "prefetch:/settings",
      url: "/settings",
      contentType: "application/x-protobuf",
      body: Data([1, 2, 3])
    )
    XCTAssertNotNil(ResourceCacheManager.shared.get(resourceId: "prefetch:/settings"))
    let navSpy = NavSpy()

    // 1. Static `COMMAND_TYPE_SET_LOCALE` with `ar_EG` (canonicalizes to `ar-EG`).
    var setCmd = Aetherux_Protocol_Command()
    setCmd.type = .setLocale
    var slp = Aetherux_Protocol_SetLocaleParams()
    slp.locale = "ar_EG"
    setCmd.setLocaleParams = slp
    handleProtoCommand(
      setCmd,
      stateStore: store,
      navigationListener: navSpy
    )
    XCTAssertEqual(savedAppLocale(), "ar-EG")
    XCTAssertEqual(resolveAcceptLanguageHeader(), "ar-EG,en-US,fr-FR")
    XCTAssertEqual(resolveDeviceLocaleTag(), "en-US")
    XCTAssertNil(ResourceCacheManager.shared.get(resourceId: "prefetch:/settings"))
    XCTAssertEqual(navSpy.navigations.count, 1)
    XCTAssertEqual(navSpy.navigations.last?.url, "/settings")
    XCTAssertEqual(navSpy.navigations.last?.replace, true)
    // Published right away, before the reload (STATE_SEMANTICS.md §24), as on Android.
    XCTAssertEqual(store.getState(key: "sys.locale"), "ar-EG")
    XCTAssertEqual(store.getState(key: "sys.dir"), "rtl")

    // 2. Dynamic `locale_expr` reading `chosenLang` from `StateStore`.
    var exprCmd = Aetherux_Protocol_Command()
    exprCmd.type = .setLocale
    var exprParams = Aetherux_Protocol_SetLocaleParams()
    var identExpr = Google_Api_Expr_V1alpha1_Expr()
    identExpr.identExpr.name = "chosenLang"
    exprParams.localeExpr = identExpr
    exprCmd.setLocaleParams = exprParams
    handleProtoCommand(
      exprCmd,
      stateStore: store,
      navigationListener: navSpy
    )
    XCTAssertEqual(savedAppLocale(), "ja-JP")
    XCTAssertEqual(resolveAcceptLanguageHeader(), "ja-JP,en-US,fr-FR")
    XCTAssertEqual(navSpy.navigations.count, 2)
    XCTAssertEqual(store.getState(key: "sys.locale"), "ja-JP")
    XCTAssertEqual(store.getState(key: "sys.dir"), "ltr")

    // 3. Invalid BCP 47 tag is rejected without mutating saved locale or navigating.
    var badCmd = Aetherux_Protocol_Command()
    badCmd.type = .setLocale
    var badParams = Aetherux_Protocol_SetLocaleParams()
    badParams.locale = "not a valid tag; Path=/"
    badCmd.setLocaleParams = badParams
    handleProtoCommand(
      badCmd,
      stateStore: store,
      navigationListener: navSpy
    )
    XCTAssertEqual(savedAppLocale(), "ja-JP")
    XCTAssertEqual(navSpy.navigations.count, 2)
    XCTAssertEqual(store.getState(key: "sys.locale"), "ja-JP")

    // 4. `PluginCall` `.setLocale` with `"fr-FR"` deduplicates and moves `fr-FR` to front.
    let engine = getOrCreateAotEngine(for: store)
    var pluginCall = Aetherux_Protocol_PluginCall()
    var pluginSlp = Aetherux_Protocol_SetLocaleParams()
    pluginSlp.locale = "fr-FR"
    pluginCall.setLocale = pluginSlp
    dispatchNativePluginCall(
      call: pluginCall,
      engine: engine,
      trust: RouteTrust(isTrusted: true, currentRoute: "/settings"),
      stateStore: store,
      navigationListener: navSpy
    )
    XCTAssertEqual(savedAppLocale(), "fr-FR")
    XCTAssertEqual(resolveAcceptLanguageHeader(), "fr-FR,en-US")
    XCTAssertEqual(navSpy.navigations.count, 3)

    // 5. Empty locale clears the saved override.
    var clearCmd = Aetherux_Protocol_Command()
    clearCmd.type = .setLocale
    clearCmd.setLocaleParams = Aetherux_Protocol_SetLocaleParams()
    handleProtoCommand(
      clearCmd,
      stateStore: store,
      navigationListener: navSpy
    )
    XCTAssertNil(savedAppLocale())
    XCTAssertEqual(resolveAcceptLanguageHeader(), "en-US,fr-FR")
    XCTAssertEqual(navSpy.navigations.count, 4)
    // A reset publishes the device locale.
    XCTAssertEqual(store.getState(key: "sys.locale"), "en-US")
    XCTAssertEqual(store.getState(key: "sys.dir"), "ltr")
  }

  func testCanvas2DAndAnimatedSvgRenderViaAe2dDisplayList() throws {
    let vp = AetherHostState()
    let store = StateStore()

    func constDouble(_ v: Double) -> Google_Api_Expr_V1alpha1_Expr {
      var e = Google_Api_Expr_V1alpha1_Expr()
      e.constExpr.doubleValue = v
      return e
    }
    func constStr(_ s: String) -> Google_Api_Expr_V1alpha1_Expr {
      var e = Google_Api_Expr_V1alpha1_Expr()
      e.constExpr.stringValue = s
      return e
    }

    var canvasNode = Aetherux_Protocol_UINode()
    canvasNode.id = "canvas_2d"
    canvasNode.type = .canvas
    canvasNode.canvas2D.width = constDouble(200.0)
    canvasNode.canvas2D.height = constDouble(100.0)
    canvasNode.canvas2D.animate = false
    canvasNode.canvas2D.drawFn = "drawTestCanvas"

    var animEl = Aetherux_Protocol_SvgElement()
    animEl.type = .animate
    animEl.attributeName = "r"
    animEl.values = ["10", "40"]
    animEl.durMs = 1000
    animEl.repeatCount = -1.0

    var circleEl = Aetherux_Protocol_SvgElement()
    circleEl.type = .circle
    circleEl.cx = constDouble(50.0)
    circleEl.cy = constDouble(50.0)
    circleEl.r = constDouble(20.0)
    circleEl.fill = constStr("#ff0000")
    circleEl.children = [animEl]

    var svgNode = Aetherux_Protocol_UINode()
    svgNode.id = "svg_anim"
    svgNode.type = .svg
    svgNode.svgElement.type = .svg
    svgNode.svgElement.viewBox = "0 0 100 100"
    svgNode.svgElement.animate = true
    svgNode.svgElement.children = [circleEl]

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [canvasNode, svgNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "canvas_svg_test"
    screen.scriptModule =
      "function drawTestCanvas(ctx, f) { ctx.fillStyle = '#00ff00'; ctx.fillRect(10, 10, 80, 40); }"
    screen.root = root

    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: vp, stateStore: store)

    let vpHandle = vp.getRawPointerOrZero()
    guard let upbCanvas = vp.findNodeById("canvas_2d") else {
      XCTFail("Expected canvas_2d node in viewport")
      return
    }
    let canvasInfo = upbCanvas.canvas2DInfo(vp: vpHandle)
    XCTAssertEqual(canvasInfo.width, 200.0, accuracy: 0.01)
    XCTAssertEqual(canvasInfo.height, 100.0, accuracy: 0.01)

    guard
      let canvasAe2d = upbCanvas.evalCanvasDisplayList(
        vp: vpHandle,
        width: 200.0,
        height: 100.0,
        dpr: 1.0,
        tSec: 0.0,
        dtSec: 0.016,
        pointerX: 0.0,
        pointerY: 0.0,
        pointerDown: false,
        isTrusted: true
      )
    else {
      XCTFail("Expected non-nil AE2D display list from evalCanvasDisplayList")
      return
    }
    XCTAssertGreaterThan(canvasAe2d.count, 12)

    guard let upbSvg = vp.findNodeById("svg_anim") else {
      XCTFail("Expected svg_anim node in viewport")
      return
    }
    let svgInfo = upbSvg.svgAnimationInfo(vp: vpHandle)
    XCTAssertTrue(svgInfo.isAnimated)

    let svgT0 = upbSvg.evalSvgDisplayList(
      vp: vpHandle, targetWidth: 100.0, targetHeight: 100.0, tSec: 0.0, dtSec: 0.016,
      pointerX: 0.0, pointerY: 0.0, pointerDown: false)
    let svgTHalf = upbSvg.evalSvgDisplayList(
      vp: vpHandle, targetWidth: 100.0, targetHeight: 100.0, tSec: 0.5, dtSec: 0.016,
      pointerX: 0.0, pointerY: 0.0, pointerDown: false)
    XCTAssertNotNil(svgT0)
    XCTAssertNotNil(svgTHalf)
    XCTAssertNotEqual(svgT0, svgTHalf)
  }

  @MainActor
  func testNodeAccessibilityModifierSpeechLanguageTagging() {
    let modWithLang = NodeAccessibilityModifier(
      label: "Fermer",
      stateText: "Ferme la boîte de dialogue",
      traits: [.isButton],
      isHidden: false,
      isContainer: false,
      announcesOnAppear: true,
      isInert: false,
      testId: "close_btn",
      languageTag: "fr-FR"
    )
    #if canImport(UIKit)
      if let attrPayload = modWithLang.localizedAnnouncementPayload("Fermer") as? NSAttributedString
      {
        XCTAssertEqual(attrPayload.string, "Fermer")
        let langAttr =
          attrPayload.attribute(.accessibilitySpeechLanguage, at: 0, effectiveRange: nil) as? String
        XCTAssertEqual(langAttr, "fr-FR")
      } else {
        XCTFail("Expected NSAttributedString announcement payload when languageTag is set")
      }
    #else
      XCTAssertEqual(modWithLang.localizedAnnouncementPayload("Fermer") as? String, "Fermer")
    #endif

    let modWithoutLang = NodeAccessibilityModifier(
      label: "Close",
      stateText: "",
      traits: [.isButton],
      isHidden: false,
      isContainer: false,
      announcesOnAppear: true,
      isInert: false,
      testId: "close_btn"
    )
    XCTAssertEqual(modWithoutLang.localizedAnnouncementPayload("Close") as? String, "Close")
  }

  func testNativeViewPropsScalarsAndStructuredValues() {
    let p = NativeViewProps([
      "n": " 1.5 ",
      "i": "3",
      "t": "true",
      "f": "0",
      "s": "hi",
      "bad": "NaN",
      "overrides":
        ##"[{"keyPath":["Heart","**"],"property":"color","value":"#FF0000"},{"value":12.5}]"##,
      "obj": ##"{"a":{"b":[true,null,-2e1]},"s":"x\"y"}"##,
      "broken": "[1, 2",
    ])
    XCTAssertEqual(p.number("n"), 1.5)
    XCTAssertEqual(p.int("i"), 3)
    XCTAssertEqual(p.bool("t"), true)
    XCTAssertEqual(p.bool("f"), false)
    XCTAssertNil(p.bool("s"))
    XCTAssertEqual(p.string("s"), "hi")
    XCTAssertNil(p.number("bad"))
    XCTAssertNil(p.number("missing"))
    XCTAssertTrue(p.has("s"))

    let list = p.list("overrides")
    XCTAssertEqual(list?.count, 2)
    let first = list?.first as? [String: Any]
    XCTAssertEqual(first?["keyPath"] as? [String], ["Heart", "**"])
    XCTAssertEqual(first?["property"] as? String, "color")

    let obj = p.object("obj")
    XCTAssertEqual(obj?["s"] as? String, #"x"y"#)
    XCTAssertNil(p.json("broken"))
    XCTAssertNil(p.list("obj"))
  }

  @MainActor
  func testNativeMapViewNotBuiltInAndUnregisteredNativeViewRendersFallback() throws {
    // NativeMapView is a manifest-driven native view (@aether/maps), not a built-in default in
    // ComponentRegistry.
    XCTAssertNil(ComponentRegistry.shared.get(type: "NativeMapView"))

    let probeBox = NativeViewFallbackProbeBox()
    LegacyComponentRegistry.register(type: "native_view_fallback_probe") { _, _, _ in
      AnyView(NativeViewFallbackProbeView(box: probeBox))
    }

    var fbProbe = Aetherux_Protocol_UINode()
    fbProbe.id = "map_fb_probe"
    fbProbe.type = .custom
    fbProbe.customType = "native_view_fallback_probe"

    var fbNode = Aetherux_Protocol_UINode()
    fbNode.id = "map_fb"
    fbNode.type = .fallback
    fbNode.children = [fbProbe]

    var mapNode = Aetherux_Protocol_UINode()
    mapNode.id = "map_node"
    mapNode.type = .nativeView
    mapNode.customType = "NativeMapView"
    mapNode.children = [fbNode]

    var rootNode = Aetherux_Protocol_UINode()
    rootNode.id = "root_stack"
    rootNode.type = .stack
    rootNode.children = [mapNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "native_map_fallback_screen"
    screen.root = rootNode
    let screenBytes = TestLinker.link(screen)

    let vp = AetherHostState()
    let store = StateStore()
    var resp = Aetherux_Protocol_LayoutResponse()
    resp.visualTree = screenBytes
    try applySerializedLayout(
      bytes: try resp.serializedData(), viewportState: vp, stateStore: store)

    let canvasView = AetherHost(viewportState: vp, stateStore: store, trust: .hostOwned)
    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 320, height: 240),
      rootView: canvasView
    )
    host.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    host.teardown()

    XCTAssertTrue(
      probeBox.rendered,
      "Expected unregistered NativeMapView to render its fallback child"
    )
  }

  func testDynamicAttributedCommandRunExposesAccessibilityAction() throws {
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "__ae_attributed"
    binding.ast.identExpr.name = "bio"

    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "attr_text"
    textNode.type = .text
    textNode.stateBindings = [binding]

    var rootNode = Aetherux_Protocol_UINode()
    rootNode.id = "root"
    rootNode.type = .stack
    rootNode.children = [textNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "attr_cmd_screen"
    screen.root = rootNode

    let viewport = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(
      key: "bio",
      value: #"{"t":"Hello @alice","r":[{"s":6,"l":6,"cmd":"tap_alice"}]}"#
    )
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let node = upbFindById(vp: vp, id: "attr_text")
    XCTAssertEqual(node.textValue(vp: vp), "Hello @alice")
    let spans = node.packedTextSpans(vp: vp)
    XCTAssertTrue(packedSpansHaveActions(spans))
    let labels = fastTextRunActionLabels(vp: vp, handle: node.handle, text: node.textValue(vp: vp))
    XCTAssertEqual(labels.count, 1)
    XCTAssertEqual(labels.first?.0, 0)
    XCTAssertEqual(labels.first?.1, "@alice")
  }
}

/// Pure policies behind the Phase 3 typed fields (canvas pacing, image fetch options, embeds,
/// overscan, cited sources, link relations); the Android twins are in
/// ComponentRegistryMediaAndScrollTest.kt.
final class TypedFieldPolicyTests: XCTestCase {
  func testCanvasFramePacingCapsAtTargetFps() {
    XCTAssertNil(Canvas2DFramePacing.minimumInterval(targetFps: 0))
    XCTAssertEqual(
      Canvas2DFramePacing.minimumInterval(targetFps: 30)!, 1.0 / 30.0, accuracy: 1e-9)
    XCTAssertEqual(
      Canvas2DFramePacing.minimumInterval(targetFps: 120)!, 1.0 / 120.0, accuracy: 1e-9)
  }

  func testCanvasWatchKeysNarrowStillRedraws() {
    let watch = ["particleCount", "state.gravity"]
    XCTAssertTrue(Canvas2DFramePacing.watchesKey(watch, changedKey: "particleCount"))
    XCTAssertTrue(Canvas2DFramePacing.watchesKey(watch, changedKey: "state.particleCount"))
    XCTAssertTrue(Canvas2DFramePacing.watchesKey(watch, changedKey: "gravity"))
    XCTAssertTrue(Canvas2DFramePacing.watchesKey(["sim"], changedKey: "sim.speed"))
    XCTAssertTrue(Canvas2DFramePacing.watchesKey(["sim.speed"], changedKey: "sim"))
    XCTAssertFalse(Canvas2DFramePacing.watchesKey(watch, changedKey: "title"))
    XCTAssertFalse(Canvas2DFramePacing.watchesKey(["sim"], changedKey: "simulation"))
    XCTAssertTrue(Canvas2DFramePacing.watchesKey([], changedKey: "anything"))
  }

  func testReferrerPolicyFollowsTheSpec() {
    let page = "https://app.example/feed/today?tab=2#top"
    let sameOrigin = "https://app.example/img/a.png"
    let crossOrigin = "https://cdn.example/a.png"
    let downgrade = "http://cdn.example/a.png"
    func ref(_ policy: Int32, _ target: String) -> String? {
      ReferrerPolicies.referrer(policy: policy, source: page, target: target)
    }
    let full = "https://app.example/feed/today?tab=2"
    let origin = "https://app.example/"
    for p in [ReferrerPolicyCode.unspecified, ReferrerPolicyCode.strictOriginWhenCrossOrigin] {
      XCTAssertEqual(ref(p, sameOrigin), full)
      XCTAssertEqual(ref(p, crossOrigin), origin)
      XCTAssertNil(ref(p, downgrade))
    }
    XCTAssertNil(ref(ReferrerPolicyCode.noReferrer, sameOrigin))
    XCTAssertEqual(ref(ReferrerPolicyCode.noReferrerWhenDowngrade, crossOrigin), full)
    XCTAssertNil(ref(ReferrerPolicyCode.noReferrerWhenDowngrade, downgrade))
    XCTAssertEqual(ref(ReferrerPolicyCode.origin, sameOrigin), origin)
    XCTAssertEqual(ref(ReferrerPolicyCode.origin, downgrade), origin)
    XCTAssertEqual(ref(ReferrerPolicyCode.originWhenCrossOrigin, sameOrigin), full)
    XCTAssertEqual(ref(ReferrerPolicyCode.originWhenCrossOrigin, crossOrigin), origin)
    XCTAssertEqual(ref(ReferrerPolicyCode.sameOrigin, sameOrigin), full)
    XCTAssertNil(ref(ReferrerPolicyCode.sameOrigin, crossOrigin))
    XCTAssertEqual(ref(ReferrerPolicyCode.strictOrigin, crossOrigin), origin)
    XCTAssertNil(ref(ReferrerPolicyCode.strictOrigin, downgrade))
    XCTAssertEqual(ref(ReferrerPolicyCode.unsafeUrl, downgrade), full)
    XCTAssertNil(
      ReferrerPolicies.referrer(policy: ReferrerPolicyCode.unsafeUrl, source: nil, target: page))
    XCTAssertNil(
      ReferrerPolicies.referrer(
        policy: ReferrerPolicyCode.unsafeUrl, source: "asset://x", target: crossOrigin))
    XCTAssertEqual(
      ReferrerPolicies.referrer(
        policy: ReferrerPolicyCode.origin, source: "http://dev:8080/a", target: crossOrigin),
      "http://dev:8080/")
    XCTAssertEqual(
      ReferrerPolicies.referrer(
        policy: ReferrerPolicyCode.strictOrigin, source: page, target: "http://localhost/a"),
      origin)
  }

  func testImageCredentialsFollowCrossOriginMode() {
    let app = "https://app.example"
    func asks(_ mode: Int32, _ url: String) -> Bool {
      ImageFetchPolicy.requestsCredentials(crossOriginMode: mode, target: url, appBaseUrl: app)
    }
    XCTAssertFalse(asks(0, "https://app.example/a.png"))
    XCTAssertTrue(asks(CrossOriginModeCode.anonymous, "https://app.example/a.png"))
    XCTAssertFalse(asks(CrossOriginModeCode.anonymous, "https://cdn.example/a.png"))
    XCTAssertTrue(asks(CrossOriginModeCode.useCredentials, "https://cdn.example/a.png"))
    XCTAssertFalse(
      ImageFetchPolicy.requestsCredentials(
        crossOriginMode: CrossOriginModeCode.anonymous, target: "https://a/b", appBaseUrl: nil))
  }

  func testImageFetchPriorityMapsToTaskPriorities() {
    XCTAssertEqual(
      ImageFetchPriority.taskPriority(FetchPriorityCode.high), URLSessionTask.highPriority)
    XCTAssertEqual(
      ImageFetchPriority.taskPriority(FetchPriorityCode.low), URLSessionTask.lowPriority)
    XCTAssertEqual(ImageFetchPriority.taskPriority(0), URLSessionTask.defaultPriority)
    XCTAssertEqual(ImageFetchPriority.downloadPriority(FetchPriorityCode.high, lazy: true), .high)
    XCTAssertEqual(
      ImageFetchPriority.downloadPriority(FetchPriorityCode.low, lazy: false), .utility)
    XCTAssertEqual(ImageFetchPriority.downloadPriority(0, lazy: false), .userInitiated)
    XCTAssertEqual(ImageFetchPriority.downloadPriority(0, lazy: true), .utility)
  }

  func testImageRequestCarriesThePolicysReferrer() async {
    let options = ImageFetchOptions(
      referrerPolicy: ReferrerPolicyCode.unsafeUrl,
      trust: RouteTrust(isTrusted: true, currentRoute: "https://app.example/feed"))
    let (request, credentialHeaders) = await CachedImage.imageRequest(
      url: URL(string: "https://cdn.example/a.png")!, options: options, wantsCredentials: false)
    XCTAssertEqual(request.value(forHTTPHeaderField: "Referer"), "https://app.example/feed")
    XCTAssertTrue(credentialHeaders.isEmpty)
    let (plain, _) = await CachedImage.imageRequest(
      url: URL(string: "https://cdn.example/a.png")!, options: .default, wantsCredentials: false)
    XCTAssertNil(plain.value(forHTTPHeaderField: "Referer"))
  }

  func testEmbedParamsScriptPostsValidJsonOnly() {
    XCTAssertNil(embedParamsScript(""))
    XCTAssertNil(embedParamsScript("{not json"))
    let script = embedParamsScript(" {\"theme\":\"dark\",\"diagnostics\":[1,2]} ")
    XCTAssertNotNil(script)
    XCTAssertTrue(script!.hasPrefix("window.postMessage({type:'aether:params',params:{"))
    XCTAssertTrue(script!.contains("\"theme\":\"dark\""))
    XCTAssertTrue(script!.contains("\"diagnostics\":[1,2]"))
    XCTAssertTrue(script!.hasSuffix("},'*');"))
    XCTAssertEqual(
      embedParamsScript("42"), "window.postMessage({type:'aether:params',params:42},'*');")
    XCTAssertFalse(embedParamsScript("\"a\u{2028}b\"")!.contains("\u{2028}"))
  }

  func testOverscanWidensPrefetchAndLookahead() {
    XCTAssertEqual(overscanLookahead(4, overscanRows: 0), 4)
    XCTAssertEqual(overscanLookahead(4, overscanRows: 10), 10)
    // No overscan: only the items ahead.
    XCTAssertEqual(lazyPrefetchIndices(index: 5, ahead: 2, overscanRows: 0, itemCount: 20), [6, 7])
    // Overscan rows on each side, the item itself excluded, clamped to the list.
    XCTAssertEqual(
      lazyPrefetchIndices(index: 5, ahead: 0, overscanRows: 2, itemCount: 20), [3, 4, 6, 7])
    XCTAssertEqual(
      lazyPrefetchIndices(index: 1, ahead: 1, overscanRows: 3, itemCount: 4), [0, 2, 3])
    XCTAssertEqual(lazyPrefetchIndices(index: 9, ahead: 3, overscanRows: 0, itemCount: 4), [])
  }

  func testCiteSourceTargetIsHttpAndTrustGated() {
    XCTAssertEqual(
      citeSourceTarget(" https://src.example/q ", isTrusted: true), "https://src.example/q")
    XCTAssertNil(citeSourceTarget("javascript:alert(1)", isTrusted: true))
    XCTAssertNil(citeSourceTarget("/relative", isTrusted: true))
    XCTAssertNil(citeSourceTarget("", isTrusted: true))
    XCTAssertEqual(citeSourceTarget("http://src.example", isTrusted: false), "http://src.example")
    // The untrusted destination block list applies.
    XCTAssertNil(citeSourceTarget("http://src.example/admin", isTrusted: false))
  }

  func testLinkRelationsOpenExternalLinksOutsideTheApp() {
    XCTAssertEqual(LinkRelations.tokens(" NoOpener\tnoreferrer "), ["noopener", "noreferrer"])
    XCTAssertTrue(LinkRelations.opensExternally(rel: "external", url: "https://x.example"))
    XCTAssertFalse(LinkRelations.opensExternally(rel: "external", url: "/in-app"))
    XCTAssertFalse(LinkRelations.opensExternally(rel: "nofollow", url: "https://x.example"))
    XCTAssertTrue(LinkRelations.opensInSeparateContext(rel: "noreferrer"))
    XCTAssertFalse(LinkRelations.opensInSeparateContext(rel: "external"))
    let inApp = TypedLinkNavigation(
      url: "https://x.example/a", targetContext: .unspecified, replacesHistoryEntry: false,
      downloadFilename: nil, prefetchStrategy: .hover)
    XCTAssertFalse(inApp.opensExternally)
    XCTAssertTrue(LinkRelations.applying("external noopener", to: inApp).opensExternally)
    XCTAssertFalse(LinkRelations.applying("noopener", to: inApp).opensExternally)
  }

  @MainActor
  func testHtmlImageLongPressSanitizesUrlAndDispatchesEventWithUserActivation() throws {
    XCTAssertTrue(WebViewCoordinator.isAllowedImageLongPressSource("/api/gmail/attachment?id=7"))
    XCTAssertTrue(WebViewCoordinator.isAllowedImageLongPressSource("https://cdn.example/img.png"))
    XCTAssertTrue(WebViewCoordinator.isAllowedImageLongPressSource("data:image/png;base64,AAAA"))
    XCTAssertFalse(WebViewCoordinator.isAllowedImageLongPressSource("javascript:alert(1)"))
    XCTAssertFalse(WebViewCoordinator.isAllowedImageLongPressSource("file:///etc/passwd"))
    XCTAssertFalse(WebViewCoordinator.isAllowedImageLongPressSource("data:text/html,hi"))
    XCTAssertFalse(WebViewCoordinator.isAllowedImageLongPressSource(""))

    let parsed = WebViewCoordinator.parseImageHitResult([
      "src": " /api/gmail/attachment?id=7 ",
      "alt": "Boarding Pass",
    ])
    XCTAssertEqual(parsed?.src, "/api/gmail/attachment?id=7")
    XCTAssertEqual(parsed?.alt, "Boarding Pass")
    XCTAssertNil(WebViewCoordinator.parseImageHitResult(["src": "file:///etc/passwd", "alt": "bad"]))
    XCTAssertTrue(UserActivation.gestureTriggers.contains("onImageLongPress"))

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "html_image_lp_test"
    var root = Aetherux_Protocol_UINode()
    root.id = "mail_html"
    root.type = .html
    root.htmlSource = "<img src=\"/api/gmail/attachment?id=7\" alt=\"Boarding Pass\" />"

    var act = Aetherux_Protocol_Action()
    act.trigger = "onImageLongPress"

    var setSrc = Aetherux_Protocol_Command()
    setSrc.type = .setState
    setSrc.setStateParams.key = "picked_src"
    var srcSelect = Google_Api_Expr_V1alpha1_Expr.Select()
    var srcIdent = Google_Api_Expr_V1alpha1_Expr()
    srcIdent.identExpr.name = "$event"
    srcSelect.operand = srcIdent
    srcSelect.field = "src"
    setSrc.setStateParams.valueExpr.selectExpr = srcSelect

    var setAlt = Aetherux_Protocol_Command()
    setAlt.type = .setState
    setAlt.setStateParams.key = "picked_alt"
    var altSelect = Google_Api_Expr_V1alpha1_Expr.Select()
    var altIdent = Google_Api_Expr_V1alpha1_Expr()
    altIdent.identExpr.name = "$event"
    altSelect.operand = altIdent
    altSelect.field = "alt"
    setAlt.setStateParams.valueExpr.selectExpr = altSelect

    act.commands = [setSrc, setAlt]
    root.actions = [act]
    screen.root = root

    let stateStore = StateStore()
    let viewportState = AetherHostState()
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewportState,
      stateStore: stateStore
    )
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let htmlNode = try XCTUnwrap(viewportState.findNodeById("mail_html"))
    let ctx = SwiftUIComponentContext(
      stateStore: stateStore,
      navigationListener: nil,
      layoutCache: nil,
      activeNamespace: "global",
      viewportState: viewportState,
      vp: vp,
      parent: nil,
      trust: .hostOwned
    )

    dispatchHtmlImageLongPress(
      node: htmlNode,
      nodeId: "mail_html",
      context: ctx,
      src: "/api/gmail/attachment?id=7",
      alt: "Boarding Pass"
    )
    XCTAssertEqual(stateStore.getState(key: "picked_src"), "/api/gmail/attachment?id=7")
    XCTAssertEqual(stateStore.getState(key: "picked_alt"), "Boarding Pass")
    XCTAssertTrue(UserActivation.shared.isActive(for: stateStore))

    // Unsafe URLs never invoke the action.
    stateStore.setState(key: "picked_src", value: "unchanged")
    dispatchHtmlImageLongPress(
      node: htmlNode,
      nodeId: "mail_html",
      context: ctx,
      src: "file:///etc/passwd",
      alt: "evil"
    )
    XCTAssertEqual(stateStore.getState(key: "picked_src"), "unchanged")
  }
}

/// Percentage corners (`border-radius: 50%`) and percentage translates resolve against the box.
@MainActor
final class PercentageRadiusAndTranslateTests: XCTestCase {
  func testPercentageCornersResolveAgainstTheShorterSide() {
    let fractions = CornerFractions(tl: 0.5, tr: 0.5, br: 0.5, bl: 0.5)
    let c = fractions.resolve(tl: 0, tr: 0, br: 0, bl: 0, width: 40, height: 20)
    XCTAssertEqual(c.tl, 10)
    XCTAssertEqual(c.br, 10)
    // A circle: the 50% path on a square matches an ellipse in the same rect.
    let rect = CGRect(x: 0, y: 0, width: 40, height: 40)
    let circle = RoundedRectShape(tl: 0, tr: 0, br: 0, bl: 0, fractions: fractions)
      .path(in: rect)
    XCTAssertEqual(circle.boundingRect, rect)
    XCTAssertTrue(circle.contains(CGPoint(x: 20, y: 20)))
    XCTAssertFalse(circle.contains(CGPoint(x: 2, y: 2)))
    XCTAssertTrue(RoundedRectShape(tl: 0, tr: 0, br: 0, bl: 0).path(in: rect).contains(
      CGPoint(x: 2, y: 2)))
    XCTAssertTrue(CornerFractions.zero.isZero)
  }

  func testPercentageTranslateMovesByTheViewsOwnSize() {
    let effect = FractionalOffsetEffect(fraction: CGSize(width: -0.5, height: -0.25))
    let t = effect.effectValue(size: CGSize(width: 80, height: 40))
    XCTAssertEqual(t.m31, -40)
    XCTAssertEqual(t.m32, -10)
  }
}
