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
  func accessibilityModifier(flags: UInt64) -> NodeAccessibilityModifier {
    if PerfFlags.precomputedTreeAndAbi,
      (node.typoHi(vp: vp) & TYPO_FLAG_A11Y_HEADING_ONLY) != 0
    {
      let isInlineTextHeading =
        renderFlagsNodeType(flags) == .text
        && !ComponentRegistry.shared.hasHostOverride(for: .text)
      return isInlineTextHeading ? .noOp : .headerOnly
    }
    let typedLabel = node.a11yLabelStr(vp: vp)
    let nodeTitle = node.nodeTitleStr(vp: vp)
    // Browsers expose `title` as the accessible *description* of an element
    // that already has a name, which is why web omits aria-describedby
    // (`a11y_hint`) whenever `node_title` is set.
    let a11yHint: String? = {
      if nodeTitle == nil { return node.a11yHintStr(vp: vp) }
      return typedLabel != nil ? nodeTitle : nil
    }()
    let a11yRole = node.a11yRoleStr(vp: vp)?
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    let a11yIsContainer = node.a11yIsContainerVal(vp: vp)
    let a11yHidden = node.a11yHiddenVal(vp: vp) == true
    let a11yLive = node.a11yLiveVal(vp: vp)
    let a11yExpanded = node.a11yExpandedVal(vp: vp)
    let a11ySelected = node.a11ySelectedVal(vp: vp)
    let a11yDisabled = node.a11yDisabledVal(vp: vp)
    let a11yHeadingLevel = node.a11yHeadingLevelVal(vp: vp)
    let testId = node.testId(vp: vp)
    // Typed `inert` (HTML `inert`: the subtree renders but is non-interactive
    // and out of the a11y tree). This was a `component_props` read until the
    // field was added; the transcoder had been routing `inert` to
    // `html_passthrough`, so the behaviour never actually applied on iOS.
    let isInert = node.inertVal(vp: vp)
    let hasExplicitRole = !(a11yRole ?? "").isEmpty
    let aria = resolveAriaExtras(node: node, vp: vp, hasExplicitRole: hasExplicitRole)
    // ARIA's accessible name: `aria-labelledby` wins over `aria-label`, which wins over `title`.
    let a11yLabel = aria.labelledBy ?? typedLabel ?? nodeTitle

    // Compose merges `aria-expanded` and `aria-describedby` into one
    // `stateDescription`; `accessibilityValue` is its SwiftUI counterpart.
    let expandedState = a11yExpanded.map { $0 ? "Expanded" : "Collapsed" }
    let stateText =
      ([expandedState].compactMap { $0 } + aria.stateParts + [a11yHint].compactMap { $0 }
      + aria.hintParts)
      .joined(separator: ", ")

    let isHidden = a11yHidden || isInert

    var traitsSet = a11yTraits(forRole: a11yRole)
    let tagRole: SemanticTagA11yRole = hasExplicitRole ? .noRole : aria.tagRole
    traitsSet.formUnion(a11yTraits(forSemanticTagRole: tagRole))
    if a11ySelected == true {
      _ = traitsSet.insert(.isSelected)
    }
    // `a11y_heading_level` is decoupled from `a11y_role`: a node can be a
    // heading by level alone (that is what <h1>..<h6> lower to).
    if let level = a11yHeadingLevel, level >= 1, level <= 6 {
      _ = traitsSet.insert(.isHeader)
    }

    // A list container is a traversal group on iOS; Android expresses the same
    // thing as `CollectionInfo`.
    let semanticTag = node.semanticTagValue(vp: vp)
    let isListContainer =
      a11yRole == "list" || semanticTag == .ul || semanticTag == .ol || semanticTag == .dl
    var labelTarget = node.labelsNodeId(vp: vp)
      .trimmingCharacters(in: .whitespacesAndNewlines)
    if labelTarget.hasPrefix("#") { labelTarget.removeFirst() }

    let rawLang = node.languageTag(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
    let languageTag = rawLang.isEmpty ? nil : canonicalBcp47LanguageTag(rawLang)
    let actX = node.a11yActivationPointXVal(vp: vp)
    let actY = node.a11yActivationPointYVal(vp: vp)
    let activationPoint: CGPoint? =
      (actX != nil || actY != nil)
      ? CGPoint(x: CGFloat(actX ?? 0), y: CGFloat(actY ?? 0))
      : nil

    let isHitRegionSvg =
      ClientNodeType.fromProtoType(node.type(vp: vp)) == .svg
      && node.svgElementHitRegionsCount(vp: vp) > 0

    return NodeAccessibilityModifier(
      label: a11yLabel,
      stateText: stateText,
      traits: traitsSet,
      isHidden: isHidden,
      isContainer: a11yIsContainer || isListContainer || tagRole.isContainer || isHitRegionSvg,
      announcesOnAppear: a11yLive != nil,
      isInert: isInert || a11yDisabled == true,
      testId: testId,
      languageTag: languageTag,
      activationPoint: activationPoint,
      labelForId: labelTarget.isEmpty ? nil : labelTarget)
  }
}

