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
import Combine
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// Layout and typography parity, typed controls, variants and declarative navigation, and
// the registry slices.
extension AetherHostTests {

  // -----------------------------------------------------------------------
  // Phase 1 regressions.
  // -----------------------------------------------------------------------

  func testPercentageSizesAreFractionsNotDoubleScaled() {
    // `DimensionValue.percentage` is already 0..1; iOS used to divide by 100
    // again, so `width: 70%` came out as 0.7% of the parent.
    withTypedNode(["width": "70%", "height": "50%"]) { node, vp in
      XCTAssertEqual(node.widthFraction(vp: vp) ?? -1.0, 0.7, accuracy: 1e-6)
      XCTAssertEqual(node.heightFraction(vp: vp) ?? -1.0, 0.5, accuracy: 1e-6)
      XCTAssertNil(node.widthCgFloat(vp: vp), "a percentage is not an absolute size")
    }
  }

  func testMinMaxPercentagesAreHonoured() {
    withTypedNode([
      "minWidth": "25%", "maxWidth": "75%", "minHeight": "10%", "maxHeight": "90%",
    ]) { node, vp in
      XCTAssertEqual(node.minWidthFraction(vp: vp) ?? -1.0, 0.25, accuracy: 1e-6)
      XCTAssertEqual(node.maxWidthFraction(vp: vp) ?? -1.0, 0.75, accuracy: 1e-6)
      XCTAssertEqual(node.minHeightFraction(vp: vp) ?? -1.0, 0.1, accuracy: 1e-6)
      XCTAssertEqual(node.maxHeightFraction(vp: vp) ?? -1.0, 0.9, accuracy: 1e-6)
    }
  }

  func testLayoutDirectionRtlFlipsRowOrder() {
    // `dir="rtl"` lowers to `LayoutStyle.layout_direction`, which the canvas
    // pushes into `EnvironmentValues.layoutDirection`; that is what reverses an
    // HStack's children, swaps leading/trailing padding and flips text
    // alignment. iOS never read the field, so RTL subtrees laid out LTR.
    withTypedNode(["dir": "rtl"]) { node, vp in
      XCTAssertEqual(node.layoutDirectionVal(vp: vp), .rightToLeft)
    }
    withTypedNode(["dir": "ltr"]) { node, vp in
      XCTAssertEqual(node.layoutDirectionVal(vp: vp), .leftToRight)
    }
    // `writingDirection` is the other authoring spelling the core lowers.
    withTypedNode(["writingDirection": "rtl"]) { node, vp in
      XCTAssertEqual(node.layoutDirectionVal(vp: vp), .rightToLeft)
    }
    // UNSPECIFIED must stay `nil` so the parent's direction is inherited
    // instead of being forced back to LTR at every level.
    withTypedNode([:]) { node, vp in
      XCTAssertNil(node.layoutDirectionVal(vp: vp))
    }
  }

  private final class StubFontResolver: FontResolver {
    func font(
      familyName: String, size: CGFloat, weight: PlatformFont.Weight, italic: Bool
    ) -> PlatformFont? {
      familyName == "CustomSans" ? PlatformFont(name: "Courier", size: size) : nil
    }
  }

  func testNamedFontFamilyAsksTheHostFontResolverInListOrder() throws {
    let previous = PlatformAdapters.shared.fontResolver
    let resolver = StubFontResolver()
    PlatformAdapters.shared.fontResolver = resolver
    defer { PlatformAdapters.shared.fontResolver = previous }
    let font = { (css: String) in
      namedUIFontFromCss(css, size: 15, weight: .regular, italic: false)
    }
    XCTAssertEqual(font("CustomSans")?.familyName, "Courier")
    XCTAssertEqual(font("Unknown, 'CustomSans'")?.familyName, "Courier")
    XCTAssertEqual(font("CustomSans")?.pointSize, 15)
    // A generic family first: the system font (`fontFamilyFromCss`) decides.
    XCTAssertNil(font("monospace, CustomSans"))
    XCTAssertNil(font("NoSuchFamilyXyz"))
    // An installed family resolves without the host.
    PlatformAdapters.shared.fontResolver = nil
    #if canImport(UIKit)
      let installed = try XCTUnwrap(UIFont.familyNames.first)
    #elseif canImport(AppKit)
      let installed = try XCTUnwrap(NSFontManager.shared.availableFontFamilies.first)
    #endif
    XCTAssertEqual(font(installed)?.familyName, installed)
  }

  func testHostImageSourcesAreRecognized() {
    XCTAssertTrue(ImageCache.isHostSource("app_icon://ICON_HOME"))
    XCTAssertTrue(ImageCache.isHostSource("host_icon://ICON_CHECK"))
    XCTAssertTrue(ImageCache.isHostSource("client_resource://bundle/ic_badge"))
    XCTAssertTrue(ImageCache.isHostSource("/_aether/assets/app_icon/ICON_HOME.svg"))
    XCTAssertTrue(
      ImageCache.isHostSource("https://cdn.example.com/_aether/assets/client_resource/ic_badge.png")
    )
    XCTAssertFalse(ImageCache.isHostSource("https://a/b.png"))
    XCTAssertFalse(ImageCache.isHostSource("asset://logo"))
    XCTAssertFalse(ImageCache.isHostSource("data:image/png;base64,AA=="))
    XCTAssertFalse(ImageCache.isHostSource("/relative.png"))
  }

  func testFontFamilyCssListPicksGenericFamily() {
    // Web emits `TextStyle.font_family` as the author's CSS list verbatim.
    // iOS has no web-font loading, so the first entry naming a generic family
    // decides the `Font.Design`.
    XCTAssertEqual(fontFamilyFromCss("\"Roboto Mono\", monospace"), .monospaced)
    XCTAssertEqual(fontFamilyFromCss("Georgia, 'Times New Roman', serif"), .serif)
    XCTAssertEqual(fontFamilyFromCss("system-ui, sans-serif"), .default)
    // A list of names iOS cannot resolve still yields the system face, not
    // `nil`: the author did ask for *something*.
    XCTAssertEqual(fontFamilyFromCss("Comic Neue, Marker Felt"), .default)
    // Unset means inherit, which is not the same as "use the system face".
    XCTAssertNil(fontFamilyFromCss(""))
    XCTAssertNil(fontFamilyFromCss("   "))

    // ... and the same through the arena. The attribute path keeps only the
    // first family, so the CSS list has to be set on the proto directly.
    var textStyle = Aetherux_Protocol_TextStyle()
    textStyle.fontFamily = "\"Roboto Mono\", monospace"
    var layoutStyle = Aetherux_Protocol_LayoutStyle()
    layoutStyle.textStyle = textStyle
    var root = Aetherux_Protocol_UINode()
    root.id = "ff_root"
    root.type = .text
    root.layoutStyle = layoutStyle
    withArenaNode(root, "ff_root") { node, vp in
      XCTAssertEqual(node.fontFamilyVal(vp: vp), .monospaced)
    }
  }

