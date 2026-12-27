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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers", "DiscouragedApi")
@file:OptIn(
  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
  androidx.compose.foundation.ExperimentalFoundationApi::class,
  androidx.compose.material3.ExperimentalMaterial3Api::class,
)

package com.google.aetherux.render

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.resolveBoxContentAlignment

fun shouldFillWidthForNode(
  node: UpbNode,
  parent: UpbNode?,
  vp: Long = node.resolveVp(),
  nodeRenderFlags: Long = node.renderFlags(vp),
): Boolean =
  shouldFillWidthForNode(
    node = node,
    parentHandle = parent?.handle ?: INVALID_NODE_HANDLE,
    vp = vp,
    nodeRenderFlags = nodeRenderFlags,
    parentRenderFlags = UNKNOWN_RENDER_FLAGS,
  )

internal fun shouldFillWidthForNode(
  node: UpbNode,
  parentHandle: Long,
  vp: Long,
  nodeRenderFlags: Long,
  parentRenderFlags: Long = UNKNOWN_RENDER_FLAGS,
): Boolean {
  val lean = PerfFlags.leanComposeNode
  val hasLayoutStyle = (nodeRenderFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) != 0L
  val hasSelfAlignFlag =
    if (lean) (nodeRenderFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
    else (nodeRenderFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
  val alignSelf =
    if (hasSelfAlignFlag) {
      node.alignSelfStr(vp)?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
    } else {
      null
    }

  val hasParent = parentHandle != 0L && parentHandle != INVALID_NODE_HANDLE
  val parentFlags =
    if (!hasParent) 0L
    else if (parentRenderFlags != UNKNOWN_RENDER_FLAGS) parentRenderFlags
    else UpbNode(parentHandle).renderFlags(vp)
  val parentHasContainerLayout = (parentFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L
  val parentIsGridBox =
    hasParent &&
      (if (lean && parentFlags != UNKNOWN_RENDER_FLAGS) {
        renderFlagsNodeType(parentFlags) == ClientNodeType.BOX
      } else {
        UpbNode(parentHandle).nodeTypeVal(vp) == ClientNodeType.BOX
      }) &&
      !UpbNode(parentHandle).isBoxFlowContainer(vp, parentFlags)

  if (parentIsGridBox) {
    // In a 1x1 CSS grid Box (`.ae-box`, `overlay.rs`), `align_self` / `align_items` is the
    // vertical (block) axis and `justify_self` / `justify_items` is the horizontal (inline) axis.
    if (alignSelf != null && alignSelf !in CSS_SELF_ALIGNMENT_KEYWORDS) {
      return false
    }
    val justifySelf =
      if (hasSelfAlignFlag) {
        node.justifySelfStr(vp)?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
      } else {
        null
      }
    val parentJustifyItems =
      if (parentHasContainerLayout) {
        UpbNode(parentHandle).justifyItemsStr(vp)?.trim()?.lowercase()?.takeIf {
          it.isNotEmpty() && it != "auto"
        }
      } else {
        null
      }
    val effectiveJustify =
      justifySelf ?: if (alignSelf == "center") "center" else parentJustifyItems
    if (effectiveJustify != null && effectiveJustify != "normal") {
      if (effectiveJustify != "stretch") {
        return false
      }
    } else if ((nodeRenderFlags and RENDER_FLAG_HAS_ASPECT_RATIO) != 0L) {
      return false
    }
    if (
      (nodeRenderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L &&
        node.marginInsets(vp, null, nodeRenderFlags)?.let {
          it.left?.isAuto == true ||
            it.right?.isAuto == true ||
            it.start?.isAuto == true ||
            it.end?.isAuto == true
        } == true
    ) {
      return false
    }
  } else {
    if (alignSelf != null && alignSelf != "stretch") {
      return false
    }
    if (alignSelf != "stretch") {
      if (lean) {
        if ((parentFlags and RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0L) {
          return false
        }
      } else {
        val parentAlignItems =
          if (parentHasContainerLayout) UpbNode(parentHandle).alignItemsStr(vp) else null
        if (parentAlignItems != null && parentAlignItems != "stretch") {
          return false
        }
      }
    }
  }

  if (lean) {
    if ((nodeRenderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L) {
      return true
    }
    if ((nodeRenderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L) {
      if (hasLayoutStyle) {
        val kinds = node.edgeKinds(vp)
        val widthFrac = node.widthFraction(vp, kinds)
        if (widthFrac != null) {
          return widthFrac >= 1.0f
        }
        if (node.widthDp(vp, null, kinds) != null) {
          return false
        }
      } else if (node.imageWidth(vp) > 0) {
        return false
      }
    }
  } else if ((nodeRenderFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L) {
    if (hasLayoutStyle) {
      val widthFrac = node.widthFraction(vp)
      if (widthFrac != null) {
        return widthFrac >= 1.0f
      }
      if (node.widthDp(vp) != null) {
        return false
      }
    } else if (node.imageWidth(vp) > 0) {
      return false
    }
  }

  if (hasLayoutStyle && (nodeRenderFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L) {
    val posCode = node.positionVal(vp)
    if (posCode == 2 || posCode == 3) {
      if ((nodeRenderFlags and RENDER_FLAG_STYLE_INSET) == 0L) {
        return false
      }
      val hasLeftOrStart =
        node.hasLayoutStyleInsetLeftDp(vp) ||
          node.hasLayoutStyleInsetLeftTokenKey(vp) ||
          node.hasLayoutStyleInsetStartDp(vp) ||
          node.hasLayoutStyleInsetStartTokenKey(vp)
      val hasRightOrEnd =
        node.hasLayoutStyleInsetRightDp(vp) ||
          node.hasLayoutStyleInsetRightTokenKey(vp) ||
          node.hasLayoutStyleInsetEndDp(vp) ||
          node.hasLayoutStyleInsetEndTokenKey(vp)
      return hasLeftOrStart && hasRightOrEnd
    }
  }

  if ((nodeRenderFlags and RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0L) {
    val flexGrow = node.flexGrowVal(vp) ?: 0f
    if (flexGrow > 0f) {
      return false
    }
  }

  if (!hasParent) {
    return true
  }

  if (lean) {
    val parentIsHorizontalRow = (parentFlags and RENDER_FLAG_IS_HORIZONTAL_STACK) != 0L
    return !parentIsHorizontalRow
  }

  val parentNode = UpbNode(parentHandle)
  val pType = parentNode.nodeTypeVal(vp)
  val parentIsHorizontalRow =
    parentHasContainerLayout &&
      (isStackLayout(pType) || pType == ClientNodeType.BOX) &&
      (parentNode.directionStr(vp) ?: "vertical") == "horizontal"

  if (parentIsHorizontalRow) {
    return false
  }

  return true
}

internal val stackComponentBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
  val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
  RenderStackNode(
    node = node,
    vp = vp,
    renderFlags = node.renderFlags(vp),
    parentHandle = context.parentHandle,
    parentFlags = UNKNOWN_RENDER_FLAGS,
    layoutModifier = layoutModifier,
    viewportState = context.viewportState,
    stateStore = context.stateStore,
    layoutCache = context.layoutCache,
    navigationListener = context.navigationListener,
    env = context.leanEnv,
    contentPaddingModifier = context.contentPaddingModifier,
  )
}

internal fun ComponentRegistry.registerLayoutComponents() {
  register("BOX") { node, layoutModifier, context ->
    val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
    RenderBoxNode(
      node = node,
      vp = vp,
      renderFlags = node.renderFlags(vp),
      parentHandle = context.parentHandle,
      parentFlags = UNKNOWN_RENDER_FLAGS,
      layoutModifier = layoutModifier,
      viewportState = context.viewportState,
      stateStore = context.stateStore,
      layoutCache = context.layoutCache,
      navigationListener = context.navigationListener,
      env = context.leanEnv,
    )
  }

  register("STACK", stackComponentBuilder)
}

/** `<meter>`: a gauge bar coloured by `meter_thresholds` (low / high / optimum). */
private val meterBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
  val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
  val valAttr = node.progressVal(vp) ?: node.textValueStr(vp)?.toFloatOrNull() ?: 0f
  val minAttr = node.minNumberVal(vp)?.toFloat() ?: 0f
  val maxAttr = node.maxNumberVal(vp)?.toFloat() ?: 100f
  val lowAttr = node.meterLowVal(vp)?.toFloat()
  val highAttr = node.meterHighVal(vp)?.toFloat()
  val optimumAttr = node.meterOptimumVal(vp)?.toFloat()

  val range = (maxAttr - minAttr).coerceAtLeast(0.001f)
  val fraction = ((valAttr - minAttr) / range).coerceIn(0f, 1f)

  // The native M3 indicator in the theme's colors: success / warning / error for the optimum /
  // suboptimum / even-less-good regions over `surface-container` (web's `<meter>` colors).
  val colors = context.leanEnv?.colorScheme ?: Theme.colorScheme
  val gaugeColor =
    when {
      optimumAttr != null && highAttr != null && lowAttr != null -> {
        if (optimumAttr >= highAttr) {
          if (valAttr >= highAttr) colors.success
          else if (valAttr >= lowAttr) colors.warning else colors.error
        } else if (optimumAttr <= lowAttr) {
          if (valAttr <= lowAttr) colors.success
          else if (valAttr <= highAttr) colors.warning else colors.error
        } else {
          if (valAttr in lowAttr..highAttr) colors.success else colors.warning
        }
      }
      else -> colors.success
    }

  LinearProgress(
    fraction = fraction,
    modifier = layoutModifier,
    color = gaugeColor,
    trackColor = colors.surfaceContainer,
  )
}

/** `<details>`: its `<summary>` toggles the rest of its children (`details_open`). */
private val detailsBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
  val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
  val typedOpen = node.detailsOpenVal(vp)
  var isOpen by remember(node.id(vp), typedOpen) { mutableStateOf(typedOpen ?: false) }
  LaunchedEffect(typedOpen) {
    if (typedOpen != null) {
      isOpen = typedOpen
    }
  }

  val summaryNode =
    node.children.firstOrNull { child ->
      child.semanticTagVal(vp) == SemanticTag.SEMANTIC_TAG_SUMMARY ||
        child.nodeTypeVal(vp) == ClientNodeType.TEXT
    } ?: node.children.firstOrNull()

  val otherChildren =
    if (summaryNode != null) node.children.filter { it.id != summaryNode.id } else node.children

  Column(modifier = layoutModifier) {
    if (summaryNode != null) {
      Box(modifier = Modifier.fillMaxWidth().clickable { isOpen = !isOpen }) {
        RenderComposeNode(
          node = summaryNode,
          viewportState = context.viewportState,
          stateStore = context.stateStore,
          modifier = Modifier,
          parent = node,
          layoutCache = context.layoutCache,
          navigationListener = context.navigationListener,
        )
      }
    }
    if (isOpen) {
      for (child in otherChildren) {
        RenderComposeNode(
          node = child,
          viewportState = context.viewportState,
          stateStore = context.stateStore,
          modifier = Modifier,
          parent = node,
          layoutCache = context.layoutCache,
          navigationListener = context.navigationListener,
        )
      }
    }
  }
}

/**
 * The renderer of a BOX that its semantic tag makes a widget: `<details>` and `<meter>` (the
 * compilers lower `Details` / `Meter` / `Gauge` to a typed BOX with that tag, or the `meter` role
 * for JSX `Gauge`), or null for a plain box. A `<summary>` is a plain box; the details builder
 * makes its summary child the toggle.
 */
internal fun semanticBoxBuilder(node: UpbNode, vp: Long): ComposeComponentBuilder? =
  when (node.semanticTagVal(vp)) {
    SemanticTag.SEMANTIC_TAG_DETAILS -> detailsBuilder
    SemanticTag.SEMANTIC_TAG_METER -> meterBuilder
    else -> if (node.a11yRole(vp) == "meter") meterBuilder else null
  }

/** The accessibility action that opens a quotation's or edit's `cite_url` source. */
internal const val CITE_SOURCE_ACTION_LABEL = "Open source"

/**
 * The source a node's `cite_url` (`<blockquote cite>`, `<q cite>`, `<del cite>`, `<ins cite>`) may
 * open, or null: only an absolute http(s) URL, and on an untrusted route only one its destination
 * block list allows ([isDestinationAllowed], `AetherHostState.isDestinationAllowed`). Mirrors iOS
 * `citeSourceTarget` (LayoutComponents.swift).
 */
internal fun citeSourceTarget(
  citeUrl: String,
  isTrusted: Boolean,
  isDestinationAllowed: (String) -> Boolean,
): String? {
  val url = citeUrl.trim()
  val scheme = url.substringBefore("://", missingDelimiterValue = "").lowercase()
  if (scheme != "http" && scheme != "https") return null
  if (!isTrusted && !isDestinationAllowed(url)) return null
  return url
}

/**
 * A container's `cite_url`, offered to accessibility services as the custom action "Open source"
 * ([CITE_SOURCE_ACTION_LABEL]), which opens the source in the system browser, the path an untrusted
 * route's external links take. [Modifier] when the node cites nothing it may open
 * ([citeSourceTarget]). Lean slots read `cite_url` only for nodes with accessibility props. Mirrors
 * iOS `CiteSourceActionModifier`.
 */
@Composable
private fun citeSourceModifier(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  viewportState: AetherHostState,
  env: LeanRenderEnv?,
): Modifier {
  if (PerfFlags.leanComposeNode && (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) == 0L) {
    return Modifier
  }
  val target =
    citeSourceTarget(node.citeUrl(vp), viewportState.isTrusted) {
      viewportState.isDestinationAllowed(it)
    } ?: return Modifier
  val androidContext = env?.androidContext ?: LocalContext.current
  return Modifier.semantics {
    customActions =
      listOf(
        CustomAccessibilityAction(CITE_SOURCE_ACTION_LABEL) {
          openInSystemBrowser(androidContext, target)
          true
        }
      )
  }
}

/** CSS self-alignment keywords; anything else in `align_self` is a legacy 2D token. */
private val CSS_SELF_ALIGNMENT_KEYWORDS =
  setOf(
    "normal",
    "stretch",
    "baseline",
    "start",
    "flex-start",
    "self-start",
    "center",
    "end",
    "flex-end",
    "self-end",
  )

internal fun resolveChildBoxAlignment(
  child: UpbNode,
  vp: Long,
  viewportState: AetherHostState?,
  childFlags: Long,
  alignSelf: String?,
  layoutDirection: androidx.compose.ui.unit.LayoutDirection,
  justifySelf: String? = null,
  boxAlignItems: String? = null,
  boxJustifyItems: String? = null,
): Alignment? {
  if ((childFlags and RENDER_FLAG_STYLE_INSET) != 0L) {
    val posCode = child.positionVal(vp)
    if (posCode == 2 || posCode == 3) {
      val effDir =
        (if ((childFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L) child.layoutDirectionVal(vp)
        else null) ?: layoutDirection
      val hasLeft = child.effectiveInsetLeftDp(vp, viewportState, effDir) != null
      val hasRight = !hasLeft && child.effectiveInsetRightDp(vp, viewportState, effDir) != null
      val hasTop = child.insetTopDp(vp, viewportState) != null
      val hasBottom = !hasTop && child.insetBottomDp(vp, viewportState) != null
      if (hasLeft || hasRight || hasBottom || hasTop) {
        return when {
          hasLeft && hasBottom -> androidx.compose.ui.AbsoluteAlignment.BottomLeft
          hasLeft -> androidx.compose.ui.AbsoluteAlignment.TopLeft
          hasRight && hasBottom -> androidx.compose.ui.AbsoluteAlignment.BottomRight
          hasRight -> androidx.compose.ui.AbsoluteAlignment.TopRight
          hasBottom ->
            if (effDir == androidx.compose.ui.unit.LayoutDirection.Rtl)
              androidx.compose.ui.AbsoluteAlignment.BottomRight
            else androidx.compose.ui.AbsoluteAlignment.BottomLeft
          else ->
            if (effDir == androidx.compose.ui.unit.LayoutDirection.Rtl)
              androidx.compose.ui.AbsoluteAlignment.TopRight
            else androidx.compose.ui.AbsoluteAlignment.TopLeft
        }
      }
    }
  }
  val a = alignSelf?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
  val j = justifySelf?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
  if (j != null || (a != null && a in CSS_SELF_ALIGNMENT_KEYWORDS)) {
    // CSS grid self-alignment, as Web lays out `.ae-box`. Web SSR renders `align_self: center`
    // as `.ae-self-center`, which also sets `justify-self: center`.
    val horizontal = j ?: if (a == "center") "center" else boxJustifyItems
    return resolveBoxContentAlignment(a ?: boxAlignItems, horizontal)
  }
  return resolveBoxAlignment(alignSelf)
}

// `@NonRestartableComposable` so it shares its caller's `RecomposeScope` without smart-skipping
// (`UpbNode` is a value class whose handle stays constant across in-place arena updates), while
// keeping a single JVM method body instead of duplicating bytecode into callers.
@Composable
@NonRestartableComposable
internal fun RenderBoxNode(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  parentHandle: Long,
  parentFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
) {
  // A collapsing header's container (STATE_SEMANTICS.md §13) is a Material 3 top app bar over
  // its scroll view.
  if (isCollapsingHeaderContainer(node, vp, renderFlags)) {
    RenderCollapsingHeaderContainer(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
    )
    return
  }
  val lean = PerfFlags.leanComposeNode
  // `<details>` / `<meter>` are typed BOXes with a semantic tag (and an a11y role,
  // so lean slots carry RENDER_FLAG_HAS_A11Y_PROPS).
  if (!lean || (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L) {
    val semanticBuilder = ComponentRegistry.semanticBoxBuilder(node, vp)
    if (semanticBuilder != null) {
      if (env != null) {
        env.invokeCustomBuilder(semanticBuilder, node, layoutModifier, parentHandle)
      } else {
        val context =
          ComposeComponentContext(
            viewportState = viewportState,
            stateStore = stateStore,
            scope = rememberCoroutineScope(),
            layoutCache = layoutCache,
            navigationListener = navigationListener,
          )
        context.parentHandle = parentHandle
        semanticBuilder(node, layoutModifier, context)
      }
      return
    }
  }

  val hasContainerLayout = (renderFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L
  val alignItems =
    if (
      hasContainerLayout &&
        (!lean || (renderFlags and RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0L)
    ) {
      node.alignItemsStr(vp)
    } else {
      null
    }
  // A Box is a 1x1 CSS grid on Web: `align_items` is the vertical axis and `justify_items` the
  // horizontal one (`justify_content` has no effect on its full-size track).
  val justifyItems = if (hasContainerLayout) node.justifyItemsStr(vp) else null
  val contentAlignment = resolveBoxContentAlignment(alignItems, justifyItems)

  val shouldFillWidth = shouldFillWidthForNode(node, parentHandle, vp, renderFlags, parentFlags)
  // A flow container renders as a stack below, which adds the cite action itself.
  val citeModifier = citeSourceModifier(node, vp, renderFlags, viewportState, env)
  val boxLayoutModifier =
    if (shouldFillWidth && layoutModifier !== Modifier.fillMaxWidth()) {
      layoutModifier.fillMaxWidth().then(citeModifier)
    } else {
      layoutModifier.then(citeModifier)
    }

  val isListItem =
    (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L &&
      (node.semanticTagVal(vp) == SemanticTag.SEMANTIC_TAG_LI || node.a11yRole(vp) == "listitem")
  val hasParent = parentHandle != 0L && parentHandle != INVALID_NODE_HANDLE
  val parentNode = if (hasParent) UpbNode(parentHandle) else null
  val parentOl =
    isListItem && parentNode != null && parentNode.semanticTagVal(vp) == SemanticTag.SEMANTIC_TAG_OL
  val parentUl =
    isListItem &&
      !parentOl &&
      parentNode != null &&
      parentNode.semanticTagVal(vp) == SemanticTag.SEMANTIC_TAG_UL
  // NOTE: `list-style: none` was previously read from custom_styles; suppressing the marker
  // needs a typed field (schema gap).

  val boxLayoutDir = env?.layoutDirection ?: LocalLayoutDirection.current

  if (!isListItem && node.isBoxFlowContainer(vp, renderFlags)) {
    RenderStackNode(
      node = node,
      vp = vp,
      renderFlags = renderFlags,
      parentHandle = parentHandle,
      parentFlags = parentFlags,
      layoutModifier = layoutModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
    )
    return
  }

  if (isListItem && (parentOl || parentUl)) {
    val styleCode =
      node.listMarkerStyleVal(vp)?.number?.takeIf { it != 0 }
        ?: parentNode?.listMarkerStyleVal(vp)?.number?.takeIf { it != 0 }
    val startVal = parentNode?.listMarkerStartVal(vp) ?: 1
    val isReversed = parentNode?.listMarkerReversedVal(vp) ?: false
    val listType = "1"
    val explicitVal = node.textValueStr(vp)?.toIntOrNull()
    val totalItems = parentNode?.childCount(vp) ?: 1
    var itemIndex = 0
    if (PerfFlags.precomputedTreeAndAbi) {
      itemIndex = node.indexInParent(vp).coerceAtLeast(0)
    } else {
      val nodeId = node.id(vp)
      if (parentNode != null && parentNode.isValid) {
        for (i in 0 until totalItems) {
          if (parentNode.child(vp, i).id(vp) == nodeId) {
            itemIndex = i
            break
          }
        }
      }
    }
    val num =
      explicitVal
        ?: (if (isReversed) (startVal + totalItems - 1 - itemIndex) else (startVal + itemIndex))
    val marker =
      formatListItemMarker(
        parentOl = parentOl,
        num = num,
        styleCode = styleCode,
        listType = listType,
      )

    Row(modifier = boxLayoutModifier, verticalAlignment = Alignment.Top) {
      if (marker.isNotEmpty()) {
        // `::marker` draws in the list item's typography, which the core resolves (own or
        // inherited) into its style.
        val markerColor =
          node.textColorVal(vp, viewportState) ?: resolveThemeColor("var(--color-text, #000000)")
        Text(
          text = marker,
          modifier = Modifier.padding(end = 6.dp),
          fontSize = node.fontSizeSp(vp, viewportState) ?: TextUnit.Unspecified,
          fontWeight = node.fontWeightVal(vp) ?: resolveHeadingFontWeight(node, vp, renderFlags),
          fontStyle = node.fontStyleVal(vp),
          fontFamily = node.fontFamilyVal(vp),
          lineHeight = node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified,
          letterSpacing = node.letterSpacingSp(vp, viewportState) ?: TextUnit.Unspecified,
          color = markerColor,
        )
      }
      val childCount = node.childCount(vp)
      // A child that starts a new line: anything but an inline TEXT run (a nested list, a `<p>`).
      fun isBlockChild(c: UpbNode): Boolean =
        c.nodeTypeVal(vp) != ClientNodeType.TEXT ||
          c.semanticTagVal(vp) == SemanticTag.SEMANTIC_TAG_P
      var hasBlockChild = false
      for (i in 0 until childCount) {
        if (isBlockChild(node.child(vp, i))) {
          hasBlockChild = true
          break
        }
      }
      // The core coalesces an item's inline runs into its own text (`TEXT_HAS_EXTRAS`) even when
      // the item also holds a block such as a nested list; drawing only that text drops the
      // block and, when the runs sit beside it, the runs too (`* **Label**:` + sub-list).
      if ((renderFlags and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L && !hasBlockChild) {
        RenderTextNode(
          node = node,
          vp = vp,
          renderFlags = renderFlags,
          layoutModifier = Modifier.weight(1f, fill = false),
          viewportState = viewportState,
          env = env,
        )
      } else {
        @Composable
        fun RenderListItemChild(child: UpbNode, inline: Boolean) {
          val childFlags = child.renderFlags(vp)
          val childFillsWidth =
            !inline &&
              lean &&
              shouldFillWidthForNode(child, node.handle, vp, childFlags, renderFlags)
          val childModifier = if (childFillsWidth) Modifier.fillMaxWidth() else Modifier
          if (lean && env != null) {
            RenderChildNodeLean(
              child = child,
              childModifier = childModifier,
              env = env,
              childFlags = childFlags,
              parentHandle = node.handle,
              parentFlags = renderFlags,
            )
          } else {
            RenderComposeNodeSingleLean(
              node = child,
              viewportState = viewportState,
              stateStore = stateStore,
              modifier = childModifier,
              parentHandle = node.handle,
              parentFlags = renderFlags,
              nodeRenderFlags = childFlags,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
              env = env,
            )
          }
        }
        if (hasBlockChild && childCount > 1) {
          Column(
            modifier = Modifier.weight(1f, fill = false),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            // Consecutive inline runs share a line (wrapping as needed), as in the item's
            // paragraph on web; each block child starts its own line.
            var i = 0
            while (i < childCount) {
              val child = node.child(vp, i)
              if (isBlockChild(child)) {
                key(child.handle) { RenderListItemChild(child, inline = false) }
                i++
              } else {
                val runStart = i
                while (i < childCount && !isBlockChild(node.child(vp, i))) i++
                val runEnd = i
                key(child.handle) {
                  androidx.compose.foundation.layout.FlowRow {
                    for (j in runStart until runEnd) {
                      RenderListItemChild(node.child(vp, j), inline = true)
                    }
                  }
                }
              }
            }
          }
        } else {
          Box(modifier = Modifier.weight(1f, fill = false), contentAlignment = contentAlignment) {
            node.forEachChild(vp) { child ->
              val childFlags = child.renderFlags(vp)
              val alignSelf =
                if (
                  if (lean) (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
                  else (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
                ) {
                  child.alignSelfStr(vp)
                } else {
                  null
                }
              val align =
                resolveChildBoxAlignment(
                  child,
                  vp,
                  viewportState,
                  childFlags,
                  alignSelf,
                  boxLayoutDir,
                  justifySelf =
                    if (
                      if (lean) (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
                      else (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
                    ) {
                      child.justifySelfStr(vp)
                    } else {
                      null
                    },
                  boxAlignItems = alignItems,
                  boxJustifyItems = justifyItems,
                )
              val childFillsWidth =
                shouldFillWidthForNode(child, node.handle, vp, childFlags, renderFlags)
              val alignedMod = if (align != null) Modifier.align(align) else Modifier
              val childModifier =
                withStackingOrder(
                  if (childFillsWidth) alignedMod.fillMaxWidth() else alignedMod,
                  child,
                  vp,
                  childFlags,
                )
              if (lean && env != null) {
                RenderChildNodeLean(
                  child = child,
                  childModifier = childModifier,
                  env = env,
                  childFlags = childFlags,
                  parentHandle = node.handle,
                  parentFlags = renderFlags,
                )
              } else {
                RenderComposeNodeSingleLean(
                  node = child,
                  viewportState = viewportState,
                  stateStore = stateStore,
                  modifier = childModifier,
                  parentHandle = node.handle,
                  parentFlags = renderFlags,
                  nodeRenderFlags = childFlags,
                  layoutCache = layoutCache,
                  navigationListener = navigationListener,
                  env = env,
                )
              }
            }
          }
        }
      }
    }
    return
  }

  val canFlattenBoxStack =
    PerfFlags.flattenBoxStack &&
      if (lean && env != null && !env.hasCustomComponentOverrides) {
        true
      } else {
        !ComponentRegistry.hasCustomOverride("BOX") &&
          !ComponentRegistry.hasCustomOverride("STACK") &&
          viewportState.runtimeScope.componentOverrides.keys.none {
            it.equals("BOX", ignoreCase = true) || it.equals("STACK", ignoreCase = true)
          }
      }
  val childCount = node.childCount(vp)
  if (childCount == 0) {
    Box(modifier = boxLayoutModifier)
    return
  }
  if (canFlattenBoxStack && childCount == 1) {
    val stackChild = node.child(vp, 0)
    val stackFlags = stackChild.renderFlags(vp)
    if ((stackFlags and RENDER_FLAG_FLATTENABLE) != 0L) {
      if (lean) {
        if ((stackFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
          rememberNodeVersion(viewportState, stackChild).intValue
        }
      } else {
        val stackId = stackChild.id(vp)
        if (stackId.isNotEmpty()) {
          rememberNodeVersion(viewportState, stackChild).intValue
        }
      }
      val stackFillsWidth =
        shouldFillWidthForNode(stackChild, node.handle, vp, stackFlags, renderFlags)
      val flattenedModifier =
        if (!shouldFillWidth && stackFillsWidth && boxLayoutModifier !== Modifier.fillMaxWidth()) {
          boxLayoutModifier.fillMaxWidth()
        } else {
          boxLayoutModifier
        }
      RenderStackNodeLayout(
        node = stackChild,
        vp = vp,
        renderFlags = stackFlags,
        layoutModifier = flattenedModifier,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = env,
        alreadyFillsWidth =
          shouldFillWidth || stackFillsWidth || (renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L,
      )
      return
    }
    if (
      lean &&
        env != null &&
        renderFlagsNodeType(stackFlags) == ClientNodeType.BOX &&
        contentAlignment == Alignment.TopStart &&
        (renderFlags and
          (RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
            RENDER_FLAG_HAS_MIN_MAX_HEIGHT or
            RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX or
            RENDER_FLAG_HAS_ABSOLUTE_CHILD)) == 0L &&
        (stackFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L &&
        (stackFlags and
          (RENDER_FLAG_HAS_MIN_MAX_WIDTH or
            RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
            RENDER_FLAG_HAS_MIN_MAX_HEIGHT or
            RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX or
            RENDER_FLAG_STYLE_MARGIN or
            RENDER_FLAG_HAS_ALIGN_SELF or
            RENDER_FLAG_STYLE_INSET or
            RENDER_FLAG_HAS_A11Y_PROPS or
            RENDER_FLAG_MAY_BE_INVALIDATED or
            RENDER_FLAG_LEAN_COMPLEX_DECORATION_MASK)) == 0L
    ) {
      RenderChildNodeLean(
        child = stackChild,
        childModifier = boxLayoutModifier,
        env = env,
        childFlags = stackFlags,
        parentHandle = node.handle,
        parentFlags = renderFlags,
      )
      return
    }
  }

  // NOTE: absolutely-positioned children (position/top/left/bottom/right) were previously
  // driven by custom_styles. They need typed LayoutStyle fields (schema gap).
  val boxHasDefiniteWidth =
    shouldFillWidth || (renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L
  val boxHasDefiniteHeight = (renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L
  val incomingFixedHeightPx = remember { IntArray(1) }
  val measuredBoxModifier =
    if (boxHasDefiniteHeight) {
      boxLayoutModifier
    } else {
      boxLayoutModifier.layout { measurable, constraints ->
        incomingFixedHeightPx[0] =
          if (constraints.hasFixedHeight && constraints.minHeight > 0) constraints.minHeight else 0
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
      }
    }
  val boxPad =
    if ((renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
      node.paddingInsets(vp, viewportState, renderFlags)
    } else {
      null
    }
  Box(modifier = measuredBoxModifier, contentAlignment = contentAlignment) {
    var boxChildIdx = 0
    node.forEachChild(vp) { child ->
      val currentChildIdx = boxChildIdx++
      val childFlags = child.renderFlags(vp)
      val alignSelf =
        if (
          if (lean) (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
          else (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
        ) {
          child.alignSelfStr(vp)
        } else {
          null
        }
      val align =
        resolveChildBoxAlignment(
          child,
          vp,
          viewportState,
          childFlags,
          alignSelf,
          boxLayoutDir,
          justifySelf =
            if (
              if (lean) (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
              else (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
            ) {
              child.justifySelfStr(vp)
            } else {
              null
            },
          boxAlignItems = alignItems,
          boxJustifyItems = justifyItems,
        )
      val childFillsWidth =
        boxHasDefiniteWidth &&
          shouldFillWidthForNode(child, node.handle, vp, childFlags, renderFlags)
      val childType = renderFlagsNodeType(childFlags, child, vp)
      val childIsAbsolute =
        (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L &&
          child.positionVal(vp).let { it == 2 || it == 3 }
      val normAlignSelf = alignSelf?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
      val normBoxAlignItems =
        alignItems?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "auto" }
      val verticalStretches =
        if (normAlignSelf != null && normAlignSelf !in CSS_SELF_ALIGNMENT_KEYWORDS) {
          false
        } else {
          val effectiveAlign = normAlignSelf ?: normBoxAlignItems
          if (effectiveAlign != null && effectiveAlign != "normal") {
            effectiveAlign == "stretch"
          } else {
            (childFlags and RENDER_FLAG_HAS_ASPECT_RATIO) == 0L
          }
        }
      val childEligibleToFillHeight =
        !childIsAbsolute &&
          verticalStretches &&
          (childType == ClientNodeType.BOX ||
            isStackLayout(childType) ||
            childType == ClientNodeType.SCROLL_VIEW) &&
          (childFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) == 0L &&
          ((childFlags and RENDER_FLAG_STYLE_MARGIN) == 0L ||
            child.marginInsets(vp, viewportState, childFlags)?.let {
              it.top?.isAuto != true && it.bottom?.isAuto != true
            } != false)
      val childFillsHeight = boxHasDefiniteHeight && childEligibleToFillHeight
      var absPadOffX = 0.dp
      var absPadOffY = 0.dp
      if (
        boxPad != null &&
          (childFlags and RENDER_FLAG_STYLE_INSET) != 0L &&
          child.positionVal(vp) == 2
      ) {
        val effDir =
          (if ((childFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L) child.layoutDirectionVal(vp)
          else null) ?: boxLayoutDir
        val hasLeft = child.effectiveInsetLeftDp(vp, viewportState, effDir) != null
        val hasRight = !hasLeft && child.effectiveInsetRightDp(vp, viewportState, effDir) != null
        val hasTop = child.insetTopDp(vp, viewportState) != null
        val hasBottom = !hasTop && child.insetBottomDp(vp, viewportState) != null
        if (hasLeft) absPadOffX = -(boxPad.effectiveLeft(boxLayoutDir)?.dp ?: 0.dp)
        else if (hasRight) absPadOffX = boxPad.effectiveRight(boxLayoutDir)?.dp ?: 0.dp
        if (hasTop) absPadOffY = -(boxPad.top?.dp ?: 0.dp)
        else if (hasBottom) absPadOffY = boxPad.bottom?.dp ?: 0.dp
      }
      val alignedMod = if (align != null) Modifier.align(align) else Modifier
      val sizedChildMod =
        if (!childFillsHeight && childEligibleToFillHeight) {
          alignedMod.layout { measurable, constraints ->
            val minH = incomingFixedHeightPx[0]
            val adjusted =
              if (minH > 0 && constraints.hasBoundedHeight && constraints.minHeight < minH) {
                constraints.copy(
                  minHeight = minH.coerceIn(constraints.minHeight, constraints.maxHeight)
                )
              } else {
                constraints
              }
            val placeable = measurable.measure(adjusted)
            layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
          }
        } else {
          alignedMod
        }
      val baseChildMod =
        when {
          childFillsWidth && childFillsHeight -> alignedMod.fillMaxSize()
          childFillsWidth && !boxHasDefiniteHeight && childEligibleToFillHeight ->
            sizedChildMod.fillMaxWidth()
          childFillsWidth -> alignedMod.fillMaxWidth()
          childFillsHeight -> alignedMod.fillMaxHeight()
          else -> sizedChildMod
        }
      val positionedChildMod =
        if (absPadOffX != 0.dp || absPadOffY != 0.dp) {
          baseChildMod.then(Modifier.absoluteOffset(x = absPadOffX, y = absPadOffY))
        } else {
          baseChildMod
        }
      val childModifier =
        withStackingOrder(
          if (childCount > 1) {
            positionedChildMod.aetherBackdropContributor(
              scope = viewportState.backdropBlurScope,
              parentHandle = node.handle,
              childIndex = currentChildIdx,
            )
          } else {
            positionedChildMod
          },
          child,
          vp,
          childFlags,
        )
      if (lean && env != null) {
        val ownAlignCode =
          if ((renderFlags and RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN) != 0L) {
            node.textAlignTypoCode(vp)
          } else {
            0
          }
        val prevAlignCode = env.inheritedTextAlignCode
        if (ownAlignCode != 0) {
          env.inheritedTextAlignCode = ownAlignCode
        }
        RenderChildNodeLean(
          child = child,
          childModifier = childModifier,
          env = env,
          childFlags = childFlags,
          parentHandle = node.handle,
          parentFlags = renderFlags,
        )
        env.inheritedTextAlignCode = prevAlignCode
      } else {
        RenderComposeNodeSingleLean(
          node = child,
          viewportState = viewportState,
          stateStore = stateStore,
          modifier = childModifier,
          parentHandle = node.handle,
          parentFlags = renderFlags,
          nodeRenderFlags = childFlags,
          layoutCache = layoutCache,
          navigationListener = navigationListener,
          env = env,
        )
      }
    }
  }
}

/**
 * An APP_BAR / DIALOG_ACTIONS builder's STACK: sized exactly as [RenderStackNode] sizes a STACK
 * (full width only where a STACK would stretch), with the builder's extra child handling.
 */
@Composable
internal fun RenderBuiltInStack(
  node: UpbNode,
  vp: Long,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
  swapChildPair: Boolean = false,
  trailingItem: (@Composable () -> Unit)? = null,
) {
  val renderFlags = node.renderFlags(vp)
  val fillsWidth = shouldFillWidthForNode(node, context.parentHandle, vp, renderFlags)
  RenderStackNodeLayout(
    node = node,
    vp = vp,
    renderFlags = renderFlags,
    layoutModifier = if (fillsWidth) layoutModifier.fillMaxWidth() else layoutModifier,
    viewportState = context.viewportState,
    stateStore = context.stateStore,
    layoutCache = context.layoutCache,
    navigationListener = context.navigationListener,
    env = context.leanEnv,
    alreadyFillsWidth = fillsWidth || (renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L,
    swapChildPair = swapChildPair,
    trailingItem = trailingItem,
    contentPaddingModifier = context.contentPaddingModifier,
  )
}

@Composable
internal inline fun RenderStackNode(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  parentHandle: Long,
  parentFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
  contentPaddingModifier: Modifier = Modifier,
) {
  val shouldFillWidth = shouldFillWidthForNode(node, parentHandle, vp, renderFlags, parentFlags)
  RenderStackNodeLayout(
    node = node,
    vp = vp,
    renderFlags = renderFlags,
    layoutModifier =
      if (shouldFillWidth && layoutModifier !== Modifier.fillMaxWidth()) {
        layoutModifier.fillMaxWidth()
      } else {
        layoutModifier
      },
    viewportState = viewportState,
    stateStore = stateStore,
    layoutCache = layoutCache,
    navigationListener = navigationListener,
    env = env,
    alreadyFillsWidth = shouldFillWidth || (renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L,
    contentPaddingModifier = contentPaddingModifier,
  )
}

// `@NonRestartableComposable` so it shares its caller's `RecomposeScope` without smart-skipping
// (`UpbNode` is a value class whose handle stays constant across in-place arena updates), while
// keeping a single JVM method body instead of duplicating bytecode into callers.
@Composable
@NonRestartableComposable
internal fun RenderStackNodeLayout(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
  alreadyFillsWidth: Boolean = false,
  // DIALOG_ACTIONS: show two children dismiss-first (see `orderDialogActions`).
  swapChildPair: Boolean = false,
  // APP_BAR: a last flex item after the node's children (the primary-action slot).
  trailingItem: (@Composable () -> Unit)? = null,
  contentPaddingModifier: Modifier = Modifier,
) {
  val lean = PerfFlags.leanComposeNode
  if (!lean || (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L) {
    val semanticBuilder = ComponentRegistry.semanticBoxBuilder(node, vp)
    if (semanticBuilder != null) {
      if (env != null) {
        env.invokeCustomBuilder(semanticBuilder, node, layoutModifier, INVALID_NODE_HANDLE)
      } else {
        val context =
          ComposeComponentContext(
            viewportState = viewportState,
            stateStore = stateStore,
            scope = rememberCoroutineScope(),
            layoutCache = layoutCache,
            navigationListener = navigationListener,
          )
        semanticBuilder(node, layoutModifier, context)
      }
      return
    }
  }
  val canFlattenStack =
    PerfFlags.flattenBoxStack &&
      !swapChildPair &&
      trailingItem == null &&
      if (lean && env != null && !env.hasCustomComponentOverrides) {
        true
      } else {
        !ComponentRegistry.hasCustomOverride("STACK") &&
          viewportState.runtimeScope.componentOverrides.keys.none {
            it.equals("STACK", ignoreCase = true)
          }
      }
  var activeNode = node
  var activeFlags = renderFlags
  var activeModifier =
    layoutModifier.then(citeSourceModifier(node, vp, renderFlags, viewportState, env))
  var fillsWidth = alreadyFillsWidth || (activeFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L
  if (canFlattenStack) {
    while (activeNode.childCount(vp) == 1) {
      val child = activeNode.child(vp, 0)
      val childFlags = child.renderFlags(vp)
      if ((childFlags and RENDER_FLAG_FLATTENABLE) == 0L) break
      if (lean) {
        if ((childFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
          rememberNodeVersion(viewportState, child).intValue
        }
      } else if (child.id(vp).isNotEmpty()) {
        rememberNodeVersion(viewportState, child).intValue
      }
      if (!fillsWidth) {
        val childFillsWidth =
          shouldFillWidthForNode(child, activeNode.handle, vp, childFlags, activeFlags)
        if (childFillsWidth) {
          if (activeModifier !== Modifier.fillMaxWidth()) {
            activeModifier = activeModifier.fillMaxWidth()
          }
          fillsWidth = true
        }
      }
      activeNode = child
      activeFlags = childFlags
    }
  }

  val activeNodeId =
    if (!lean || (activeFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
      activeNode.id(vp)
    } else {
      ""
    }

  val hasContainerLayout = (activeFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L
  val isHorizontal =
    if (lean) {
      (activeFlags and RENDER_FLAG_IS_HORIZONTAL_STACK) != 0L
    } else {
      hasContainerLayout && (activeNode.directionStr(vp) ?: "vertical") == "horizontal"
    }
  val hasGap = !lean || (activeFlags and RENDER_FLAG_HAS_GAP) != 0L
  val spacing =
    if (hasContainerLayout && hasGap) activeNode.gapDp(vp, viewportState) ?: 0.dp else 0.dp
  val rowSpacing =
    if (hasContainerLayout && hasGap) activeNode.rowGapDp(vp, viewportState) else null
  val columnSpacing =
    if (hasContainerLayout && hasGap) activeNode.columnGapDp(vp, viewportState) else null
  // `gap: N%` (LayoutStyle.gap percentage arm) is relative to the container's main-axis size,
  // so it must be resolved at arrange time rather than as a fixed Dp.
  val gapFraction = if (hasContainerLayout && hasGap) activeNode.gapFraction(vp) else null
  val rowGapFraction = if (hasContainerLayout && hasGap) activeNode.rowGapFraction(vp) else null
  val columnGapFraction =
    if (hasContainerLayout && hasGap) activeNode.columnGapFraction(vp) else null

  val justifyContent =
    if (hasContainerLayout && (!lean || (activeFlags and RENDER_FLAG_HAS_JUSTIFY_CONTENT) != 0L)) {
      activeNode.justifyContentStr(vp)
    } else {
      null
    }
  val alignItems =
    if (
      hasContainerLayout &&
        (!lean || (activeFlags and RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0L)
    ) {
      activeNode.alignItemsStr(vp)
    } else {
      null
    }
  val alignContent = if (hasContainerLayout) activeNode.alignContentStr(vp) else null
  val isWrapped =
    if (lean) {
      (activeFlags and RENDER_FLAG_HAS_FLEX_WRAP) != 0L
    } else {
      hasContainerLayout && activeNode.flexWrapVal(vp)
    }
  val isReverse = hasContainerLayout && activeNode.flexReverseVal(vp)
  val isWrapReverse = isWrapped && activeNode.flexWrapReverseVal(vp)

  val hasLayoutStyle = (activeFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) != 0L
  val isVerticallyScrollableStack =
    !isHorizontal &&
      hasLayoutStyle &&
      (activeNode.overflowYVal(vp) in 3..4 || activeNode.overflowVal(vp) in 3..4)
  if (isVerticallyScrollableStack) {
    val stackScrollState = rememberScrollState()
    val viewportId = env?.scrollViewportId ?: ScrollRegistry.idFor(viewportState)
    ScrollRegistry.registerScrollState(viewportId, stackScrollState)
    if (activeNodeId.isNotEmpty()) {
      DisposableEffect(activeNodeId, stackScrollState, viewportState) {
        ScrollRegistry.registerNodeScrollState(
          activeNodeId,
          stackScrollState,
          isHorizontal = false,
          viewportState = viewportState,
        )
        onDispose { ScrollRegistry.unregisterNodeScrollTarget(activeNodeId, viewportState) }
      }
    }
    DisposableEffect(viewportId, stackScrollState) {
      ScrollRegistry.registerScrollState(viewportId, stackScrollState)
      onDispose { ScrollRegistry.unregisterScrollState(viewportId, stackScrollState) }
    }
    activeModifier =
      activeModifier
        .onPlaced { coordinates ->
          ScrollRegistry.registerScrollViewCoordinates(viewportId, coordinates)
        }
        .verticalScroll(stackScrollState)
        .then(contentPaddingModifier)
  }

  val noShrinkChildren =
    isVerticallyScrollableStack || activeNode.isBlockNoShrinkContainer(vp, activeFlags)
  val prevHasScrollContainer = env?.hasScrollContainer ?: false
  if (isVerticallyScrollableStack) {
    env?.hasScrollContainer = true
  }

  val measurePolicy =
    remember(
      isHorizontal,
      isWrapped,
      isReverse,
      isWrapReverse,
      spacing,
      rowSpacing,
      columnSpacing,
      gapFraction,
      rowGapFraction,
      columnGapFraction,
      justifyContent,
      alignItems,
      alignContent,
    ) {
      FlexMeasurePolicy(
        isHorizontal = isHorizontal,
        isWrapped = isWrapped,
        spacing = spacing,
        rowSpacing = rowSpacing,
        columnSpacing = columnSpacing,
        gapFraction = gapFraction,
        rowGapFraction = rowGapFraction,
        columnGapFraction = columnGapFraction,
        justifyContent = justifyContent,
        alignItems = alignItems,
        alignContent = alignContent,
        isReverse = isReverse,
        isWrapReverse = isWrapReverse,
      )
    }

  val isEach = renderFlagsNodeType(activeFlags) == ClientNodeType.EACH
  val hasOverlappingStackChild = (activeFlags and RENDER_FLAG_HAS_ABSOLUTE_CHILD) != 0L
  Layout(
    modifier = activeModifier,
    measurePolicy = measurePolicy,
    content = {
      var stackChildIdx = 0

      // `suspenseHidden` is set (to whether it is hidden) on a SUSPENSE's content and everything
      // flattened into this stack from it: see [SuspenseContentElement].
      @Composable
      fun emitStackChild(child: UpbNode, childFlags: Long, suspenseHidden: Boolean? = null) {
        val childType = renderFlagsNodeType(childFlags)
        if (childType == ClientNodeType.ERROR_BOUNDARY && !child.hiddenVal(vp)) {
          val hasError =
            isErroredBoundary(stateStore.observeState(ERROR_BOUNDARIES_KEY).value, child.id(vp))
          child.forEachChild(vp) { grandChild ->
            val gcFlags = grandChild.renderFlags(vp)
            val isFallback = renderFlagsNodeType(gcFlags) == ClientNodeType.FALLBACK
            if (isFallback == hasError) {
              emitStackChild(grandChild, gcFlags, suspenseHidden)
            }
          }
          return
        }
        if (childType == ClientNodeType.SUSPENSE && !child.hiddenVal(vp)) {
          // A pending SUSPENSE shows its FALLBACK and keeps its content composed but hidden, so
          // the loads under it continue (README §7 rule 4d); a settled one shows its content.
          val pending =
            isPendingSuspense(stateStore.observeState(SUSPENSE_PENDING_KEY).value, child.id(vp))
          child.forEachChild(vp) { grandChild ->
            val gcFlags = grandChild.renderFlags(vp)
            key(grandChild.handle) {
              if (renderFlagsNodeType(gcFlags) == ClientNodeType.FALLBACK) {
                if (pending) emitStackChild(grandChild, gcFlags, suspenseHidden)
              } else {
                emitStackChild(grandChild, gcFlags, suspenseHidden == true || pending)
              }
            }
          }
          return
        }
        if (childType == ClientNodeType.EACH && !child.hiddenVal(vp)) {
          // A repeater has no box of its own (`Kind::Contents` in core/src/computed.rs, CSS
          // `display: contents` on web): its rows are this stack's children, so the stack's gap,
          // alignment and flex rules apply between them. Observe its structural version so the
          // rows follow data updates.
          rememberNodeVersion(viewportState, child).intValue
          child.forEachChild(vp) { row ->
            key(row.handle) { emitStackChild(row, row.renderFlags(vp), suspenseHidden) }
          }
          return
        }
        val currentStackChildIdx = stackChildIdx++
        observeFlexItemChanges(child, childFlags, viewportState)
        val flexChildModifier =
          buildStackChildFlexModifier(
            child = child,
            vp = vp,
            childFlags = childFlags,
            isHorizontal = isHorizontal,
            lean = lean,
            viewportState = viewportState,
            inScroll = noShrinkChildren,
          )
        val stackChildModifier =
          if (hasOverlappingStackChild) {
            flexChildModifier.aetherBackdropContributor(
              scope = viewportState.backdropBlurScope,
              parentHandle = activeNode.handle,
              childIndex = currentStackChildIdx,
            )
          } else {
            flexChildModifier
          }
        val childModifier =
          if (suspenseHidden == null) stackChildModifier
          else suspenseContentModifier(suspenseHidden, stackChildModifier)
        if (lean && env != null) {
          val ownAlignCode =
            if ((activeFlags and RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN) != 0L) {
              activeNode.textAlignTypoCode(vp)
            } else {
              0
            }
          val prevAlignCode = env.inheritedTextAlignCode
          if (ownAlignCode != 0) {
            env.inheritedTextAlignCode = ownAlignCode
          }
          RenderChildNodeLean(
            child = child,
            childModifier = childModifier,
            env = env,
            childFlags = childFlags,
            parentHandle = activeNode.handle,
            parentFlags = activeFlags,
          )
          env.inheritedTextAlignCode = prevAlignCode
        } else {
          RenderComposeNodeSingleLean(
            node = child,
            viewportState = viewportState,
            stateStore = stateStore,
            modifier = childModifier,
            parentHandle = activeNode.handle,
            parentFlags = activeFlags,
            nodeRenderFlags = childFlags,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
        }
      }
      if (isEach) {
        if (lean && env != null) {
          activeNode.forEachChild(vp) { child ->
            key(child.handle) {
              RenderEachChildLean(
                child = child,
                env = env,
                parentHandle = activeNode.handle,
                parentFlags = activeFlags,
                isHorizontal = isHorizontal,
                noShrinkChildren = noShrinkChildren,
              )
            }
          }
        } else {
          activeNode.forEachChild(vp) { child ->
            key(child.handle) { emitStackChild(child, child.renderFlags(vp)) }
          }
        }
      } else if (swapChildPair && activeNode.childCount(vp) == 2) {
        val second = activeNode.child(vp, 1)
        val first = activeNode.child(vp, 0)
        emitStackChild(second, second.renderFlags(vp))
        emitStackChild(first, first.renderFlags(vp))
      } else {
        activeNode.forEachChild(vp) { child -> emitStackChild(child, child.renderFlags(vp)) }
      }
      trailingItem?.invoke()
    },
  )
  if (isVerticallyScrollableStack) {
    env?.hasScrollContainer = prevHasScrollContainer
  }
}

@Composable
private fun RenderEachChildLean(
  child: UpbNode,
  env: LeanRenderEnv,
  parentHandle: Long,
  parentFlags: Long,
  isHorizontal: Boolean,
  noShrinkChildren: Boolean,
  suspenseHidden: Boolean? = null,
) {
  val vp = env.vp
  val childFlags = child.renderFlags(vp)
  val childType = renderFlagsNodeType(childFlags)
  if (
    (childType == ClientNodeType.ERROR_BOUNDARY || childType == ClientNodeType.SUSPENSE) &&
      !child.hiddenVal(vp)
  ) {
    val hasError =
      childType == ClientNodeType.ERROR_BOUNDARY &&
        isErroredBoundary(env.stateStore.observeState(ERROR_BOUNDARIES_KEY).value, child.id(vp))
    // A pending SUSPENSE shows its FALLBACK and keeps its content composed but hidden (README §7
    // rule 4d), exactly as `emitStackChild` renders it.
    val pending =
      childType == ClientNodeType.SUSPENSE &&
        isPendingSuspense(env.stateStore.observeState(SUSPENSE_PENDING_KEY).value, child.id(vp))
    child.forEachChild(vp) { grandChild ->
      val gcFlags = grandChild.renderFlags(vp)
      val isFallback = renderFlagsNodeType(gcFlags) == ClientNodeType.FALLBACK
      val shown =
        if (childType == ClientNodeType.ERROR_BOUNDARY) isFallback == hasError
        else !isFallback || pending
      if (shown) {
        key(grandChild.handle) {
          RenderEachChildLean(
            child = grandChild,
            env = env,
            parentHandle = parentHandle,
            parentFlags = parentFlags,
            isHorizontal = isHorizontal,
            noShrinkChildren = noShrinkChildren,
            suspenseHidden =
              if (childType == ClientNodeType.SUSPENSE && !isFallback) {
                suspenseHidden == true || pending
              } else {
                suspenseHidden
              },
          )
        }
      }
    }
    return
  }
  val flexModifier =
    buildStackChildFlexModifier(
      child = child,
      vp = vp,
      childFlags = childFlags,
      isHorizontal = isHorizontal,
      lean = true,
      viewportState = env.viewportState,
      inScroll = noShrinkChildren,
    )
  val childModifier =
    if (suspenseHidden == null) flexModifier
    else suspenseContentModifier(suspenseHidden, flexModifier)
  RenderChildNodeLean(
    child = child,
    childModifier = childModifier,
    env = env,
    childFlags = childFlags,
    parentHandle = parentHandle,
    parentFlags = parentFlags,
  )
}