/// Node types that render as controls with accessibility of their own (a button, a text field, a
/// toggle, ...): a tap action on them must not add a second element.
let selfSemanticNodeTypes: Set<ClientNodeType> = [
  .button, .input, .checkbox, .radioButton, .slider, .switch, .picker, .datePicker,
  .segmentedControl,
]

/// Applies the typed accessibility attributes `RenderSwiftUINodeInternal.accessibilityModifier()`
/// resolved.
struct NodeAccessibilityModifier: ViewModifier {
  let label: String?
  /// `aria-expanded` and `aria-describedby` merged, mirroring Compose's `stateDescription`.
  let stateText: String
  let traits: AccessibilityTraits
  let isHidden: Bool
  let isContainer: Bool
  /// `aria-live`: announce the label once on appear.
  let announcesOnAppear: Bool
  let isInert: Bool
  let testId: String
  /// Optional BCP-47 language tag (from `UINode.language_tag`) for VoiceOver speech synthesis.
  var languageTag: String? = nil
  /// Optional VoiceOver activation point (from `UINode.a11y_activation_point_x/y`).
  var activationPoint: CGPoint? = nil
  /// The control a `<label>` names (`UINode.labels_node_id`, HTML `for`): tapping the label
  /// focuses it, as a browser does.
  var labelForId: String? = nil

  static let noOp = NodeAccessibilityModifier(
    label: nil,
    stateText: "",
    traits: [],
    isHidden: false,
    isContainer: false,
    announcesOnAppear: false,
    isInert: false,
    testId: ""
  )

  static let headerOnly = NodeAccessibilityModifier(
    label: nil,
    stateText: "",
    traits: .isHeader,
    isHidden: false,
    isContainer: false,
    announcesOnAppear: false,
    isInert: false,
    testId: ""
  )

  /// True when the node carries no accessibility treatment at all, so applying this modifier
  /// would leave `content` exactly as it is (`accessibilityAddTraits` with no traits is a no-op).
  var isNoOp: Bool {
    return !isHidden && !isContainer && traits.isEmpty && testId.isEmpty && (label ?? "").isEmpty
      && stateText.isEmpty && !announcesOnAppear && !isInert && activationPoint == nil
      && labelForId == nil
  }

  /// True when the only accessibility treatment is `traits` (e.g. `.headerOnly`).
  var isTraitsOnly: Bool {
    return !isHidden && !isContainer && !traits.isEmpty && testId.isEmpty && (label ?? "").isEmpty
      && stateText.isEmpty && !announcesOnAppear && !isInert && activationPoint == nil
      && labelForId == nil
  }

  /// Builds a `Text` carrying `AttributedString.languageIdentifier` when `languageTag` is set so
  /// VoiceOver speaks the label/value in the node's BCP-47 language rather than the device default.
  func localizedAccessibilityText(_ raw: String) -> Text {
    guard let lang = languageTag, !lang.isEmpty else {
      return Text(raw)
    }
    var attr = AttributedString(raw)
    attr.languageIdentifier = lang
    return Text(attr)
  }