  /// A hovered node's color reaches its own text and text that inherits its color from it, never
  /// text with a color of its own or under a nearer ancestor that sets one (CSS inheritance).
  func testInteractionTextColorReachesOnlyTextInheritingFromTheOwner() {
    func colored(_ argb: UInt32) -> Aetherux_Protocol_LayoutStyle {
      var style = Aetherux_Protocol_LayoutStyle()
      style.textStyle.color.argb = argb
      return style
    }
    func node(
      _ id: String, _ type: Aetherux_Protocol_NodeType, _ children: [Aetherux_Protocol_UINode] = []
    ) -> Aetherux_Protocol_UINode {
      var n = Aetherux_Protocol_UINode()
      n.id = id
      n.type = type
      n.children = children
      if type == .text { n.textValue = id }
      return n
    }
    var own = node("own", .text)
    own.layoutStyle = colored(0xFF00_FF00)
    var nearer = node("nearer", .box, [node("under_nearer", .text)])
    nearer.layoutStyle = colored(0xFF00_00FF)
    let root = node("card", .box, [node("plain", .text), own, nearer])

    let viewportState = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      try applySerializedLayout(
        bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: StateStore())
    } catch {
      XCTFail("failed to apply screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let card = viewportState.findNodeById("card"),
      let plain = viewportState.findNodeById("plain"),
      let ownNode = viewportState.findNodeById("own"),
      let underNearer = viewportState.findNodeById("under_nearer")
    else {
      XCTFail("failed to resolve nodes")
      return
    }
    let hover = InteractionText(ownerHandle: card.handle, color: .red)
    XCTAssertNil(aetherInteractionTextColor(nil, node: plain, vp: vp))
    XCTAssertEqual(aetherInteractionTextColor(hover, node: card, vp: vp), .red)
    XCTAssertEqual(aetherInteractionTextColor(hover, node: plain, vp: vp), .red)
    XCTAssertNil(aetherInteractionTextColor(hover, node: ownNode, vp: vp))
    XCTAssertNil(aetherInteractionTextColor(hover, node: underNearer, vp: vp))
    // The text's own hover color beats its own color.
    let ownHover = InteractionText(ownerHandle: ownNode.handle, color: .yellow)
    XCTAssertEqual(aetherInteractionTextColor(ownHover, node: ownNode, vp: vp), .yellow)
    withExtendedLifetime(viewportState) {}
  }

  /// Non-color hover/pressed text styles (`fontWeight`, `fontStyle`, `textDecoration`,
  /// `textTransform`, `fontSize`, `lineHeight`, `letterSpacing`, `textAlign`, `fontFamily`),
  /// SVG `currentColor`, controls (`input`, `progress`), and `FastTextState`'s platform TextKit
  /// fallback all follow CSS inheritance from the hovered/pressed owner.
  func testInteractionNonColorTypographySvgControlsAndFastTextFallback() throws {
    func makeNode(
      _ id: String, _ type: Aetherux_Protocol_NodeType, _ children: [Aetherux_Protocol_UINode] = []
    ) -> Aetherux_Protocol_UINode {
      var n = Aetherux_Protocol_UINode()
      n.id = id
      n.type = type
      n.children = children
      if type == .text { n.textValue = "hello world" }
      return n
    }

    let plain = makeNode("plain", .text)
    var ownWeight = makeNode("own_weight", .text)
    ownWeight.layoutStyle.textStyle.fontWeight = 500
    var h1Node = makeNode("h1_node", .text)
    h1Node.semanticTag = .h1
    var nearerBox = makeNode("nearer_box", .box, [makeNode("under_nearer_weight", .text)])
    nearerBox.layoutStyle.textStyle.fontWeight = 600
    let svgInheriting = makeNode("svg_inheriting", .svg)
    var svgOwnColor = makeNode("svg_own_color", .svg)
    svgOwnColor.layoutStyle.textStyle.color.argb = 0xFF00_FF00
    let inputInheriting = makeNode("input_inheriting", .input)
    var inputOwnColor = makeNode("input_own_color", .input)
    inputOwnColor.layoutStyle.textStyle.color.argb = 0xFF00_00FF
    let progressInheriting = makeNode("progress_inheriting", .progress)

    var card = makeNode(
      "card", .box,
      [
        plain, ownWeight, h1Node, nearerBox,
        svgInheriting, svgOwnColor,
        inputInheriting, inputOwnColor, progressInheriting,
      ])
    card.layoutStyle.textStyle.color.argb = 0xFF11_2233

    let viewportState = AetherHostState()
    defer { withExtendedLifetime(viewportState) {} }
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = card
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: StateStore())
    let vp = viewportState.getRawPointerOrZero()

    let cardUpb = try XCTUnwrap(viewportState.findNodeById("card"))
    let plainUpb = try XCTUnwrap(viewportState.findNodeById("plain"))
    let ownWeightUpb = try XCTUnwrap(viewportState.findNodeById("own_weight"))
    let h1Upb = try XCTUnwrap(viewportState.findNodeById("h1_node"))
    let underNearerUpb = try XCTUnwrap(viewportState.findNodeById("under_nearer_weight"))
    let svgInhUpb = try XCTUnwrap(viewportState.findNodeById("svg_inheriting"))
    let svgOwnUpb = try XCTUnwrap(viewportState.findNodeById("svg_own_color"))
    let inputInhUpb = try XCTUnwrap(viewportState.findNodeById("input_inheriting"))
    let inputOwnUpb = try XCTUnwrap(viewportState.findNodeById("input_own_color"))
    let progressInhUpb = try XCTUnwrap(viewportState.findNodeById("progress_inheriting"))

    #if canImport(UIKit)
      let installedFamily = try XCTUnwrap(UIFont.familyNames.first)
    #elseif canImport(AppKit)
      let installedFamily = try XCTUnwrap(NSFontManager.shared.availableFontFamilies.first)
    #endif
    let hover = InteractionText(
      ownerHandle: cardUpb.handle,
      color: .red,
      fontWeightCss: 700,
      fontStyleCode: 2,
      textDecorationCode: 1,
      textTransformCode: 1,
      fontSize: .points(22),
      lineHeight: .points(30),
      letterSpacing: .points(3),
      textAlign: .center,
      fontFamilyCss: installedFamily
    )

    // 1. Plain descendant inherits all non-color hover properties from `card`.
    let resolvedPlain = try XCTUnwrap(
      resolvedAetherInteractionText(hover, for: plainUpb, vp: vp, viewportState: viewportState))
    XCTAssertEqual(resolvedPlain.color, .red)
    XCTAssertEqual(resolvedPlain.fontWeightCss, 700)
    XCTAssertEqual(resolvedPlain.fontStyleCode, 2)
    XCTAssertEqual(resolvedPlain.textDecorationCode, 1)
    XCTAssertEqual(resolvedPlain.textTransformCode, 1)
    XCTAssertEqual(resolvedPlain.fontSize, .points(22))
    XCTAssertEqual(resolvedPlain.lineHeight, .points(30))
    XCTAssertEqual(resolvedPlain.letterSpacing, .points(3))
    XCTAssertEqual(resolvedPlain.textAlign, .center)
    XCTAssertEqual(resolvedPlain.fontFamilyCss, installedFamily)

    // 2. Descendant with its own `fontWeight` keeps its weight while still inheriting the rest.
    let resolvedOwnWeight = try XCTUnwrap(
      resolvedAetherInteractionText(hover, for: ownWeightUpb, vp: vp, viewportState: viewportState))
    XCTAssertNil(resolvedOwnWeight.fontWeightCss)
    XCTAssertEqual(resolvedOwnWeight.fontStyleCode, 2)
    XCTAssertEqual(resolvedOwnWeight.fontSize, .points(22))

    // 3. Semantic `<h1>` has its own UA `fontSize` (2em) and `fontWeight` (bold), so hover does
    //    not clobber those, but still inherits `fontStyleCode` and `textDecorationCode`.
    let resolvedH1 = try XCTUnwrap(
      resolvedAetherInteractionText(hover, for: h1Upb, vp: vp, viewportState: viewportState))
    XCTAssertNil(resolvedH1.fontSize)
    XCTAssertNil(resolvedH1.fontWeightCss)
    XCTAssertEqual(resolvedH1.fontStyleCode, 2)
    XCTAssertEqual(resolvedH1.textDecorationCode, 1)

    // 4. Descendant under a nearer container that sets `fontWeight` does not take `card`'s weight.
    let resolvedUnderNearer = try XCTUnwrap(
      resolvedAetherInteractionText(
        hover, for: underNearerUpb, vp: vp, viewportState: viewportState))
    XCTAssertNil(resolvedUnderNearer.fontWeightCss)
    XCTAssertEqual(resolvedUnderNearer.fontStyleCode, 2)

    // 5. Packed typography updates for FastText / scalar text paths.
    let (baseLo, baseHi) = plainUpb.packedTypography(vp: vp)
    let (updLo, updHi, updLs) = applyAetherInteractionTypography(
      hover, node: plainUpb, vp: vp, typoLo: baseLo, typoHi: baseHi, letterSpacingSp: .nan,
      viewportState: viewportState)
    XCTAssertEqual((updHi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK, 700)
    XCTAssertEqual((updHi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK, 2)
    XCTAssertEqual((updHi >> TYPO_HI_TEXT_DECORATION_SHIFT) & TYPO_HI_TEXT_DECORATION_MASK, 1)
    XCTAssertEqual((updHi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK, 1)
    XCTAssertEqual((updHi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK, 5)
    XCTAssertEqual(Float(bitPattern: UInt32(truncatingIfNeeded: updLo)), 22.0, accuracy: 1e-4)
    XCTAssertEqual(updLs, 3.0, accuracy: 1e-4)

    // 6. Rich text model (`RichTextModel.build`) and `FastTextState` platform TextKit
    //    fallback (`measureWithPlatformTextKit`) apply both color and non-color interaction styles.
    let fastState = FastTextState(
      vp: vp,
      handle: plainUpb.handle,
      revision: c_upb_tree_revision(vp),
      typoLo: updLo,
      typoHi: updHi,
      maxLines: Int32.max,
      letterSpacingSp: updLs,
      isRtl: false,
      viewportState: viewportState,
      interaction: hover
    )
    _ = fastState.measure(minWidthPx: 0, maxWidthPx: 300)
    let attrText = try XCTUnwrap(
      fastState.fallbackStorage,
      "Expected FastTextState with custom named interaction font ('\(installedFamily)') to use platform TextKit"
    )
    XCTAssertEqual(attrText.string, "HELLO WORLD")
    let attrs = attrText.attributes(at: 0, effectiveRange: nil)
    let uiFont = try XCTUnwrap(attrs[.font] as? PlatformFont)
    XCTAssertEqual(uiFont.pointSize, 22.0, accuracy: 0.5)
    XCTAssertEqual(attrs[.underlineStyle] as? Int, NSUnderlineStyle.single.rawValue)
    XCTAssertEqual((attrs[.kern] as? CGFloat) ?? 0, 3.0, accuracy: 1e-4)
    let fgColor = try XCTUnwrap(attrs[.foregroundColor] as? PlatformColor)
    var r: CGFloat = 0
    var g: CGFloat = 0
    var b: CGFloat = 0
    var a: CGFloat = 0
    var wantR: CGFloat = 0
    var wantG: CGFloat = 0
    var wantB: CGFloat = 0
    var wantA: CGFloat = 0
    #if canImport(UIKit)
      XCTAssertTrue(fgColor.getRed(&r, green: &g, blue: &b, alpha: &a))
      XCTAssertTrue(UIColor(.red).getRed(&wantR, green: &wantG, blue: &wantB, alpha: &wantA))
    #elseif canImport(AppKit)
      let srgbFg = try XCTUnwrap(fgColor.usingColorSpace(.sRGB))
      let srgbRed = try XCTUnwrap(NSColor(.red).usingColorSpace(.sRGB))
      srgbFg.getRed(&r, green: &g, blue: &b, alpha: &a)
      srgbRed.getRed(&wantR, green: &wantG, blue: &wantB, alpha: &wantA)
    #endif
    XCTAssertEqual(r, wantR, accuracy: 0.02)
    XCTAssertEqual(g, wantG, accuracy: 0.02)
    XCTAssertEqual(b, wantB, accuracy: 0.02)

    // 7. SVG `currentColor`, `<input>`, and `<progress>` take the hover color only when inheriting.
    XCTAssertEqual(
      resolveSvgCurrentColor(
        interaction: hover, node: svgInhUpb, vp: vp, viewportState: viewportState),
      .red)
    XCTAssertNotEqual(
      resolveSvgCurrentColor(
        interaction: hover, node: svgOwnUpb, vp: vp, viewportState: viewportState),
      .red)
    let inputInhProps = NativeTextFieldProps(
      node: inputInhUpb, viewportState: viewportState)
    let inputOwnProps = NativeTextFieldProps(
      node: inputOwnUpb, viewportState: viewportState)
    XCTAssertNotNil(inputInhProps.textColor)
    XCTAssertEqual(aetherInteractionTextColor(hover, node: inputInhUpb, vp: vp), .red)
    XCTAssertNil(aetherInteractionTextColor(hover, node: inputOwnUpb, vp: vp))
    XCTAssertNotNil(inputOwnProps.textColor)
    XCTAssertEqual(aetherInteractionTextColor(hover, node: progressInhUpb, vp: vp), .red)
  }

  func testTextAlignTokensMapOneToOne() {
    // All six CSS tokens have to survive the trip. They used to be collapsed
    // onto SwiftUI's three-arm `TextAlignment` at read time, so `left` in an
    // RTL subtree and `justify` were indistinguishable from `start`.
    let expected: [String: TypedTextAlign] = [
      "start": .start,
      "end": .end,
      "left": .left,
      "right": .right,
      "center": .center,
      "justify": .justify,
    ]
    for (token, want) in expected {
      withTypedNode(["textAlign": token]) { node, vp in
        XCTAssertEqual(node.textAlignVal(vp: vp), want, "text-align: \(token)")
      }
    }
    // Unknown tokens inherit rather than silently becoming `start`.
    withTypedNode(["textAlign": "middle"]) { node, vp in
      XCTAssertNil(node.textAlignVal(vp: vp))
    }
    withTypedNode([:]) { node, vp in
      XCTAssertNil(node.textAlignVal(vp: vp))
    }
  }

  func testSemanticH1IsTwiceTheInheritedFontSize() {
    // The UA stylesheet gives <h1> `font-size: 2em; font-weight: bold`. The
    // compiler does not emit those as typed `TextStyle` fields, so the client
    // has to supply them from `semantic_tag`; iOS rendered every heading at
    // body size and regular weight.
    var root = Aetherux_Protocol_UINode()
    root.id = "h1_root"
    root.type = .text
    root.semanticTag = .h1
    root.textValue = "Title"
    withArenaNode(root, "h1_root") { node, vp in
      XCTAssertEqual(node.resolvedFontSizeVal(vp: vp), .em(2.0))
      // 17pt is SwiftUI's `.body` size, which is what the TEXT builder
      // measures an `em` against.
      XCTAssertEqual(
        node.resolvedFontSizeVal(vp: vp)?.resolved(fontSize: 17.0) ?? -1.0, 34.0,
        accuracy: 1e-6)
      XCTAssertEqual(node.resolvedFontWeight(vp: vp), .bold)
    }

    // An explicit typed size still wins over the UA default.
    var textStyle = Aetherux_Protocol_TextStyle()
    var sizeDim = Aetherux_Protocol_DimensionValue()
    sizeDim.dp = 12.0
    textStyle.fontSize = sizeDim
    var layoutStyle = Aetherux_Protocol_LayoutStyle()
    layoutStyle.textStyle = textStyle
    var sized = Aetherux_Protocol_UINode()
    sized.id = "h1_sized"
    sized.type = .text
    sized.semanticTag = .h1
    sized.layoutStyle = layoutStyle
    withArenaNode(sized, "h1_sized") { node, vp in
      XCTAssertEqual(node.resolvedFontSizeVal(vp: vp), .points(12.0))
    }

    // <code> keeps the inherited size but changes face; <em> only slants.
    var codeNode = Aetherux_Protocol_UINode()
    codeNode.id = "code_root"
    codeNode.type = .text
    codeNode.semanticTag = .code
    withArenaNode(codeNode, "code_root") { node, vp in
      XCTAssertEqual(node.resolvedFontDesign(vp: vp), .monospaced)
      XCTAssertNil(node.resolvedFontSizeVal(vp: vp), "<code> inherits its size")
    }
    var emNode = Aetherux_Protocol_UINode()
    emNode.id = "em_root"
    emNode.type = .text
    emNode.semanticTag = .em
    withArenaNode(emNode, "em_root") { node, vp in
      XCTAssertEqual(node.resolvedIsItalic(vp: vp), true)
    }
  }

  func testTypedA11yHiddenLiveAndHeadingReachSemantics() {
    // These used to be read out of the untyped `custom_styles` bag
    // (`aria-hidden`, `a11y-live`, ...), which the core never populates, so
    // the typed fields were invisible to the renderer.
    var root = Aetherux_Protocol_UINode()
    root.id = "a11y_root"
    root.type = .box
    root.a11YHidden = true
    // `A11Y_LIVE_ASSERTIVE` = 2. Set by wire number because this enum's value
    // names are not prefixed with the enum name, so the generated Swift case
    // name is not the obvious one.
    root.a11YLive = .init(rawValue: 2)!
    root.a11YHeadingLevel = 3
    root.a11YLabel = "Status"
    withArenaNode(root, "a11y_root") { node, vp in
      XCTAssertEqual(node.a11yHiddenVal(vp: vp), true)
      XCTAssertEqual(node.a11yLiveVal(vp: vp), .assertive)
      XCTAssertEqual(node.a11yHeadingLevelVal(vp: vp), 3)
      XCTAssertEqual(node.a11yLabelStr(vp: vp), "Status")
    }

    // `A11Y_LIVE_NONE` = 0 means "not a live region", not "polite".
    var quiet = Aetherux_Protocol_UINode()
    quiet.id = "a11y_quiet"
    quiet.type = .box
    withArenaNode(quiet, "a11y_quiet") { node, vp in
      XCTAssertNil(node.a11yLiveVal(vp: vp))
      XCTAssertNil(node.a11yHiddenVal(vp: vp))
      XCTAssertNil(node.a11yHeadingLevelVal(vp: vp))
    }
  }

  func testA11yRoleIsExactMatchNotSubstring() {
    // ARIA roles are single tokens. The old mapping tested
    // `traits.contains("button")`, so every role with "button" or "header"
    // anywhere in it was announced as that control.
    XCTAssertTrue(a11yTraits(forRole: "button").contains(.isButton))
    XCTAssertFalse(a11yTraits(forRole: "buttonbar").contains(.isButton))
    XCTAssertFalse(a11yTraits(forRole: "menu-button-group").contains(.isButton))

    XCTAssertTrue(a11yTraits(forRole: "header").contains(.isHeader))
    XCTAssertTrue(a11yTraits(forRole: "heading").contains(.isHeader))
    XCTAssertFalse(a11yTraits(forRole: "submenu-header").contains(.isHeader))

    XCTAssertTrue(a11yTraits(forRole: "image").contains(.isImage))
    XCTAssertTrue(a11yTraits(forRole: "img").contains(.isImage))
    XCTAssertFalse(a11yTraits(forRole: "imagemap").contains(.isImage))

    // Unknown and unset roles add nothing at all.
    XCTAssertTrue(a11yTraits(forRole: "presentation").isEmpty)
    XCTAssertTrue(a11yTraits(forRole: nil).isEmpty)
  }

  func testDashedBorderDrawsInterruptedStroke() {
    // `border.style` was ignored entirely: DASHED and DOTTED both drew a solid
    // line. The dash geometry mirrors Android's `cssStroke`.
    let dashed = cssStrokeStyle(width: 2.0, styleCode: borderStyleDashed)
    XCTAssertEqual(dashed.dash, [6.0, 6.0], "dashed is 3w on / 3w off")
    XCTAssertEqual(dashed.lineCap, .butt)

    let dotted = cssStrokeStyle(width: 2.0, styleCode: borderStyleDotted)
    XCTAssertEqual(dotted.lineCap, .round, "round caps are what make the dots round")
    XCTAssertEqual(dotted.dash.count, 2)
    XCTAssertEqual(dotted.dash[1], 4.0, accuracy: 1e-6, "dots sit on a 2w period")

    // SOLID - and the legacy string border, which `borderVal` reports as
    // code 1 - must stay an unbroken line.
    XCTAssertTrue(cssStrokeStyle(width: 2.0, styleCode: 1).dash.isEmpty)

    // ... and the style code has to survive the trip through the arena.
    withTypedNode(["borderWidth": "2px", "borderStyle": "dashed", "borderColor": "#ff0000"]) {
      node, vp in
      XCTAssertEqual(node.borderVal(vp: vp)?.styleCode, borderStyleDashed)
    }
  }

  func testOutlineStyleNoneIsInvisibleLikeWeb() {
    // `outline: none` lowers to BORDER_STYLE_NONE with width 0. iOS drew the
    // outline regardless of style, so a focus ring that CSS had switched off
    // was still painted.
    withTypedNode(["outline": "none"]) { node, vp in
      XCTAssertNil(node.outlineVal(vp: vp))
    }
    withTypedNode(["outlineStyle": "none"]) { node, vp in
      XCTAssertNil(node.outlineVal(vp: vp), "the longhand switches the ring off too")
    }
    // `outline-style: none` plus a non-zero width must still paint nothing:
    // CSS's initial `outline-style` is `none`, so a width on its own is not an
    // outline. This used to be impossible to assert -- `apply_layout_style_kv`
    // promoted a NONE outline back to SOLID whenever a width or colour longhand
    // arrived, and because attributes lower in sorted order `outlineStyle`
    // always ran first, so the width silently resurrected the ring. The
    // promotion is gone (protocol/style_kv/src/lib.rs).
    withTypedNode(["outlineStyle": "none", "outlineWidth": "3px"]) { node, vp in
      XCTAssertNil(
        node.outlineVal(vp: vp),
        "a width must not resurrect an outline the author switched off")
    }
    withTypedNode(["outlineWidth": "2px"]) { node, vp in
      XCTAssertNil(
        node.outlineVal(vp: vp),
        "outline-width with no outline-style paints nothing, as in CSS")
    }

    // A real outline still resolves, including its offset - which is what
    // places the ring outside the border box rather than on top of it.
    withTypedNode([
      "outlineWidth": "2px", "outlineStyle": "dashed", "outlineColor": "#00ff00",
      "outlineOffset": "4px",
    ]) { node, vp in
      guard let outline = node.outlineVal(vp: vp) else {
        XCTFail("a dashed outline must resolve")
        return
      }
      XCTAssertEqual(outline.width, 2.0, accuracy: 1e-6)
      XCTAssertEqual(outline.styleCode, borderStyleDashed)
      XCTAssertEqual(outline.offset, 4.0, accuracy: 1e-6)
    }
  }

  /// `input_type` reaches the client, and the legacy bool only fills the gap.
  ///
  /// iOS read neither field before, so a `<input type=password>` rendered as a
  /// plain text field. The precedence is the part worth pinning: web resolves
  /// the same way at `html.rs:3787-3798`, and getting it backwards would make
  /// every explicitly-typed field collapse to `number`.
  func testEffectiveInputTypeFoldsTheLegacyNumberBool() {
    withProtoNode({ $0.inputType = Aetherux_Protocol_InputType(rawValue: 2)! }) { node, vp in
      XCTAssertEqual(node.inputTypeVal(vp: vp), .password)
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .password)
    }

    // Typed NUMBER input type.
    withProtoNode({ $0.inputType = .number }) { node, vp in
      XCTAssertEqual(node.inputTypeVal(vp: vp), .number)
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .number)
    }

    // Typed EMAIL input type.
    withProtoNode({
      $0.inputType = Aetherux_Protocol_InputType(rawValue: 3)!  // EMAIL
    }) { node, vp in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .email)
    }

    // Neither: the author said nothing.
    withProtoNode({ _ in }) { node, vp in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .unspecified)
    }
  }

