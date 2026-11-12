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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")
@file:OptIn(
  androidx.compose.ui.ExperimentalComposeUiApi::class,
  androidx.compose.animation.ExperimentalSharedTransitionApi::class,
)

package com.google.aetherux.render

import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.CollectionItemInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.collectionItemInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.invisibleToUser
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState

/**
 * Node types that render as controls with semantics of their own (a Material button, a text field,
 * a checkbox, ...): a tap action on them must not add a second clickable node.
 */
internal val SELF_SEMANTIC_TYPES =
  setOf(
    ClientNodeType.BUTTON,
    ClientNodeType.INPUT,
    ClientNodeType.CHECKBOX,
    ClientNodeType.RADIO_BUTTON,
    ClientNodeType.SLIDER,
    ClientNodeType.SWITCH,
    ClientNodeType.PICKER,
    ClientNodeType.DATE_PICKER,
    ClientNodeType.SEGMENTED_CONTROL,
  )

internal val HeadingOnlySemanticsModifier = Modifier.semantics { heading() }

internal val AccessibilityActivationPointKey =
  SemanticsPropertyKey<Offset>("AetherAccessibilityActivationPoint")
internal var SemanticsPropertyReceiver.aetherAccessibilityActivationPoint by
  AccessibilityActivationPointKey

internal val RoleDescriptionKey = SemanticsPropertyKey<String>("AetherRoleDescription")
internal var SemanticsPropertyReceiver.aetherRoleDescription by RoleDescriptionKey

internal fun applyA11ySemanticsModifier(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  rawParentHandle: Long,
  env: LeanRenderEnv,
  baseModifier: Modifier,
): Modifier {
  if ((renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) == 0L) return baseModifier
  if (
    PerfFlags.precomputedTreeAndAbi && (node.typoHi(styleVp) and TYPO_FLAG_A11Y_HEADING_ONLY) != 0L
  ) {
    return baseModifier.then(HeadingOnlySemanticsModifier)
  }
  var result = baseModifier
  nodeA11ySemantics(
      node,
      styleVp,
      parentHandle = { resolveLeanParentHandle(node, rawParentHandle, env) },
      nodeId = { node.id(styleVp) },
    )
    ?.let { result = result.then(it) }
  result = result.labelActivatesControl(node, styleVp, env.viewportState)
  val testIdVal = node.testId(styleVp)
  if (testIdVal.isNotEmpty()) {
    result = result.testTag(testIdVal)
  }
  return result
}