  /// Builds the announcement payload for VoiceOver announcements,
  /// tagging `.accessibilitySpeechLanguage` when `languageTag` is set on UIKit.
  func localizedAnnouncementPayload(_ raw: String) -> Any {
    guard let lang = languageTag, !lang.isEmpty else {
      return raw
    }
    #if canImport(UIKit)
      return NSAttributedString(
        string: raw,
        attributes: [.accessibilitySpeechLanguage: lang]
      )
    #else
      return raw
    #endif
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    if PerfFlags.mergedModifiers && isTraitsOnly {
      content.accessibilityAddTraits(traits)
    } else {
      let base = Group {
        if isHidden {
          content.accessibilityHidden(true)
        } else if isContainer {
          content.accessibilityElement(children: .contain)
        } else {
          content
        }
      }

      let viewWithTraits = base.accessibilityAddTraits(traits)

      let viewWithId = Group {
        if !testId.isEmpty {
          viewWithTraits.accessibilityIdentifier(testId)
        } else {
          viewWithTraits
        }
      }

      // Only an authored, non-empty label or value is applied. An explicit empty
      // `accessibilityLabel("")` is not "no label": it replaces the child-derived label VoiceOver
      // would otherwise synthesise for a container or a button, leaving it announced as nothing.
      let viewWithLabels = Group {
        if isHidden {
          viewWithId
        } else if let label = label, !label.isEmpty, !stateText.isEmpty {
          viewWithId
            .accessibilityLabel(localizedAccessibilityText(label))
            .accessibilityValue(localizedAccessibilityText(stateText))
        } else if let label = label, !label.isEmpty {
          viewWithId.accessibilityLabel(localizedAccessibilityText(label))
        } else if !stateText.isEmpty {
          viewWithId.accessibilityValue(localizedAccessibilityText(stateText))
        } else {
          viewWithId
        }
      }

      // SwiftUI has no live-region modifier, so an `aria-live` node announces
      // itself once on appear. Both `polite` and `assertive` post the same
      // `.announcement`; UIKit has no interruption-priority knob for it.
      let viewWithLive = Group {
        if announcesOnAppear, !isHidden {
          viewWithLabels
            .onAppear {
              if let label = label {
                let payload = localizedAnnouncementPayload(label)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                  PlatformShim.postAccessibilityAnnouncement(payload)
                }
              }
            }
        } else {
          viewWithLabels
        }
      }

      let viewWithActivationPoint = Group {
        if let pt = activationPoint, !isHidden {
          viewWithLive.accessibilityActivationPoint(pt)
        } else {
          viewWithLive
        }
      }

      let viewWithLabelTarget = Group {
        if let target = labelForId, !isInert {
          viewWithActivationPoint.onTapGesture {
            FocusRegistry.shared.focus(targetNodeID: target)
          }
        } else {
          viewWithActivationPoint
        }
      }

      Group {
        if isInert {
          viewWithLabelTarget.disabled(true)
        } else {
          viewWithLabelTarget
        }
      }
    }
  }
}

// MARK: - ARIA role -> accessibility traits

internal func a11yTraits(forRole role: String?) -> AccessibilityTraits {
  var traits = AccessibilityTraits()
  switch role {
  case "button":
    _ = traits.insert(.isButton)
  case "link":
    _ = traits.insert(.isLink)
  case "image", "img":
    _ = traits.insert(.isImage)
  case "header", "heading":
    _ = traits.insert(.isHeader)
  case "searchbox":
    _ = traits.insert(.isSearchField)
  default:
    break
  }
  return traits
}

// MARK: - Semantic tag -> implicit role

/// The accessibility role a `SemanticTag` carries by itself (the implicit ARIA role web SSR gets
/// by emitting the element), applied when the node sets no `a11y_role` of its own. Mirrors
/// Android `SemanticTagA11yRole` (NodeAccessibility.kt); the tags that map to anything but
/// `.noRole`
/// are the ones the core flags with `RENDER_FLAG_HAS_A11Y_PROPS`
/// (`render_flags::semantic_tag_has_a11y_semantics`).
internal enum SemanticTagA11yRole {
  case noRole, button, link, image, table, rowGroup, row, headerCell, cell, list, group, dialog
  case progress, status, dropdown, highlight, time

  /// Roles whose element groups its children for VoiceOver (Android: a traversal group or
  /// `CollectionInfo`).
  var isContainer: Bool {
    switch self {
    case .table, .rowGroup, .row, .list, .group, .dialog: return true
    default: return false
    }
  }
}

