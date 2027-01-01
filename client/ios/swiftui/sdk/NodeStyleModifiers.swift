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

// Box-model layout, paint/border facet caches, style modifiers, and accessibility modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

@MainActor
extension NodeRenderer {
  func renderStyledNodeContent(flags: UInt64) -> some View {
    let upbNode = node.upb(vp: vp)
    let hasSemanticsExtras = (flags & RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0
    let nodeLayoutDirection = hasSemanticsExtras ? node.layoutDirectionVal(vp: vp) : nil
    let nodeIsAutoDir = hasSemanticsExtras && node.isAutoLayoutDirectionVal(vp: vp)
    let effectiveRenderer: NodeRenderer = {
      if let dir = nodeLayoutDirection {
        return withLayoutDirection(dir, isAuto: nodeIsAutoDir)
      }
      return self
    }()
    let effectiveLayoutDirection = effectiveRenderer.layoutDirection
    let isRtl = effectiveLayoutDirection == .rightToLeft

    let hasInteractionStyles = (flags & RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE) != 0
    // The states the node styles; only these are tracked. A set's states come with one linked
    // combo per subset, so hovered-and-pressed or focused-and-hovered read the cascade's own
    // result for that combination (`UpbNode.stateStyle`) rather than one state winning.
    let styledStates: StyleState = hasInteractionStyles ? upbNode.interactionStates(vp: vp) : []
    var activeStates: StyleState = []
    if isHovered && styledStates.contains(.hover) { activeStates.insert(.hover) }
    if isPressed && styledStates.contains(.pressed) { activeStates.insert(.pressed) }
    // iOS focus on a non-text view is keyboard / accessibility driven, so a focused node is
    // also `:focus-visible`.
    if isFocused && !styledStates.isDisjoint(with: [.focus, .focusVisible]) {
      activeStates.formUnion([.focus, .focusVisible])
    }
    // The node's style under `activeStates`; invalid while no styled state is on, so the base
    // accessors below apply.
    let stateUpb: UpbNode = {
      guard !activeStates.isEmpty else { return UpbNode(handle: -1) }
      let styled = upbNode.stateStyle(vp: vp, active: activeStates)
      return styled.handle == upbNode.handle ? UpbNode(handle: -1) : styled
    }()
    let inState = stateUpb.isValid
    // The hover / pressed / focus text style (`color`, `font-weight`, `font-style`,
    // `text-decoration`, `text-transform`, `font-size`, `line-height`, `letter-spacing`,
    // `text-align`, `font-family`, `text-decoration-style`, `text-shadow`), for this node's own
    // text and the descendants that inherit from it (`InteractionText`). Nil when the state
    // leaves every text property as is, so an outer hovered ancestor's text style still reaches
    // text this node passes it to.
    let stateInteractionText: InteractionText? = {
      guard inState else { return nil }
      let stateFlags = stateUpb.renderFlags(vp: vp)
      guard (stateFlags & STYLE_MASK_TEXT_STYLE) != 0 else { return nil }
      let hasColor = (stateFlags & RENDER_FLAG_TEXT_HAS_COLOR) != 0
      let hasWeight = (stateFlags & RENDER_FLAG_TEXT_HAS_FONT_WEIGHT) != 0
      let hasSize = (stateFlags & RENDER_FLAG_TEXT_HAS_FONT_SIZE) != 0
      let hasLhOrAlign = (stateFlags & RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN) != 0
      let hasExtras = (stateFlags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0

      let color: Color? = {
        guard hasColor,
          let c = stateUpb.textColorVal(vp: vp, viewportState: viewportState),
          c != upbNode.textColorVal(vp: vp, viewportState: viewportState)
        else { return nil }
        return c
      }()
      let fontWeightCss: Int32? = {
        guard hasWeight else { return nil }
        let fw = stateUpb.layoutStyleTextStyleFontWeight(vp: vp)
        guard fw > 0, fw != upbNode.layoutStyleTextStyleFontWeight(vp: vp) else { return nil }
        return fw
      }()
      let fontStyleCode: Int32? = {
        guard hasExtras else { return nil }
        let fs = stateUpb.layoutStyleTextStyleFontStyle(vp: vp)
        guard fs != 0, fs != upbNode.layoutStyleTextStyleFontStyle(vp: vp) else { return nil }
        return fs
      }()
      let textDecorationCode: Int32? = {
        guard hasExtras else { return nil }
        let td = stateUpb.textDecorationCode(vp: vp)
        guard td != 0, td != upbNode.textDecorationCode(vp: vp) else { return nil }
        return td
      }()
      let textTransformCode: Int32? = {
        guard hasExtras else { return nil }
        let tt = stateUpb.textTransformCode(vp: vp)
        guard tt != 0, tt != upbNode.textTransformCode(vp: vp) else { return nil }
        return tt
      }()
      let fontSize: UpbNode.TypedTextLength? = {
        guard hasSize,
          let sz = stateUpb.fontSizeVal(vp: vp, viewportState: viewportState),
          sz != upbNode.fontSizeVal(vp: vp, viewportState: viewportState)
        else { return nil }
        return sz
      }()
      let lineHeight: UpbNode.TypedTextLength? = {
        guard hasLhOrAlign,
          let lh = stateUpb.lineHeightVal(vp: vp, viewportState: viewportState),
          lh != upbNode.lineHeightVal(vp: vp, viewportState: viewportState)
        else { return nil }
        return lh
      }()
      let letterSpacing: UpbNode.TypedTextLength? = {
        guard hasExtras,
          let ls = stateUpb.letterSpacingVal(vp: vp, viewportState: viewportState),
          ls != upbNode.letterSpacingVal(vp: vp, viewportState: viewportState)
        else { return nil }
        return ls
      }()
      let textAlign: TypedTextAlign? = {
        guard hasLhOrAlign,
          let ta = stateUpb.textAlignVal(vp: vp),
          ta != upbNode.textAlignVal(vp: vp)
        else { return nil }
        return ta
      }()
      let fontFamilyCss: String? = {
        guard hasExtras else { return nil }
        let ff = stateUpb.layoutStyleTextStyleFontFamily(vp: vp)
        guard !ff.isEmpty, ff != upbNode.layoutStyleTextStyleFontFamily(vp: vp) else { return nil }
        return ff
      }()
      let decorationStyleCode: Int32? = {
        guard hasExtras else { return nil }
        let ds = stateUpb.layoutStyleTextStyleDecorationStyle(vp: vp)
        guard ds != 0, ds != upbNode.layoutStyleTextStyleDecorationStyle(vp: vp) else {
          return nil
        }
        return ds
      }()
      // Carried whenever the state's layers differ from the base's, including a state's
      // `text-shadow: none` (empty) over a shadowed base.
      let textShadows: [TypedBoxShadow]? = {
        guard hasExtras || (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 else { return nil }
        let shadows = stateUpb.textShadowsList(vp: vp, viewportState: viewportState)
        guard shadows != upbNode.textShadowsList(vp: vp, viewportState: viewportState) else {
          return nil
        }
        return shadows
      }()
      let candidate = InteractionText(
        ownerHandle: node.handle,
        color: color,
        fontWeightCss: fontWeightCss,
        fontStyleCode: fontStyleCode,
        textDecorationCode: textDecorationCode,
        textTransformCode: textTransformCode,
        fontSize: fontSize,
        lineHeight: lineHeight,
        letterSpacing: letterSpacing,
        textAlign: textAlign,
        fontFamilyCss: fontFamilyCss,
        decorationStyleCode: decorationStyleCode,
        textShadows: textShadows
      )
      return candidate.isEmpty ? nil : candidate
    }()

    let baseOpacity: Double =
      (flags & RENDER_FLAG_HAS_OPACITY) != 0 ? (node.opacityVal(vp: vp) ?? 1.0) : 1.0

    // Declarative trigger and continuous keyframe animations.
    let hasTransitionOrAnim = (flags & RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION) != 0
    let hasAnimation = (flags & RENDER_FLAG_HAS_ANIMATION) != 0
    let animName = hasAnimation ? node.animationNameStr(vp: vp) : nil
    let animTriggerKey = hasAnimation ? node.animationTriggerStateKeyStr(vp: vp) : nil
    let allAnimTracks = hasAnimation ? node.animationTracksList(vp: vp) : []
    // Declarative transition tracks (STATE_SEMANTICS.md §17) are presented by
    // `TransitionModifier`, never played here as keyframe / trigger animations.
    let animTracks = allAnimTracks.filter { !$0.isTransition }
    // A scroll transition (STATE_SEMANTICS.md §13), applied by `ScrollTransitionModifier`.
    let scrollTransitionSpec = node.scrollTransitionSpec(vp: vp)
    let transitionTracks: [TransitionTrackSpec] =
      allAnimTracks.count == animTracks.count
      ? []
      : TransitionTrackSpec.paintTracks(
        allAnimTracks,
        // The node-level summary flags (§2.1, §17.4) gate the mount and unmount passes.
        mountsEnabled: node.animationAnimateOnMount(vp: vp),
        unmountsEnabled: node.hasUnmountTransition(vp: vp),
        animationDurationMs: node.animationDurationMsVal(vp: vp) ?? 0,
        animationDelayMs: node.animationDelayMsVal(vp: vp) ?? 0,
        animationCurve: node.animationCurveStr(vp: vp) ?? "",
        transitionDurationMs: Int(node.transitionDurationMsVal(vp: vp)),
        animationSpring: node.animationSpringFields(vp: vp))
    let bgTransition: TransitionMath.Timing? = {
      guard allAnimTracks.count != animTracks.count,
        let t = allAnimTracks.first(where: { $0.isTransition && $0.propertyCode == 2 })
      else { return nil }
      return TransitionMath.resolveTrackTiming(
        t, animationSpring: node.animationSpringFields(vp: vp),
        animationDurationMs: node.animationDurationMsVal(vp: vp) ?? 0,
        animationDelayMs: node.animationDelayMsVal(vp: vp) ?? 0,
        animationCurve: node.animationCurveStr(vp: vp) ?? "",
        transitionDurationMs: Int(node.transitionDurationMsVal(vp: vp)))
    }()
    let hasAnimTracks = !animTracks.isEmpty && animName != "none"
    var animTrigger = false
    var animDuration: Double = 0.3
    var animCurve = "ease_in_out"
    var isOpacityAnimated = false
    var animatedOpacity: Double = baseOpacity
    var triggeredScaleX: CGFloat? = nil
    var triggeredScaleY: CGFloat? = nil
    var triggeredRotationDeg: CGFloat? = nil
    var triggeredTranslationX: CGFloat? = nil
    var triggeredTranslationY: CGFloat? = nil
    var animatedBgColor: Color? = nil

    if hasAnimTracks {
      if let key = animTriggerKey {
        animTrigger = stateStore.observedState(key: key) == "true"
      } else {
        animTrigger = continuousAnimPhase
      }
      animDuration =
        node.animationDurationMsVal(vp: vp).map { Double($0) / 1000.0 } ?? 0.3
      animCurve = node.animationCurveStr(vp: vp) ?? "ease_in_out"
      let dirVal = node.animationDirectionVal(vp: vp)
      let isReverse = (dirVal == .reverse || dirVal == .alternateReverse)

      for track in animTracks {
        guard track.stops.count >= 2 else { continue }
        let firstStop = isReverse ? track.stops.last! : track.stops.first!
        let lastStop = isReverse ? track.stops.first! : track.stops.last!

        if track.propertyCode == 2 {  // BACKGROUND_COLOR
          let activeStop = animTrigger ? lastStop : firstStop
          if let c = activeStop.colorValue {
            animatedBgColor = c
          }
          continue
        }

        let neutral: Double = {
          switch track.propertyCode {
          case 1, 5, 6, 7: return 1.0
          default: return 0.0
          }
        }()
        let startVal = Double(firstStop.hasFloatValue ? firstStop.floatValue : Float(neutral))
        let endVal = Double(lastStop.hasFloatValue ? lastStop.floatValue : Float(neutral))
        let animated = animTrigger ? endVal : startVal

        switch track.propertyCode {
        case 1:
          isOpacityAnimated = true
          animatedOpacity = animated
        case 3:
          triggeredTranslationX = CGFloat(animated)
        case 4:
          triggeredTranslationY = CGFloat(animated)
        case 5:
          triggeredScaleX = CGFloat(animated)
          triggeredScaleY = CGFloat(animated)
        case 6:
          triggeredScaleX = CGFloat(animated)
        case 7:
          triggeredScaleY = CGFloat(animated)
        case 8:
          triggeredRotationDeg = CGFloat(animated)
        default:
          break
        }
      }
    }

    // A string-keyed reactive `background` / `backgroundColor` binding (the Kotlin compiler's;
    // JSX lowers bound styles to `StyleOverride`s, which arrive through the node's style like any
    // other value) may carry either a plain colour or a `linear-gradient(...)` string.
    let hasBgFlag = (flags & RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0
    let hasBgGradFlag = (flags & STYLE_MASK_BACKGROUND_GRADIENT) != 0
    // Base paint values shared per paint facet id; nil for a node whose style has no facet id.
    let paint = PaintFacetCache.entry(
      node: upbNode, vp: vp, flags: flags, viewportState: viewportState)
    let hasReactiveBindings = (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0
    let boundBgString: String? =
      (hasBgFlag && hasReactiveBindings)
      ? renderedBindingValue(
        firstOf: ["background", "backgroundColor"], of: node, stateStore: stateStore,
        coreValueFallback: true)
      : nil
    let boundGradient = boundBgString.flatMap { parseGradientColorStrings(bg: $0) }

    // Classes are not resolved here. The core folds a node's classes -- static selectors, the
    // evaluated `class_expr`, and `class.<id>.<cls>` toggles -- into its typed `layout_style`,
    // `hover_style` and `active_style` when the tree mounts and on every write those depend on;
    // the stylesheet is active before the first mount (bundled seed). Inline values win over
    // class values there, as they do in the web cascade. Reading the merged node below is exactly
    // what Android does; a second, draw-time lookup used to run here per frame and let a class
    // override the node's own inline values.

    // A built-in button whose box the box model owns (CSS padding, background or border) paints
    // nothing itself (`renderAetherButtonNode`): its variant palette stands in here for a missing
    // CSS fill or border, so the fill covers the padded box, not just the label.
    let buttonBoxPalette: ButtonPalette? = {
      guard aetherButtonBoxModelPaints(renderFlags: flags) else { return nil }
      let type =
        PerfFlags.precomputedTreeAndAbi
        ? renderFlagsNodeType(flags, node: node, vp: vp)
        : ClientNodeType.fromProtoType(node.type(vp: vp))
      guard type == .button, !ComponentRegistry.shared.hasHostOverride(for: .button) else {
        return nil
      }
      return aetherButtonPalette(variant: node.variantVal(vp: vp))
    }()

    // Resolve dynamic styling overrides directly from UPB arena sub-handles (zero intermediate strings)
    let background: NodeBackground = {
      let baseColor: Color = {
        if inState, let c = stateUpb.backgroundColorVal(vp: vp, viewportState: viewportState) {
          return c
        }
        if let animBg = animatedBgColor {
          return animBg
        }
        if let bound = boundBgString, !bound.isEmpty, boundGradient == nil {
          return resolveThemeColor(bound, viewportState: viewportState)
        }
        if hasBgFlag,
          let c = paint?.background
            ?? node.backgroundColorVal(vp: vp, viewportState: viewportState)
        {
          return c
        }
        return buttonBoxPalette?.background ?? Color.clear
      }()
      if inState, let grad = stateUpb.backgroundGradientVal(vp: vp, viewportState: viewportState) {
        return .gradient(grad, baseColor: baseColor)
      }
      if let gradStrings = boundGradient {
        return .verticalGradient(
          resolveThemeColor(gradStrings[0], viewportState: viewportState),
          resolveThemeColor(gradStrings[1], viewportState: viewportState))
      }
      if hasBgGradFlag,
        let grad = paint?.backgroundGradient
          ?? node.backgroundGradientVal(vp: vp, viewportState: viewportState)
      {
        return .gradient(grad, baseColor: baseColor)
      }
      return .color(baseColor)
    }()

    let activeSurfaceMaterial: SurfaceMaterial = {
      if inState {
        let m = stateUpb.surfaceMaterialVal(vp: vp, viewportState: viewportState)
        if m != .unspecified { return m }
      }
      if hasBgFlag {
        return paint?.surfaceMaterial
          ?? node.surfaceMaterialVal(vp: vp, viewportState: viewportState)
      }
      return .unspecified
    }()

    let activeBackdropBlur: CGFloat? = {
      if inState, let b = stateUpb.backdropBlurCgFloat(vp: vp, viewportState: viewportState) {
        return b
      }
      if hasBgFlag {
        return paint?.backdropBlur
          ?? node.backdropBlurCgFloat(vp: vp, viewportState: viewportState)
      }
      return nil
    }()

    let hasTranslucentMaterial: Bool = {
      switch activeSurfaceMaterial {
      case .ultraThin, .thin, .regular, .thick, .chrome, .liquidGlass, .liquidGlassClear:
        return true
      default:
        return (activeBackdropBlur ?? 0.0) > 0.0
      }
    }()

    let activeOpacity: Double = {
      if inState, let op = stateUpb.opacityVal(vp: vp) { return op }
      return baseOpacity
    }()

    // The hover/active sub-node is a full LayoutStyle (a class `:hover` / `:active` rule merged
    // by the core), so its uniform corner radius and border override the base style while the
    // state holds, as Android's `interactionCornerRadius` / `interactionBorder` do.
    let interactionCornerRadius: CGFloat? = {
      guard inState else { return nil }
      return stateUpb.cornerRadiusCgFloat(vp: vp, viewportState: viewportState)
    }()

    // Typed corners directly from UPB arena. An active hover/press radius replaces the base
    // corners outright: `border-radius` lowers to all four corners, so falling back per corner
    // would let the base shadow the override.
    // SwiftUI's `UnevenRoundedRectangle` takes `topLeadingRadius` / `topTrailingRadius` /
    // `bottomLeadingRadius` / `bottomTrailingRadius`, which SwiftUI flips automatically in RTL.
    // Logical `topStart`/`topEnd`/`bottomStart`/`bottomEnd` therefore map directly to
    // leading/trailing (winning over physical), while physical `topLeft`/`topRight`/
    // `bottomLeft`/`bottomRight` swap leading/trailing when `isRtl` is true so physical corners
    // stay on their physical side in RTL.
    let hasBaseCorners = (flags & STYLE_MASK_RADIUS) != 0
    let baseCorners: PaintFacetCache.Corners? =
      hasBaseCorners
      ? (paint?.corners
        ?? PaintFacetCache.Corners(node: node, vp: vp, viewportState: viewportState))
      : nil
    let cornerRadius = interactionCornerRadius ?? baseCorners?.uniform ?? 0.0
    let usesBaseCorners = hasBaseCorners && interactionCornerRadius == nil
    let crPhysTopLeft = usesBaseCorners ? baseCorners?.topLeft : nil
    let crPhysTopRight = usesBaseCorners ? baseCorners?.topRight : nil
    let crPhysBottomLeft = usesBaseCorners ? baseCorners?.bottomLeft : nil
    let crPhysBottomRight = usesBaseCorners ? baseCorners?.bottomRight : nil
    let crTopStart = usesBaseCorners ? baseCorners?.topStart : nil
    let crTopEnd = usesBaseCorners ? baseCorners?.topEnd : nil
    let crBottomStart = usesBaseCorners ? baseCorners?.bottomStart : nil
    let crBottomEnd = usesBaseCorners ? baseCorners?.bottomEnd : nil

    let crTopLeading = crTopStart ?? (isRtl ? crPhysTopRight : crPhysTopLeft)
    let crTopTrailing = crTopEnd ?? (isRtl ? crPhysTopLeft : crPhysTopRight)
    let crBottomLeading = crBottomStart ?? (isRtl ? crPhysBottomRight : crPhysBottomLeft)
    let crBottomTrailing = crBottomEnd ?? (isRtl ? crPhysBottomLeft : crPhysBottomRight)

    // Percentage corners (`border-radius: 50%`): a corner is a length or a fraction, never both.
    let fPhysTopLeft = usesBaseCorners ? baseCorners?.topLeftFraction : nil
    let fPhysTopRight = usesBaseCorners ? baseCorners?.topRightFraction : nil
    let fPhysBottomLeft = usesBaseCorners ? baseCorners?.bottomLeftFraction : nil
    let fPhysBottomRight = usesBaseCorners ? baseCorners?.bottomRightFraction : nil
    let fTopStart = usesBaseCorners ? baseCorners?.topStartFraction : nil
    let fTopEnd = usesBaseCorners ? baseCorners?.topEndFraction : nil
    let fBottomStart = usesBaseCorners ? baseCorners?.bottomStartFraction : nil
    let fBottomEnd = usesBaseCorners ? baseCorners?.bottomEndFraction : nil
    let hasCornerFractions =
      [
        fPhysTopLeft, fPhysTopRight, fPhysBottomLeft, fPhysBottomRight, fTopStart, fTopEnd,
        fBottomStart, fBottomEnd,
      ].contains { $0 != nil }

    let hasNonUniformCorners =
      crTopLeading != nil || crTopTrailing != nil || crBottomLeading != nil
      || crBottomTrailing != nil || hasCornerFractions

    // Every typed shadow renders, in proto order, on the node's corner shape.
    let baseBoxShadows =
      (flags & STYLE_MASK_BOX_SHADOWS) != 0
      ? (paint?.boxShadows ?? node.boxShadowsList(vp: vp, viewportState: viewportState)) : []
    let boxShadows: [TypedBoxShadow] = {
      guard inState else { return baseBoxShadows }
      let stateShadows = stateUpb.boxShadowsList(vp: vp, viewportState: viewportState)
      if !stateShadows.isEmpty || (stateUpb.renderFlags(vp: vp) & STYLE_MASK_BOX_SHADOWS) != 0 {
        return stateShadows
      }
      return baseBoxShadows
    }()
    let baseOutlineInfo =
      (flags & STYLE_MASK_OUTLINE) != 0
      ? (paint.map { $0.outline } ?? node.outlineVal(vp: vp, viewportState: viewportState)) : nil
    let outlineInfo: TypedOutline? = {
      guard inState else { return baseOutlineInfo }
      if let stateOutline = stateUpb.outlineVal(vp: vp, viewportState: viewportState) {
        return stateOutline
      }
      return (stateUpb.renderFlags(vp: vp) & STYLE_MASK_OUTLINE) != 0 ? nil : baseOutlineInfo
    }()

    // CSS `transform`, plus whatever the trigger animation is driving, plus `mirror_in_rtl`
    // (`scaleX(-1)` when the effective layout direction is `.rightToLeft`).
    let typedTransform =
      (flags & STYLE_MASK_TRANSFORM) != 0
      ? node.transformVal(vp: vp, viewportState: viewportState) : nil
    let mirrorScaleX: CGFloat =
      (hasSemanticsExtras && isRtl && node.mirrorInRtlVal(vp: vp)) ? -1.0 : 1.0
    let activeScaleX =
      (triggeredScaleX ?? 1.0) * (typedTransform?.scaleX ?? 1.0) * mirrorScaleX
    let activeScaleY = (triggeredScaleY ?? 1.0) * (typedTransform?.scaleY ?? 1.0)
    let activeRotationDeg = (triggeredRotationDeg ?? 0.0) + (typedTransform?.rotateDeg ?? 0.0)
    let activeTranslationX = (triggeredTranslationX ?? 0.0) + (typedTransform?.translateX ?? 0.0)
    let activeTranslationY = (triggeredTranslationY ?? 0.0) + (typedTransform?.translateY ?? 0.0)
    // A percentage `translate` (fractions of the view's own size), resolved at layout.
    let activeTranslationFraction = CGSize(
      width: typedTransform?.translateXFraction ?? 0.0,
      height: typedTransform?.translateYFraction ?? 0.0)
    let activeSkewXDeg = typedTransform?.skewXDeg ?? 0.0
    let activeSkewYDeg = typedTransform?.skewYDeg ?? 0.0
    let activeTransformOrigin = node.transformOrigin(vp: vp) ?? .center

    let precomputed = PerfFlags.precomputedTreeAndAbi
    let hasSizeBounds = (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
    let hasExplicitWidth =
      precomputed ? (flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0 : hasSizeBounds
    let hasExplicitHeight =
      precomputed ? (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0 : hasSizeBounds
    let hasMinMaxW =
      precomputed ? (flags & RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0 : hasSizeBounds
    let hasMinMaxH =
      precomputed ? (flags & RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0 : hasSizeBounds
    let isFullWidth = precomputed && (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0
    var widthCg =
      (hasExplicitWidth && !isFullWidth)
      ? node.widthCgFloat(vp: vp, viewportState: viewportState) : nil
    let widthFrac: CGFloat? =
      isFullWidth ? 1.0 : (hasExplicitWidth ? node.widthFraction(vp: vp) : nil)
    var heightCg =
      hasExplicitHeight ? node.heightCgFloat(vp: vp, viewportState: viewportState) : nil
    let heightFrac = hasExplicitHeight ? node.heightFraction(vp: vp) : nil

    let hasAspectOrFlex = (flags & RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0
    let hasAspectRatio =
      precomputed ? (flags & RENDER_FLAG_HAS_ASPECT_RATIO) != 0 : hasAspectOrFlex
    let aspectRatio = hasAspectRatio ? upbNode.aspectRatioVal(vp: vp) : nil
    if let ar = aspectRatio, ar > 0.0 {
      if let w = widthCg, heightCg == nil, heightFrac == nil {
        heightCg = w / ar
      } else if let h = heightCg, widthCg == nil, widthFrac == nil {
        widthCg = h * ar
      }
    }

    let effectiveParentWidth: CGFloat? = {
      if let pw = parentWidth { return pw }
      if parentType == .box, let wf = widthFrac, wf != 1.0 {
        return staticContainingBlockWidth(of: node, vp: vp, viewportState: viewportState)
      }
      return nil
    }()
    let minW: CGFloat? =
      hasMinMaxW
      ? (node.minWidthCgFloat(vp: vp, viewportState: viewportState)
        ?? (node.minWidthFraction(vp: vp).flatMap {
          effectiveParentWidth != nil ? effectiveParentWidth! * $0 : nil
        }))
      : nil
    let maxW: CGFloat? =
      hasMinMaxW
      ? (node.maxWidthCgFloat(vp: vp, viewportState: viewportState)
        ?? (node.maxWidthFraction(vp: vp).flatMap {
          effectiveParentWidth != nil ? effectiveParentWidth! * $0 : nil
        }))
      : nil
    let minH: CGFloat? =
      hasMinMaxH
      ? (node.minHeightCgFloat(vp: vp, viewportState: viewportState)
        ?? (node.minHeightFraction(vp: vp).flatMap {
          parentHeight != nil ? parentHeight! * $0 : nil
        }))
      : nil
    let maxH: CGFloat? =
      hasMinMaxH
      ? (node.maxHeightCgFloat(vp: vp, viewportState: viewportState)
        ?? (node.maxHeightFraction(vp: vp).flatMap {
          parentHeight != nil ? parentHeight! * $0 : nil
        }))
      : nil
    // CSS `overflow` is typed now (`LayoutStyle.overflow{,_x,_y}`); `clipBounds` used to be
    // scraped from `custom_styles`, which `aether_style_kv` no longer writes.
    let isOverflowHidden = (flags & RENDER_FLAG_IS_OVERFLOW_HIDDEN) != 0

    let interactionBorder: (width: CGFloat, styleCode: Int32, color: Color)? = {
      guard inState else { return nil }
      return stateUpb.borderVal(vp: vp, viewportState: viewportState)
    }()
    let interactionBorderSides: TypedBorderSides? = {
      guard inState else { return nil }
      return stateUpb.borderSidesVal(vp: vp, viewportState: viewportState)
    }()
    // Border width and style are layout, its color paint: shared per (layout id, paint id).
    let borderEntry = BorderFacetCache.entry(
      node: node, vp: vp, flags: flags, viewportState: viewportState)
    let borderSides =
      interactionBorderSides
      ?? (borderEntry.map { $0.borderSides }
        ?? ((flags & STYLE_MASK_BORDER_SIDES) != 0
          ? node.borderSidesVal(vp: vp, viewportState: viewportState) : nil))
    let borderInfo =
      interactionBorder
      ?? (borderEntry.map { $0.border }
        ?? ((flags & STYLE_MASK_BORDER) != 0
          ? node.borderVal(vp: vp, viewportState: viewportState) : nil))
      // The button palette's border (outline variant) when the style has none.
      ?? (borderSides == nil
        ? buttonBoxPalette?.borderColor.map { (width: 1.0, styleCode: borderStyleSolid, color: $0) }
        : nil)

    let hasInset = (flags & STYLE_MASK_INSET) != 0
    let posTop = hasInset ? node.insetTopCgFloat(vp: vp, viewportState: viewportState) : nil
    let isFixedNode =
      (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0 && node.isPositionFixed(vp: vp)
    // A percentage inset is a set edge of length 0 here; `AbsoluteLayout.resolved` adds its length.
    let insetFractions =
      (hasInset && node.isPositionAbsolute(vp: vp))
      ? node.insetFractions(vp: vp, layoutDirection: effectiveLayoutDirection) : InsetFractions()
    let parsedPosLeading =
      (hasInset
        ? node.effectiveInsetLeadingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: effectiveLayoutDirection) : nil)
      ?? insetFractions.leading.map { _ in 0.0 }
    let parsedPosTrailing =
      (hasInset
        ? node.effectiveInsetTrailingCgFloat(
          vp: vp, viewportState: viewportState, layoutDirection: effectiveLayoutDirection) : nil)
      ?? insetFractions.trailing.map { _ in 0.0 }
    let parsedPosPhysLeft =
      effectiveLayoutDirection == .rightToLeft ? parsedPosTrailing : parsedPosLeading
    let parsedPosPhysRight =
      effectiveLayoutDirection == .rightToLeft ? parsedPosLeading : parsedPosTrailing

    // Each physical corner takes its logical corner (RTL-mapped), else its physical one, else the
    // uniform radius; whichever wins is a length or a percentage.
    func physicalCorner(
      _ logical: (CGFloat?, CGFloat?), _ physical: (CGFloat?, CGFloat?)
    ) -> (length: CGFloat, fraction: CGFloat) {
      if logical.0 != nil || logical.1 != nil { return (logical.0 ?? 0, logical.1 ?? 0) }
      if physical.0 != nil || physical.1 != nil { return (physical.0 ?? 0, physical.1 ?? 0) }
      return (cornerRadius, 0)
    }
    let cornerTL = physicalCorner(
      isRtl ? (crTopEnd, fTopEnd) : (crTopStart, fTopStart), (crPhysTopLeft, fPhysTopLeft))
    let cornerTR = physicalCorner(
      isRtl ? (crTopStart, fTopStart) : (crTopEnd, fTopEnd), (crPhysTopRight, fPhysTopRight))
    let cornerBR = physicalCorner(
      isRtl ? (crBottomStart, fBottomStart) : (crBottomEnd, fBottomEnd),
      (crPhysBottomRight, fPhysBottomRight))
    let cornerBL = physicalCorner(
      isRtl ? (crBottomEnd, fBottomEnd) : (crBottomStart, fBottomStart),
      (crPhysBottomLeft, fPhysBottomLeft))
    let physTL = cornerTL.length
    let physTR = cornerTR.length
    let physBR = cornerBR.length
    let physBL = cornerBL.length
    let cornerFractions = CornerFractions(
      tl: cornerTL.fraction, tr: cornerTR.fraction, br: cornerBR.fraction, bl: cornerBL.fraction)

    let shape: AnyShape = {
      if hasNonUniformCorners || cornerRadius > 0.0 {
        return AnyShape(
          RoundedRectShape(
            tl: physTL, tr: physTR, br: physBR, bl: physBL, fractions: cornerFractions))
      }
      return zeroCornerShape
    }()

    let borderShape: AnyShape = {
      guard let b = borderInfo, b.width > 0.0 else { return shape }
      return AnyShape(
        RoundedRectShape(
          tl: physTL, tr: physTR, br: physBR, bl: physBL, insetBy: b.width / 2.0,
          fractions: cornerFractions))
    }()

    let outline: NodeOutline? = {
      guard let ol = outlineInfo, ol.width > 0.0 else { return nil }
      let expand = ol.offset + ol.width / 2.0
      func grown(_ radius: CGFloat) -> CGFloat {
        return radius <= 0.0 ? 0.0 : max(radius + expand, 0.0)
      }
      let outlineShape = AnyShape(
        RoundedRectShape(
          tl: grown(physTL),
          tr: grown(physTR),
          br: grown(physBR),
          bl: grown(physBL),
          fractions: cornerFractions,
          grow: expand
        ))
      return NodeOutline(
        shape: outlineShape, color: ol.color,
        strokeStyle: cssStrokeStyle(width: ol.width, styleCode: ol.styleCode), expand: expand)
    }()

    let hasPositionOrAlign = (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
    let isAbsNode = hasPositionOrAlign && node.isPositionAbsolute(vp: vp)
    let nodeTypeVal =
      precomputed
      ? renderFlagsNodeType(flags, node: node, vp: vp)
      : ClientNodeType.fromProtoType(node.type(vp: vp))

    let shouldFillWidth = stackShouldFillWidth(isAbsNode: isAbsNode, nodeTypeVal: nodeTypeVal)
    let shouldFillHeight = stackShouldFillHeight(
      isAbsNode: isAbsNode, nodeTypeVal: nodeTypeVal,
      effectiveLayoutDirection: effectiveLayoutDirection)

    // Resolve Absolute Stretch Positioning from the typed `LayoutStyle.inset` EdgeInsets.
    // `Alignment` (.leading / .trailing) and `.padding(.leading / .trailing)` flip in RTL, so
    // they use `parsedPosLeading` / `parsedPosTrailing`. `.offset(x:)` is in physical coordinates
    // (+x is physical right), so `offsetX` uses `parsedPosPhysLeft` / `parsedPosPhysRight`.
    // When parent is a padded `Box` or stack, its content sits inside the padding box while CSS
    // anchors `position: absolute` children to the `Box`'s padding edge (which in CSS includes
    // padding, whereas our `Box` modifier already inset the `ZStack` by `padding`). Subtracting
    // the parent `Box`'s padding from authored insets aligns `top: 0; left: 0` with the `Box`'s
    // border/padding box edge.
    let parentBoxPad: EdgeInsets = {
      guard isAbsNode, !isFixedNode, let p = parent,
        parentType == .box
          || (parentType == .stack
            && !p.isScrollableStack(vp: vp, flags: p.renderFlags(vp: vp), nodeType: .stack)),
        (p.renderFlags(vp: vp) & STYLE_MASK_PADDING) != 0
      else { return EdgeInsets() }
      return effectiveRenderer.resolvePadding(node: p, isMargin: false)
    }()
    let parentBoxPhysLeftPad = isRtl ? parentBoxPad.trailing : parentBoxPad.leading
    let parentBoxPhysRightPad = isRtl ? parentBoxPad.leading : parentBoxPad.trailing
    let parsedPosTop = posTop ?? insetFractions.top.map { _ in 0.0 }
    let parsedPosBottom =
      (hasInset ? node.insetBottomCgFloat(vp: vp, viewportState: viewportState) : nil)
      ?? insetFractions.bottom.map { _ in 0.0 }

    let isStretchedHorizontally = isAbsNode && parsedPosLeading != nil && parsedPosTrailing != nil
    let isStretchedVertically = isAbsNode && parsedPosTop != nil && parsedPosBottom != nil

    let alignment: Alignment = {
      if isStretchedHorizontally {
        if parsedPosBottom != nil { return .bottomLeading }
        if parsedPosTop != nil { return .topLeading }
        return .leading
      }
      if isStretchedVertically {
        if parsedPosTrailing != nil { return .topTrailing }
        if parsedPosLeading != nil { return .topLeading }
        return .top
      }
      if parsedPosBottom != nil && parsedPosTrailing != nil { return .bottomTrailing }
      if parsedPosBottom != nil && parsedPosLeading != nil { return .bottomLeading }
      if parsedPosTop != nil && parsedPosTrailing != nil { return .topTrailing }
      if parsedPosTop != nil && parsedPosLeading != nil { return .topLeading }
      if parsedPosBottom != nil { return .bottom }
      if parsedPosTop != nil { return .top }
      if parsedPosTrailing != nil { return .trailing }
      if parsedPosLeading != nil { return .leading }
      return .topLeading
    }()

    let offsetX: CGFloat = {
      if isStretchedHorizontally { return 0.0 }
      if let physRight = parsedPosPhysRight { return -physRight + parentBoxPhysRightPad }
      if let physLeft = parsedPosPhysLeft { return physLeft - parentBoxPhysLeftPad }
      return 0.0
    }()
    let offsetY: CGFloat = {
      if isStretchedVertically { return 0.0 }
      if let parsedPosBottom = parsedPosBottom { return -parsedPosBottom + parentBoxPad.bottom }
      if let parsedPosTop = parsedPosTop { return parsedPosTop - parentBoxPad.top }
      return 0.0
    }()

    let transitionDuration: Double =
      hasTransitionOrAnim ? Double(node.transitionDurationMsVal(vp: vp)) / 1000.0 : 0.0

    let isScrollableStack = node.isScrollableStack(
      vp: vp, flags: flags, nodeType: nodeTypeVal, precomputed: precomputed)
    // A scrollable `STACK` applies its authored padding inside its inner `ScrollView`
    // (`renderAetherStackNodeCore`) so the padding scrolls with the content, matching Android's
    // `NodeStyleModifiers.kt` (`shouldApplyPaddingInModifier`).
    let authoredPadding =
      ((flags & STYLE_MASK_PADDING) != 0 && !isScrollableStack)
      ? effectiveRenderer.resolvePadding(node: node, isMargin: false) : EdgeInsets()
    // CSS `box-sizing: border-box` lays content out inside the border, while the border painters
    // only stroke over the box, so the legacy layout insets the content by the (static) border
    // widths as extra padding, like Android's `paddingWithBorder`. A SCROLL_VIEW's border belongs
    // to its viewport, not its content.
    let padding: EdgeInsets = {
      guard nodeTypeVal != .scrollView,
        (flags & (STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES)) != 0
      else { return authoredPadding }
      let uniform =
        (flags & STYLE_MASK_BORDER) != 0
        ? (node.borderVal(vp: vp, viewportState: viewportState)?.width ?? 0.0) : 0.0
      let bTop = borderSides?.top?.width ?? uniform
      let bBottom = borderSides?.bottom?.width ?? uniform
      let bLeft =
        borderSides?.effectiveLeft(layoutDirection: effectiveLayoutDirection)?.width ?? uniform
      let bRight =
        borderSides?.effectiveRight(layoutDirection: effectiveLayoutDirection)?.width ?? uniform
      return EdgeInsets(
        top: authoredPadding.top + max(0.0, bTop),
        leading: authoredPadding.leading + max(0.0, isRtl ? bRight : bLeft),
        bottom: authoredPadding.bottom + max(0.0, bBottom),
        trailing: authoredPadding.trailing + max(0.0, isRtl ? bLeft : bRight))
    }()
    let margin =
      (flags & STYLE_MASK_MARGIN) != 0
      ? effectiveRenderer.resolvePadding(node: node, isMargin: true) : EdgeInsets()
    // An absolutely positioned node is sized inside its paint, like any other: its authored
    // width / height (and on an axis stretched between two insets, the stretched size) frame the
    // body before the background and borders are added, so they cover the node's whole box.
    // `AbsolutePositioningModifier` then only places that box. Percentages stay with it, as they
    // resolve against the containing block it is given.
    let frameWidthCg = isAbsNode ? (isStretchedHorizontally ? nil : widthCg) : widthCg
    let frameWidthFraction = isAbsNode ? nil : widthFrac
    let frameHeightCg = isAbsNode ? (isStretchedVertically ? nil : heightCg) : heightCg
    let frameHeightFraction = isAbsNode ? nil : heightFrac

    let hasAlignSelf =
      precomputed ? (flags & RENDER_FLAG_HAS_ALIGN_SELF) != 0 : hasPositionOrAlign
    let alignSelf = hasAlignSelf ? node.alignSelfStr(vp: vp) : nil
    let justifySelf =
      (hasAlignSelf && parentType == .box) ? node.justifySelfStr(vp: vp) : nil
    let boxSelfAligned = parentType == .box && (alignSelf != nil || justifySelf != nil)
    let boxAlignItems = boxSelfAligned ? parent?.alignItemsStr(vp: vp) : nil
    let boxJustifyItems = boxSelfAligned ? parent?.justifyItemsStr(vp: vp) : nil
    let flexGrow =
      hasAspectOrFlex ? Double(node.flexGrowVal(vp: vp) ?? 0.0) : 0.0
    let colSpan =
      hasAspectOrFlex ? Double(node.tableCellColspan(vp: vp) ?? 0) : 0.0
    let effectivePriority = flexGrow > 0 ? flexGrow : (colSpan > 1 ? colSpan : 0.0)

    let isStackChild = !isAbsNode && isStackLayout(parentType)
    let isHorizontalStackParent = isStackChild && parentDirection == STACK_DIRECTION_HORIZONTAL
    let parentAlignItems: String = {
      guard isStackChild, let p = parent else { return "stretch" }
      let raw = p.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines)
        .lowercased()
      return (raw == nil || raw!.isEmpty) ? "stretch" : raw!
    }()
    let normalizedAlignSelf = alignSelf?.trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    let effectiveCrossAlign =
      (normalizedAlignSelf == nil || normalizedAlignSelf!.isEmpty || normalizedAlignSelf == "auto")
      ? parentAlignItems : normalizedAlignSelf!
    let isCrossStretchedW =
      isStackChild && !isHorizontalStackParent && effectiveCrossAlign == "stretch"
      && frameWidthCg == nil && frameWidthFraction == nil
    let isCrossStretchedH =
      isStackChild && isHorizontalStackParent && effectiveCrossAlign == "stretch"
      && frameHeightCg == nil && frameHeightFraction == nil
    let isFlexGrowW = isStackChild && isHorizontalStackParent && flexGrow > 0.0
    let isFlexGrowH = isStackChild && !isHorizontalStackParent && flexGrow > 0.0

    let fillsWidth =
      isAbsNode
      ? (isStretchedHorizontally || widthFrac == 1.0)
      : (shouldFillWidth || isCrossStretchedW || isFlexGrowW)
    let fillsHeight =
      isAbsNode
      ? (isStretchedVertically || heightFrac == 1.0)
      : (shouldFillHeight || isCrossStretchedH || isFlexGrowH)
    let offsetTop = isAbsNode ? nil : (posTop ?? (parsedPosBottom.map { -$0 }))
    let offsetStart =
      isAbsNode ? nil : (parsedPosLeading ?? (parsedPosTrailing.map { -$0 }))
    let boxContentAlignment: Alignment = {
      if nodeTypeVal == .box && (flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
        && !node.isBoxFlowContainer(vp: vp)
      {
        return resolveBoxZStackAlignment(
          alignItems: node.alignItemsStr(vp: vp), justifyItems: node.justifyItemsStr(vp: vp))
      }
      if nodeTypeVal == .button {
        return resolveBoxZStackAlignment(
          alignItems: node.alignItemsStr(vp: vp) ?? "center",
          justifyItems: node.justifyContentStr(vp: vp) ?? node.justifyItemsStr(vp: vp) ?? "center")
      }
      return .topLeading
    }()
    let usesBoxModel =
      padding != EdgeInsets() || frameWidthCg != nil || frameWidthFraction != nil
      || frameHeightCg != nil || frameHeightFraction != nil || fillsWidth || fillsHeight
      || isStackChild || aspectRatio != nil || minW != nil || maxW != nil || minH != nil
      || maxH != nil || offsetTop != nil || offsetStart != nil
      || boxContentAlignment != .topLeading

    let hasBackground: Bool = {
      if boundBgString != nil { return true }
      if case .color(let color) = background, color == Color.clear { return false }
      return true
    }()
    let merged = PerfFlags.mergedModifiers
    let hasCornerClip = cornerRadius > 0.0 || hasNonUniformCorners
    let needsCornerClip =
      hasCornerClip
      && (!merged || isOverflowHidden || nodeTypeVal == .image || nodeTypeVal == .video)
    let needsBoundsClip = isOverflowHidden && (!merged || !hasCornerClip)
    let hasBaseTouchFeedback = hasInteractionStyles
    let baseTouchFeedback =
      hasBaseTouchFeedback ? node.touchFeedbackVal(vp: vp, viewportState: viewportState) : nil
    let activeTouchFeedback: UpbNode.TypedTouchFeedbackInfo? = {
      if inState, let tf = stateUpb.touchFeedbackVal(vp: vp, viewportState: viewportState) {
        return tf
      }
      return baseTouchFeedback
    }()
    let hasActiveTouchFeedback =
      activeTouchFeedback != nil && activeTouchFeedback?.enabled != false
    let usesPaint =
      hasBackground || hasTranslucentMaterial || hasInteractionStyles || hasActiveTouchFeedback
      || needsCornerClip || needsBoundsClip || borderInfo != nil || borderSides != nil
      || outline != nil || !boxShadows.isEmpty

    let renderedOpacity = isOpacityAnimated ? animatedOpacity : activeOpacity
    let transitionAnimation: Animation? =
      transitionDuration > 0.0 ? .easeInOut(duration: transitionDuration) : nil
    // Properties a transition track presents (§17) are left at identity by the static transform;
    // `TransitionModifier` draws them at their presented value instead.
    let txProps = Set(transitionTracks.map { $0.property })
    let txScaleX = txProps.contains(.scale) || txProps.contains(.scaleX)
    let txScaleY = txProps.contains(.scale) || txProps.contains(.scaleY)
    let transitionResting = TransitionValues(
      opacity: renderedOpacity,
      scaleX: (triggeredScaleX ?? 1.0) * (typedTransform?.scaleX ?? 1.0),
      scaleY: activeScaleY,
      rotationDeg: activeRotationDeg,
      translationX: activeTranslationX,
      translationY: activeTranslationY,
      // `BOUNDS_X` / `BOUNDS_Y` target the laid-out position `TransitionModifier` measures
      // (§17.7); `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` fall back to the explicit size until it
      // measures the laid-out size (0 = auto, measured).
      boundsX: 0,
      boundsY: 0,
      boundsWidth: widthCg ?? 0,
      boundsHeight: heightCg ?? 0)
    let hasBoundsPosition = txProps.contains(.boundsX) || txProps.contains(.boundsY)
    // The box model draws the typed inset offsets inside the border box the position measurement
    // sees (an `.offset`, or the fused layout's child placement), so the measured origin adds them.
    let boundsPositionInset: CGSize =
      hasBoundsPosition
      ? CGSize(
        width: offsetStart.map { isRtl ? -$0 : $0 } ?? 0, height: offsetTop ?? 0)
      : .zero
    // A node declares its content box as the parent space when a child measures its position in
    // it (§17.7); gated on having children so the declaration rarely changes structure.
    let hasChildren = node.childCount(vp: vp) > 0
    let hasTapOrNav = (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0
    let pointerEventsNone = hasTapOrNav && node.layoutStylePointerEvents(vp: vp) == 2
    let declaresBoundsParentSpace =
      hasChildren && node.childrenHaveParentBoundsPositionTrack(vp: vp)
    let staticOpacity = txProps.contains(.opacity) ? 1.0 : renderedOpacity
    let staticScaleX = txScaleX ? mirrorScaleX : activeScaleX
    let staticScaleY = txScaleY ? 1.0 : activeScaleY
    let staticRotationDeg = txProps.contains(.rotation) ? 0.0 : activeRotationDeg
    let staticTranslationX = txProps.contains(.translationX) ? 0.0 : activeTranslationX
    let staticTranslationY = txProps.contains(.translationY) ? 0.0 : activeTranslationY
    // A translation transition animates the dp part only: the percentage (`translate(-50%,
    // -50%)` centering) stays under it.
    let staticTranslationFraction = activeTranslationFraction
    let onTransitionComplete: ((String) -> Void)? = {
      guard
        !transitionTracks.isEmpty || bgTransition != nil
          || allAnimTracks.contains(where: { $0.isTransition && $0.propertyCode == 13 }),
        (flags & RENDER_FLAG_HAS_ACTIONS) != 0,
        let act = node.protoAction(forTrigger: "onTransitionComplete", vp: vp)
          ?? node.protoAction(forTrigger: "onTransitionEnd", vp: vp)
      else { return nil }
      let stateStore = stateStore
      let navigationListener = navigationListener
      let layoutCache = layoutCache
      let activeNamespace = activeNamespace
      let routeTrust = routeTrust
      let actionScheduler = actionScheduler
      let nodeId = nodeId
      return { phase in
        handleProtoAction(
          act,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          actionKey: "\(nodeId):onTransitionComplete",
          scheduler: actionScheduler,
          userInitiated: false,
          event: InteractionEvent([("phase", .string(phase))])
        )
        StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      }
    }()
    let bgTransitionColor: Color? = {
      guard bgTransition != nil, case .color(let c) = background else { return nil }
      return c
    }()
    // Color change tracks join the completion batch (§17.5): `TransitionModifier` times their
    // changes, while the colors themselves animate on the background and the text.
    let completionColorTracks: [TransitionTrackSpec] =
      onTransitionComplete == nil
      ? []
      : TransitionTrackSpec.colorTracks(
        allAnimTracks,
        animationDurationMs: node.animationDurationMsVal(vp: vp) ?? 0,
        animationDelayMs: node.animationDelayMsVal(vp: vp) ?? 0,
        animationCurve: node.animationCurveStr(vp: vp) ?? "",
        transitionDurationMs: Int(node.transitionDurationMsVal(vp: vp)),
        animationSpring: node.animationSpringFields(vp: vp))
    let modifierTracks = transitionTracks + completionColorTracks
    let modifierResting: TransitionValues = {
      var r = transitionResting
      for t in completionColorTracks {
        if t.property == .bgColor {
          r.bgColorKey = TransitionValues.colorKey(bgTransitionColor)
        } else {
          r.textColorKey = TransitionValues.colorKey(
            node.textColorVal(vp: vp, viewportState: viewportState))
        }
      }
      return r
    }()
    let usesTransform =
      hasAnimTracks || hasInteractionStyles || transitionAnimation != nil || renderedOpacity != 1.0
      || activeScaleX != 1.0 || activeScaleY != 1.0 || activeRotationDeg != 0.0
      || activeTranslationX != 0.0 || activeTranslationY != 0.0
      || activeTranslationFraction != .zero
      || activeSkewXDeg != 0.0 || activeSkewYDeg != 0.0

    let fuseOuterMargin =
      merged && PerfFlags.fusedBoxModelLayout && !usesPaint && !usesTransform
      && margin != EdgeInsets()
    let effectiveUsesBoxModel = usesBoxModel || fuseOuterMargin
    let needsOuterMargin = margin != EdgeInsets() && !fuseOuterMargin

    let baseView =
      effectiveRenderer.renderBody(flags: flags)
      // Gated on the node styling a state at all (not on being in one), so entering and leaving
      // the state keeps the body's identity.
      .gated(
        hasInteractionStyles,
        InteractionTextModifier(interaction: stateInteractionText)
      )
      .gated(hasChildren, BoundsParentSpaceModifier(active: declaresBoundsParentSpace))
      .gated(
        effectiveUsesBoxModel,
        BoxModelModifier(
          padding: padding,
          outerMargin: fuseOuterMargin ? margin : EdgeInsets(),
          widthCg: frameWidthCg,
          widthFraction: frameWidthFraction,
          heightCg: frameHeightCg,
          heightFraction: frameHeightFraction,
          shouldFillWidth: fillsWidth,
          shouldFillHeight: fillsHeight,
          isStackChild: isStackChild,
          aspectRatio: isAbsNode ? nil : aspectRatio,
          parentWidth: effectiveParentWidth,
          parentHeight: parentHeight,
          minW: minW,
          maxW: maxW,
          minH: minH,
          maxH: maxH,
          offsetTop: offsetTop,
          offsetStart: offsetStart,
          contentAlignment: boxContentAlignment,
          isRtl: isRtl
        )
      )
      .gated(
        usesPaint,
        // Inset shadows go on first so the background (added behind them) stays below.
        InsetShadowsModifier(
          shadows: boxShadows.filter { $0.inset }, tl: physTL, tr: physTR, br: physBR, bl: physBL,
          fractions: cornerFractions
        )
        .concat(
          NodeBackgroundModifier(
            background: background,
            shape: (merged && hasCornerClip && !needsCornerClip) ? shape : nil,
            isEnabled: !hasTranslucentMaterial && (!merged || hasBackground || hasInteractionStyles),
            allowsHitTesting: !pointerEventsNone
          )
        )
        .concat(
          SurfaceMaterialModifier(
            material: activeSurfaceMaterial,
            backdropBlur: activeBackdropBlur,
            tintColor: {
              if case .color(let c) = background, c != Color.clear { return c }
              return nil
            }(),
            shape: shape,
            isInteractive: !pointerEventsNone && hasTapOrNav,
            isPressedOrHovered: inState,
            allowsHitTesting: !pointerEventsNone
          )
        )
        .concat(
          TouchFeedbackModifier(
            info: activeTouchFeedback,
            isPressed: isPressed,
            fallbackCornerRadius: cornerRadius
          )
        )
        .concat(
          TypedBorderModifier(
            border: borderInfo.map {
              TypedBorderModifier.Border(
                width: $0.width, styleCode: $0.styleCode, color: $0.color)
            },
            shape: borderShape)
        )
        .concat(
          TypedBorderSidesModifier(
            borderSides: borderSides, layoutDirection: effectiveLayoutDirection)
        )
        .concat(NodeClipShapeModifier(shape: needsCornerClip ? shape : nil))
        .concat(ClipBoundsModifier(clip: needsBoundsClip))
        .concat(NodeOutlineModifier(outline: outline))
        .concat(
          ShadowsModifier(
            shadows: boxShadows.filter { !$0.inset }, shape: shape, tl: physTL, tr: physTR,
            br: physBR, bl: physBL, fractions: cornerFractions,
            keepMountedWhenEmpty: hasInteractionStyles)
        )
        // A background-color change transition (§17.3): colors have no presented value to
        // drive, so the change itself animates with the track's timing.
        .concat(
          TransitionAnimationModifier(
            animation: bgTransition.map { TransitionMath.animation($0) },
            value: bgTransitionColor))
      )
      .gated(
        usesTransform,
        TransformModifier(
          opacity: staticOpacity,
          scaleX: staticScaleX,
          scaleY: staticScaleY,
          rotationDeg: staticRotationDeg,
          translationX: staticTranslationX,
          translationY: staticTranslationY,
          skewXDeg: activeSkewXDeg,
          skewYDeg: activeSkewYDeg,
          anchor: activeTransformOrigin.unit,
          anchorOffset: activeTransformOrigin.offset,
          canElideIdentityTransform: !hasAnimTracks && !hasInteractionStyles,
          translationFraction: staticTranslationFraction
        )
        .concat(TransitionAnimationModifier(animation: transitionAnimation, value: activeOpacity))
        .concat(TransitionAnimationModifier(animation: transitionAnimation, value: activeScaleX))
      )
      .gated(
        !modifierTracks.isEmpty,
        TransitionModifier(
          tracks: modifierTracks,
          resting: modifierResting,
          anchor: activeTransformOrigin.unit,
          isExiting: isExiting,
          onUnmountFinished: onUnmountFinished,
          onComplete: onTransitionComplete,
          positionInset: boundsPositionInset)
      )
      .gated(
        scrollTransitionSpec != nil,
        ScrollTransitionModifier(spec: scrollTransitionSpec ?? .identity)
      )
      .gated(needsOuterMargin, NodePaddingModifier(insets: margin))
      .gated(hasBoundsPosition, BoundsNoImplicitMotionModifier())

    let tracksHover = !pointerEventsNone && styledStates.contains(.hover)
    let tracksPress = !pointerEventsNone && (styledStates.contains(.pressed) || hasActiveTouchFeedback)
    // `.input` nodes manage their own `@FocusState` inside `NativeTextField`; attaching a second
    // `.focused(_:)` modifier in `HoverPressTrackingModifier` causes SwiftUI to immediately drop
    // focus on the first tap when the outer modifier re-renders for `:focus` styles.
    let tracksFocus =
      nodeTypeVal != .input && !styledStates.isDisjoint(with: [.focus, .focusVisible])

    let absoluteLayout: AbsoluteLayout? =
      isAbsNode
      ? AbsoluteLayout(
        isStretchedHorizontally: isStretchedHorizontally,
        isStretchedVertically: isStretchedVertically,
        widthCg: widthCg, widthIsMatch: widthFrac == 1.0,
        heightCg: heightCg, heightIsMatch: heightFrac == 1.0,
        posLeft: parsedPosLeading.map { $0 - parentBoxPad.leading },
        posRight: parsedPosTrailing.map { $0 - parentBoxPad.trailing },
        posTop: parsedPosTop.map { $0 - parentBoxPad.top },
        posBottom: parsedPosBottom.map { $0 - parentBoxPad.bottom },
        alignment: alignment, offsetX: offsetX, offsetY: offsetY,
        isFixed: isFixedNode, fractions: insetFractions,
        parentPadding: CGSize(
          width: parentBoxPad.leading + parentBoxPad.trailing,
          height: parentBoxPad.top + parentBoxPad.bottom),
        isRtl: isRtl)
      : nil

    let triggerAnimation: Animation? = {
      guard hasAnimTracks else { return nil }
      let baseAnim = resolveSwiftUIAnimation(curve: animCurve, duration: animDuration)
      let repeatMode = node.animationRepeatModeVal(vp: vp)
      let repeatCount = Int(node.animationRepeatCountVal(vp: vp) ?? 1)
      let dirVal = node.animationDirectionVal(vp: vp)
      let autoreverses = (dirVal == .alternate || dirVal == .alternateReverse)
      if repeatMode == .infinite {
        return baseAnim.repeatForever(autoreverses: autoreverses)
      } else if repeatMode == .count || repeatCount > 1 {
        return baseAnim.repeatCount(max(repeatCount, 1), autoreverses: autoreverses)
      }
      return baseAnim
    }()

    let effectiveAspectRatio =
      (frameWidthCg == nil || frameHeightCg == nil) ? aspectRatio : nil
    let usesLayoutExtras =
      tracksHover || tracksPress || tracksFocus || absoluteLayout != nil || hasAnimTracks
      || effectiveAspectRatio != nil || alignSelf != nil || justifySelf != nil
      || effectivePriority != 0.0
      || LayoutBoundsProbe.isRecording

    let layoutView =
      baseView
      .gated(
        usesLayoutExtras,
        HoverPressTrackingModifier(
          tracksHover: tracksHover, tracksPress: tracksPress, tracksFocus: tracksFocus,
          isHovered: isHoveredBinding, isPressed: isPressedBinding, isFocused: isFocusedBinding
        )
        .concat(
          AbsolutePositioningModifier(
            layout: absoluteLayout,
            captureNodeId: LayoutBoundsProbe.isRecording ? nodeId : "",
            captureMargin: margin
          )
        )
        .concat(TransitionAnimationModifier(animation: triggerAnimation, value: animTrigger))
        .concat(AspectRatioModifier(ratio: effectiveAspectRatio))
        .concat(
          BoundsCaptureModifier(
            isEnabled: LayoutBoundsProbe.isRecording && absoluteLayout == nil,
            nodeId: nodeId,
            margin: margin,
            offsetStart: offsetStart ?? 0.0,
            offsetTop: offsetTop ?? 0.0,
            isRtl: isRtl
          )
        )
        .concat(
          AlignSelfModifier(
            alignSelf: alignSelf,
            parentType: parentType,
            parentDirection: parentDirection,
            layoutDirection: effectiveLayoutDirection,
            justifySelf: justifySelf,
            boxAlignItems: boxAlignItems,
            boxJustifyItems: boxJustifyItems
          )
        )
        .concat(NodeLayoutPriorityModifier(priority: effectivePriority))
      )

    let hasGesturesOrDrag = !pointerEventsNone && (flags & RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0
    let hasActions = (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    let hasTapAction =
      !pointerEventsNone && hasActions && node.hasAction(forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
    let linkNav = !pointerEventsNone && hasTapOrNav ? node.linkNavigationVal(vp: vp) : nil
    let prefetchStrategy =
      hasTapOrNav ? node.effectivePrefetchStrategyVal(vp: vp) : .none
    // The link target only: an image's or a video's `url` is its source (`urlIsLink`), and a tap
    // handler on it would take the tap from the clickable row around it.
    let attrNav = linkNav?.url

    let prefetchTarget: String? = {
      guard prefetchStrategy != .none else { return nil }
      if let attrNav = attrNav, !attrNav.isEmpty {
        return attrNav
      }
      guard hasTapAction else { return nil }
      if let protoAct = node.firstProtoAction(
        forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
      {
        return typedNavigateTarget(of: protoAct).flatMap { $0.isEmpty ? nil : $0 }
      }
      let script =
        node.actionScriptPayload(forTrigger: "onTap", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onPress", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp) ?? ""
      if script.starts(with: "navigateRoute(") || script.starts(with: "navigate(") {
        let prefixLen = script.starts(with: "navigateRoute(") ? 14 : 9
        let inner = String(script.dropFirst(prefixLen))
        if let closing = inner.firstIndex(of: ")") {
          let raw = String(inner[..<closing]).trimmingCharacters(in: .whitespacesAndNewlines)
          let target = raw.trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
          return target.isEmpty ? nil : target
        }
      }
      return nil
    }()

    let isNativeButton =
      nodeTypeVal == .button && !ComponentRegistry.shared.hasHostOverride(for: .button)
    let isHitRegionSvg =
      nodeTypeVal == .svg && !ComponentRegistry.shared.hasHostOverride(for: .svg)
      && node.svgElementHitRegionsCount(vp: vp) > 0
    let hasTapHandler =
      !isNativeButton && !isHitRegionSvg
      && (hasTapAction || (attrNav != nil && !attrNav!.isEmpty) || linkNav != nil
        || (prefetchTarget != nil && prefetchStrategy == .hover))

    // `location` is the tap point relative to the node (points): `$event.x` / `$event.y` (§10).
    let onTap: (CGPoint) -> Void = { location in
      let clickTelemetry = Telemetry.shared.logClick(
        elementId: nodeId,
        metadata: node.telemetryMetadata(vp: vp),
        payload: node.loggingPayload(vp: vp)
      )
      if hasTapAction,
        let protoAct = node.firstProtoAction(
          forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
      {
        handleProtoAction(
          protoAct,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          actionKey: "\(nodeId):onTap",
          scheduler: actionScheduler,
          event: InteractionEvent([("x", .number(location.x)), ("y", .number(location.y))]),
          telemetry: clickTelemetry
        )
      } else if hasTapAction,
        let onTapAction = node.actionScriptPayload(forTrigger: "onTap", vp: vp)
          ?? node.actionScriptPayload(forTrigger: "onPress", vp: vp)
          ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp),
        !onTapAction.isEmpty
      {
        runScriptPayload(
          onTapAction, actionKey: "\(nodeId):onTap", stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache, namespace: activeNamespace, trust: routeTrust,
          scheduler: actionScheduler)
      } else if let linkNav = linkNav {
        performTypedNavigation(
          nav: linkNav,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          scheduler: actionScheduler,
          telemetry: clickTelemetry
        )
      }
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    }

    let dragXKey = hasGesturesOrDrag ? node.gestureDragXKeyStr(vp: vp) : nil
    let dragYKey = hasGesturesOrDrag ? node.gestureDragYKeyStr(vp: vp) : nil
    let hasDragStartAction =
      !pointerEventsNone && hasActions && node.hasAction(forTriggers: ["onDragStart"], vp: vp)
    let hasDragEndAction =
      !pointerEventsNone && hasActions
      && node.hasAction(
        forTriggers: [
          "onDragEnd", "onSwipe", "onSwipeLeft", "onSwipeRight", "onSwipeUp", "onSwipeDown",
        ], vp: vp)
    let explicitDragAxis = hasGesturesOrDrag ? Int(node.gestureDragAxis(vp: vp)) : 0
    let dragAxis: Int = {
      if explicitDragAxis != 0 { return explicitDragAxis }
      if hasDragEndAction && !hasDragStartAction {
        let hasGeneric = node.hasAction(forTriggers: ["onDragEnd", "onSwipe"], vp: vp)
        let hasHoriz = node.hasAction(forTriggers: ["onSwipeLeft", "onSwipeRight"], vp: vp)
        let hasVert = node.hasAction(forTriggers: ["onSwipeUp", "onSwipeDown"], vp: vp)
        if !hasGeneric && hasHoriz && !hasVert && dragYKey == nil {
          return DragAxisGate.horizontal
        }
        if !hasGeneric && hasVert && !hasHoriz && dragXKey == nil {
          return DragAxisGate.vertical
        }
      }
      return DragAxisGate.unspecified
    }()
    let hasDropAction =
      !pointerEventsNone && hasActions
      && node.hasAction(
        forTriggers: ["onDrop", "onDragEnter", "onDragOver", "onDragLeave"], vp: vp)
    // `onPinchEnd` / `onRotateEnd` (§31.4) and the gesture physics they settle.
    let hasTransformEndAction =
      !pointerEventsNone && hasActions && node.hasAction(forTriggers: ["onPinchEnd", "onRotateEnd"], vp: vp)
    let gesturePhysics = hasGesturesOrDrag ? node.gesturePhysicsSpec(vp: vp) : nil
    // `draggable` opts a node into drag-and-drop; with drag state keys and no `onDragStart` the
    // drag drives the keys instead. A plain `onDragStart` / `onDragEnd` / swipe handler without
    // `draggable` is a pointer drag (`DragStateKeysModifier`), never drag-and-drop.
    let isDraggableNode =
      hasGesturesOrDrag && node.draggableVal(vp: vp)
      && ((dragXKey == nil && dragYKey == nil) || hasDragStartAction)
    let dragPayload: String? =
      isDraggableNode
      ? (node.textValueStr(vp: vp) ?? nodeId) : nil
    let doubleTapScript =
      hasGesturesOrDrag
      ? node.gestureOnDoubleTapStr(vp: vp).flatMap { $0.isEmpty ? nil : $0 } : nil
    let longPressScript =
      hasGesturesOrDrag
      ? node.gestureOnLongPressStr(vp: vp).flatMap { $0.isEmpty ? nil : $0 } : nil
    let hasDoubleTapAction =
      doubleTapScript != nil
      || (hasGesturesOrDrag && hasActions && node.hasAction(forTriggers: ["onDoubleTap"], vp: vp))
    let hasLongPressAction =
      longPressScript != nil
      || (hasGesturesOrDrag && hasActions
        && node.hasAction(forTriggers: ["onLongPress", "onContextMenu"], vp: vp))

    let hasLogging = (flags & RENDER_FLAG_HAS_LOGGING) != 0
    let usesInteraction =
      hasTapHandler || dragPayload != nil || hasDragStartAction || hasDragEndAction || hasDropAction
      || dragXKey != nil || dragYKey != nil
      || hasTransformEndAction || gesturePhysics?.hasPinchOrRotation == true
      || hasDoubleTapAction || hasLongPressAction || hasLogging

    let hitSlopInsets =
      hasTapHandler
      ? node.hitSlopInsets(
        vp: vp, viewportState: viewportState, layoutDirection: effectiveLayoutDirection)
      : nil
    let dragTargetKey = nodeId.isEmpty ? "h_\(node.handle)" : nodeId
    let dispatchDragTrigger: (String) -> Void = { trigger in
      let liveNode = (!nodeId.isEmpty ? viewportState.findNodeById(nodeId) : nil) ?? node
      if let protoAct = liveNode.firstProtoAction(forTriggers: [trigger], vp: vp) {
        handleProtoAction(
          protoAct,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          actionKey: "\(dragTargetKey):\(trigger)",
          scheduler: actionScheduler
        )
        StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      } else if let script = liveNode.actionScriptPayload(forTrigger: trigger, vp: vp),
        !script.isEmpty
      {
        runScriptPayload(
          script,
          actionKey: "\(dragTargetKey):\(trigger)",
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          scheduler: actionScheduler
        )
        StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      }
    }
    let dispatchPointerDragTrigger: (String, InteractionEvent, String) -> Void = {
      trigger, event, swipeDirection in
      let liveNode = (!nodeId.isEmpty ? viewportState.findNodeById(nodeId) : nil) ?? node
      let fireTrigger: (String) -> Void = { trig in
        if let protoAct = liveNode.firstProtoAction(forTriggers: [trig], vp: vp) {
          handleProtoAction(
            protoAct,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: activeNamespace,
            trust: routeTrust,
            actionKey: "\(dragTargetKey):\(trig)",
            scheduler: actionScheduler,
            event: event
          )
          StateChangeDrain.drainAfterUserInteraction(on: stateStore)
        } else if let script = liveNode.actionScriptPayload(forTrigger: trig, vp: vp),
          !script.isEmpty
        {
          runScriptPayload(
            script,
            actionKey: "\(dragTargetKey):\(trig)",
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: activeNamespace,
            trust: routeTrust,
            scheduler: actionScheduler
          )
          StateChangeDrain.drainAfterUserInteraction(on: stateStore)
        }
      }
      fireTrigger(trigger)
      if trigger == "onDragEnd" && !swipeDirection.isEmpty {
        fireTrigger("onSwipe")
        switch swipeDirection {
        case "left": fireTrigger("onSwipeLeft")
        case "right": fireTrigger("onSwipeRight")
        case "up": fireTrigger("onSwipeUp")
        case "down": fireTrigger("onSwipeDown")
        default: break
        }
      }
    }
    let swipeThresholdDp =
      Double(node.dataAttribute("swipe-threshold-px", vp: vp) ?? "") ?? 48.0
    let interactiveView =
      layoutView
      .gated(
        usesInteraction,
        TapActionModifier(
          isEnabled: hasTapHandler,
          prefetchTarget: prefetchStrategy == .hover ? prefetchTarget : nil,
          onPrefetch: { route in
            PrefetchManager.shared.prefetch(
              route: route, trust: routeTrust,
              stateStore: stateStore)
          },
          hitSlop: hitSlopInsets,
          accessibility: tapAccessibilityTraits(
            nodeType: ClientNodeType.fromProtoType(node.type(vp: vp)),
            hasTapAction: hasTapAction, hasLink: linkNav != nil),
          onTap: onTap
        )
        .concat(
          DragProviderModifier(
            payload: dragPayload,
            vp: vp,
            targetKey: dragTargetKey,
            isDraggable: isDraggableNode,
            hasDropAction: hasDropAction,
            dispatchTrigger: (isDraggableNode || hasDropAction)
              ? dispatchDragTrigger : nil
          )
        )
        .concat(
          DragStateKeysModifier(
            xKey: dragXKey,
            yKey: dragYKey,
            stateStore: stateStore,
            routeTrust: routeTrust,
            hasDragStart: !isDraggableNode && hasDragStartAction,
            hasDragEnd: !isDraggableNode && hasDragEndAction,
            dragAxis: dragAxis,
            isRtl: effectiveLayoutDirection == .rightToLeft,
            swipeThresholdDp: swipeThresholdDp,
            dispatchEventTrigger: dispatchPointerDragTrigger,
            physics: gesturePhysics,
            hasTransformEnd: hasTransformEndAction
          )
        )
        .concat(
          ScriptGesturesModifier(
            doubleTapScript: doubleTapScript,
            longPressScript: longPressScript,
            hasDoubleTap: hasDoubleTapAction,
            hasLongPress: hasLongPressAction
          ) { script, trigger in
            let triggers =
              trigger == "onLongPress" ? ["onLongPress", "onContextMenu"] : [trigger]
            let actionType = trigger == "onLongPress" ? "LONG_PRESS" : "DOUBLE_TAP"
            let gestureTelemetry = Telemetry.shared.logInteraction(
              elementId: nodeId,
              actionType: actionType,
              metadata: node.telemetryMetadata(vp: vp),
              payload: node.loggingPayload(vp: vp)
            )
            if hasActions,
              let protoAct = node.firstProtoAction(forTriggers: triggers, vp: vp)
            {
              handleProtoAction(
                protoAct,
                stateStore: stateStore,
                navigationListener: navigationListener,
                layoutCache: layoutCache,
                namespace: activeNamespace,
                trust: routeTrust,
                actionKey: "\(nodeId):\(trigger)",
                scheduler: actionScheduler,
                telemetry: gestureTelemetry
              )
            } else if let actionScript =
              (hasActions
                ? triggers.lazy.compactMap({ node.actionScriptPayload(forTrigger: $0, vp: vp) })
                  .first(where: { !$0.isEmpty })
                : nil) ?? script,
              !actionScript.isEmpty
            {
              runScriptPayload(
                actionScript, actionKey: "\(nodeId):\(trigger)", stateStore: stateStore,
                navigationListener: navigationListener,
                layoutCache: layoutCache, namespace: activeNamespace, trust: routeTrust,
                scheduler: actionScheduler)
            }
            StateChangeDrain.drainAfterUserInteraction(on: stateStore)
          }
        )
        .concat(
          ImpressionTrackingModifier(node: node, vp: vp, nodeId: nodeId, isEnabled: hasLogging)
        )
        // The core flags a node with a `cursor` as tap-or-nav, so only those pay for the read.
        .concat(NodeCursorModifier(cursor: hasTapOrNav && !pointerEventsNone ? node.layoutStyleCursor(vp: vp) : 0))
      )

    let hasA11yProps = (flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0
    let accessibility = hasA11yProps ? accessibilityModifier(flags: flags) : .noOp
    let sharedElementTag = hasSemanticsExtras ? node.sharedElementTagStr(vp: vp) : nil
    let locale = hasSemanticsExtras ? node.localeVal(vp: vp) : nil
    let usesSemantics =
      !accessibility.isNoOp || sharedElementTag != nil || nodeLayoutDirection != nil
      || locale != nil

    // SwiftUI `.allowsHitTesting(false)` disables the entire subtree (a child cannot
    // re-enable hit-testing with `.allowsHitTesting(true)`), so on containers with children
    // we disable only the container's own background, material, and gesture modifiers above,
    // letting inherited `pointer-events: none` disable descendants unless they override `auto`.
    let isLeafOrControl: Bool = {
      if !hasChildren { return true }
      switch nodeTypeVal {
      case .button, .input, .slider, .checkbox, .radioButton, .switch, .picker, .datePicker,
        .segmentedControl, .image, .svg, .video, .text, .icon, .progress, .canvas, .nativeView,
        .html, .cameraView, .audio:
        return true
      default:
        return false
      }
    }()

    return
      interactiveView
      .allowsHitTesting(!(pointerEventsNone && isLeafOrControl))
      .gated(
        usesSemantics,
        accessibility
          .concat(SharedElementModifier(tag: sharedElementTag, namespace: sharedElementNamespace))
          .concat(LayoutDirectionModifier(direction: nodeLayoutDirection, locale: locale))
      )
  }

  /// Accessibility is typed-only, mirroring Android (`AetherHost.kt`
  /// L2059-2144), which reads exactly these fields off the node:
  ///  - `a11y_label`         -> aria-label       -> accessibilityLabel
  ///  - `node_title`         -> title="..."      -> accessibilityLabel, only when `a11y_label` is unset
  ///  - `a11y_hint`          -> aria-describedby -> accessibilityValue (Compose `stateDescription`)
  ///  - `a11y_hidden`        -> aria-hidden      -> accessibilityHidden(true)
  ///  - `a11y_live`          -> aria-live        -> VoiceOver announcement on appear
  ///  - `a11y_expanded`      -> aria-expanded    -> accessibilityValue "Expanded"/"Collapsed"
  ///  - `a11y_heading_level` -> <h1>..<h6>       -> .isHeader
  ///  - `a11y_role`          -> role="..."       -> traits, matched EXACTLY
  ///  - `a11y_is_container`  -> traversal group  -> accessibilityElement(children: .contain)
  ///
  /// What this used to do, and why it was wrong:
  ///  - It read `aria-label`, `aria-labelledby`, `aria-describedby`,
  ///    `aria-hidden`, `aria-live`, `aria-current`, `role`, `a11y-traits`,
  ///    `a11yIsContainer` and four `a11y-state-*-key` keys out of the untyped
  ///    `custom_styles` bag. The core never puts those keys there
  ///    (`apply_layout_style_kv` drops attributes it cannot type), so every one
  ///    of them was a dead read that masked the missing typed plumbing.
  ///  - The role was resolved by *substring* (`traits.contains("button")`), so
  ///    `role="buttonbar"` or `role="submenu-header"` announced themselves as a
  ///    button / header. ARIA roles are single tokens and are matched exactly.
  ///  - `a11y_is_container` was only honoured via the untyped key, so the typed
}

struct TransitionAnimationModifier<Value: Equatable>: ViewModifier {
  let animation: Animation?
  let value: Value

  @ViewBuilder
  func body(content: Content) -> some View {
    if !PerfFlags.mergedModifiers || animation != nil {
      content.animation(animation, value: value)
    } else {
      content
    }
  }
}

struct SharedElementModifier: ViewModifier {
  let tag: String?
  let namespace: Namespace.ID?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let tag = tag, let namespace = namespace {
      content.matchedGeometryEffect(id: tag, in: namespace)
    } else {
      content
    }
  }
}

/// Typed `layout_direction` / `locale` overrides for a subtree.
struct LayoutDirectionModifier: ViewModifier {
  let direction: LayoutDirection?
  let locale: Locale?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let direction = direction, let locale = locale {
      content.environment(\.layoutDirection, direction).environment(\.locale, locale)
        .environment(\.aetherSpeechLanguage, aetherSpeechLanguageTag(for: locale))
    } else if let direction = direction {
      content.environment(\.layoutDirection, direction)
    } else if let locale = locale {
      content.environment(\.locale, locale)
        .environment(\.aetherSpeechLanguage, aetherSpeechLanguageTag(for: locale))
    } else {
      content
    }
  }
}

/// The BCP-47 language VoiceOver should speak text under a `lang` of `locale` in, or nil when it
/// is the device's own language (which VoiceOver already speaks), so a page-wide `lang` that
/// matches the device leaves text untagged.
func aetherSpeechLanguageTag(for locale: Locale) -> String? {
  let tag = canonicalBcp47LanguageTag(locale.identifier)
  guard !tag.isEmpty else { return nil }
  let device = resolveDeviceLocaleTag()
  if device.caseInsensitiveCompare(tag) == .orderedSame
    || device.lowercased().hasPrefix(tag.lowercased() + "-")
  {
    return nil
  }
  return tag
}

private struct SpeechLanguageKey: EnvironmentKey {
  static let defaultValue: String? = nil
}

extension EnvironmentValues {
  /// The language VoiceOver speaks text in, from the nearest node with a `lang` (its own or an
  /// ancestor's, as CSS inherits `lang`; see ``aetherSpeechLanguageTag(for:)``). SwiftUI's
  /// `\.locale` reaches the same text, but VoiceOver needs the language on the label itself.
  var aetherSpeechLanguage: String? {
    get { self[SpeechLanguageKey.self] }
    set { self[SpeechLanguageKey.self] = newValue }
  }
}

/// `label` as VoiceOver text in `language` (`AttributedString.languageIdentifier`, as
/// ``NodeAccessibilityModifier`` tags an authored label), or plain when `language` is nil.
func aetherSpokenText(_ label: String, language: String?) -> Text {
  guard let language else { return Text(verbatim: label) }
  var attr = AttributedString(label)
  attr.languageIdentifier = language
  return Text(attr)
}

/// Speaks a text node's `label` in `language` (``aetherSpokenText(_:language:)``); leaves the
/// view as is when `language` is nil.
struct SpeechLanguageModifier: ViewModifier {
  let language: String?
  let label: String

  @ViewBuilder
  func body(content: Content) -> some View {
    if language != nil {
      content.accessibilityLabel(aetherSpokenText(label, language: language))
    } else {
      content
    }
  }
}

/// The SwiftUI animation of an animation curve (STATE_SEMANTICS.md §17.2): keywords have their CSS
/// definitions (every spelling: `ease-in`, `ease_in`, `easeIn`), `cubic-bezier(x1, y1, x2, y2)` is
/// honored, anything else is `ease-in-out`. The hyphenated keywords used to fall back to
/// `easeInOut`.
func resolveSwiftUIAnimation(curve: String, duration: Double) -> Animation {
  let p = TransitionMath.parseCurve(curve)
  if p == [0, 0, 1, 1] {
    return .linear(duration: duration)
  }
  return .timingCurve(p[0], p[1], p[2], p[3], duration: duration)
}

/// A hovered / pressed / focused node's state text style (its handle and the changed text fields),
/// handed to its subtree so text, icons, SVGs and controls draw it the way CSS inheritance does.
struct InteractionText: Equatable, @unchecked Sendable {
  let ownerHandle: Int64
  let color: Color?
  let fontWeightCss: Int32?
  let fontStyleCode: Int32?
  let textDecorationCode: Int32?
  let textTransformCode: Int32?
  let fontSize: UpbNode.TypedTextLength?
  let lineHeight: UpbNode.TypedTextLength?
  let letterSpacing: UpbNode.TypedTextLength?
  let textAlign: TypedTextAlign?
  let fontFamilyCss: String?
  /// `text-decoration-style` (`TextDecorationStyle` code: 2 dotted, 3 dashed, 4 double, 5 wavy).
  let decorationStyleCode: Int32?
  /// `text-shadow` layers; empty for a state's `text-shadow: none` over a shadowed base.
  let textShadows: [TypedBoxShadow]?

  init(
    ownerHandle: Int64,
    color: Color? = nil,
    fontWeightCss: Int32? = nil,
    fontStyleCode: Int32? = nil,
    textDecorationCode: Int32? = nil,
    textTransformCode: Int32? = nil,
    fontSize: UpbNode.TypedTextLength? = nil,
    lineHeight: UpbNode.TypedTextLength? = nil,
    letterSpacing: UpbNode.TypedTextLength? = nil,
    textAlign: TypedTextAlign? = nil,
    fontFamilyCss: String? = nil,
    decorationStyleCode: Int32? = nil,
    textShadows: [TypedBoxShadow]? = nil
  ) {
    self.ownerHandle = ownerHandle
    self.color = color
    self.fontWeightCss = fontWeightCss
    self.fontStyleCode = fontStyleCode
    self.textDecorationCode = textDecorationCode
    self.textTransformCode = textTransformCode
    self.fontSize = fontSize
    self.lineHeight = lineHeight
    self.letterSpacing = letterSpacing
    self.textAlign = textAlign
    self.fontFamilyCss = fontFamilyCss
    self.decorationStyleCode = decorationStyleCode
    self.textShadows = textShadows
  }

  var isEmpty: Bool {
    color == nil && fontWeightCss == nil && fontStyleCode == nil && textDecorationCode == nil
      && textTransformCode == nil && fontSize == nil && lineHeight == nil && letterSpacing == nil
      && textAlign == nil && fontFamilyCss == nil && decorationStyleCode == nil
      && textShadows == nil
  }

  var hasNonColor: Bool {
    fontWeightCss != nil || fontStyleCode != nil || textDecorationCode != nil
      || textTransformCode != nil || fontSize != nil || lineHeight != nil || letterSpacing != nil
      || textAlign != nil || fontFamilyCss != nil || decorationStyleCode != nil
      || textShadows != nil
  }

  /// This style without its `text-shadow`, for a FastText node's platform fallback: the node view
  /// draws a reaching shadow itself (`RenderFastTextNode`), so its glyphs must not carry one too.
  func withoutTextShadows() -> InteractionText {
    InteractionText(
      ownerHandle: ownerHandle,
      color: color,
      fontWeightCss: fontWeightCss,
      fontStyleCode: fontStyleCode,
      textDecorationCode: textDecorationCode,
      textTransformCode: textTransformCode,
      fontSize: fontSize,
      lineHeight: lineHeight,
      letterSpacing: letterSpacing,
      textAlign: textAlign,
      fontFamilyCss: fontFamilyCss,
      decorationStyleCode: decorationStyleCode
    )
  }
}

private struct InteractionTextKey: EnvironmentKey {
  static let defaultValue: InteractionText? = nil
}

extension EnvironmentValues {
  /// The nearest node in an interaction state that changes text styling (see `InteractionText`).
  var aetherInteractionText: InteractionText? {
    get { self[InteractionTextKey.self] }
    set { self[InteractionTextKey.self] = newValue }
  }
}

/// Hands `interaction` (when set) to the subtree as `\.aetherInteractionText`; otherwise leaves an
/// outer node's value in place.
struct InteractionTextModifier: ViewModifier {
  let interaction: InteractionText?

  func body(content: Content) -> some View {
    content.transformEnvironment(\.aetherInteractionText) { value in
      if let interaction { value = interaction }
    }
  }
}

/// The interaction color `node` draws, or nil for its usual color. The owner's own text always
/// takes it; a descendant takes it only in place of a color it inherits from the owner
/// (`c_upb_tree_takes_text_color_from`), never in place of its own or a nearer ancestor's.
func aetherInteractionTextColor(_ interaction: InteractionText?, node: UpbNode, vp: Int64)
  -> Color?
{
  guard let interaction, let color = interaction.color else { return nil }
  if interaction.ownerHandle == node.handle { return color }
  return c_upb_tree_takes_text_color_from(vp, node.handle, interaction.ownerHandle) != 0
    ? color : nil
}

/// Whether `node` inherits a non-color text property (evaluated via `getter`) from `ownerHandle`:
/// `ownerHandle` is `node` itself, or `ownerHandle` is an ancestor of `node` with no nearer
/// ancestor setting the property and `node`'s resolved property equal to what it inherited from
/// `ownerHandle` (or above `ownerHandle`).
private func aetherNodeTakesInheritedProperty<T: Equatable>(
  node: UpbNode,
  ownerHandle: Int64,
  vp: Int64,
  getter: (UpbNode) -> T?
) -> Bool {
  if node.handle == ownerHandle { return true }
  guard vp != 0 else { return false }
  var cur = c_upb_tree_parent(vp, node.handle)
  var reachedOwner = false
  var inheritedFromOwnerOrAbove: T? = nil
  while cur >= 0 {
    let curNode = UpbNode(handle: cur)
    if !reachedOwner {
      if cur == ownerHandle {
        reachedOwner = true
        if let val = getter(curNode) {
          inheritedFromOwnerOrAbove = val
          break
        }
      } else if getter(curNode) != nil {
        return false
      }
    } else if let val = getter(curNode) {
      inheritedFromOwnerOrAbove = val
      break
    }
    cur = c_upb_tree_parent(vp, cur)
  }
  guard reachedOwner else { return false }
  let nodeVal = getter(node)
  return nodeVal == nil || nodeVal == inheritedFromOwnerOrAbove
}

/// The interaction text fields `node` draws, filtered by CSS inheritance from
/// `interaction.ownerHandle`, or `nil` when none reach `node`.
func resolvedAetherInteractionText(
  _ interaction: InteractionText?,
  for node: UpbNode,
  vp: Int64,
  viewportState: AetherHostState? = nil
) -> InteractionText? {
  guard let interaction, !interaction.isEmpty else { return nil }
  let owner = interaction.ownerHandle
  if owner == node.handle {
    return interaction
  }
  let color = aetherInteractionTextColor(interaction, node: node, vp: vp)
  if !interaction.hasNonColor {
    guard let color else { return nil }
    return InteractionText(ownerHandle: owner, color: color)
  }
  let fontWeightCss = interaction.fontWeightCss.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      $0.resolvedFontWeight(vp: vp)
    } ? val : nil
  }
  let fontStyleCode = interaction.fontStyleCode.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      $0.resolvedIsItalic(vp: vp)
    } ? val : nil
  }
  let textDecorationCode = interaction.textDecorationCode.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      let c = $0.resolvedTextDecorationCode(vp: vp)
      return c != 0 ? c : nil
    } ? val : nil
  }
  let textTransformCode = interaction.textTransformCode.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      let c = $0.textTransformCode(vp: vp)
      return c != 0 ? c : nil
    } ? val : nil
  }
  let fontSize = interaction.fontSize.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) { n in
      n.resolvedFontSizeVal(vp: vp, viewportState: viewportState)
    } ? val : nil
  }
  let lineHeight = interaction.lineHeight.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      $0.lineHeightVal(vp: vp, viewportState: viewportState)
    } ? val : nil
  }
  let letterSpacing = interaction.letterSpacing.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      $0.letterSpacingVal(vp: vp, viewportState: viewportState)
    } ? val : nil
  }
  let textAlign = interaction.textAlign.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      $0.textAlignVal(vp: vp)
    } ? val : nil
  }
  let fontFamilyCss = interaction.fontFamilyCss.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) { n in
      let ff = n.layoutStyleTextStyleFontFamily(vp: vp)
      if !ff.isEmpty { return ff }
      if let sem = n.semanticTypographyVal(vp: vp).fontDesign { return "\(sem)" }
      return nil
    } ? val : nil
  }
  let decorationStyleCode = interaction.decorationStyleCode.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      let c = $0.layoutStyleTextStyleDecorationStyle(vp: vp)
      return c != 0 ? c : nil
    } ? val : nil
  }
  let textShadows = interaction.textShadows.flatMap { val in
    aetherNodeTakesInheritedProperty(node: node, ownerHandle: owner, vp: vp) {
      let shadows = $0.textShadowsList(vp: vp, viewportState: viewportState)
      return shadows.isEmpty ? nil : shadows
    } ? val : nil
  }
  let resolved = InteractionText(
    ownerHandle: owner,
    color: color,
    fontWeightCss: fontWeightCss,
    fontStyleCode: fontStyleCode,
    textDecorationCode: textDecorationCode,
    textTransformCode: textTransformCode,
    fontSize: fontSize,
    lineHeight: lineHeight,
    letterSpacing: letterSpacing,
    textAlign: textAlign,
    fontFamilyCss: fontFamilyCss,
    decorationStyleCode: decorationStyleCode,
    textShadows: textShadows
  )
  return resolved.isEmpty ? nil : resolved
}