  /// `type="password"` authored as an attribute lowers to the same enum.
  ///
  /// Guards the other half of the path: the accessor above could be perfect
  /// while `apply_attributes_to_proto_node` dropped the attribute on the floor.
  func testInputTypeAttributeLowersToTheTypedEnum() {
    withTypedNode(["type": "password"], nodeType: .input) { node, vp in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .password)
    }
    withTypedNode(["type": "datetime-local"], nodeType: .input) { node, vp in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .dateTime)
    }
    // An unrecognised spelling is UNSPECIFIED, not a silent default to text.
    withTypedNode(["type": "not-a-real-type"], nodeType: .input) { node, vp in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .unspecified)
    }
  }

  #if canImport(UIKit)
    /// Every input kind asks for the keyboard Android asks for.
    ///
    /// Exhaustive on purpose: the mapping is the only place the enum is consumed,
    /// and a case that silently falls to `.default` is invisible at runtime -- the
    /// field still works, it just asks for the wrong keys.
    func testKeyboardTypeMatchesAndroidForEveryInputKind() {
      XCTAssertEqual(keyboardTypeForInput(.email), .emailAddress)
      XCTAssertEqual(keyboardTypeForInput(.number), .decimalPad)
      XCTAssertEqual(keyboardTypeForInput(.phone), .phonePad)
      XCTAssertEqual(keyboardTypeForInput(.url), .URL)
      XCTAssertEqual(keyboardTypeForInput(.search), .webSearch)
      XCTAssertEqual(keyboardTypeForInput(.time), .numbersAndPunctuation)
      // PASSWORD has no dedicated iOS keyboard; secure entry is what hides the
      // text, and that is asserted by the SecureField branch, not here.
      XCTAssertEqual(keyboardTypeForInput(.password), .default)
      // COLOR and FILE have no text-entry equivalent on either platform.
      XCTAssertEqual(keyboardTypeForInput(.color), .default)
      XCTAssertEqual(keyboardTypeForInput(.file), .default)
      XCTAssertEqual(keyboardTypeForInput(.text), .default)
      XCTAssertEqual(keyboardTypeForInput(.unspecified), .default)
    }
  #endif

  /// `variant` and `size` read through, and default to UNSPECIFIED when unset.
  func testButtonVariantAndSizeComeFromTypedFields() {
    withProtoNode({
      $0.variant = Aetherux_Protocol_ComponentVariant(rawValue: 5)!  // DESTRUCTIVE
      $0.size = Aetherux_Protocol_ComponentSize(rawValue: 4)!  // LG
    }) { node, vp in
      XCTAssertEqual(node.variantVal(vp: vp), .destructive)
      XCTAssertEqual(node.sizeVal(vp: vp), .lg)
    }

    withProtoNode({ _ in }) { node, vp in
      XCTAssertEqual(node.variantVal(vp: vp), .unspecified)
      XCTAssertEqual(node.sizeVal(vp: vp), .unspecified)
    }
  }

  /// A node with no `url` carries no navigation at all.
  ///
  /// The nil case is load-bearing: the Button builder decides whether to
  /// navigate on tap purely on this, so a non-nil empty navigation would make
  /// every button on the screen try to route to "".
  func testLinkNavigationIsNilWithoutAUrl() {
    withProtoNode({ _ in }) { node, vp in
      XCTAssertNil(node.linkNavigationVal(vp: vp))
    }
    withProtoNode({ $0.url = "" }) { node, vp in
      XCTAssertNil(node.linkNavigationVal(vp: vp))
    }
  }

  /// An unspecified `prefetch_strategy` resolves to HOVER, not to "off".
  ///
  /// `layout.proto:332-334` makes UNSPECIFIED mean "inherit the application
  /// default", which is distinct from NONE. Treating the two alike would
  /// disable prefetching for every link that did not opt in explicitly.
  func testUnspecifiedPrefetchStrategyResolvesToHover() {
    withProtoNode({ $0.url = "/next" }) { node, vp in
      guard let nav = node.linkNavigationVal(vp: vp) else {
        XCTFail("a node with a url must carry navigation")
        return
      }
      XCTAssertEqual(nav.url, "/next")
      XCTAssertEqual(nav.prefetchStrategy, .hover)
      XCTAssertTrue(nav.prefetchesOnPress)
      XCTAssertFalse(nav.prefetchesInViewport)
      XCTAssertFalse(nav.opensExternally)
      XCTAssertFalse(nav.isDownload)
      XCTAssertFalse(nav.replacesHistoryEntry)
    }

    withProtoNode({
      $0.url = "/next"
      $0.prefetchStrategy = Aetherux_Protocol_PrefetchStrategy(rawValue: 1)!  // NONE
    }) { node, vp in
      let nav = node.linkNavigationVal(vp: vp)
      XCTAssertEqual(nav?.prefetchStrategy, PrefetchStrategy.none)
      XCTAssertFalse(nav?.prefetchesOnPress ?? true)
      XCTAssertFalse(nav?.prefetchesInViewport ?? true)
    }
  }

  /// A bare `download` is presence, not content.
  ///
  /// `download_filename` is `optional string`, and web treats the attribute's
  /// presence alone as "download this" (`html.rs:3017-3028`). Reading it as a
  /// plain string would make `<a download>` -- the common spelling --
  /// indistinguishable from no download at all.
  func testBareDownloadIsPresenceNotAFilename() {
    withProtoNode({
      $0.url = "https://example.test/report.pdf"
      $0.downloadFilename = ""
    }) { node, vp in
      XCTAssertEqual(node.downloadFilenameVal(vp: vp), "")
      XCTAssertTrue(node.linkNavigationVal(vp: vp)?.isDownload ?? false)
    }

    withProtoNode({
      $0.url = "https://example.test/report.pdf"
      $0.downloadFilename = "q3.pdf"
    }) { node, vp in
      XCTAssertEqual(node.linkNavigationVal(vp: vp)?.downloadFilename, "q3.pdf")
    }

    withProtoNode({ $0.url = "https://example.test/report.pdf" }) { node, vp in
      XCTAssertNil(node.downloadFilenameVal(vp: vp))
      XCTAssertFalse(node.linkNavigationVal(vp: vp)?.isDownload ?? true)
    }
  }

  /// `target_context` and `replaces_history_entry` reach the navigation struct.
  func testExternalTargetAndHistoryReplacementReadThrough() {
    withProtoNode({
      $0.url = "https://example.test/"
      $0.targetContext = Aetherux_Protocol_TargetContext(rawValue: 2)!  // NEW
      $0.replacesHistoryEntry = true
    }) { node, vp in
      guard let nav = node.linkNavigationVal(vp: vp) else {
        XCTFail("a node with a url must carry navigation")
        return
      }
      XCTAssertTrue(nav.opensExternally)
      XCTAssertTrue(nav.replacesHistoryEntry)
    }

    // CURRENT is explicitly "stay here", and must not read as external.
    withProtoNode({
      $0.url = "/local"
      $0.targetContext = Aetherux_Protocol_TargetContext(rawValue: 1)!  // CURRENT
    }) { node, vp in
      XCTAssertFalse(node.linkNavigationVal(vp: vp)?.opensExternally ?? true)
    }
  }

  func testScrollProxyRegistryCommands() {
    let stateStore = StateStore()
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }

    XCTAssertEqual(ScrollProxyRegistry.shared.resolveAnchor("top"), .top)
    XCTAssertEqual(ScrollProxyRegistry.shared.resolveAnchor("start"), .topLeading)
    XCTAssertEqual(ScrollProxyRegistry.shared.resolveAnchor("center"), .center)
    XCTAssertEqual(ScrollProxyRegistry.shared.resolveAnchor("bottom"), .bottom)
    XCTAssertEqual(ScrollProxyRegistry.shared.resolveAnchor("end"), .bottomTrailing)

    var receivedEvents: [(String, UnitPoint?, Bool)] = []
    ScrollProxyRegistry.shared.addScrollListener(targetNodeId: "item_42") { id, anchor, animated in
      receivedEvents.append((id, anchor, animated))
    }

    var cmd10 = Aetherux_Protocol_Command()
    cmd10.type = .scrollIntoView
    var scrollIntoViewParams = Aetherux_Protocol_ScrollIntoViewParams()
    scrollIntoViewParams.targetNodeID = "item_42"
    scrollIntoViewParams.animated = true
    scrollIntoViewParams.alignBlock = "center"
    cmd10.payload = .scrollIntoViewParams(scrollIntoViewParams)

    handleProtoCommand(cmd10, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(receivedEvents.count, 1)
    XCTAssertEqual(receivedEvents.first?.0, "item_42")
    XCTAssertEqual(receivedEvents.first?.1, .center)
    XCTAssertEqual(receivedEvents.first?.2, true)

    var cmd11 = Aetherux_Protocol_Command()
    cmd11.type = .scrollNode
    var scrollNodeParams = Aetherux_Protocol_ScrollNodeParams()
    scrollNodeParams.targetNodeID = "item_42"
    scrollNodeParams.animated = false
    scrollNodeParams.x = 12
    scrollNodeParams.y = 34
    cmd11.payload = .scrollNodeParams(scrollNodeParams)

    handleProtoCommand(cmd11, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(receivedEvents.count, 2)
    XCTAssertEqual(receivedEvents.last?.2, false)
  }

  func testFocusRegistrySelectAllAndBlur() {
    #if canImport(UIKit)
      class SpyTextField: UITextField {
        var didBecomeFirstResponder = false
        var didSelectAll = false
        var didResignFirstResponder = false

        override func becomeFirstResponder() -> Bool {
          didBecomeFirstResponder = true
          return true
        }

        override func selectAll(_ sender: Any?) {
          didSelectAll = true
        }

        override func resignFirstResponder() -> Bool {
          didResignFirstResponder = true
          return true
        }
      }
    #elseif canImport(AppKit)
      class SpyTextField: NSTextField {
        var didBecomeFirstResponder = false
        var didSelectAll = false
        var didResignFirstResponder = false

        override func becomeFirstResponder() -> Bool {
          didBecomeFirstResponder = true
          return true
        }

        override func selectText(_ sender: Any?) {
          didSelectAll = true
        }

        override func resignFirstResponder() -> Bool {
          didResignFirstResponder = true
          return true
        }
      }
    #endif

    let stateStore = StateStore()
    FocusRegistry.shared.clear()
    defer { FocusRegistry.shared.clear() }

    let spyField = SpyTextField()
    FocusRegistry.shared.register(nodeId: "email_input", textField: spyField)

    var focusCmd = Aetherux_Protocol_Command()
    focusCmd.type = .focusNode
    var focusParams = Aetherux_Protocol_FocusNodeParams()
    focusParams.targetNodeID = "email_input"
    focusParams.selectAll = true
    focusCmd.payload = .focusNodeParams(focusParams)

    handleProtoCommand(focusCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertTrue(spyField.didBecomeFirstResponder)
    XCTAssertTrue(spyField.didSelectAll)

    var blurCmd = Aetherux_Protocol_Command()
    blurCmd.type = .blurNode
    var blurParams = Aetherux_Protocol_BlurNodeParams()
    blurParams.targetNodeID = "email_input"
    blurCmd.payload = .blurNodeParams(blurParams)

    handleProtoCommand(blurCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertTrue(spyField.didResignFirstResponder)
  }

  func testResolveScreenTransitions() {
    XCTAssertEqual(resolveScreenTransitionToken(1), "fade")
    XCTAssertEqual(resolveScreenTransitionToken(2), "slide-left")
    XCTAssertEqual(resolveScreenTransitionToken(3), "slide-right")
    XCTAssertEqual(resolveScreenTransitionToken(4), "zoom")
    XCTAssertEqual(resolveScreenTransitionToken(5), "none")
    XCTAssertNil(resolveScreenTransitionToken(0))
  }

  func testDirectProtoExecutionAllCommandTypes() {
    let stateStore = StateStore()

    // Case 0: Untrusted storage/session sandbox prefix
    var setCmd = Aetherux_Protocol_Command()
    setCmd.type = .setState
    var setParams = Aetherux_Protocol_SetStateParams()
    setParams.key = "storage.token"
    var lit = Aetherux_Protocol_LiteralValue()
    lit.stringValue = "secret"
    setParams.value = lit
    setCmd.payload = .setStateParams(setParams)
    handleProtoCommand(
      setCmd, stateStore: stateStore, navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: []))
    XCTAssertEqual(
      stateStore.getState(key: "\(SecurityConstants.sandboxPrefix)storage.token"),
      "secret"
    )
    XCTAssertNil(stateStore.getState(key: "storage.token"))

    // Case 7: COMMAND_TYPE_INVALIDATE_RESOURCES
    var invCmd = Aetherux_Protocol_Command()
    invCmd.type = .invalidateResources
    var invParams = Aetherux_Protocol_InvalidateResourcesParams()
    invParams.tagPattern = "users/*"
    invCmd.payload = .invalidateResourcesParams(invParams)
    handleProtoCommand(invCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "sys.resources.invalidated"), "users/*")
    XCTAssertNotNil(stateStore.getState(key: "resource.invalidated.users/*"))

    // Case 12: COMMAND_TYPE_MEDIA_CONTROL
    var mediaCmd = Aetherux_Protocol_Command()
    mediaCmd.type = .mediaControl
    var mediaParams = Aetherux_Protocol_MediaControlParams()
    mediaParams.targetNodeID = "hero_vid"
    mediaParams.command = .seek
    mediaParams.seekTimeSeconds = 42.5
    mediaCmd.payload = .mediaControlParams(mediaParams)
    handleProtoCommand(mediaCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "media.hero_vid.command"), "seek")
    XCTAssertEqual(stateStore.getState(key: "media.hero_vid.seekTimeSeconds"), "42.5")
    XCTAssertEqual(stateStore.getState(key: "media.hero_vid.time"), "42.5")

    // Case 13: COMMAND_TYPE_DIALOG (CUSTOM)
    var dlgCmd = Aetherux_Protocol_Command()
    dlgCmd.type = .dialog
    var dlgParams = Aetherux_Protocol_DialogParams()
    dlgParams.dialogType = .custom
    dlgParams.targetNodeID = "settings_modal"
    dlgParams.open = true
    dlgParams.modal = true
    dlgParams.targetStateKey = "is_settings_open"
    dlgParams.targetBinding = "$modalOpen"
    dlgCmd.payload = .dialogParams(dlgParams)
    handleProtoCommand(dlgCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "modal.settings_modal.open"), "true")
    XCTAssertEqual(stateStore.getState(key: "dialog.settings_modal.open"), "true")
    XCTAssertEqual(stateStore.getState(key: "dialog.settings_modal.modal"), "true")
    XCTAssertEqual(stateStore.getState(key: "is_settings_open"), "true")
    XCTAssertEqual(stateStore.getState(key: "$modalOpen"), "true")

    // Case 14: COMMAND_TYPE_TOGGLE_CLASS
    var classCmd = Aetherux_Protocol_Command()
    classCmd.type = .toggleClass
    var classParams = Aetherux_Protocol_ToggleClassParams()
    classParams.targetNodeID = "card_1"
    classParams.className = "active"
    classParams.toggle = true
    classCmd.payload = .toggleClassParams(classParams)
    handleProtoCommand(classCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "class.card_1.active"), "true")

    // Case 15: COMMAND_TYPE_SET_METADATA
    var metaCmd = Aetherux_Protocol_Command()
    metaCmd.type = .setMetadata
    var metaParams = Aetherux_Protocol_SetMetadataParams()
    metaParams.title = "Dashboard Overview"
    metaCmd.payload = .setMetadataParams(metaParams)
    handleProtoCommand(metaCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "sys.screen_title"), "Dashboard Overview")

    // Case 19: COMMAND_TYPE_CAMERA
    var camCmd = Aetherux_Protocol_Command()
    camCmd.type = .camera
    var camParams = Aetherux_Protocol_CameraParams()
    camParams.action = .capturePhoto
    camParams.facing = .front
    camParams.quality = 0.85
    camParams.allowEditing = true
    camParams.targetStateKey = "captured_photo"
    camParams.targetBinding = "$photo"
    camCmd.payload = .cameraParams(camParams)
    handleProtoCommand(camCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "sys.camera.action"), "capture_photo")
    XCTAssertEqual(stateStore.getState(key: "sys.camera.facing"), "front")
    XCTAssertEqual(stateStore.getState(key: "sys.camera.allow_editing"), "true")
    XCTAssertNil(stateStore.getState(key: "captured_photo"))
    XCTAssertNil(stateStore.getState(key: "$photo"))

    // Case 20: COMMAND_TYPE_SERIALIZE_FORM
    FormRegistry.shared.registerField(formId: "login_form", fieldName: "username", value: "alice")
    var formCmd = Aetherux_Protocol_Command()
    formCmd.type = .serializeForm
    var formParams = Aetherux_Protocol_SerializeFormParams()
    formParams.formNodeID = "login_form"
    formParams.targetStateKey = "login_payload"
    formCmd.payload = .serializeFormParams(formParams)
    handleProtoCommand(formCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "login_payload"), "{\"username\":\"alice\"}")
    XCTAssertEqual(stateStore.getState(key: "$form"), "{\"username\":\"alice\"}")
  }

  func testThrottleMsGatesHandleProtoAction() {
    let stateStore = StateStore()
    var toggleCmd = Aetherux_Protocol_Command()
    toggleCmd.type = .toggleState
    var toggleParams = Aetherux_Protocol_ToggleStateParams()
    toggleParams.key = "throttled_flag"
    toggleCmd.payload = .toggleStateParams(toggleParams)

    var action = Aetherux_Protocol_Action()
    action.throttleMs = 5000
    action.commands = [toggleCmd]

    handleProtoAction(action, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "throttled_flag"), "true")

    // Second immediate call within throttle window should be suppressed
    handleProtoAction(action, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "throttled_flag"), "true")
  }

  func testSlice8MediaRegistryDispatchAllVariants() {
    let stateStore = StateStore()
    MediaRegistry.shared.clear()
    defer { MediaRegistry.shared.clear() }

    let player = AVPlayer()
    MediaRegistry.shared.register(nodeId: "vid_1", player: player)
    XCTAssertNotNil(MediaRegistry.shared.player(for: "vid_1"))

    // 1. Set Muted via Proto command
    var muteCmd = Aetherux_Protocol_Command()
    muteCmd.type = .mediaControl
    var muteParams = Aetherux_Protocol_MediaControlParams()
    muteParams.targetNodeID = "vid_1"
    muteParams.command = .setMuted
    muteParams.muted = true
    muteCmd.payload = .mediaControlParams(muteParams)
    handleProtoCommand(muteCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertTrue(player.isMuted)

    // 2. Set Volume via Proto command (with clamping)
    var volCmd = Aetherux_Protocol_Command()
    volCmd.type = .mediaControl
    var volParams = Aetherux_Protocol_MediaControlParams()
    volParams.targetNodeID = "vid_1"
    volParams.command = .setVolume
    volParams.volume = 0.45
    volCmd.payload = .mediaControlParams(volParams)
    handleProtoCommand(volCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(player.volume, 0.45, accuracy: 0.001)

    // 3. Direct dispatch variants (play, pause, stop, seek, set_muted, set_volume)
    MediaRegistry.shared.dispatch(
      targetId: "vid_1", command: "MEDIA_COMMAND_SET_MUTED", muted: false)
    XCTAssertFalse(player.isMuted)
    MediaRegistry.shared.dispatch(
      targetId: "vid_1", command: "MEDIA_COMMAND_SET_VOLUME", volume: 2.5)
    XCTAssertEqual(player.volume, 1.0, accuracy: 0.001)
    MediaRegistry.shared.dispatch(targetId: "vid_1", command: "MEDIA_COMMAND_PLAY")
    MediaRegistry.shared.dispatch(targetId: "vid_1", command: "MEDIA_COMMAND_PAUSE")
    MediaRegistry.shared.dispatch(
      targetId: "vid_1", command: "MEDIA_COMMAND_SEEK", seekTimeSeconds: 12.5)
    MediaRegistry.shared.dispatch(targetId: "vid_1", command: "MEDIA_COMMAND_STOP")

    MediaRegistry.shared.unregister(nodeId: "vid_1")
    XCTAssertNil(MediaRegistry.shared.player(for: "vid_1"))
  }

  func testSlice9ToggleClassCommandsWriteClassState() {
    let stateStore = StateStore()

    // Node starts with static classes ["card", "elevated"]
    // Toggle "elevated" -> false, toggle "highlighted" -> true via Proto command
    var disableElevated = Aetherux_Protocol_Command()
    disableElevated.type = .toggleClass
    var p1 = Aetherux_Protocol_ToggleClassParams()
    p1.targetNodeID = "node_9"
    p1.className = "elevated"
    p1.toggle = false
    disableElevated.payload = .toggleClassParams(p1)
    handleProtoCommand(
      disableElevated, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)

    var enableHighlighted = Aetherux_Protocol_Command()
    enableHighlighted.type = .toggleClass
    var p2 = Aetherux_Protocol_ToggleClassParams()
    p2.targetNodeID = "node_9"
    p2.className = "highlighted"
    p2.toggle = true
    enableHighlighted.payload = .toggleClassParams(p2)
    handleProtoCommand(
      enableHighlighted, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)

    XCTAssertEqual(stateStore.getState(key: "class.node_9.elevated"), "false")
    XCTAssertEqual(stateStore.getState(key: "class.node_9.highlighted"), "true")
  }

  func testSlice9DialogVisibilityFallbackAndWindowTitle() {
    let stateStore = StateStore()
    let navListener = MockNavigationListener()

    // Test COMMAND_TYPE_SET_METADATA updates stateStore & NavigationListener
    var metaCmd = Aetherux_Protocol_Command()
    metaCmd.type = .setMetadata
    var metaParams = Aetherux_Protocol_SetMetadataParams()
    metaParams.title = "Profile Settings"
    metaCmd.payload = .setMetadataParams(metaParams)
    handleProtoCommand(
      metaCmd, stateStore: stateStore, navigationListener: navListener, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "sys.screen_title"), "Profile Settings")
    XCTAssertEqual(navListener.lastTitle, "Profile Settings")

    // Test custom dialog command sets both modal.<id>.open and dialog.<id>.open
    var dialogParams = Aetherux_Protocol_DialogParams()
    dialogParams.dialogType = .custom
    dialogParams.targetNodeID = "foo"
    dialogParams.open = true
    handleProtoCommand(
      cmd(.dialog, .dialogParams(dialogParams)), stateStore: stateStore, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "dialog.foo.open"), "true")
    XCTAssertEqual(stateStore.getState(key: "modal.foo.open"), "true")
  }

  func testSlice11ScrollNodePixelCoordinateScrolling() {
    let stateStore = StateStore()
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }

    #if canImport(UIKit)
      let scrollView = UIScrollView(frame: CGRect(x: 0, y: 0, width: 300, height: 600))
      scrollView.contentSize = CGSize(width: 1000, height: 2000)
    #elseif canImport(AppKit)
      let scrollView = NSScrollView(frame: CGRect(x: 0, y: 0, width: 300, height: 600))
      scrollView.documentView = NSView(frame: CGRect(x: 0, y: 0, width: 1000, height: 2000))
    #endif
    ScrollProxyRegistry.shared.register(nodeId: "main_scroll", scrollView: scrollView)

    // Absolute scroll to (120, 340)
    var absCmd = Aetherux_Protocol_Command()
    absCmd.type = .scrollNode
    var absParams = Aetherux_Protocol_ScrollNodeParams()
    absParams.targetNodeID = "main_scroll"
    absParams.x = 120
    absParams.y = 340
    absParams.relative = false
    absParams.animated = false
    absCmd.payload = .scrollNodeParams(absParams)
    handleProtoCommand(absCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    #if canImport(UIKit)
      XCTAssertEqual(scrollView.contentOffset.x, 120, accuracy: 0.5)
      XCTAssertEqual(scrollView.contentOffset.y, 340, accuracy: 0.5)
    #elseif canImport(AppKit)
      XCTAssertEqual(scrollView.contentView.bounds.origin.x, 120, accuracy: 0.5)
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 340, accuracy: 0.5)
    #endif

    // Relative scroll by delta (+30, +60) -> (150, 400)
    var relCmd = Aetherux_Protocol_Command()
    relCmd.type = .scrollNode
    var relParams = Aetherux_Protocol_ScrollNodeParams()
    relParams.targetNodeID = "main_scroll"
    relParams.deltaX = 30
    relParams.deltaY = 60
    relParams.relative = true
    relParams.animated = false
    relCmd.payload = .scrollNodeParams(relParams)
    handleProtoCommand(relCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    #if canImport(UIKit)
      XCTAssertEqual(scrollView.contentOffset.x, 150, accuracy: 0.5)
      XCTAssertEqual(scrollView.contentOffset.y, 400, accuracy: 0.5)
    #elseif canImport(AppKit)
      XCTAssertEqual(scrollView.contentView.bounds.origin.x, 150, accuracy: 0.5)
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 400, accuracy: 0.5)
    #endif
  }

  func testSlice12ResourceCacheAndRegexInvalidation() {
    let stateStore = StateStore()
    ResourceCacheManager.shared.clear()
    defer { ResourceCacheManager.shared.clear() }

    // Pre-populate cache entries with raw responses, as `fetchResource` stores them.
    ResourceCacheManager.shared.set(
      resourceId: "users_list",
      url: "https://example.invalid/api/users",
      contentType: "application/json",
      body: Data("{\"users\":[\"alice\"]}".utf8)
    )
    ResourceCacheManager.shared.set(
      resourceId: "posts_list",
      url: "https://example.invalid/api/posts",
      contentType: "application/json",
      body: Data("{\"posts\":[\"hello\"]}".utf8)
    )

    // COMMAND_TYPE_FETCH_RESOURCE with forceRefetch = false replays the cached response through
    // the core immediately: the body lands under the resource id, like a network response.
    var fetchCmd = Aetherux_Protocol_Command()
    fetchCmd.type = .fetchResource
    var fetchParams = Aetherux_Protocol_FetchResourceParams()
    fetchParams.resourceID = "users_list"
    fetchParams.url = "https://example.invalid/api/users"
    fetchParams.forceRefetch = false
    fetchCmd.payload = .fetchResourceParams(fetchParams)
    handleProtoCommand(fetchCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "users_list"), "{\"users\":[\"alice\"]}")
    XCTAssertEqual(stateStore.getState(key: "resource.users_list.data"), "{\"users\":[\"alice\"]}")
    XCTAssertEqual(stateStore.getState(key: "resource.users_list.status"), "loaded")

    // Glob invalidation evicts matching entries while keeping non-matching entries. Patterns are
    // globs only; regular expression syntax is treated literally.
    XCTAssertTrue(ResourceCacheManager.shared.invalidate(tagPattern: "^users_.*").isEmpty)
    let evicted = ResourceCacheManager.shared.invalidate(tagPattern: "users_*")
    XCTAssertEqual(evicted.count, 1)
    XCTAssertEqual(evicted.first?.resourceId, "users_list")
    XCTAssertNil(ResourceCacheManager.shared.get(resourceId: "users_list"))
    XCTAssertNotNil(ResourceCacheManager.shared.get(resourceId: "posts_list"))
  }

  func testSlice12RouterForwardStackAndPrefetch() {
    let stateStore = StateStore()
    let navListener = MockNavigationListener()
    Router.shared.clear()
    PrefetchManager.shared.clear()
    defer {
      Router.shared.clear()
      PrefetchManager.shared.clear()
    }

    Router.shared.push("/home")
    Router.shared.push("/feed")
    Router.shared.push("/profile")
    XCTAssertEqual(Router.shared.history, ["/home", "/feed", "/profile"])

    let popped1 = Router.shared.pop()
    let popped2 = Router.shared.pop()
    XCTAssertEqual(popped1, "/profile")
    XCTAssertEqual(popped2, "/feed")
    XCTAssertEqual(Router.shared.forwardStack, ["/profile", "/feed"])

    // Navigate with historyDelta = +2 moves forward twice
    var fwdCmd = Aetherux_Protocol_Command()
    fwdCmd.type = .navigate
    var fwdParams = Aetherux_Protocol_NavigateParams()
    fwdParams.historyDelta = 2
    fwdCmd.payload = .navigateParams(fwdParams)
    handleProtoCommand(
      fwdCmd, stateStore: stateStore, navigationListener: navListener, trust: .hostOwned)
    XCTAssertEqual(Router.shared.history, ["/home", "/feed", "/profile"])
    XCTAssertTrue(Router.shared.forwardStack.isEmpty)
    XCTAssertEqual(navListener.lastUrl, "/profile")

    // Navigate with prefetchStrategy != .none warms route URL
    var navCmd = Aetherux_Protocol_Command()
    navCmd.type = .navigate
    var navParams = Aetherux_Protocol_NavigateParams()
    navParams.screenID = "/notifications"
    navParams.prefetchStrategy = .hover
    navCmd.payload = .navigateParams(navParams)
    handleProtoCommand(
      navCmd, stateStore: stateStore, navigationListener: navListener, trust: .hostOwned)
    XCTAssertTrue(PrefetchManager.shared.prefetchedRoutes.contains("/notifications"))
  }

  @MainActor
  func testPostAuditFinalPolishMicroGaps() async {
    let stateStore = StateStore()

    // 1. MediaRegistry deferred play handler for preload="none" (deferPrepare == true)
    MediaRegistry.shared.clear()
    defer { MediaRegistry.shared.clear() }
    var deferredTriggered = false
    MediaRegistry.shared.registerDeferredPlayHandler(nodeId: "vid_deferred") {
      deferredTriggered = true
    }
    MediaRegistry.shared.dispatch(targetId: "vid_deferred", command: "MEDIA_COMMAND_PLAY")
    XCTAssertTrue(deferredTriggered)

    // 2. DialogParams.modal writes dialog.<id>.modal
    var dialogParams = Aetherux_Protocol_DialogParams()
    dialogParams.dialogType = .custom
    dialogParams.targetNodeID = "dlg_modal_test"
    dialogParams.open = true
    dialogParams.modal = false
    handleProtoCommand(
      cmd(.dialog, .dialogParams(dialogParams)), stateStore: stateStore, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "dialog.dlg_modal_test.open"), "true")
    XCTAssertEqual(stateStore.getState(key: "dialog.dlg_modal_test.modal"), "false")

    // 3. SerializeFormParams writes to both targetStateKey and targetBinding (defaulting targetBinding to "$form")
    FormRegistry.shared.registerField(formId: "frm_polish", fieldName: "email", value: "a@b.com")
    var serializeBoth = Aetherux_Protocol_SerializeFormParams()
    serializeBoth.formNodeID = "frm_polish"
    serializeBoth.targetStateKey = "form.saved"
    serializeBoth.targetBinding = "local.form_bind"
    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(serializeBoth)), stateStore: stateStore,
      navigationListener: nil, trust: .hostOwned)
    XCTAssertNotNil(stateStore.getState(key: "form.saved"))
    XCTAssertNotNil(stateStore.getState(key: "local.form_bind"))

    var serializeDefaultBinding = Aetherux_Protocol_SerializeFormParams()
    serializeDefaultBinding.formNodeID = "frm_polish"
    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(serializeDefaultBinding)), stateStore: stateStore,
      navigationListener: nil, trust: .hostOwned)
    XCTAssertNotNil(stateStore.getState(key: "$form"))

    // 4. ServerActionParams.target_binding writes to both targetStateKey and targetBinding
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    defer { urlSessionForServerActions = URLSession.shared }

    MockURLProtocol.requestHandler = { req in
      let resp = HTTPURLResponse(
        url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (resp, Data("{\"ok\":true}".utf8))
    }

    await executeServerAction(
      urlStr: "https://example.com/api/submit",
      params: [:],
      targetKey: "server.state_key",
      targetBinding: "server.binding_key",
      stateStore: stateStore,
      trust: .hostOwned
    )
    XCTAssertEqual(stateStore.getState(key: "server.state_key"), "{\"ok\":true}")
    XCTAssertEqual(stateStore.getState(key: "server.binding_key"), "{\"ok\":true}")
  }

  func testInheritedTextDecorationAccentColorListStyleAndLazyViewLiveUpdate() throws {
    let stateStore = StateStore()
    let parentViewport = AetherHostState()

    func makeRoot(colorArgb: UInt32) -> Aetherux_Protocol_UINode {
      var root = Aetherux_Protocol_UINode()
      root.id = "root"
      root.type = .box
      root.layoutStyle.accentColor.argb = colorArgb
      root.layoutStyle.listStyleType = .square
      root.layoutStyle.textStyle.color.argb = colorArgb
      root.layoutStyle.textStyle.textDecoration = .underline

      var childTxt = Aetherux_Protocol_UINode()
      childTxt.id = "child_txt"
      childTxt.type = .text
      childTxt.textValue = "Underlined child"
      root.children.append(childTxt)

      for (id, ty): (String, Aetherux_Protocol_NodeType) in [
        ("child_cb", .checkbox),
        ("child_radio", .radioButton),
        ("child_slider", .slider),
        ("child_sw", .switch),
        ("child_prog", .progress),
      ] {
        var c = Aetherux_Protocol_UINode()
        c.id = id
        c.type = ty
        root.children.append(c)
      }

      var ul = Aetherux_Protocol_UINode()
      ul.id = "child_ul"
      ul.type = .box
      ul.semanticTag = .ul
      var li = Aetherux_Protocol_UINode()
      li.id = "child_li"
      li.type = .box
      li.semanticTag = .li
      ul.children.append(li)
      root.children.append(ul)

      var lazy = Aetherux_Protocol_UINode()
      lazy.id = "lazy_slot"
      lazy.type = .lazyView
      root.children.append(lazy)
      return root
    }

    var screen1 = Aetherux_Protocol_UIScreen()
    screen1.screenID = "screen1"
    screen1.root = makeRoot(colorArgb: 0xFFFF_0000)
    try applySerializedLayout(
      bytes: TestLinker.link(screen1), viewportState: parentViewport, stateStore: stateStore)
    let vp1 = parentViewport.getRawPointerOrZero()

    let childTxt = try XCTUnwrap(parentViewport.findNodeById("child_txt"))
    XCTAssertEqual(childTxt.resolvedTextDecorationCode(vp: vp1), 1)

    for id in ["child_cb", "child_radio", "child_slider", "child_sw", "child_prog"] {
      let n = try XCTUnwrap(parentViewport.findNodeById(id))
      XCTAssertEqual(
        n.accentColorVal(vp: vp1, viewportState: parentViewport),
        Color(argb: 0xFFFF_0000),
        id
      )
    }

    let childLi = try XCTUnwrap(parentViewport.findNodeById("child_li"))
    XCTAssertEqual(childLi.listMarkerStyleVal(vp: vp1), .square)

    // Mount a lazy sub-viewport and verify later parent style updates reach it.
    let subViewport = AetherHostState()
    defer { withExtendedLifetime((parentViewport, subViewport)) {} }
    let lazyNode1 = try XCTUnwrap(parentViewport.findNodeById("lazy_slot"))
    _ = subViewport.inheritTextFrom(parent: parentViewport, nodeHandle: lazyNode1.handle)

    var subScreen = Aetherux_Protocol_UIScreen()
    subScreen.screenID = "sub_screen"
    subScreen.root.id = "sub_root"
    subScreen.root.type = .box
    var subTxt = Aetherux_Protocol_UINode()
    subTxt.id = "sub_txt"
    subTxt.type = .text
    subTxt.textValue = "Lazy text"
    subScreen.root.children.append(subTxt)
    try applySerializedLayout(
      bytes: TestLinker.link(subScreen), viewportState: subViewport, stateStore: stateStore)

    let subVp1 = subViewport.getRawPointerOrZero()
    let subTxtNode1 = try XCTUnwrap(subViewport.findNodeById("sub_txt"))
    XCTAssertEqual(
      subTxtNode1.textColorVal(vp: subVp1, viewportState: subViewport),
      Color(argb: 0xFFFF_0000)
    )

    // Update parent screen's color to blue and re-sync the already-mounted lazy sub-viewport.
    var screen2 = Aetherux_Protocol_UIScreen()
    screen2.screenID = "screen1"
    screen2.root = makeRoot(colorArgb: 0xFF00_00FF)
    try applySerializedLayout(
      bytes: TestLinker.link(screen2), viewportState: parentViewport, stateStore: stateStore)
    let lazyNode2 = try XCTUnwrap(parentViewport.findNodeById("lazy_slot"))
    let changed = subViewport.inheritTextFrom(parent: parentViewport, nodeHandle: lazyNode2.handle)
    XCTAssertFalse(changed.isEmpty)
    let subVp2 = subViewport.getRawPointerOrZero()
    let subTxtNode2 = try XCTUnwrap(subViewport.findNodeById("sub_txt"))
    XCTAssertEqual(
      subTxtNode2.textColorVal(vp: subVp2, viewportState: subViewport),
      Color(argb: 0xFF00_00FF)
    )
  }

  func testCssSizedControlsClearIntrinsicFloorsForCompact28ptHeight() throws {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    defer { withExtendedLifetime(viewportState) {} }

    var heightStyle = Aetherux_Protocol_LayoutStyle()
    heightStyle.height.dp = 28

    var maxHeightStyle = Aetherux_Protocol_LayoutStyle()
    maxHeightStyle.maxHeight.dp = 28

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack

    for (id, ty, style): (String, Aetherux_Protocol_NodeType, Aetherux_Protocol_LayoutStyle) in [
      ("seg_h28", .segmentedControl, heightStyle),
      ("slider_h28", .slider, heightStyle),
      ("cb_h28", .checkbox, heightStyle),
      ("sw_h28", .switch, heightStyle),
      ("btn_maxh28", .button, maxHeightStyle),
    ] {
      var c = Aetherux_Protocol_UINode()
      c.id = id
      c.type = ty
      c.layoutStyle = style
      root.children.append(c)
    }

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "css_sized_controls"
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    for id in ["seg_h28", "slider_h28", "cb_h28", "sw_h28"] {
      let node = try XCTUnwrap(viewportState.findNodeById(id))
      let flags = node.renderFlags(vp: vp)
      XCTAssertNotEqual(flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT, 0, id)
    }
    let btnNode = try XCTUnwrap(viewportState.findNodeById("btn_maxh28"))
    let btnFlags = btnNode.renderFlags(vp: vp)
    XCTAssertNotEqual(btnFlags & RENDER_FLAG_HAS_MIN_MAX_HEIGHT, 0)
    XCTAssertEqual(btnNode.layoutStyleMaxHeightDp(vp: vp), 28, accuracy: 0.01)
  }

  func testHorizontalSwipeRowInScrollViewPreservesDragAxisAndRenderFlags() throws {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    defer { withExtendedLifetime(viewportState) {} }

    var row = Aetherux_Protocol_UINode()
    row.id = "swipe_row"
    row.type = .box
    row.gesture.dragAxis = .horizontal

    var leftCmd = Aetherux_Protocol_Command()
    leftCmd.type = .setState
    leftCmd.setStateParams.key = "swiped"
    leftCmd.setStateParams.value.stringValue = "left"
    var leftAction = Aetherux_Protocol_Action()
    leftAction.trigger = "onSwipeLeft"
    leftAction.commands = [leftCmd]

    var rightCmd = Aetherux_Protocol_Command()
    rightCmd.type = .setState
    rightCmd.setStateParams.key = "swiped"
    rightCmd.setStateParams.value.stringValue = "right"
    var rightAction = Aetherux_Protocol_Action()
    rightAction.trigger = "onSwipeRight"
    rightAction.commands = [rightCmd]
    row.actions = [leftAction, rightAction]

    var sv = Aetherux_Protocol_UINode()
    sv.id = "list_scroll"
    sv.type = .scrollView
    sv.children = [row]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "swipe_in_scroll"
    screen.root = sv
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let rowNode = try XCTUnwrap(viewportState.findNodeById("swipe_row"))
    XCTAssertEqual(Int(rowNode.gestureDragAxis(vp: vp)), DragAxisGate.horizontal)
    XCTAssertNotEqual(rowNode.renderFlags(vp: vp) & RENDER_FLAG_HAS_GESTURES_OR_DRAG, 0)
    XCTAssertTrue(rowNode.hasAction(forTriggers: ["onSwipeLeft"], vp: vp))
    XCTAssertTrue(rowNode.hasAction(forTriggers: ["onSwipeRight"], vp: vp))
  }

  @MainActor
  func testScrollViewPullToRefreshFiresActionAndTracksRefreshingStateWithoutRouteReload()
    async throws
  {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    defer { withExtendedLifetime(viewportState) {} }

    var setSyncingCmd = Aetherux_Protocol_Command()
    setSyncingCmd.type = .setState
    setSyncingCmd.setStateParams.key = "isSyncing"
    setSyncingCmd.setStateParams.value.stringValue = "true"

    var setCountCmd = Aetherux_Protocol_Command()
    setCountCmd.type = .setState
    setCountCmd.setStateParams.key = "refreshCount"
    setCountCmd.setStateParams.value.stringValue = "1"

    var refreshAction = Aetherux_Protocol_Action()
    refreshAction.trigger = "onRefresh"
    refreshAction.commands = [setSyncingCmd, setCountCmd]

    var refreshingBinding = Aetherux_Protocol_StateBinding()
    refreshingBinding.key = "refreshing"
    refreshingBinding.ast.identExpr.name = "isSyncing"

    var sv = Aetherux_Protocol_UINode()
    sv.id = "ptr_scroll"
    sv.type = .scrollView
    sv.scrollRefreshing = false
    sv.stateBindings = [refreshingBinding]
    sv.actions = [refreshAction]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "ptr_screen"
    screen.root = sv
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let svNode = try XCTUnwrap(viewportState.findNodeById("ptr_scroll"))
    XCTAssertFalse(svNode.scrollRefreshing(vp: vp))
    XCTAssertTrue(svNode.hasAction(forTriggers: ["onRefresh"], vp: vp))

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
    let drainSub = StateChangeDrain.drain(for: stateStore).events.sink { event in
      _ = viewportState.applyChangedKeysFast(event.changes.map(\.key))
    }
    defer { drainSub.cancel() }
    let refreshTask = Task { @MainActor in
      await ScrollPullToRefreshModifier.performRefresh(
        scroll: svNode, nodeId: "ptr_scroll", context: ctx)
    }

    // Give the task a beat to execute `onRefresh` and enter the refreshing wait loop.
    try await Task.sleep(nanoseconds: 80_000_000)
    XCTAssertEqual(stateStore.getState(key: "refreshCount"), "1")
    XCTAssertEqual(stateStore.getState(key: "isSyncing"), "true")
    let vpDuring = viewportState.getRawPointerOrZero()
    let liveDuring = try XCTUnwrap(viewportState.findNodeById("ptr_scroll"))
    XCTAssertTrue(liveDuring.scrollRefreshing(vp: vpDuring))

    // Clearing the bound state ends the pull-to-refresh task cleanly.
    stateStore.setState(key: "isSyncing", value: "false")
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    await refreshTask.value
    let vpAfter = viewportState.getRawPointerOrZero()
    let liveAfter = try XCTUnwrap(viewportState.findNodeById("ptr_scroll"))
    XCTAssertFalse(liveAfter.scrollRefreshing(vp: vpAfter))
  }

  @MainActor
  func testScrollViewScriptOnlyProtoActionRefreshWaitsForAsyncRefreshingAndFlatScrollViewSyncs()
    async throws
  {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(key: "isSyncing", value: "false")
    defer { withExtendedLifetime(viewportState) {} }

    var refreshAction = Aetherux_Protocol_Action()
    refreshAction.trigger = "onRefresh"
    refreshAction.scriptPayload =
      "Aether.write('isSyncing', 'true'); Aether.write('scriptRefreshCount', '1');"

    var refreshingBinding = Aetherux_Protocol_StateBinding()
    refreshingBinding.key = "refreshing"
    refreshingBinding.ast.identExpr.name = "isSyncing"

    var row = Aetherux_Protocol_UINode()
    row.id = "row_0"
    row.type = .text
    row.textValue = "Mail"
    row.layoutStyle.height.dp = 48

    var wrap = Aetherux_Protocol_UINode()
    wrap.id = "wrap"
    wrap.type = .stack
    wrap.layoutStyle.direction = .vertical
    wrap.children = [row]

    var sv = Aetherux_Protocol_UINode()
    sv.id = "ptr_script_scroll"
    sv.type = .scrollView
    sv.layoutStyle.direction = .vertical
    sv.scrollRefreshing = false
    sv.stateBindings = [refreshingBinding]
    sv.actions = [refreshAction]
    sv.children = [wrap]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "ptr_script_screen"
    screen.root = sv
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    let svNode = try XCTUnwrap(viewportState.findNodeById("ptr_script_scroll"))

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
    let drainSub = StateChangeDrain.drain(for: stateStore).events.sink { event in
      _ = viewportState.applyChangedKeysFast(event.changes.map(\.key))
    }
    defer { drainSub.cancel() }

    // 1. SwiftUI `ScrollPullToRefreshModifier.performRefresh` sleeps briefly for script-only
    //    `protoAction`s so `isSyncing = true` keeps the spinner active until reset.
    let refreshTask = Task { @MainActor in
      await ScrollPullToRefreshModifier.performRefresh(
        scroll: svNode, nodeId: "ptr_script_scroll", context: ctx)
    }
    for _ in 0..<50 {
      let curVp = viewportState.getRawPointerOrZero()
      let isSync = stateStore.getState(key: "scriptRefreshCount") == "1"
        && (viewportState.findNodeById("ptr_script_scroll")?.scrollRefreshing(vp: curVp) ?? false)
      if isSync { break }
      try await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertEqual(stateStore.getState(key: "scriptRefreshCount"), "1")
    XCTAssertEqual(stateStore.getState(key: "isSyncing"), "true")
    let vpDuring = viewportState.getRawPointerOrZero()
    XCTAssertTrue(
      try XCTUnwrap(viewportState.findNodeById("ptr_script_scroll")).scrollRefreshing(vp: vpDuring))

    stateStore.setState(key: "isSyncing", value: "false")
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    await refreshTask.value

    #if canImport(UIKit)
      // 2. UIKit `FlatScrollView` defers `endRefreshing()` across async script dispatch and ends it
      //    once `scrollRefreshing` clears on `submit(...)`.
      final class SpyRefreshControl: UIRefreshControl {
        var activeRefreshing = false
        var endCount = 0

        override var isRefreshing: Bool {
          activeRefreshing || super.isRefreshing
        }

        override func beginRefreshing() {
          activeRefreshing = true
          super.beginRefreshing()
        }

        override func endRefreshing() {
          activeRefreshing = false
          endCount += 1
          super.endRefreshing()
        }
      }

      let curVp = viewportState.getRawPointerOrZero()
      let curScroll = try XCTUnwrap(viewportState.findNodeById("ptr_script_scroll"))
      let plan = try XCTUnwrap(
        planLazyScroll(
          scroll: curScroll,
          vp: curVp,
          viewportState: viewportState,
          stateStore: stateStore,
          isVirtualized: false,
          isNested: false,
          allowOptedOut: true
        ).plan)
      let flatScroll = FlatScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
      let hostVC = UIViewController()
      hostVC.view.addSubview(flatScroll)
      window.rootViewController = hostVC
      window.makeKeyAndVisible()
      flatScroll.layoutIfNeeded()
      defer {
        flatScroll.release()
        window.isHidden = true
        window.rootViewController = nil
      }
      flatScroll.setEnvironment(
        viewportState: viewportState,
        density: 1.0,
        fontScale: 1.0,
        isRtl: false,
        dark: false,
        actionEnv: FlatActionEnv(viewportState: viewportState, stateStore: stateStore),
        hybridContent: { _, _, _ in AnyView(EmptyView()) },
        itemFallbackBuilder: nil,
        layoutCache: nil
      )
      let spyRc = SpyRefreshControl()
      flatScroll.refreshControl = spyRc
      flatScroll.configurePullToRefresh(node: curScroll, vp: curVp, nodeId: "ptr_script_scroll")
      flatScroll.submit(plan: plan, vp: curVp)

      XCTAssertTrue(flatScroll.refreshControl === spyRc)
      XCTAssertFalse(spyRc.isRefreshing)
      stateStore.setState(key: "scriptRefreshCount", value: "0")
      spyRc.beginRefreshing()
      XCTAssertTrue(spyRc.isRefreshing)
      flatScroll.handlePullToRefresh()
      for _ in 0..<50 {
        let liveVp = viewportState.getRawPointerOrZero()
        let isSync = stateStore.getState(key: "scriptRefreshCount") == "1"
          && (viewportState.findNodeById("ptr_script_scroll")?.scrollRefreshing(vp: liveVp)
            ?? false)
        if isSync { break }
        try await Task.sleep(nanoseconds: 20_000_000)
      }
      // Allow any @MainActor completion idle check to settle and confirm `endRefreshing()` was not
      // called while `scrollRefreshing` is true.
      try await Task.sleep(nanoseconds: 50_000_000)
      XCTAssertEqual(stateStore.getState(key: "scriptRefreshCount"), "1")
      XCTAssertEqual(stateStore.getState(key: "isSyncing"), "true")
      XCTAssertTrue(spyRc.isRefreshing)
      XCTAssertEqual(spyRc.endCount, 0)

      stateStore.setState(key: "isSyncing", value: "false")
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      let clearedVp = viewportState.getRawPointerOrZero()
      flatScroll.submit(plan: plan, vp: clearedVp)
      XCTAssertFalse(spyRc.isRefreshing)
      XCTAssertGreaterThanOrEqual(spyRc.endCount, 1)
    #endif
  }
}