internal func semanticTagA11yRole(_ tag: SemanticTag) -> SemanticTagA11yRole {
  switch tag {
  case .button: return .button
  case .a, .area: return .link
  case .img, .picture, .canvas: return .image
  case .table: return .table
  case .thead, .tbody, .tfoot: return .rowGroup
  case .tr: return .row
  case .th: return .headerCell
  case .td: return .cell
  case .menu: return .list
  case .fieldset, .optgroup, .map, .iframe, .embed, .object, .math, .video, .audio: return .group
  case .dialog: return .dialog
  case .progress: return .progress
  case .output: return .status
  case .select: return .dropdown
  case .mark: return .highlight
  case .time: return .time
  // Generic, structural, or never-rendered elements: no semantics of their own (ARIA `generic` /
  // `none`). Their content (an `<abbr>`'s title, a `<label>`'s text, a `<caption>`) is announced
  // through the typed fields; `<option>` / `<datalist>` belong to the control that presents them.
  case .abbr, .bdi, .bdo, .body, .caption, .col, .colgroup, .data, .datalist, .dd, .div, .dt,
    .figcaption, .head, .html, .input, .label, .legend, .option, .param, .q, .rp, .rt, .ruby, .slot,
    .source, .span, .style, .template, .title, .track, .wbr:
    return .noRole
  // Headings, lists, details, landmarks, links and form controls get their semantics from their
  // own fields and node types (a11y_heading_level, list containers, ...).
  default:
    return .noRole
  }
}

/// The traits of a semantic tag's implicit role. VoiceOver has no table, list or progress role:
/// containers group their children (`SemanticTagA11yRole.isContainer`), a dialog is modal, and a
/// progress indicator or `<output>` status updates frequently.
internal func a11yTraits(forSemanticTagRole role: SemanticTagA11yRole) -> AccessibilityTraits {
  var traits = AccessibilityTraits()
  switch role {
  case .button, .dropdown: _ = traits.insert(.isButton)
  case .link: _ = traits.insert(.isLink)
  case .image: _ = traits.insert(.isImage)
  case .headerCell: _ = traits.insert(.isHeader)
  case .dialog: _ = traits.insert(.isModal)
  case .progress, .status: _ = traits.insert(.updatesFrequently)
  case .noRole, .table, .rowGroup, .row, .cell, .list, .group, .highlight, .time: break
  }
  return traits
}

// MARK: - ARIA extras

/// The ARIA attributes beyond role, label and hint that `accessibilityModifier` folds in. Mirrors
/// Android `AriaExtras`.
internal struct AriaExtras {
  /// The semantic tag's implicit role (`semanticTagA11yRole`).
  var tagRole: SemanticTagA11yRole
  /// `a11y_labelled_by`'s referenced nodes' text, the accessible name over `a11y_label`.
  var labelledBy: String?
  /// Announced with the node's state: `a11y_current`, `a11y_value_text`, a `<time>`'s `datetime`,
  /// a `<mark>`, a header cell's `scope`, and a cell's spans.
  var stateParts: [String]
  /// Announced with the node's hint: what `a11y_controls` names, and a cell's `header_ids`.
  var hintParts: [String]
}

/// `aria-current`'s token as announced, or `nil` for `false` / unset. Mirrors Android.
internal func ariaCurrentDescription(_ token: String) -> String? {
  switch token.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "", "false": return nil
  case "page": return "Current page"
  case "step": return "Current step"
  case "location": return "Current location"
  case "date": return "Current date"
  case "time": return "Current time"
  // `true`, and (as ARIA requires) any unknown token, which is treated as `true`.
  default: return "Current"
  }
}

/// A header cell's `TableHeaderScope` as announced, or `nil` when unset. Mirrors Android.
internal func tableHeaderScopeDescription(_ scope: Int32) -> String? {
  switch scope {
  case 1: return "Row header"
  case 2: return "Column header"
  case 3: return "Row group header"
  case 4: return "Column group header"
  default: return nil
  }
}

