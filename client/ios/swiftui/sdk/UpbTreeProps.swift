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

public struct TypedSelectOption {
  public let label: String
  public let value: String
  public let disabled: Bool
  public let groupLabel: String
  public var group: String { groupLabel }
  public init(label: String, value: String, disabled: Bool = false, groupLabel: String = "") {
    self.label = label
    self.value = value
    self.disabled = disabled
    self.groupLabel = groupLabel
  }
}

public struct TypedRepeaterInfo {
  public let itemsStateKey: String
  public let itemVariableName: String
  public let indexVariableName: String
  public let filterQueryStateKey: String
  public let filterMatchFields: [String]
  public let filterKeywordsField: String
  public let filterMatchModeCode: Int32
  public let filterMaxResults: Int32
  public init(
    itemsStateKey: String,
    itemVariableName: String,
    indexVariableName: String,
    filterQueryStateKey: String,
    filterMatchFields: [String],
    filterKeywordsField: String,
    filterMatchModeCode: Int32,
    filterMaxResults: Int32
  ) {
    self.itemsStateKey = itemsStateKey
    self.itemVariableName = itemVariableName
    self.indexVariableName = indexVariableName
    self.filterQueryStateKey = filterQueryStateKey
    self.filterMatchFields = filterMatchFields
    self.filterKeywordsField = filterKeywordsField
    self.filterMatchModeCode = filterMatchModeCode
    self.filterMaxResults = filterMaxResults
  }
}

extension UpbNode {
  public func selectOptionsList(vp: Int64) -> [TypedSelectOption] {
    guard isValid else { return [] }
    let count = selectOptionsCount(vp: vp)
    guard count > 0 else { return [] }
    var list: [TypedSelectOption] = []
    list.reserveCapacity(Int(count))
    for i in 0..<count {
      let lbl = selectOptionsLabel(vp: vp, i)
      if lbl.isEmpty { continue }
      let rawVal = selectOptionsValue(vp: vp, i)
      list.append(
        TypedSelectOption(
          label: lbl,
          value: rawVal.isEmpty ? lbl : rawVal,
          disabled: selectOptionsDisabled(vp: vp, i),
          groupLabel: selectOptionsGroupLabel(vp: vp, i)
        )
      )
    }
    return list
  }

  public func repeaterInfoVal(vp: Int64) -> TypedRepeaterInfo? {
    guard isValid else { return nil }
    let itemsKey = repeaterItemsStateKey(vp: vp)
    let itemVar = repeaterItemVariableName(vp: vp)
    if itemsKey.isEmpty && itemVar.isEmpty { return nil }
    let fieldsCount = repeaterFilterMatchFieldsCount(vp: vp)
    var fields: [String] = []
    fields.reserveCapacity(Int(fieldsCount))
    for i in 0..<fieldsCount {
      fields.append(repeaterFilterMatchFields(vp: vp, i))
    }
    return TypedRepeaterInfo(
      itemsStateKey: itemsKey,
      itemVariableName: itemVar.isEmpty ? "item" : itemVar,
      indexVariableName: repeaterIndexVariableName(vp: vp),
      filterQueryStateKey: repeaterFilterQueryStateKey(vp: vp),
      filterMatchFields: fields,
      filterKeywordsField: "",
      filterMatchModeCode: repeaterFilterMatchMode(vp: vp),
      filterMaxResults: repeaterFilterMaxResults(vp: vp)
    )
  }

  public func checkedVal(vp: Int64) -> Bool? {
    return (isValid && hasChecked(vp: vp)) ? checked(vp: vp) : nil
  }

  public func disabledVal(vp: Int64) -> Bool {
    return isValid && disabled(vp: vp)
  }

  public func readOnlyVal(vp: Int64) -> Bool {
    return isValid && readOnly(vp: vp)
  }

  public func autoFocusVal(vp: Int64) -> Bool {
    return isValid && autoFocus(vp: vp)
  }

  public func multilineVal(vp: Int64) -> Bool {
    return isValid && inputMultiline(vp: vp)
  }

  public func progressVal(vp: Int64) -> Double? {
    return (isValid && hasProgressValue(vp: vp)) ? progressValue(vp: vp) : nil
  }