internal fun Modifier.applyDecoratedA11ySemantics(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  lean: Boolean,
  parentHandle: Long,
  cachedNodeId: String?,
  hasBoundsTransition: Boolean,
  viewportState: UiViewportState? = null,
): Modifier {
  var layoutModifier: Modifier = this
  if ((renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L) {
    nodeA11ySemantics(
        node,
        styleVp,
        parentHandle = { parentHandle },
        nodeId = { cachedNodeId ?: node.id(styleVp) },
      )
      ?.let { layoutModifier = layoutModifier.then(it) }
    layoutModifier = layoutModifier.labelActivatesControl(node, styleVp, viewportState)

    if (!hasBoundsTransition && (!lean || (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L)) {
      val testIdVal = node.testId(styleVp)
      if (testIdVal.isNotEmpty()) {
        layoutModifier = layoutModifier.testTag(testIdVal)
      }
    }
  }
  return layoutModifier
}

/**
 * The typed accessibility semantics of [node], or `null` when it has none. Shared by the lean and
 * the decorated modifier paths. [parentHandle] and [nodeId] are resolved lazily: only a list item
 * or a table cell needs them.
 *
 * Accessibility is typed-only (web html.rs reads the same fields verbatim):
 * - `a11y_labelled_by` -> aria-labelledby -> contentDescription (the referenced nodes' text; wins
 *   over `a11y_label`, as in ARIA's accessible name computation)
 * - `a11y_label` -> aria-label -> contentDescription
 * - `node_title` -> title="..." -> contentDescription, only when there is no a11y_label
 * - `a11y_hint` -> aria-describedby -> stateDescription (web drops it when node_title is set)
 * - `a11y_hidden` -> aria-hidden -> hideFromAccessibility()
 * - `a11y_live` -> aria-live -> liveRegion
 * - `a11y_expanded` -> aria-expanded -> stateDescription "Expanded"/"Collapsed"
 * - `a11y_heading_level` -> <h1..h6> -> heading() (Compose has no level)
 * - `a11y_current`, `a11y_value_text`, `a11y_controls`, `table_cell.*` and the semantic tag's
 *   implicit role ([resolveAriaExtras])
 */
private fun nodeA11ySemantics(
  node: UpbNode,
  styleVp: Long,
  parentHandle: () -> Long,
  nodeId: () -> String,
): Modifier? {
  val typedLabel = node.a11yLabel(styleVp).ifEmpty { null }
  val nodeTitle = node.nodeTitleStr(styleVp)
  // Browsers expose `title` as the accessible *description* of an element that already has a
  // name, which is why web omits aria-describedby (a11y_hint) whenever node_title is set.
  val a11yHint =
    when {
      nodeTitle == null -> node.a11yHint(styleVp).ifEmpty { null }
      typedLabel != null -> nodeTitle
      else -> null
    }
  // `a11y_role` is a typed field (web emits it verbatim as `role="..."`). It is ONE ARIA role
  // token, matched exactly (case-insensitively), never by substring.
  val a11yRole = node.a11yRole(styleVp).trim().lowercase().ifEmpty { null }
  val a11yIsContainer = node.a11yIsContainerVal(styleVp)
  val a11yHidden = node.a11yHiddenVal(styleVp)
  val a11yLive = node.a11yLiveVal(styleVp)
  val a11yExpanded = node.a11yExpandedVal(styleVp)
  val a11ySelected = node.a11ySelectedVal(styleVp)
  val a11yChecked = node.a11yCheckedVal(styleVp)
  val a11yDisabled = node.a11yDisabledVal(styleVp)
  val a11yHeadingLevel = node.a11yHeadingLevelVal(styleVp)
  val a11yActX = node.a11yActivationPointXVal(styleVp)
  val a11yActY = node.a11yActivationPointYVal(styleVp)
  val a11yActivationPoint =
    if (a11yActX != null || a11yActY != null) {
      Offset(a11yActX ?: 0f, a11yActY ?: 0f)
    } else {
      null
    }
  val aria = resolveAriaExtras(node, styleVp, hasExplicitRole = a11yRole != null, parentHandle)
  val a11yLabel = aria.labelledBy ?: typedLabel ?: nodeTitle
  val expandedState = a11yExpanded?.let { if (it) "Expanded" else "Collapsed" }
  val stateText =
    (listOfNotNull(expandedState) + aria.stateParts + listOfNotNull(a11yHint) + aria.hintParts)
      .joinToString(", ")
      .ifEmpty { null }
  val tagRole = if (a11yRole == null) aria.tagRole else SemanticTagA11yRole.NONE

  if (
    a11yLabel == null &&
      stateText == null &&
      a11yRole == null &&
      tagRole == SemanticTagA11yRole.NONE &&
      !a11yIsContainer &&
      !a11yHidden &&
      a11yLive == null &&
      a11ySelected == null &&
      a11yChecked == null &&
      a11yDisabled == null &&
      a11yHeadingLevel == null &&
      a11yActivationPoint == null
  ) {
    return null
  }
  return Modifier.semantics {
    if (a11yLabel != null) {
      contentDescription = a11yLabel
    }
    if (stateText != null) {
      stateDescription = stateText
    }
    if (a11yIsContainer) {
      isTraversalGroup = true
    }
    if (a11yHidden) {
      hideFromA11yCompat()
    }
    if (a11yLive != null) {
      liveRegion = a11yLive
    }
    if (a11ySelected != null) {
      selected = a11ySelected
    }
    if (a11yChecked != null) {
      toggleableState = if (a11yChecked) ToggleableState.On else ToggleableState.Off
    }
    if (a11yDisabled == true) {
      disabled()
    }
    if (a11yHeadingLevel != null) {
      heading()
    }
    if (a11yActivationPoint != null) {
      aetherAccessibilityActivationPoint = a11yActivationPoint
    }
    when (a11yRole) {
      null -> applySemanticTagRole(tagRole, aria, a11yLabel, a11yLive != null)
      "button" -> role = Role.Button
      "link" -> aetherRoleDescription = "link"
      "image",
      "img" -> role = Role.Image
      "header",
      "heading" -> heading()
      "checkbox" -> role = Role.Checkbox
      "radio",
      "radiobutton" -> role = Role.RadioButton
      "tab" -> role = Role.Tab
      "switch" -> role = Role.Switch
      "combobox",
      "dropdownlist" -> role = Role.DropdownList
      "listitem" -> {
        var itemIndex = 0
        if (PerfFlags.precomputedTreeAndAbi) {
          itemIndex = node.indexInParent(styleVp).coerceAtLeast(0)
        } else {
          val ph = parentHandle()
          val parentNode = if (ph != INVALID_NODE_HANDLE && ph != 0L) UpbNode(ph) else null
          val itemNodeId = nodeId()
          if (parentNode != null && parentNode.isValid) {
            val pCount = parentNode.childCount(styleVp)
            for (i in 0 until pCount) {
              if (parentNode.child(styleVp, i).id(styleVp) == itemNodeId) {
                itemIndex = i
                break
              }
            }
          }
        }
        collectionItemInfo =
          CollectionItemInfo(rowIndex = itemIndex, rowSpan = 1, columnIndex = 0, columnSpan = 1)
      }
      "list" -> {
        collectionInfo = CollectionInfo(rowCount = node.childCount(styleVp), columnCount = 1)
      }
      // Unknown / unsupported ARIA roles have no Compose equivalent; leave semantics alone.
      else -> {}
    }
  }
}

/** Applies the implicit role of the node's semantic tag ([semanticTagA11yRole]). */
private fun SemanticsPropertyReceiver.applySemanticTagRole(
  tagRole: SemanticTagA11yRole,
  aria: AriaExtras,
  label: String?,
  hasLiveRegion: Boolean,
) {
  when (tagRole) {
    SemanticTagA11yRole.BUTTON -> role = Role.Button
    SemanticTagA11yRole.IMAGE -> role = Role.Image
    SemanticTagA11yRole.DROPDOWN -> role = Role.DropdownList
    SemanticTagA11yRole.TABLE,
    SemanticTagA11yRole.LIST -> aria.collectionInfo?.let { collectionInfo = it }
    SemanticTagA11yRole.ROW,
    SemanticTagA11yRole.ROW_GROUP,
    SemanticTagA11yRole.GROUP -> isTraversalGroup = true
    SemanticTagA11yRole.HEADER_CELL -> {
      heading()
      aria.collectionItemInfo?.let { collectionItemInfo = it }
    }
    SemanticTagA11yRole.CELL -> aria.collectionItemInfo?.let { collectionItemInfo = it }
    SemanticTagA11yRole.DIALOG -> {
      // A dialog is a pane TalkBack announces by title when it appears.
      paneTitle = label ?: "Dialog"
      isTraversalGroup = true
    }
    SemanticTagA11yRole.PROGRESS -> progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
    // `<output>` is an implicit `role="status"`: a polite live region.
    SemanticTagA11yRole.STATUS -> if (!hasLiveRegion) liveRegion = LiveRegionMode.Polite
    // Compose's Role enum has no Link entry; record roleDescription so assistive and conformance
    // consumers can distinguish links from plain text.
    SemanticTagA11yRole.LINK -> aetherRoleDescription = "link"
    // Announced through `AriaExtras.stateParts` ("Highlighted", the `datetime`).
    SemanticTagA11yRole.HIGHLIGHT,
    SemanticTagA11yRole.TIME,
    SemanticTagA11yRole.NONE -> {}
  }
}

/**
 * A `<label>` whose `labels_node_id` (HTML `for`) names a control focuses that control when tapped,
 * as a browser does; `this` when the node labels nothing or no viewport is known.
 */
private fun Modifier.labelActivatesControl(
  node: UpbNode,
  styleVp: Long,
  viewportState: UiViewportState?,
): Modifier {
  val target = node.labelsNodeId(styleVp).trim().removePrefix("#")
  if (target.isEmpty() || viewportState == null) return this
  return pointerInput(target) {
    detectTapGestures(onTap = { FocusRegistry.requestFocus(target, viewportState) })
  }
}

/**
 * The accessibility role a `SemanticTag` carries by itself (the implicit ARIA role web SSR gets by
 * emitting the element), applied when the node sets no `a11y_role` of its own. Mirrors iOS
 * `SemanticTagA11yRole` (NodeAccessibility.swift); the tags that map to anything but [NONE] are the
 * ones the core flags with `RENDER_FLAG_HAS_A11Y_PROPS`
 * (`render_flags::semantic_tag_has_a11y_semantics`).
 */
internal enum class SemanticTagA11yRole {
  NONE,
  BUTTON,
  LINK,
  IMAGE,
  TABLE,
  ROW_GROUP,
  ROW,
  HEADER_CELL,
  CELL,
  LIST,
  GROUP,
  DIALOG,
  PROGRESS,
  STATUS,
  DROPDOWN,
  HIGHLIGHT,
  TIME,
}

internal fun semanticTagA11yRole(tag: SemanticTag): SemanticTagA11yRole =
  when (tag) {
    SemanticTag.SEMANTIC_TAG_BUTTON -> SemanticTagA11yRole.BUTTON
    SemanticTag.SEMANTIC_TAG_AREA -> SemanticTagA11yRole.LINK
    SemanticTag.SEMANTIC_TAG_IMG,
    SemanticTag.SEMANTIC_TAG_PICTURE,
    SemanticTag.SEMANTIC_TAG_CANVAS -> SemanticTagA11yRole.IMAGE
    SemanticTag.SEMANTIC_TAG_TABLE -> SemanticTagA11yRole.TABLE
    SemanticTag.SEMANTIC_TAG_THEAD,
    SemanticTag.SEMANTIC_TAG_TBODY,
    SemanticTag.SEMANTIC_TAG_TFOOT -> SemanticTagA11yRole.ROW_GROUP
    SemanticTag.SEMANTIC_TAG_TR -> SemanticTagA11yRole.ROW
    SemanticTag.SEMANTIC_TAG_TH -> SemanticTagA11yRole.HEADER_CELL
    SemanticTag.SEMANTIC_TAG_TD -> SemanticTagA11yRole.CELL
    SemanticTag.SEMANTIC_TAG_MENU -> SemanticTagA11yRole.LIST
    SemanticTag.SEMANTIC_TAG_FIELDSET,
    SemanticTag.SEMANTIC_TAG_OPTGROUP,
    SemanticTag.SEMANTIC_TAG_MAP,
    SemanticTag.SEMANTIC_TAG_IFRAME,
    SemanticTag.SEMANTIC_TAG_EMBED,
    SemanticTag.SEMANTIC_TAG_OBJECT,
    SemanticTag.SEMANTIC_TAG_MATH,
    SemanticTag.SEMANTIC_TAG_VIDEO,
    SemanticTag.SEMANTIC_TAG_AUDIO -> SemanticTagA11yRole.GROUP
    SemanticTag.SEMANTIC_TAG_DIALOG -> SemanticTagA11yRole.DIALOG
    SemanticTag.SEMANTIC_TAG_PROGRESS -> SemanticTagA11yRole.PROGRESS
    SemanticTag.SEMANTIC_TAG_OUTPUT -> SemanticTagA11yRole.STATUS
    SemanticTag.SEMANTIC_TAG_SELECT -> SemanticTagA11yRole.DROPDOWN
    SemanticTag.SEMANTIC_TAG_MARK -> SemanticTagA11yRole.HIGHLIGHT
    SemanticTag.SEMANTIC_TAG_TIME -> SemanticTagA11yRole.TIME
    // Generic, structural, or never-rendered elements: no semantics of their own (ARIA `generic`
    // / `none`). Their content (an `<abbr>`'s title, a `<label>`'s text, a `<caption>`) is
    // announced through the typed fields; `<option>` / `<datalist>` belong to the control that
    // presents them.
    SemanticTag.SEMANTIC_TAG_ABBR,
    SemanticTag.SEMANTIC_TAG_BDI,
    SemanticTag.SEMANTIC_TAG_BDO,
    SemanticTag.SEMANTIC_TAG_BODY,
    SemanticTag.SEMANTIC_TAG_CAPTION,
    SemanticTag.SEMANTIC_TAG_COL,
    SemanticTag.SEMANTIC_TAG_COLGROUP,
    SemanticTag.SEMANTIC_TAG_DATA,
    SemanticTag.SEMANTIC_TAG_DATALIST,
    SemanticTag.SEMANTIC_TAG_DD,
    SemanticTag.SEMANTIC_TAG_DIV,
    SemanticTag.SEMANTIC_TAG_DT,
    SemanticTag.SEMANTIC_TAG_FIGCAPTION,
    SemanticTag.SEMANTIC_TAG_HEAD,
    SemanticTag.SEMANTIC_TAG_HTML,
    SemanticTag.SEMANTIC_TAG_INPUT,
    SemanticTag.SEMANTIC_TAG_LABEL,
    SemanticTag.SEMANTIC_TAG_LEGEND,
    SemanticTag.SEMANTIC_TAG_OPTION,
    SemanticTag.SEMANTIC_TAG_PARAM,
    SemanticTag.SEMANTIC_TAG_Q,
    SemanticTag.SEMANTIC_TAG_RP,
    SemanticTag.SEMANTIC_TAG_RT,
    SemanticTag.SEMANTIC_TAG_RUBY,
    SemanticTag.SEMANTIC_TAG_SLOT,
    SemanticTag.SEMANTIC_TAG_SOURCE,
    SemanticTag.SEMANTIC_TAG_SPAN,
    SemanticTag.SEMANTIC_TAG_STYLE,
    SemanticTag.SEMANTIC_TAG_TEMPLATE,
    SemanticTag.SEMANTIC_TAG_TITLE,
    SemanticTag.SEMANTIC_TAG_TRACK,
    SemanticTag.SEMANTIC_TAG_WBR -> SemanticTagA11yRole.NONE
    // Headings, lists, details, landmarks, links and form controls get their semantics from
    // their own fields and node types (a11y_heading_level, list CollectionInfo, ...).
    else -> SemanticTagA11yRole.NONE
  }

/** The ARIA attributes beyond role, label and hint that [nodeA11ySemantics] folds in. */
internal class AriaExtras(
  /** The semantic tag's implicit role ([semanticTagA11yRole]). */
  val tagRole: SemanticTagA11yRole,
  /** `a11y_labelled_by`'s referenced nodes' text, the accessible name over `a11y_label`. */
  val labelledBy: String?,
  /**
   * Announced with the node's state: `a11y_current`, `a11y_value_text`, a `<time>`'s `datetime`, a
   * `<mark>`, and a header cell's `scope`.
   */
  val stateParts: List<String>,
  /** Announced with the node's hint: what `a11y_controls` names, and a cell's `header_ids`. */
  val hintParts: List<String>,
  /** A `<table>`'s rows x columns, or a `<menu>`'s items. */
  val collectionInfo: CollectionInfo?,
  /** A `<td>` / `<th>`'s position and spans in its table. */
  val collectionItemInfo: CollectionItemInfo?,
)

/** `aria-current`'s token as announced, or `null` for `false` / unset. Mirrors iOS. */
internal fun ariaCurrentDescription(token: String): String? =
  when (token.trim().lowercase()) {
    "",
    "false" -> null
    "page" -> "Current page"
    "step" -> "Current step"
    "location" -> "Current location"
    "date" -> "Current date"
    "time" -> "Current time"
    // `true`, and (as ARIA requires) any unknown token, which is treated as `true`.
    else -> "Current"
  }

/** A header cell's `TableHeaderScope` as announced, or `null` when unset. Mirrors iOS. */
internal fun tableHeaderScopeDescription(scope: Int): String? =
  when (scope) {
    1 -> "Row header"
    2 -> "Column header"
    3 -> "Row group header"
    4 -> "Column group header"
    else -> null
  }

/**
 * The text a node referenced by id (`a11y_labelled_by`, `a11y_controls`, `table_cell.header_ids`)
 * contributes to another node's announcement: its `a11y_label`, else its text, else its title. A
 * header cell's `table_cell.abbreviation`, the short form read in place of its full text when the
 * cells it heads are announced, comes first when [preferAbbreviation].
 */
internal fun referencedNodeText(
  vp: Long,
  id: String,
  preferAbbreviation: Boolean = false,
): String? {
  val clean = id.trim().removePrefix("#")
  if (clean.isEmpty() || vp == 0L) return null
  val n = upbFindById(vp, clean)
  if (!n.isValid) return null
  if (preferAbbreviation) {
    n.tableCellAbbreviation(vp)
      .trim()
      .ifEmpty { null }
      ?.let {
        return it
      }
  }
  return n.a11yLabel(vp).trim().ifEmpty { null }
    ?: n.textValue(vp).trim().ifEmpty { null }
    ?: n.coalescedText(vp)?.trim()?.ifEmpty { null }
    ?: n.nodeTitle(vp).trim().ifEmpty { null }
}

/** The node's [AriaExtras]. */
internal fun resolveAriaExtras(
  node: UpbNode,
  vp: Long,
  hasExplicitRole: Boolean,
  parentHandle: () -> Long,
): AriaExtras {
  val tag = SemanticTag.forNumber(node.semanticTag(vp)) ?: SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  val tagRole = semanticTagA11yRole(tag)
  // aria-labelledby is an IDREF list: the names of every referenced node, space-joined.
  val labelledBy =
    node
      .a11yLabelledBy(vp)
      .split(' ', '\t', '\n')
      .mapNotNull { referencedNodeText(vp, it) }
      .joinToString(" ")
      .ifEmpty { null }
  val stateParts = ArrayList<String>(2)
  ariaCurrentDescription(node.a11yCurrent(vp))?.let { stateParts.add(it) }
  node.a11yValueText(vp).trim().ifEmpty { null }?.let { stateParts.add(it) }
  if (!hasExplicitRole) {
    when (tagRole) {
      SemanticTagA11yRole.HIGHLIGHT -> stateParts.add("Highlighted")
      SemanticTagA11yRole.TIME ->
        node
          .dateTime(vp)
          .trim()
          .ifEmpty { null }
          ?.let { if (it != node.textValue(vp).trim()) stateParts.add(it) }
      SemanticTagA11yRole.HEADER_CELL ->
        tableHeaderScopeDescription(node.tableCellScope(vp))?.let { stateParts.add(it) }
      else -> {}
    }
  }
  val hintParts = ArrayList<String>(2)
  val controls =
    node
      .a11yControls(vp)
      .split(' ', '\t', '\n')
      .mapNotNull { referencedNodeText(vp, it) }
      .joinToString(", ")
  if (controls.isNotEmpty()) hintParts.add("Controls $controls")
  val headerCount = node.tableCellHeaderIdsCount(vp)
  if (headerCount > 0) {
    val headers =
      (0 until headerCount)
        .mapNotNull { referencedNodeText(vp, node.tableCellHeaderIds(vp, it), true) }
        .joinToString(", ")
    if (headers.isNotEmpty()) hintParts.add(headers)
  }
  var collectionInfo: CollectionInfo? = null
  var collectionItemInfo: CollectionItemInfo? = null
  if (!hasExplicitRole) {
    when (tagRole) {
      SemanticTagA11yRole.TABLE -> collectionInfo = tableCollectionInfo(node, vp)
      SemanticTagA11yRole.LIST ->
        collectionInfo = CollectionInfo(rowCount = node.childCount(vp), columnCount = 1)
      SemanticTagA11yRole.HEADER_CELL,
      SemanticTagA11yRole.CELL -> {
        val ph = parentHandle()
        val rowIndex =
          if (ph != INVALID_NODE_HANDLE && ph != 0L) UpbNode(ph).indexInParent(vp) else 0
        collectionItemInfo =
          CollectionItemInfo(
            rowIndex = rowIndex.coerceAtLeast(0),
            rowSpan = node.tableCellRowSpan(vp).coerceAtLeast(1),
            columnIndex = node.indexInParent(vp).coerceAtLeast(0),
            columnSpan = node.tableCellColumnSpan(vp).coerceAtLeast(1),
          )
      }
      else -> {}
    }
  }
  return AriaExtras(tagRole, labelledBy, stateParts, hintParts, collectionInfo, collectionItemInfo)
}

/**
 * A `<table>`'s rows (its `<tr>`s and those of its row groups) x columns (the cells of its first
 * row, counting `colSpan`s), the grid TalkBack reads a cell's position in.
 */
private fun tableCollectionInfo(table: UpbNode, vp: Long): CollectionInfo {
  var rows = 0
  var firstRow: UpbNode? = null
  for (i in 0 until table.childCount(vp)) {
    val child = table.child(vp, i)
    when (SemanticTag.forNumber(child.semanticTag(vp))) {
      SemanticTag.SEMANTIC_TAG_TR -> {
        rows++
        if (firstRow == null) firstRow = child
      }
      SemanticTag.SEMANTIC_TAG_THEAD,
      SemanticTag.SEMANTIC_TAG_TBODY,
      SemanticTag.SEMANTIC_TAG_TFOOT -> {
        val n = child.childCount(vp)
        rows += n
        if (firstRow == null && n > 0) firstRow = child.child(vp, 0)
      }
      else -> {}
    }
  }
  var columns = 0
  firstRow?.let { row ->
    for (i in 0 until row.childCount(vp)) {
      columns += row.child(vp, i).tableCellColumnSpan(vp).coerceAtLeast(1)
    }
  }
  return CollectionInfo(rowCount = rows, columnCount = columns.coerceAtLeast(1))
}

private val hideFromAccessibilityKey: SemanticsPropertyKey<Unit>? by lazy {
  runCatching {
      @Suppress("UNCHECKED_CAST")
      SemanticsProperties::class
        .java
        .getMethod("getHideFromAccessibility")
        .invoke(SemanticsProperties) as? SemanticsPropertyKey<Unit>
    }
    .getOrNull()
}

internal fun SemanticsPropertyReceiver.hideFromA11yCompat() {
  @Suppress("DEPRECATION") invisibleToUser()
  hideFromAccessibilityKey?.let { this[it] = Unit }
}