/// The text a node referenced by id (`a11y_labelled_by`, `a11y_controls`,
/// `table_cell.header_ids`) contributes to another node's announcement: its `a11y_label`, else its
/// text, else its title. A header cell's `table_cell.abbreviation`, the short form read in place
/// of its full text when the cells it heads are announced, comes first when `preferAbbreviation`.
internal func referencedNodeText(vp: Int64, id: String, preferAbbreviation: Bool = false)
  -> String?
{
  var clean = id.trimmingCharacters(in: .whitespacesAndNewlines)
  if clean.hasPrefix("#") { clean.removeFirst() }
  guard !clean.isEmpty, vp != 0 else { return nil }
  let n = upbFindById(vp: vp, id: clean)
  guard n.isValid else { return nil }
  func nonEmpty(_ s: String?) -> String? {
    guard let t = s?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty else {
      return nil
    }
    return t
  }
  if preferAbbreviation, let abbr = nonEmpty(n.tableCellAbbreviation(vp: vp)) { return abbr }
  return nonEmpty(n.a11yLabel(vp: vp)) ?? nonEmpty(n.textValue(vp: vp))
    ?? nonEmpty(n.coalescedText(vp: vp)) ?? nonEmpty(n.nodeTitle(vp: vp))
}

/// The node's `AriaExtras`.
internal func resolveAriaExtras(node: UpbNode, vp: Int64, hasExplicitRole: Bool) -> AriaExtras {
  let semanticTag = SemanticTag(rawValue: Int32(node.semanticTag(vp: vp))) ?? .unspecified
  let tagRole = semanticTagA11yRole(semanticTag)
  let idrefs = { (raw: String) -> [String] in
    raw.split(whereSeparator: { $0 == " " || $0 == "\t" || $0 == "\n" }).map(String.init)
  }
  // aria-labelledby is an IDREF list: the names of every referenced node, space-joined.
  let labelledNames = idrefs(node.a11yLabelledBy(vp: vp)).compactMap {
    referencedNodeText(vp: vp, id: $0)
  }
  var stateParts: [String] = []
  if let current = ariaCurrentDescription(node.a11yCurrent(vp: vp)) {
    stateParts.append(current)
  }
  let valueText = node.a11yValueText(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
  if !valueText.isEmpty { stateParts.append(valueText) }
  if !hasExplicitRole {
    switch tagRole {
    case .highlight:
      stateParts.append("Highlighted")
    case .time:
      let dateTime = node.dateTime(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
      if !dateTime.isEmpty,
        dateTime != node.textValue(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
      {
        stateParts.append(dateTime)
      }
    case .headerCell, .cell:
      if tagRole == .headerCell,
        let scope = tableHeaderScopeDescription(node.tableCellScope(vp: vp))
      {
        stateParts.append(scope)
      }
      // VoiceOver has no table grid in SwiftUI to read a cell's extent from (Android announces
      // it through `CollectionItemInfo`), so a spanning cell says so.
      let rowSpan = node.tableCellRowSpan(vp: vp)
      if rowSpan > 1 { stateParts.append("Spans \(rowSpan) rows") }
      let columnSpan = node.tableCellColumnSpan(vp: vp)
      if columnSpan > 1 { stateParts.append("Spans \(columnSpan) columns") }
    default:
      break
    }
  }
  var hintParts: [String] = []
  let controls = idrefs(node.a11yControls(vp: vp)).compactMap {
    referencedNodeText(vp: vp, id: $0)
  }
  if !controls.isEmpty { hintParts.append("Controls " + controls.joined(separator: ", ")) }
  let headerCount = node.tableCellHeaderIdsCount(vp: vp)
  if headerCount > 0 {
    let headers = (0..<headerCount).compactMap {
      referencedNodeText(vp: vp, id: node.tableCellHeaderIds(vp: vp, $0), preferAbbreviation: true)
    }
    if !headers.isEmpty { hintParts.append(headers.joined(separator: ", ")) }
  }
  return AriaExtras(
    tagRole: tagRole,
    labelledBy: labelledNames.isEmpty ? nil : labelledNames.joined(separator: " "),
    stateParts: stateParts,
    hintParts: hintParts)
}

// MARK: - CSS text-transform

/// CSS `text-transform: capitalize`: uppercase the first letter of EVERY word,
/// leaving the rest of each word alone. Browsers keep apostrophes word-internal
/// ("don't" -> "Don't").
internal func capitalizeWords(_ text: String) -> String {
  if text.isEmpty { return text }
  var out = ""
  out.reserveCapacity(text.count)
  var atWordStart = true
  for ch in text {
    if ch.isLetter || ch.isNumber {
      out.append(atWordStart ? Character(String(ch).uppercased()) : ch)
      atWordStart = false
    } else {
      out.append(ch)
      atWordStart = ch != "'" && ch != "\u{2019}"
    }
  }
  return out
}