  public func minNumberVal(vp: Int64) -> Double? {
    return (isValid && hasMinValueNumber(vp: vp)) ? minValueNumber(vp: vp) : nil
  }

  public func maxNumberVal(vp: Int64) -> Double? {
    return (isValid && hasMaxValueNumber(vp: vp)) ? maxValueNumber(vp: vp) : nil
  }

  public func stepVal(vp: Int64) -> Double? {
    return (isValid && hasValueStep(vp: vp)) ? valueStep(vp: vp) : nil
  }

  // --- Tier 12: attributes recovered from the untyped maps -----------------
  //
  // These replace `component_props` reads that could never fire: the keys are
  // HTML attribute names, so the JSX transcoder routed them to
  // `html_passthrough`, which iOS does not read. See the 2026-09-18 audit.

  /// `<ol start="N">`. Absent means 1.
  public func listMarkerStartVal(vp: Int64) -> Int32? {
    return (isValid && hasListMarkerStart(vp: vp)) ? listMarkerStart(vp: vp) : nil
  }

  /// `<ol reversed>`.
  public func listMarkerReversedVal(vp: Int64) -> Bool {
    return isValid && listMarkerReversed(vp: vp)
  }

  /// `<ol type>` / `<ul type>` / CSS `list-style-type` marker glyph.
  public func listMarkerStyleVal(vp: Int64) -> ListMarkerStyle {
    guard isValid else { return .unspecified }
    switch layoutStyleListStyleType(vp: vp) {
    case 1: return .none
    case 2: return .disc
    case 3: return .circle
    case 4: return .square
    case 5: return .decimal
    case 6: return .lowerAlpha
    case 7: return .upperAlpha
    case 8: return .lowerRoman
    case 9: return .upperRoman
    default: break
    }
    return ListMarkerStyle(rawValue: listMarkerStyle(vp: vp)) ?? .unspecified
  }

  /// `<meter low>`. Absent is distinct from 0.
  public func meterLowVal(vp: Int64) -> Double? {
    return (isValid && hasMeterThresholdsLow(vp: vp)) ? meterThresholdsLow(vp: vp) : nil
  }

  /// `<meter high>`. Absent is distinct from 0.
  public func meterHighVal(vp: Int64) -> Double? {
    return (isValid && hasMeterThresholdsHigh(vp: vp)) ? meterThresholdsHigh(vp: vp) : nil
  }

  /// `<meter optimum>`. Absent is distinct from 0.
  public func meterOptimumVal(vp: Int64) -> Double? {
    return (isValid && hasMeterThresholdsOptimum(vp: vp)) ? meterThresholdsOptimum(vp: vp) : nil
  }

  /// `<details open>`. Absent means the element controls its own state.
  public func detailsOpenVal(vp: Int64) -> Bool? {
    return (isValid && hasDetailsOpen(vp: vp)) ? detailsOpen(vp: vp) : nil
  }

  /// HTML `hidden` or CSS `display: none`: not rendered, occupies no space. This is NOT `a11y_hidden`,
  /// which renders normally but is removed from the accessibility tree.
  public func hiddenVal(vp: Int64) -> Bool {
    return isValid && hidden(vp: vp)
  }

  /// HTML `inert`: renders, but is non-interactive and out of the a11y tree.
  public func inertVal(vp: Int64) -> Bool {
    return isValid && inert(vp: vp)
  }