/// Applies `interaction` (filtered by ``resolvedAetherInteractionText``) to packed scalar
/// typography words `(typoLo, typoHi)` and `letterSpacingSp`.
func applyAetherInteractionTypography(
  _ interaction: InteractionText?,
  node: UpbNode,
  vp: Int64,
  typoLo: UInt64,
  typoHi: UInt64,
  letterSpacingSp: Float = .nan,
  defaultFontSize: CGFloat = 14.0,
  viewportState: AetherHostState? = nil
) -> (typoLo: UInt64, typoHi: UInt64, letterSpacingSp: Float) {
  guard
    let resolved = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
  else {
    return (typoLo, typoHi, letterSpacingSp)
  }
  var lo = typoLo
  var hi = typoHi
  var lsSp = letterSpacingSp

  if let color = resolved.color {
    lo = (lo & 0x0000_0000_FFFF_FFFF) | (UInt64(argbFromSwiftUIColor(color)) << 32)
    hi =
      (hi & ~(TYPO_HI_COLOR_KIND_MASK << TYPO_HI_COLOR_KIND_SHIFT))
      | (1 << TYPO_HI_COLOR_KIND_SHIFT)
  }
  if let fw = resolved.fontWeightCss, fw > 0 {
    let clamped = UInt64(min(fw, 1000)) & TYPO_HI_FONT_WEIGHT_MASK
    hi =
      (hi & ~(TYPO_HI_FONT_WEIGHT_MASK << TYPO_HI_FONT_WEIGHT_SHIFT))
      | (clamped << TYPO_HI_FONT_WEIGHT_SHIFT)
  }
  if let fs = resolved.fontStyleCode, fs == 1 || fs == 2 {
    hi =
      (hi & ~(TYPO_HI_FONT_STYLE_MASK << TYPO_HI_FONT_STYLE_SHIFT))
      | ((UInt64(fs) & TYPO_HI_FONT_STYLE_MASK) << TYPO_HI_FONT_STYLE_SHIFT)
  }
  if let td = resolved.textDecorationCode, td == 1 || td == 2 {
    hi =
      (hi & ~(TYPO_HI_TEXT_DECORATION_MASK << TYPO_HI_TEXT_DECORATION_SHIFT))
      | ((UInt64(td) & TYPO_HI_TEXT_DECORATION_MASK) << TYPO_HI_TEXT_DECORATION_SHIFT)
  }
  if let tt = resolved.textTransformCode, (1...3).contains(tt) {
    hi =
      (hi & ~(TYPO_HI_TEXT_TRANSFORM_MASK << TYPO_HI_TEXT_TRANSFORM_SHIFT))
      | ((UInt64(tt) & TYPO_HI_TEXT_TRANSFORM_MASK) << TYPO_HI_TEXT_TRANSFORM_SHIFT)
  }
  if let sz = resolved.fontSize {
    switch sz {
    case .points(let pt) where pt > 0 && pt.isFinite:
      let bits = UInt64(Float(pt).bitPattern)
      lo = (lo & 0xFFFF_FFFF_0000_0000) | bits
      hi =
        (hi & ~(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
        | (1 << TYPO_HI_FONT_SIZE_KIND_SHIFT)
    case .em(let em) where em > 0 && em.isFinite:
      let bits = UInt64(Float(em).bitPattern)
      lo = (lo & 0xFFFF_FFFF_0000_0000) | bits
      hi =
        (hi & ~(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
        | (2 << TYPO_HI_FONT_SIZE_KIND_SHIFT)
    default:
      break
    }
  }
  let effectiveFontSize: CGFloat = {
    let fsKind = (hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK
    let v = Float(bitPattern: UInt32(truncatingIfNeeded: lo))
    if fsKind == 1 && v > 0 && v.isFinite { return CGFloat(v) }
    if fsKind == 2 && v > 0 && v.isFinite { return CGFloat(v) * defaultFontSize }
    return defaultFontSize
  }()
  if let lh = resolved.lineHeight {
    switch lh {
    case .points(let pt) where pt > 0 && pt.isFinite:
      let bits = UInt64(Float(pt).bitPattern)
      hi =
        (hi & 0xFFFF_FFFF_0000_0000
          & ~(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT))
        | bits | (1 << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
    case .em(let em) where em > 0 && em.isFinite:
      let bits = UInt64(Float(em).bitPattern)
      hi =
        (hi & 0xFFFF_FFFF_0000_0000
          & ~(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT))
        | bits | (2 << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
    default:
      break
    }
  }
  if let ls = resolved.letterSpacing {
    lsSp = Float(ls.resolved(fontSize: effectiveFontSize))
  }
  if let ta = resolved.textAlign {
    let taCode: UInt64 = {
      switch ta {
      case .start: return 1
      case .end: return 2
      case .left: return 3
      case .right: return 4
      case .center: return 5
      case .justify: return 6
      }
    }()
    hi =
      (hi & ~(TYPO_HI_TEXT_ALIGN_MASK << TYPO_HI_TEXT_ALIGN_SHIFT))
      | (taCode << TYPO_HI_TEXT_ALIGN_SHIFT)
  }
  if let ff = resolved.fontFamilyCss {
    let ffCode: UInt64 = {
      switch fontFamilyFromCss(ff) {
      case .some(.serif): return 2
      case .some(.monospaced): return 3
      case .some(.rounded): return 4
      case .some(.default):
        return namedUIFontFromCss(ff, size: 17, weight: .regular, italic: false) != nil
          ? TYPO_FONT_FAMILY_NAMED : 1
      case .none: return 0
      @unknown default: return 1
      }
    }()
    if ffCode != 0 {
      hi =
        (hi & ~(TYPO_HI_FONT_FAMILY_MASK << TYPO_HI_FONT_FAMILY_SHIFT))
        | ((ffCode & TYPO_HI_FONT_FAMILY_MASK) << TYPO_HI_FONT_FAMILY_SHIFT)
    }
  }
  return (lo, hi, lsSp)
}

/// The node's foreground: `base` (its own color, when it has one), replaced by an interaction color
/// that reaches it (`aetherInteractionTextColor`).
struct InteractionForegroundModifier: ViewModifier {
  @Environment(\.aetherInteractionText) private var interaction
  let node: UpbNode
  let vp: Int64
  let base: Color?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let color = aetherInteractionTextColor(interaction, node: node, vp: vp) ?? base {
      content.foregroundStyle(color)
    } else {
      content
    }
  }
}

/// The node's tint (`ProgressView`): `base`, replaced by an interaction color that reaches it
/// (`aetherInteractionTextColor`).
struct InteractionTintModifier: ViewModifier {
  @Environment(\.aetherInteractionText) private var interaction
  let node: UpbNode
  let vp: Int64
  let base: Color

  func body(content: Content) -> some View {
    content.tint(aetherInteractionTextColor(interaction, node: node, vp: vp) ?? base)
  }
}

/// CSS `cursor` (`LayoutStyle.cursor`, a `CssCursor`) on iPadOS's pointer. SwiftUI on iOS offers
/// no pointer shapes, only hover effects, so a cursor that says "this is interactive" -- the
/// pointer, grab, move, copy, alias and zoom cursors -- highlights the element under the pointer,
/// the iPadOS idiom for a clickable region; every other cursor (`auto`, `default`, `text`,
/// `not-allowed`, the resize cursors, ...) keeps the system pointer with no effect. Android maps
/// each keyword to its `PointerIcon` (`aetherPointerIcon`).
struct NodeCursorModifier: ViewModifier {
  let cursor: Int32

  /// Whether `cursor` marks the element as interactive under the pointer.
  static func highlights(_ cursor: Int32) -> Bool {
    switch cursor {
    case 6,  // CSS_CURSOR_POINTER
      13,  // CSS_CURSOR_ALIAS
      14,  // CSS_CURSOR_COPY
      15,  // CSS_CURSOR_MOVE
      18,  // CSS_CURSOR_GRAB
      19,  // CSS_CURSOR_GRABBING
      35,  // CSS_CURSOR_ZOOM_IN
      36:  // CSS_CURSOR_ZOOM_OUT
      return true
    default:
      return false
    }
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    content
  }
}