  /// `<input name>` - the field's key within its owning form.
  public func formFieldNameStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = formFieldName(vp: vp)
    return s.isEmpty ? nil : s
  }

  /// `<input form="...">`. Empty means the implicit "default" form.
  public func formIdStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = formId(vp: vp)
    return s.isEmpty ? nil : s
  }

  public func scrollEndReachedThresholdVal(vp: Int64) -> Double? {
    guard isValid else { return nil }
    let thr = scrollEndReachedThreshold(vp: vp)
    return thr > 0 ? Double(thr) : nil
  }

  public func scrollItemHeightVal(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    let h = scrollItemHeight(vp: vp)
    return h > 0 ? CGFloat(h) : nil
  }

  public func softWrapVal(vp: Int64) -> Bool {
    return isValid ? softWrap(vp: vp) : true
  }

  public func scrollIndicatorVisibleVal(vp: Int64) -> Bool {
    return isValid ? scrollIndicatorVisible(vp: vp) : true
  }

  public func disableNestedScrollVal(vp: Int64) -> Bool {
    return isValid && hasDisableNestedScroll(vp: vp) && disableNestedScroll(vp: vp)
  }

  public func scrollOverscrollModeVal(vp: Int64) -> Int32 {
    return isValid ? scrollOverscrollMode(vp: vp) : 0
  }

  public func safeAreaScrollInsetsVal(vp: Int64) -> Bool {
    return isValid && hasSafeAreaScrollInsets(vp: vp) && safeAreaScrollInsets(vp: vp)
  }

  public func initialScrollXVal(vp: Int64) -> Float? {
    return isValid && hasInitialScrollX(vp: vp) ? initialScrollX(vp: vp) : nil
  }

  public func initialScrollYVal(vp: Int64) -> Float? {
    return isValid && hasInitialScrollY(vp: vp) ? initialScrollY(vp: vp) : nil
  }

  public func mediaAutoPlayVal(vp: Int64) -> Bool {
    return isValid && mediaAutoPlay(vp: vp)
  }

  public func mediaLoopVal(vp: Int64) -> Bool {
    return isValid && mediaLoop(vp: vp)
  }

  // MARK: - Escape Hatch Map Lookup
  //
  // `LayoutStyle.css_passthrough` is intentionally NOT exposed here. It is a web-only escape
  // hatch; anything iOS needs must be a strongly typed field (otherwise it is a schema/compiler
  // gap). The same rule Android states at `UpbTree.kt:1940-1943`.

  public func componentProp(_ key: String, vp: Int64) -> String? {
    guard isValid else { return nil }
    let cp = componentProps(vp: vp, key: key)
    return cp.isEmpty ? nil : cp
  }

  public func componentProp(vp: Int64, key: String) -> String? {
    return componentProp(key, vp: vp)
  }

  public func componentPropOr(_ key: String, fallback: String, vp: Int64) -> String {
    return componentProp(key, vp: vp) ?? fallback
  }

  public func hasComponentProp(_ key: String, vp: Int64) -> Bool {
    return componentProp(key, vp: vp) != nil
  }

  public func dataAttribute(_ key: String, vp: Int64) -> String? {
    guard isValid else { return nil }
    let da = dataAttributes(vp: vp, key: key)
    return da.isEmpty ? nil : da
  }

  public func dataAttribute(vp: Int64, key: String) -> String? {
    return dataAttribute(key, vp: vp)
  }

  public func dataAttributeOr(_ key: String, fallback: String, vp: Int64) -> String {
    return dataAttribute(key, vp: vp) ?? fallback
  }

  public func a11yCheckedVal(vp: Int64) -> Bool? {
    guard isValid && hasA11yChecked(vp: vp) else { return nil }
    return a11yChecked(vp: vp)
  }

  public func a11ySelectedVal(vp: Int64) -> Bool? {
    guard isValid && hasA11ySelected(vp: vp) else { return nil }
    return a11ySelected(vp: vp)
  }

  public func a11yDisabledVal(vp: Int64) -> Bool? {
    guard isValid && hasA11yDisabled(vp: vp) else { return nil }
    return a11yDisabled(vp: vp)
  }

  public func a11yInvalidVal(vp: Int64) -> Bool? {
    guard isValid && hasA11yInvalid(vp: vp) else { return nil }
    return a11yInvalid(vp: vp)
  }

  public func a11yValueNowVal(vp: Int64) -> Double? {
    guard isValid && hasA11yValueNow(vp: vp) else { return nil }
    return a11yValueNow(vp: vp)
  }

  public func a11yValueMinVal(vp: Int64) -> Double? {
    guard isValid && hasA11yValueMin(vp: vp) else { return nil }
    return a11yValueMin(vp: vp)
  }

  public func a11yValueMaxVal(vp: Int64) -> Double? {
    guard isValid && hasA11yValueMax(vp: vp) else { return nil }
    return a11yValueMax(vp: vp)
  }

  public func a11yActivationPointXVal(vp: Int64) -> Float? {
    guard isValid && hasA11yActivationPointX(vp: vp) else { return nil }
    return a11yActivationPointX(vp: vp)
  }

  public func a11yActivationPointYVal(vp: Int64) -> Float? {
    guard isValid && hasA11yActivationPointY(vp: vp) else { return nil }
    return a11yActivationPointY(vp: vp)
  }

  public func linkActiveColorVal(vp: Int64) -> UInt32? {
    guard isValid && hasLinkActiveColor(vp: vp) else { return nil }
    return UInt32(bitPattern: linkActiveColor(vp: vp))
  }

  public func highlightPaddingHorizontalVal(vp: Int64) -> Float? {
    guard isValid && hasHighlightPaddingHorizontal(vp: vp) else { return nil }
    return highlightPaddingHorizontal(vp: vp)
  }

  public func highlightPaddingVerticalVal(vp: Int64) -> Float? {
    guard isValid && hasHighlightPaddingVertical(vp: vp) else { return nil }
    return highlightPaddingVertical(vp: vp)
  }

  public func imageFadeTransitionVal(vp: Int64) -> Bool {
    return isValid && hasImageFadeTransition(vp: vp) && imageFadeTransition(vp: vp)
  }

  public func imagePlaybackPlayingVal(vp: Int64) -> Bool? {
    return isValid && hasImagePlaybackPlaying(vp: vp) ? imagePlaybackPlaying(vp: vp) : nil
  }

  public func sliderShowValueLabelVal(vp: Int64) -> Bool {
    return isValid && hasSliderShowValueLabel(vp: vp) && sliderShowValueLabel(vp: vp)
  }

  public func sliderThumbHollowAtStartVal(vp: Int64) -> Bool {
    return isValid && hasSliderThumbHollowAtStart(vp: vp) && sliderThumbHollowAtStart(vp: vp)
  }

  public func sliderTickVisibilityVal(vp: Int64) -> Int32 {
    return isValid && hasSliderTickVisibility(vp: vp) ? sliderTickVisibility(vp: vp) : 0
  }

  public func sliderHapticFeedbackVal(vp: Int64) -> Bool {
    return isValid && hasSliderHapticFeedback(vp: vp) && sliderHapticFeedback(vp: vp)
  }

  public func scaleToFitVal(vp: Int64) -> Bool {
    return isValid && hasScaleToFit(vp: vp) && scaleToFit(vp: vp)
  }

  public func telemetryMetadata(vp: Int64) -> [String: String] {
    guard isValid else { return [:] }
    var map: [String: String] = [:]
    forEachComponentProps(vp: vp) { i in
      let k = componentPropsKey(vp: vp, i)
      if !k.isEmpty && !k.hasPrefix("__aether_"), let v = componentProp(k, vp: vp) {
        map[k] = v
      }
    }
    let ve = trackingId(vp: vp)
    let tType = trackingType(vp: vp)
    let tDesc = trackingDescription(vp: vp)
    if !ve.isEmpty { map["ve"] = ve }
    if !tType.isEmpty { map["trackingType"] = tType }
    if !tDesc.isEmpty { map["trackingDescription"] = tDesc }
    let lParent = loggedParent(vp: vp)
    if lParent.isValid {
      let pId = lParent.id(vp: vp)
      let resolvedParentId = !pId.isEmpty ? pId : lParent.trackingId(vp: vp)
      if !resolvedParentId.isEmpty {
        map["parentElementId"] = resolvedParentId
      }
    }
    let sibIdx = loggedSiblingIndex(vp: vp)
    if sibIdx >= 0 {
      map["siblingIndex"] = String(sibIdx)
    }
    return map
  }

  public func customComponentProps(vp: Int64) -> [String: String] {
    guard isValid else { return [:] }
    var map: [String: String] = [:]
    if let u = urlStr(vp: vp) {
      map["url"] = u
      map["src"] = u
    }
    if let tv = textValueStr(vp: vp) {
      map["value"] = tv
    }
    if let nt = nodeTitleStr(vp: vp) {
      map["title"] = nt
    }
    if let dt = dateTimeStr(vp: vp) {
      map["datetime"] = dt
    }
    forEachDataAttributes(vp: vp) { i in
      let k = dataAttributesKey(vp: vp, i)
      if !k.isEmpty, !k.hasPrefix("__"), let v = dataAttribute(k, vp: vp) {
        map[k] = v
      }
    }
    forEachComponentProps(vp: vp) { i in
      let k = componentPropsKey(vp: vp, i)
      if !k.isEmpty, let v = componentProp(k, vp: vp) {
        map[k] = v
      }
    }
    return map
  }

  // MARK: - Strongly-Typed UPB Accessors (NO FALLBACKS)

  internal func nonEmpty(_ s: String) -> String? {
    return s.isEmpty ? nil : s
  }

  public func customTypeStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(customType(vp: vp))
  }

  public func dateTimeStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(dateTime(vp: vp))
  }

  public func textValueStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(textValue(vp: vp))
  }

  /// `url`, then `media_src`. This order is deliberate: it is what web resolves
  /// for links and images. `<video src>` resolves the other way round -- use
  /// ``videoSourceStr(vp:)`` there.
  public func urlStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(url(vp: vp)) ?? nonEmpty(mediaSrc(vp: vp))
  }

  /// Video source in web's order: `media_src` first, then `url`.
  ///
  /// ``urlStr(vp:)`` prefers `url`, which is right for links and images but not
  /// for `<video src>`. Mirrors Android's `videoSourceStr`.
  public func videoSourceStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(mediaSrc(vp: vp)) ?? nonEmpty(url(vp: vp))
  }

  public func directionVal(vp: Int64) -> Int32 {
    guard isValid else { return STACK_DIRECTION_UNSPECIFIED }
    let t = type(vp: vp)
    let disp =
      t == 0
      ? CssKeywords.of(CssKeywords.cssDisplay, layoutStyleDisplay(vp: vp))
        .trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      : ""
    if disp == "block" || disp == "flow-root" {
      return STACK_DIRECTION_VERTICAL
    }
    let rawDir = layoutStyleDirection(vp: vp)
    if rawDir == STACK_DIRECTION_HORIZONTAL || rawDir == STACK_DIRECTION_VERTICAL {
      return rawDir
    }
    if t == 1 { return STACK_DIRECTION_VERTICAL }
    if t == 0 {
      if isBlockSemanticTag(vp: vp) && disp != "flex" && disp != "inline-flex" {
        return STACK_DIRECTION_VERTICAL
      }
      if disp == "flex" || disp == "inline-flex" {
        return layoutStyleFlexReverse(vp: vp)
          ? STACK_DIRECTION_VERTICAL : STACK_DIRECTION_HORIZONTAL
      }
      if layoutStyleFlexReverse(vp: vp) { return STACK_DIRECTION_VERTICAL }
    }
    return STACK_DIRECTION_UNSPECIFIED
  }

  public func alignItemsStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(CssKeywords.of(CssKeywords.cssAlign, layoutStyleAlignItems(vp: vp)))
  }

  public func alignContentStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(
      CssKeywords.of(CssKeywords.cssAlign, layoutStyleAlignContent(vp: vp)))
  }

  public func justifyContentStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(
      CssKeywords.of(CssKeywords.cssJustifyContent, layoutStyleJustifyContent(vp: vp)))
  }

  public func alignSelfStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(CssKeywords.of(CssKeywords.cssAlign, layoutStyleAlignSelf(vp: vp)))
  }

  /// Box inline-axis alignment (`justify-items`); see `LayoutStyle.justify_items`.
  public func justifyItemsStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(
      CssKeywords.of(CssKeywords.cssAlign, layoutStyleJustifyItems(vp: vp)))
  }

  /// Box child inline-axis self alignment (`justify-self`); see `LayoutStyle.justify_self`.
  public func justifySelfStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(
      CssKeywords.of(CssKeywords.cssAlign, layoutStyleJustifySelf(vp: vp)))
  }

  public func textAlignStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(
      CssKeywords.of(CssKeywords.cssTextAlign, layoutStyleTextStyleTextAlign(vp: vp)))
  }

  /// `input_placeholder`, then `image_placeholder`.
  ///
  /// Only ever call this on nodes that take text input. For images use
  /// ``imagePlaceholderVal(vp:)``, which does not fall through.
  public func placeholderStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(inputPlaceholder(vp: vp)) ?? nonEmpty(imagePlaceholder(vp: vp))
  }

  /// `image_placeholder`, or nil when absent.
  ///
  /// Unlike ``placeholderStr(vp:)`` this never falls through to
  /// `input_placeholder`, so an image never shows an input's hint text as a
  /// stand-in. Mirrors Android's `imagePlaceholderVal`.
  public func imagePlaceholderVal(vp: Int64) -> String? {
    guard isValid, hasImagePlaceholder(vp: vp) else { return nil }
    return nonEmpty(imagePlaceholder(vp: vp))
  }

  public func imageErrorPlaceholderVal(vp: Int64) -> String? {
    guard isValid, hasImageErrorPlaceholder(vp: vp) else { return nil }
    return nonEmpty(imageErrorPlaceholder(vp: vp))
  }

  public func inputStateKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(inputStateKey(vp: vp))
  }

  /// `SyncTriggerType` is `ALWAYS = 0` (default) and `ON_COMMIT = 1`.
  public func inputSyncTriggerStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return inputSyncTrigger(vp: vp) == 1 ? "onCommit" : "always"
  }

  /// `input_sync_debounce_ms`. Zero means "no debounce", so it reads as nil.
  public func syncDebounceMsVal(vp: Int64) -> Int32? {
    guard isValid else { return nil }
    let ms = inputSyncDebounceMs(vp: vp)
    return ms > 0 ? ms : nil
  }

  public func scrollOnEndReachedStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(scrollOnEndReached(vp: vp))
  }

  public func scrollIsLoadingKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(scrollIsLoadingKey(vp: vp))
  }

  public func visibleKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(dialogVisibleKey(vp: vp)) ?? nonEmpty(drawerVisibleKey(vp: vp))
  }

  public func drawerDirectionStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(drawerDirection(vp: vp))
  }

  public func htmlSourceStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(htmlSource(vp: vp))
  }

  public func imageAltStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(imageAlt(vp: vp))
  }

  /// `image_aspect_scale`, then `media_object_fit`.
  ///
  /// For video use ``mediaObjectFitStr(vp:)``, which does not fall through to
  /// the image field.
  public func imageAspectScaleStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(imageAspectScale(vp: vp)) ?? nonEmpty(mediaObjectFit(vp: vp))
  }

  /// `media_object_fit` only, with no `image_aspect_scale` fallback.
  ///
  /// Mirrors Android's `mediaObjectFitStr`.
  public func mediaObjectFitStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(mediaObjectFit(vp: vp))
  }

  public func imageSrcsetStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(imageSrcset(vp: vp))
  }

  public func mediaPosterStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(mediaPoster(vp: vp))
  }

  public func mediaPlaysInlineVal(vp: Int64) -> Bool {
    guard isValid else { return false }
    return playsInline(vp: vp)
  }

  public func mediaPlaybackRateVal(vp: Int64) -> Float? {
    guard isValid, hasMediaPlaybackRate(vp: vp) else { return nil }
    return mediaPlaybackRate(vp: vp)
  }

  public func minValueIso8601Str(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(minValueIso8601(vp: vp))
  }

  public func maxValueIso8601Str(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(maxValueIso8601(vp: vp))
  }

  public func nodeTitleStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(nodeTitle(vp: vp))
  }

  public func gestureDragXKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(gestureDragXKey(vp: vp))
  }

  public func gestureDragYKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(gestureDragYKey(vp: vp))
  }

  public func gestureOnDoubleTapStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(gestureOnDoubleTap(vp: vp))
  }

  public func gestureOnLongPressStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(gestureOnLongPress(vp: vp))
  }

  public func animationCurveStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(animationCurve(vp: vp))
  }

  public func animationNameStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(animationName(vp: vp))
  }

  public func animationDurationMsVal(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let d = animationDurationMs(vp: vp)
    return d > 0 ? Int(d) : nil
  }

  public func animationDelayMsVal(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let d = animationDelayMs(vp: vp)
    return d > 0 ? Int(d) : nil
  }

  public func animationDirectionVal(vp: Int64) -> AnimationDirection {
    guard isValid else { return .normal }
    return AnimationDirection(rawValue: Int32(animationDirection(vp: vp)))
      ?? .normal
  }

  public func animationRepeatModeVal(vp: Int64) -> AnimationRepeatMode {
    guard isValid else { return .unspecified }
    return AnimationRepeatMode(rawValue: Int32(animationRepeatMode(vp: vp)))
      ?? .unspecified
  }

  public func animationRepeatCountVal(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let c = animationRepeatCount(vp: vp)
    return c > 0 ? Int(c) : nil
  }

  public func tableCellColspan(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let c = tableCellColumnSpan(vp: vp)
    return c > 0 ? Int(c) : nil
  }

  public func draggableVal(vp: Int64) -> Bool {
    guard isValid else { return false }
    return draggable(vp: vp)
  }

  public func hasTrackingVe(vp: Int64) -> Bool {
    return isValid && !trackingId(vp: vp).isEmpty
  }

  public func a11yLabelStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(a11yLabel(vp: vp))
  }

  public func a11yHintStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(a11yHint(vp: vp))
  }

  public func a11yRoleStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(a11yRole(vp: vp))
  }

  public func a11yHeadingLevelVal(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let lvl = a11yHeadingLevel(vp: vp)
    return lvl > 0 ? Int(lvl) : nil
  }

  /// `a11y_expanded` is an `optional bool`: unset means "not an expandable
  /// control at all", which is not the same as `aria-expanded="false"`. This
  /// used to collapse `false` into `nil`, so a collapsed disclosure announced
  /// itself as having no expanded state.
  public func a11yExpandedVal(vp: Int64) -> Bool? {
    guard isValid, hasA11yExpanded(vp: vp) else { return nil }
    return a11yExpanded(vp: vp)
  }

  /// `a11y_is_container` is an `optional bool`; only an explicit `true` makes
  /// the node an accessibility traversal container.
  public func a11yIsContainerVal(vp: Int64) -> Bool {
    return isValid && hasA11yIsContainer(vp: vp) && a11yIsContainer(vp: vp)
  }

  /// `dialog_modal`, `dialog_dismissible` and `drawer_modal` are optional bools
  /// with presence. Unset defaults to `true` on Web and Android; iOS used to
  /// read the raw field, so an unset value came back `false` and every dialog
  /// was non-modal and non-dismissible.
  public func dialogModalVal(vp: Int64) -> Bool {
    guard isValid, hasDialogModal(vp: vp) else { return true }
    return dialogModal(vp: vp)
  }

  public func dialogDismissibleVal(vp: Int64) -> Bool {
    guard isValid, hasDialogDismissible(vp: vp) else { return true }
    return dialogDismissible(vp: vp)
  }

  public func drawerModalVal(vp: Int64) -> Bool {
    guard isValid, hasDrawerModal(vp: vp) else { return true }
    return drawerModal(vp: vp)
  }

  /// `dialog_backdrop_blur` in dp. Zero means "no blur".
  public func dialogBackdropBlurVal(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    let blur = dialogBackdropBlur(vp: vp)
    return blur > 0 ? CGFloat(blur) : nil
  }

  public func dialogPresentationVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return dialogPresentation(vp: vp)
  }

  public func dialogAutoDismissMsVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return max(0, dialogAutoDismissMs(vp: vp))
  }

  public func dialogScrimOpacityVal(vp: Int64) -> Float? {
    guard isValid, hasDialogScrimOpacity(vp: vp) else { return nil }
    return min(1.0, max(0.0, dialogScrimOpacity(vp: vp)))
  }

  public func dialogSheetPeekFractionVal(vp: Int64) -> Float? {
    guard isValid, hasDialogSheetPeekFraction(vp: vp) else { return nil }
    return min(1.0, max(0.0, dialogSheetPeekFraction(vp: vp)))
  }

  public func a11yHiddenVal(vp: Int64) -> Bool? {
    guard isValid else { return nil }
    return a11yHidden(vp: vp) ? true : nil
  }

  public func classSelectorsStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let count = classSelectorsCount(vp: vp)
    guard count > 0 else { return nil }
    return (0..<count).map { classSelectors(vp: vp, $0) }.joined(separator: " ")
  }

}
