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

@file:Suppress("PackageName")

package com.google.aetherux

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.core.os.LocaleListCompat
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.FocusRegistry
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.TYPO_FONT_FAMILY_NAMED
import com.google.aetherux.render.TYPO_HI_FONT_FAMILY_MASK
import com.google.aetherux.render.TYPO_HI_FONT_FAMILY_SHIFT
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.componentPropOr
import com.google.aetherux.render.fontFamilyFromCss
import com.google.aetherux.render.fontFamilyVal
import com.google.aetherux.render.fontSizeSp
import com.google.aetherux.render.forEachChild
import com.google.aetherux.render.gapFraction
import com.google.aetherux.render.id
import com.google.aetherux.render.isHostImageSource
import com.google.aetherux.render.isUntrustedInvalidationAllowed
import com.google.aetherux.render.layoutDirectionVal
import com.google.aetherux.render.letterSpacingSp
import com.google.aetherux.render.loadHostImageSource
import com.google.aetherux.render.maxHeightFraction
import com.google.aetherux.render.maxWidthFraction
import com.google.aetherux.render.minHeightFraction
import com.google.aetherux.render.minWidthFraction
import com.google.aetherux.render.namedFontFamilyFromCss
import com.google.aetherux.render.nodeTypeVal
import com.google.aetherux.render.outlineVal
import com.google.aetherux.render.progressStyleVal
import com.google.aetherux.render.resolveVp
import com.google.aetherux.render.resolvedFontSizeSp
import com.google.aetherux.render.resolvedFontWeight
import com.google.aetherux.render.resolves
import com.google.aetherux.render.semanticTypography
import com.google.aetherux.render.sharedElementTagStr
import com.google.aetherux.render.textAlignVal
import com.google.aetherux.render.typoHi
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.google.thirdparty.robolectric.screendiffing.captureToBitmap
import java.io.File
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Phase 3A/4b layout and typography parity with web: direction, fonts, semantics, borders and
 * dividers, plus the media, focus, resource-cache and runtime-scope slices.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostLayoutParityTest : AetherHostTestBase() {

  private fun textStyle() = com.google.aetherux.protocol.TextStyle.newBuilder()

  @Test
  fun testLayoutDirectionRtlFlipsRowOrder() {
    // `LayoutStyle.layout_direction = RTL` == web `dir="rtl"` (html.rs L2846-2850): the first
    // child of a horizontal STACK lands on the RIGHT.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode("rtl_row", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL)
            .setWidth(dpDim(200f))
        )
        it.addChildren(
          uiNode("rtl_a", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("rtl_a")
            c.setLayoutStyle(layoutStyle().setWidth(dpDim(40f)).setHeight(dpDim(40f)))
          }
        )
        it.addChildren(
          uiNode("rtl_b", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("rtl_b")
            c.setLayoutStyle(layoutStyle().setWidth(dpDim(40f)).setHeight(dpDim(40f)))
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    val vp = viewportState.getRawHandle()
    val n = com.google.aetherux.render.upbFindById(vp, "rtl_row")
    assertThat(n.layoutDirectionVal(vp)).isEqualTo(LayoutDirection.Rtl)

    composeTestRule.setContent {
      RenderComposeNode(nodeId = "rtl_row", viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()

    val ax = composeTestRule.onNodeWithTag("rtl_a").fetchSemanticsNode().positionInRoot.x
    val bx = composeTestRule.onNodeWithTag("rtl_b").fetchSemanticsNode().positionInRoot.x
    assertThat(ax).isGreaterThan(bx)
  }

  private fun sizedBox(
    id: String,
    w: Float?,
    h: Float?,
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ) =
    uiNode(id, nt("BOX")) { c ->
      c.setTestId(id)
      val ls = layoutStyle()
      if (w != null) ls.setWidth(dpDim(w))
      if (h != null) ls.setHeight(dpDim(h))
      c.setLayoutStyle(ls)
      build(c)
    }

  @Test
  fun testSuspenseLaysOutItsChildrenWithoutTheFallback() {
    // Web shows a FALLBACK only until the SUSPENSE's content streams in (README §7 rule 4d).
    val root =
      uiNode("susp_root", nt("STACK")) {
        it.addChildren(sizedBox("susp_before", 40f, 40f))
        it.addChildren(
          uiNode("susp", nt("SUSPENSE")) { s ->
            s.addChildren(
              uiNode("susp_fb", nt("FALLBACK")) { f ->
                f.addChildren(sizedBox("susp_spinner", 50f, 50f))
              }
            )
            s.addChildren(sizedBox("susp_real", 30f, 30f))
          }
        )
      }
    renderRoot(root)
    composeTestRule.onNodeWithTag("susp_spinner", useUnmergedTree = true).assertDoesNotExist()
    val before = boundsOf("susp_before")
    val real = boundsOf("susp_real")
    assertThat(real.top).isWithin(1f).of(before.bottom)
    assertThat(real.width).isWithin(1f).of(before.width * 30f / 40f)
  }

  @Test
  fun testNestedScreenLaysOutAfterItsSibling() {
    // The legacy SCREEN builder emits its children into the parent's layout; under a Rust parent
    // they were stray measurables at (0, 0). On the Rust path it is a container of its own.
    val root =
      uiNode("nscr_root", nt("STACK")) {
        it.addChildren(sizedBox("nscr_a", 40f, 40f))
        it.addChildren(
          uiNode("nscr", nt("SCREEN")) { s -> s.addChildren(sizedBox("nscr_b", 40f, 40f)) }
        )
      }
    renderRoot(root)
    val a = boundsOf("nscr_a")
    val b = boundsOf("nscr_b")
    assertThat(b.top).isWithin(1f).of(a.bottom)
    assertThat(b.left).isWithin(1f).of(a.left)
  }

  @Test
  fun testSubtreeRenderPlacesFixedDescendants() {
    // A non-root node rendered on its own gets a wrapper that places its `fixed` descendants.
    val root =
      uiNode("sub_root", nt("STACK")) {
        it.addChildren(
          uiNode("sub_section", nt("STACK")) { s ->
            s.addChildren(sizedBox("sub_a", 60f, 60f))
            s.addChildren(
              sizedBox("sub_fab", 20f, 20f) { c ->
                c.setLayoutStyle(
                  c.layoutStyle
                    .toBuilder()
                    .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_FIXED)
                )
              }
            )
          }
        )
      }
    renderRoot(root, renderId = "sub_section")
    val a = boundsOf("sub_a")
    val fab = boundsOf("sub_fab")
    assertThat(fab.width).isGreaterThan(0f)
    // Out of flow: at the wrapper's start corner, over the first child.
    assertThat(fab.top).isWithin(1f).of(a.top)
    assertThat(fab.left).isWithin(1f).of(a.left)
  }

  @Test
  fun testTextAlignTokensMapOneToOne() {
    // Web emits `TextStyle.text_align` verbatim (html.rs L2483); `justify`, `left`, `right`,
    // `start`, `end` all have to survive, not collapse to Start.
    fun alignOf(token: String): androidx.compose.ui.text.style.TextAlign? {
      val node =
        uiNode("ta_$token", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("x")
          val align = cssEnum<com.google.aetherux.protocol.CssTextAlign>("CSS_TEXT_ALIGN_", token)
          it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setTextAlign(align)))
        }
      val (vp, n) = arenaNode(node, "ta_$token")
      return n.textAlignVal(vp)
    }
    assertThat(alignOf("justify")).isEqualTo(androidx.compose.ui.text.style.TextAlign.Justify)
    assertThat(alignOf("left")).isEqualTo(androidx.compose.ui.text.style.TextAlign.Left)
    assertThat(alignOf("right")).isEqualTo(androidx.compose.ui.text.style.TextAlign.Right)
    assertThat(alignOf("start")).isEqualTo(androidx.compose.ui.text.style.TextAlign.Start)
    assertThat(alignOf("end")).isEqualTo(androidx.compose.ui.text.style.TextAlign.End)
    assertThat(alignOf("center")).isEqualTo(androidx.compose.ui.text.style.TextAlign.Center)
    assertThat(alignOf("bogus")).isNull()
  }

  @Test
  fun testFontFamilyCssListPicksGenericFamily() {
    // `TextStyle.font_family` is a CSS list (html.rs L2454-2456). The first generic family in
    // the list decides the Compose family; unknown-only lists fall back to Default.
    val node =
      uiNode("ff_mono", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(
          layoutStyle().setTextStyle(textStyle().setFontFamily("'Roboto Mono', monospace"))
        )
      }
    val (vp, n) = arenaNode(node, "ff_mono")
    assertThat(n.fontFamilyVal(vp)).isEqualTo(FontFamily.Monospace)
    assertThat(fontFamilyFromCss("Georgia, serif")).isEqualTo(FontFamily.Serif)
    assertThat(fontFamilyFromCss("Inter, sans-serif")).isEqualTo(FontFamily.Default)
    assertThat(fontFamilyFromCss("SomeUnknownFace")).isEqualTo(FontFamily.Default)
    assertThat(fontFamilyFromCss("")).isNull()

    // Unset on the node -> null (inherit), so CR keeps LocalTextStyle's family.
    val plain =
      uiNode("ff_none", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
      }
    val (vp2, n2) = arenaNode(plain, "ff_none")
    assertThat(n2.fontFamilyVal(vp2)).isNull()
  }

  @Test
  fun testFontFamilyCssAsksTheHostFontResolverInListOrder() {
    // Any family object stands in for the host's bundled face.
    val customSans = FontFamily.Cursive
    val previous = com.google.aetherux.adapter.PlatformAdapterRegistry.fontResolver
    com.google.aetherux.adapter.PlatformAdapterRegistry.fontResolver =
      com.google.aetherux.adapter.FontResolver { name ->
        if (name == "CustomSans") customSans else null
      }
    try {
      // A name the host has wins wherever it is in the list, as in CSS.
      assertThat(fontFamilyFromCss("CustomSans")).isEqualTo(customSans)
      assertThat(fontFamilyFromCss("'CustomSans', monospace")).isEqualTo(customSans)
      // A name it does not have is skipped: the next family decides.
      assertThat(fontFamilyFromCss("Unknown, CustomSans")).isEqualTo(customSans)
      assertThat(fontFamilyFromCss("Unknown, serif")).isEqualTo(FontFamily.Serif)
      // A generic family first wins over a later name.
      assertThat(fontFamilyFromCss("monospace, CustomSans")).isEqualTo(FontFamily.Monospace)
      assertThat(namedFontFamilyFromCss("monospace, CustomSans")).isNull()
      assertThat(namedFontFamilyFromCss("CustomSans")).isEqualTo(customSans)
      assertThat(namedFontFamilyFromCss("Unknown")).isNull()

      val node =
        uiNode("ff_host", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("x")
          it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setFontFamily("CustomSans")))
        }
      val (vp, n) = arenaNode(node, "ff_host")
      assertThat(n.fontFamilyVal(vp)).isEqualTo(customSans)
      // Packed as a named family, so the lean and FastText paths read the name.
      assertThat(
          ((n.typoHi(vp) ushr TYPO_HI_FONT_FAMILY_SHIFT) and TYPO_HI_FONT_FAMILY_MASK).toInt()
        )
        .isEqualTo(TYPO_FONT_FAMILY_NAMED)
    } finally {
      com.google.aetherux.adapter.PlatformAdapterRegistry.fontResolver = previous
    }
  }

  @Test
  fun testHostImageSourcesGoToTheImageSourceResolver() {
    assertThat(isHostImageSource("app_icon://ICON_HOME")).isTrue()
    assertThat(isHostImageSource("host_icon://ICON_CHECK")).isTrue()
    assertThat(isHostImageSource("client_resource://ic_badge")).isTrue()
    assertThat(isHostImageSource("/_aether/assets/app_icon/ICON_HOME.svg")).isTrue()
    assertThat(
        isHostImageSource("https://cdn.example.com/_aether/assets/client_resource/ic_badge.png")
      )
      .isTrue()
    assertThat(isHostImageSource("https://a/b.png")).isFalse()
    assertThat(isHostImageSource("asset://logo")).isFalse()
    assertThat(isHostImageSource("data:image/png;base64,AA==")).isFalse()
    assertThat(isHostImageSource("/relative.png")).isFalse()

    val ctx: android.content.Context = org.robolectric.RuntimeEnvironment.getApplication()
    val bitmap =
      android.graphics.Bitmap.createBitmap(2, 2, android.graphics.Bitmap.Config.ARGB_8888)
    val previous = com.google.aetherux.adapter.PlatformAdapterRegistry.imageSourceResolver
    com.google.aetherux.adapter.PlatformAdapterRegistry.imageSourceResolver =
      com.google.aetherux.adapter.ImageSourceResolver { url, _ ->
        if (url == "app_icon://ICON_HOME") bitmap else null
      }
    try {
      val icon = kotlinx.coroutines.runBlocking { loadHostImageSource("app_icon://ICON_HOME", ctx) }
      assertThat(icon.bitmap).isSameInstanceAs(bitmap)
      val cdnIcon =
        kotlinx.coroutines.runBlocking {
          loadHostImageSource("https://cdn.example.com/_aether/assets/app_icon/ICON_HOME.svg", ctx)
        }
      assertThat(cdnIcon.bitmap).isSameInstanceAs(bitmap)
      // Not the host's and no drawable of that name: a failed load, not a network fetch.
      val missing =
        kotlinx.coroutines.runBlocking {
          loadHostImageSource("client_resource://no_such_drawable_xyz", ctx)
        }
      assertThat(missing.failed).isTrue()
    } finally {
      com.google.aetherux.adapter.PlatformAdapterRegistry.imageSourceResolver = previous
    }
  }

  @Test
  fun testSemanticH1IsTwiceTheInheritedFontSize() {
    // UA stylesheet for the `<h1>` web picks for SEMANTIC_TAG_H1 (html.rs L40-133): 2em bold.
    assertThat(
        semanticTypography(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_H1).fontScaleEm
      )
      .isEqualTo(2f)
    assertThat(
        semanticTypography(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_H1).fontWeight
      )
      .isEqualTo(FontWeight.Bold)
    assertThat(
        semanticTypography(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_CODE).fontFamily
      )
      .isEqualTo(FontFamily.Monospace)

    val h1 =
      uiNode("h1", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Title")
        it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_H1)
      }
    val (vp, n) = arenaNode(h1, "h1")
    assertThat(n.resolvedFontSizeSp(vp)).isEqualTo(2.em)
    assertThat(n.resolvedFontWeight(vp)).isEqualTo(FontWeight.Bold)

    // A plain TEXT has no semantic default: null means "inherit".
    val plain =
      uiNode("plain", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("body")
      }
    val (vp2, n2) = arenaNode(plain, "plain")
    assertThat(n2.resolvedFontSizeSp(vp2)).isNull()
    assertThat(n2.resolvedFontWeight(vp2)).isNull()

    // No semantic tag but `a11y_heading_level = 1` -> web still emits <h1> (html.rs L3194-3246).
    val lvl =
      uiNode("lvl1", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Title")
        it.setA11YHeadingLevel(1)
      }
    val (vp3, n3) = arenaNode(lvl, "lvl1")
    assertThat(n3.resolvedFontSizeSp(vp3)).isEqualTo(2.em)

    // A typed font_size always beats the semantic default.
    val sized =
      uiNode("h1_sized", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Title")
        it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_H1)
        it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setFontSize(dpDim(11f))))
      }
    val (vp4, n4) = arenaNode(sized, "h1_sized")
    assertThat(n4.resolvedFontSizeSp(vp4)).isEqualTo(11.sp)
  }

  @Test
  fun testTypedA11yHiddenLiveAndHeadingReachSemantics() {
    // `a11y_hidden` -> aria-hidden, `a11y_live` -> aria-live, `a11y_heading_level` -> <hN>
    // (html.rs L2791-2819 / L3194-3246).
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode("a11y_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("hidden", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("hidden")
            c.setA11YLabel("Hidden thing")
            c.setA11YHidden(true)
          }
        )
        it.addChildren(
          uiNode("live", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("live")
            c.setA11YLabel("Status")
            c.setA11YLive(com.google.aetherux.protocol.A11yLiveMode.A11Y_LIVE_POLITE)
          }
        )
        it.addChildren(
          uiNode("heading", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { c ->
            c.setTestId("heading")
            c.setTextValue("Section")
            c.setA11YHeadingLevel(2)
          }
        )
        it.addChildren(
          uiNode("expanded", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("expanded")
            c.setA11YLabel("Disclosure")
            c.setA11YExpanded(true)
          }
        )
        it.addChildren(
          uiNode("titled", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("titled")
            c.setNodeTitle("Tooltip title")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)

    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "a11y_root",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()

    composeTestRule
      .onNodeWithTag("hidden")
      .assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.HideFromAccessibility))
    composeTestRule
      .onNodeWithTag("live")
      .assert(SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite))
    composeTestRule
      .onNodeWithTag("heading")
      .assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading))
    composeTestRule
      .onNodeWithTag("expanded")
      .assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "Expanded"))
    // `node_title` (web `title="..."`) names an otherwise unlabeled element.
    composeTestRule.onNodeWithTag("titled").assert(hasContentDescription("Tooltip title"))
    // The unhidden siblings are not hidden.
    composeTestRule
      .onNodeWithTag("live")
      .assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.HideFromAccessibility))
  }

  @Test
  fun testComponentPropA11yLabelNoLongerShadowsTypedField() {
    // The `a11y-label` / `a11y-hint` component-prop fallbacks are gone: only the typed
    // `a11y_label` / `a11y_hint` fields reach the semantics tree.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode(
        "prop_only",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX,
        mapOf("a11y-label" to "Prop Label", "a11y-hint" to "Prop Hint"),
      ) {
        it.setTestId("prop_only")
      }
    applyTestScreen(viewportState, stateStore, node)
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "prop_only",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasContentDescription("Prop Label")).assertDoesNotExist()
    composeTestRule
      .onNode(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "Prop Hint"))
      .assertDoesNotExist()
    composeTestRule.onNodeWithTag("prop_only").assertExists()
  }

  @Test
  fun testLetterSpacingAndFontSizeArmsMatchWeb() {
    // `format_dimension_value` (html.rs L800-827): percentage -> `{p*100}%` of the font size
    // (em here), dp -> px (sp here). `UINode.font_size` used to be a second, untyped source
    // for this; it is now a reserved tag, so `TextStyle.font_size` is the only path.
    val emNode =
      uiNode("ls_em", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setLetterSpacing(pctDim(0.1f))))
      }
    val (vp1, n1) = arenaNode(emNode, "ls_em")
    assertThat(n1.letterSpacingSp(vp1)).isEqualTo(0.1.em)

    val spNode =
      uiNode("ls_sp", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setLetterSpacing(dpDim(2f))))
      }
    val (vp2, n2) = arenaNode(spNode, "ls_sp")
    assertThat(n2.letterSpacingSp(vp2)).isEqualTo(2.sp)

    val dpFont =
      uiNode("fs_typed", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setFontSize(dpDim(12f))))
      }
    val (vp3, n3) = arenaNode(dpFont, "fs_typed")
    assertThat(n3.fontSizeSp(vp3)).isEqualTo(12.sp)

    val pctFont =
      uiNode("fs_pct", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(layoutStyle().setTextStyle(textStyle().setFontSize(pctDim(1.5f))))
      }
    val (vp4, n4) = arenaNode(pctFont, "fs_pct")
    assertThat(n4.fontSizeSp(vp4)).isEqualTo(1.5.em)

    // No typed font size at all: the reader must report "unset" rather than
    // inventing a default, so callers can fall back to the theme.
    val noFont =
      uiNode("fs_none", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
      }
    val (vp5, n5) = arenaNode(noFont, "fs_none")
    assertThat(n5.fontSizeSp(vp5)).isNull()
  }

  @Test
  fun testGapAndMinMaxPercentageArmsAreFractions() {
    val node =
      uiNode("frac", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          layoutStyle()
            .setGap(pctDim(0.05f))
            .setMinWidth(pctDim(0.25f))
            .setMaxWidth(pctDim(0.75f))
            .setMinHeight(pctDim(0.1f))
            .setMaxHeight(pctDim(0.9f))
        )
      }
    val (vp, n) = arenaNode(node, "frac")
    assertThat(n.gapFraction(vp)).isEqualTo(0.05f)
    assertThat(n.minWidthFraction(vp)).isEqualTo(0.25f)
    assertThat(n.maxWidthFraction(vp)).isEqualTo(0.75f)
    assertThat(n.minHeightFraction(vp)).isEqualTo(0.1f)
    assertThat(n.maxHeightFraction(vp)).isEqualTo(0.9f)
  }

  @Test
  fun testDashedBorderDrawsInterruptedStroke() {
    // `border: 4px dashed red` (html.rs L2405-2411). A dashed stroke along the top edge must
    // contain BOTH red and non-red pixels; a solid one would be red all the way across.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode("dashed", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          layoutStyle()
            .setWidth(dpDim(100f))
            .setHeight(dpDim(100f))
            .setBorder(
              com.google.aetherux.protocol.BorderSide.newBuilder()
                .setWidth(4f)
                .setStyle(com.google.aetherux.protocol.BorderStyle.BORDER_STYLE_DASHED)
                .setColor(argb(0xFFFF0000L))
            )
        )
      }
    applyTestScreen(viewportState, stateStore, node)

    composeTestRule.setContent {
      Box(modifier = Modifier.size(100.dp).background(Color.White)) {
        RenderComposeNode(nodeId = "dashed", viewportState = viewportState, stateStore = stateStore)
      }
    }
    composeTestRule.waitForIdle()

    val bitmap = composeTestRule.onRoot().captureToBitmap()
    // xxhdpi: 4dp = 12px, so y = 6 is the centre of the top edge.
    var red = 0
    var notRed = 0
    for (x in 0 until minOf(bitmap.width, 300)) {
      val p = bitmap.getPixel(x, 6)
      val isRed =
        android.graphics.Color.red(p) > 200 &&
          android.graphics.Color.green(p) < 80 &&
          android.graphics.Color.blue(p) < 80
      if (isRed) red++ else notRed++
    }
    assertThat(red).isGreaterThan(0)
    assertThat(notRed).isGreaterThan(0)
    // The very first dash (3w = 36px on) starts at the top-left corner.
    val first = bitmap.getPixel(6, 6)
    assertThat(android.graphics.Color.red(first)).isGreaterThan(200)
  }

  @Test
  fun testOutlineStyleNoneIsInvisibleLikeWeb() {
    // `outline: 2px none red` paints nothing on web (html.rs L2444), so the typed outline is
    // dropped; a SOLID one with an offset is kept with its offset.
    val none =
      uiNode("ol_none", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          layoutStyle()
            .setOutline(
              com.google.aetherux.protocol.OutlineInfo.newBuilder()
                .setWidth(dpDim(2f))
                .setColor(argb(0xFFFF0000L))
            )
        )
      }
    val (vp1, n1) = arenaNode(none, "ol_none")
    assertThat(n1.outlineVal(vp1)).isNull()

    val solid =
      uiNode("ol_solid", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          layoutStyle()
            .setOutline(
              com.google.aetherux.protocol.OutlineInfo.newBuilder()
                .setWidth(dpDim(2f))
                .setStyle(com.google.aetherux.protocol.BorderStyle.BORDER_STYLE_DOTTED)
                .setOffset(dpDim(3f))
                .setColor(argb(0xFFFF0000L))
            )
        )
      }
    val (vp2, n2) = arenaNode(solid, "ol_solid")
    val o = n2.outlineVal(vp2)
    assertThat(o).isNotNull()
    assertThat(o!!.width).isEqualTo(2.dp)
    assertThat(o.offset).isEqualTo(3.dp)
    assertThat(o.styleCode).isEqualTo(3)
    assertThat(o.color).isEqualTo(Color(0xFFFF0000))
  }

  @Test
  fun testSharedElementTagRendersWithoutTransitionScope() {
    // A `shared_element_tag` outside any SharedTransitionLayout (plain RenderComposeNode) must
    // simply render; the modifier is only attached when both scopes are provided.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode("hero", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setTestId("hero")
        it.setSharedElementTag("hero-image")
        it.setLayoutStyle(layoutStyle().setWidth(dpDim(50f)).setHeight(dpDim(50f)))
      }
    applyTestScreen(viewportState, stateStore, node)
    val vp = viewportState.getRawHandle()
    assertThat(com.google.aetherux.render.upbFindById(vp, "hero").sharedElementTagStr(vp))
      .isEqualTo("hero-image")

    composeTestRule.setContent {
      RenderComposeNode(nodeId = "hero", viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithTag("hero").assertExists()
  }

  /** Renders [root] (linked as the tests link: its inline styles become its linked style). */
  private fun renderLinked(root: com.google.aetherux.protocol.UINode) {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
  }

  /**
   * An `hr` node; [style] is what the stylesheet resolves for it (the dev linker the tests use
   * links inline styles, not classes): `.ae-divider` is a 1px box filled with `--color-border`.
   */
  private fun hrNode(id: String, style: com.google.aetherux.protocol.LayoutStyle.Builder? = null) =
    uiNode(id, com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
      c.setTestId(id)
      c.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_HR)
      if (style != null) c.setLayoutStyle(style)
    }

  private val dividerColor = 0xFF336699L

  /**
   * A styled horizontal divider (`.ae-divider`) is that box: one 1dp rule spanning its container in
   * the stylesheet's colour, not a native line on top.
   */
  @Test
  fun testStyledHorizontalDividerIsOneRuleInTheBorderColour() {
    val root =
      uiNode("hr_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder().setWidth(dpDim(200f))
        )
        it.addChildren(
          hrNode(
            "divider",
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setHeight(dpDim(1f))
              .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setPercentage(1f))
              .setBackgroundColor(argb(dividerColor)),
          )
        )
      }
    renderLinked(root)
    val density = composeTestRule.density.density
    val bounds = composeTestRule.onNodeWithTag("divider").fetchSemanticsNode().boundsInRoot
    assertThat(bounds.height / density).isWithin(0.5f).of(1f)
    assertThat(bounds.width / density).isWithin(0.5f).of(200f)
    val pixels =
      composeTestRule.onNodeWithTag("divider").captureToBitmap().asImageBitmap().toPixelMap()
    // The middle row: the rule's edge rows are partly covered at a fractional density. The
    // capture's colour encoding shifts each channel slightly, so compare within a tolerance that
    // still tells the stylesheet's colour from Material's (light grey) outlineVariant.
    val expected = Color(dividerColor.toInt())
    val actual = pixels[pixels.width / 2, pixels.height / 2]
    assertThat(actual.red).isWithin(0.06f).of(expected.red)
    assertThat(actual.green).isWithin(0.06f).of(expected.green)
    assertThat(actual.blue).isWithin(0.06f).of(expected.blue)
  }

  /** A styled vertical divider (`.ae-divider-vertical`) is 1dp wide and stretches to its row. */
  @Test
  fun testStyledVerticalDividerStretchesToItsRow() {
    val root =
      uiNode("vr_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setHeight(dpDim(48f))
        )
        it.addChildren(
          uiNode("vr_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
            t.setTextValue("Left")
          }
        )
        it.addChildren(
          hrNode(
            "vdivider",
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(1f))
              .setAlignSelf(com.google.aetherux.protocol.CssAlign.CSS_ALIGN_STRETCH)
              .setBackgroundColor(argb(dividerColor)),
          )
        )
      }
    renderLinked(root)
    val density = composeTestRule.density.density
    val bounds = composeTestRule.onNodeWithTag("vdivider").fetchSemanticsNode().boundsInRoot
    assertThat(bounds.width / density).isWithin(0.5f).of(1f)
    assertThat(bounds.height / density).isWithin(0.5f).of(48f)
  }

  /** An unstyled `hr` (no stylesheet) is today's default: a 1dp rule spanning its container. */
  @Test
  fun testPlainHrIsUnchanged() {
    val root =
      uiNode("plain_hr_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder().setWidth(dpDim(120f))
        )
        it.addChildren(hrNode("plain_hr"))
      }
    renderLinked(root)
    val density = composeTestRule.density.density
    val bounds = composeTestRule.onNodeWithTag("plain_hr").fetchSemanticsNode().boundsInRoot
    assertThat(bounds.height / density).isWithin(0.5f).of(1f)
    assertThat(bounds.width / density).isWithin(0.5f).of(120f)
  }

  /**
   * An `hr` with only a size paints nothing of its own (no background, border or border side), so
   * it is not "styled": it keeps the native 1dp line, drawn along the top of its sized box rather
   * than disappearing (same test as iOS `hrIsPainted`).
   */
  @Test
  fun testSizedButUnpaintedHrKeepsTheNativeLineInsideItsBox() {
    val root =
      uiNode("sized_hr_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder().setWidth(dpDim(200f))
        )
        it.addChildren(
          hrNode(
            "sized_hr",
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(80f))
              .setHeight(dpDim(12f)),
          )
        )
      }
    renderLinked(root)
    val density = composeTestRule.density.density
    val bounds = composeTestRule.onNodeWithTag("sized_hr").fetchSemanticsNode().boundsInRoot
    assertThat(bounds.width / density).isWithin(0.5f).of(80f)
    assertThat(bounds.height / density).isWithin(0.5f).of(12f)
    val pixels =
      composeTestRule.onNodeWithTag("sized_hr").captureToBitmap().asImageBitmap().toPixelMap()
    // The line is drawn along the top but does not fill the box: the bottom row is the window
    // behind it, a different colour from the rule's.
    val top = pixels[pixels.width / 2, 0]
    val bottom = pixels[pixels.width / 2, pixels.height - 1]
    val difference =
      maxOf(
        kotlin.math.abs(top.red - bottom.red),
        kotlin.math.abs(top.green - bottom.green),
        kotlin.math.abs(top.blue - bottom.blue),
      )
    assertWithMessage("top %s vs bottom %s", top, bottom).that(difference).isGreaterThan(0.05f)
  }

  @Test
  fun testSemanticHrAndBrRenderAsVoidElements() {
    // `<hr>` / `<br>` (html.rs L95-96) render no text and no children, whatever the node type.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode("void_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("hr", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { c ->
            c.setTestId("hr")
            c.setTextValue("SHOULD NOT RENDER")
            c.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_HR)
          }
        )
        it.addChildren(
          uiNode("br", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { c ->
            c.setTestId("br")
            c.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_BR)
            c.addChildren(
              uiNode("br_child", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { g ->
                g.setTextValue("NOR THIS")
              }
            )
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "void_root",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithTag("hr").assertExists()
    composeTestRule.onNodeWithTag("br").assertExists()
    composeTestRule.onNode(hasText("SHOULD NOT RENDER")).assertDoesNotExist()
    composeTestRule.onNode(hasText("NOR THIS")).assertDoesNotExist()
    val brHeight = composeTestRule.onNodeWithTag("br").fetchSemanticsNode().size.height
    assertThat(brHeight).isGreaterThan(0)
  }

  @Test
  fun genericBoxNodeResolvesTypedLinkNavigationAndTriggersNavListener() {
    val viewportState = trustedViewportState()
    val stateStore = StateStore()

    val root =
      com.google.aetherux.protocol.UINode.newBuilder()
        .setId("clickable_box")
        .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
        .setUrl("/cards/detail_42")
        .setReplacesHistoryEntry(true)
        .setPrefetchStrategy(com.google.aetherux.protocol.PrefetchStrategy.PREFETCH_STRATEGY_HOVER)
        .setTestId("clickable_box_tag")
        .addChildren(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("box_label")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
            .setTextValue("Open Card 42")
            .build()
        )
        .build()

    applyTestScreen(viewportState, stateStore, root)

    var navigatedUrl: String? = null
    var isReplace: Boolean? = null
    val navigationListener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigatedUrl = url
          isReplace = replace
        }

        override fun onTitleChanged(title: String) {}
      }

    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "clickable_box",
        viewportState = viewportState,
        stateStore = stateStore,
        navigationListener = navigationListener,
      )
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithTag("clickable_box_tag").performClick()
    composeTestRule.waitForIdle()

    assertThat(navigatedUrl).isEqualTo("/cards/detail_42")
    assertThat(isReplace).isTrue()
  }

  @Test
  fun slice8_mediaRegistryDispatchesAllCommandsAndHandlesProtoActions() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)
    var playCount = 0
    var pauseCount = 0
    var stopCount = 0
    var lastSeek = -1.0
    var lastMuted: Boolean? = null
    var lastVolume = -1f

    com.google.aetherux.render.MediaRegistry.clear()
    com.google.aetherux.render.MediaRegistry.register(
      "video_player_1",
      com.google.aetherux.render.MediaControllerHandle(
        onPlay = { playCount++ },
        onPause = { pauseCount++ },
        onStop = { stopCount++ },
        onSeekTo = { lastSeek = it },
        onSetMuted = { lastMuted = it },
        onSetVolume = { lastVolume = it },
      ),
    )

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch("video_player_1", "MEDIA_COMMAND_PLAY")
      )
      .isTrue()
    assertThat(playCount).isEqualTo(1)

    assertThat(com.google.aetherux.render.MediaRegistry.dispatch("video_player_1", "1")).isTrue()
    assertThat(pauseCount).isEqualTo(1)

    assertThat(com.google.aetherux.render.MediaRegistry.dispatch("video_player_1", "stop")).isTrue()
    assertThat(stopCount).isEqualTo(1)

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch(
          "video_player_1",
          "seek",
          seekTimeSeconds = 42.5,
        )
      )
      .isTrue()
    assertThat(lastSeek).isEqualTo(42.5)

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch(
          "video_player_1",
          "set_muted",
          muted = true,
        )
      )
      .isTrue()
    assertThat(lastMuted).isTrue()

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch("video_player_1", "5", volume = 1.8f)
      )
      .isTrue()
    assertThat(lastVolume).isEqualTo(1.0f)

    // Test via handleProtoCommand
    val protoCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_MEDIA_CONTROL)
        .setMediaControlParams(
          com.google.aetherux.protocol.MediaControlParams.newBuilder()
            .setTargetNodeId("video_player_1")
            .setCommand(com.google.aetherux.protocol.MediaCommand.MEDIA_COMMAND_PLAY)
            .build()
        )
        .build()
    handleProtoCommand(protoCmd, stateStore, scope)
    assertThat(playCount).isEqualTo(2)

    // Test via handleProtoAction
    dispatch(
      stateStore,
      scope,
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_MEDIA_CONTROL) {
        it.setMediaControlParams(
          com.google.aetherux.protocol.MediaControlParams.newBuilder()
            .setTargetNodeId("video_player_1")
            .setCommand(com.google.aetherux.protocol.MediaCommand.MEDIA_COMMAND_PAUSE)
        )
      },
    )
    assertThat(pauseCount).isEqualTo(2)
    com.google.aetherux.render.MediaRegistry.clear()
  }

  @Test
  fun slice9_toggleClassStateKeysAndCustomDialogVisibilityAndWindowTitle() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)

    // Toggle class on and off
    val toggleAddCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_CLASS)
        .setToggleClassParams(
          com.google.aetherux.protocol.ToggleClassParams.newBuilder()
            .setTargetNodeId("card_1")
            .setClassName("highlighted")
            .setToggle(true)
            .build()
        )
        .build()
    handleProtoCommand(toggleAddCmd, stateStore, scope)

    val toggleRemoveCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_CLASS)
        .setToggleClassParams(
          com.google.aetherux.protocol.ToggleClassParams.newBuilder()
            .setTargetNodeId("card_1")
            .setClassName("static_removed")
            .setToggle(false)
            .build()
        )
        .build()
    handleProtoCommand(toggleRemoveCmd, stateStore, scope)

    // The native cascade re-merges `card_1`'s classes from these keys; Kotlin only writes them.
    assertThat(stateStore.getState("class.card_1.highlighted")).isEqualTo("true")
    assertThat(stateStore.getState("class.card_1.static_removed")).isEqualTo("false")

    // Window / Activity title via COMMAND_TYPE_SET_METADATA
    val activity =
      org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).create().get()
    val setMetaCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_METADATA)
        .setSetMetadataParams(
          com.google.aetherux.protocol.SetMetadataParams.newBuilder()
            .setTitle("Aether Dashboard")
            .build()
        )
        .build()
    val titleViewport = trustedViewportState()
    handleProtoCommand(
      setMetaCmd,
      stateStore,
      scope,
      context = activity,
      viewportState = titleViewport,
    )
    titleViewport.close()
    assertThat(stateStore.getState("sys.screen_title")).isEqualTo("Aether Dashboard")
    assertThat(activity.title.toString()).isEqualTo("Aether Dashboard")
  }

  @Test
  fun slice10_focusSelectAllAndImperativeBlurHandler() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)
    var blurredNodeId: String? = null
    com.google.aetherux.render.FocusRegistry.registerBlurHandler { id -> blurredNodeId = id }

    val focusCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FOCUS_NODE)
        .setFocusNodeParams(
          com.google.aetherux.protocol.FocusNodeParams.newBuilder()
            .setTargetNodeId("input_email")
            .setSelectAll(true)
            .build()
        )
        .build()
    handleProtoCommand(focusCmd, stateStore, scope)
    assertThat(stateStore.getState("sys.focused_node_id")).isEqualTo("input_email")
    assertThat(stateStore.getState("sys.focus.select_all")).isEqualTo("true")

    val blurCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_BLUR_NODE)
        .setBlurNodeParams(
          com.google.aetherux.protocol.BlurNodeParams.newBuilder()
            .setTargetNodeId("input_email")
            .build()
        )
        .build()
    handleProtoCommand(blurCmd, stateStore, scope)
    assertThat(blurredNodeId).isEqualTo("input_email")
    assertThat(stateStore.getState("sys.focused_node_id")).isEqualTo("")
  }

  /**
   * A developer host's origin session moves the base URL to its own server, so a relative resource
   * URL names a different server there. A cached body answers only requests that resolve to the
   * server it came from, and a session's entries go when it closes.
   */
  @Test
  fun resourceCacheServesAnEntryOnlyToTheServerItCameFrom() {
    val savedBase = RuntimeEnv.baseUrl
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)
    val viewportState = trustedViewportState()
    val host = "https://host.example"
    // `.invalid` never resolves, so the session's refetch fails fast in the background.
    val session = "http://session.invalid:8080"
    com.google.aetherux.render.ResourceCacheManager.clear()
    try {
      RuntimeEnv.baseUrl = host
      com.google.aetherux.render.ResourceCacheManager.put(
        "users",
        "/api/users",
        "application/json",
        """["host"]""".toByteArray(Charsets.UTF_8),
      )
      val fetch =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE)
          .setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("users")
              .setUrl("/api/users")
              .build()
          )
          .build()

      // In the session the same id and URL is another server's resource: not replayed.
      RuntimeEnv.baseUrl = session
      handleProtoCommand(fetch, stateStore, scope, viewportState = viewportState)
      assertThat(stateStore.getState("users")).isNull()
      assertThat(stateStore.getState("resource.users.status")).isEqualTo("loading")
      assertThat(
          com.google.aetherux.render.ResourceCacheManager.get("users")!!.answers("/api/users")
        )
        .isFalse()

      // Back on the host's server it answers again.
      RuntimeEnv.baseUrl = host
      val hostStore = StateStore()
      handleProtoCommand(fetch, hostStore, scope, viewportState = viewportState)
      assertThat(hostStore.getState("users")).isEqualTo("""["host"]""")

      // The session's own entries are dropped when it closes; the host's stay.
      com.google.aetherux.render.ResourceCacheManager.put(
        "feed",
        "/feed",
        "application/json",
        "[]".toByteArray(Charsets.UTF_8),
        resolvedUrl = "$session/feed",
      )
      com.google.aetherux.render.ResourceCacheManager.evictOrigin(session)
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("feed")).isNull()
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("users")).isNotNull()
    } finally {
      RuntimeEnv.baseUrl = savedBase
      com.google.aetherux.render.ResourceCacheManager.clear()
    }
  }

  /** A viewport given its own history records its navigations there, not in the host's. */
  @Test
  fun navigateRecordsIntoTheViewportsOwnHistory() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)
    val sessionHistory = com.google.aetherux.render.NavigationHistory()
    val viewportState = trustedViewportState().apply { navigationHistory = sessionHistory }
    com.google.aetherux.render.NavigationHistoryStack.clear()
    com.google.aetherux.render.NavigationHistoryStack.recordPush("/host")
    try {
      stateStore.setState("_aether_known_routes./one", "true")
      stateStore.setState("_aether_known_routes./two", "true")
      fun navigate(screen: String = "", delta: Int = 0) =
        handleProtoCommand(
          com.google.aetherux.protocol.Command.newBuilder()
            .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE)
            .setNavigateParams(
              com.google.aetherux.protocol.NavigateParams.newBuilder()
                .setScreenId(screen)
                .setHistoryDelta(delta)
                .build()
            )
            .build(),
          stateStore,
          scope,
          viewportState = viewportState,
        )
      navigate("/one")
      navigate("/two")
      assertThat(sessionHistory.getBackStack()).containsExactly("/one", "/two").inOrder()
      navigate(delta = -1)
      assertThat(sessionHistory.getBackStack()).containsExactly("/one")
      assertThat(com.google.aetherux.render.NavigationHistoryStack.getBackStack())
        .containsExactly("/host")
    } finally {
      com.google.aetherux.render.NavigationHistoryStack.clear()
    }
  }

  @Test
  fun slice12_resourceCacheManagerInvalidateResourcesAndForwardNavigation() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext)
    // FETCH_RESOURCE is RPC-class: with no viewport to vouch for the route the dispatcher fails
    // closed and blocks it, so this test runs on a trusted viewport like a real layout would.
    val viewportState = trustedViewportState()
    com.google.aetherux.render.ResourceCacheManager.clear()
    com.google.aetherux.render.NavigationHistoryStack.clear()

    // Seed cache and verify immediate cache hit on COMMAND_TYPE_FETCH_RESOURCE. The hit replays the
    // raw cached response through the core decoder, exactly like a network response.
    com.google.aetherux.render.ResourceCacheManager.put(
      "users_list",
      "/api/users",
      "application/json",
      """[{"id":1}]""".toByteArray(Charsets.UTF_8),
    )
    val fetchCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE)
        .setFetchResourceParams(
          com.google.aetherux.protocol.FetchResourceParams.newBuilder()
            .setResourceId("users_list")
            .setUrl("/api/users")
            .setForceRefetch(false)
            .build()
        )
        .build()
    handleProtoCommand(fetchCmd, stateStore, scope, viewportState = viewportState)
    assertThat(stateStore.getState("users_list")).isEqualTo("""[{"id":1}]""")
    assertThat(stateStore.getState("resource.users_list.data")).isEqualTo("""[{"id":1}]""")
    assertThat(stateStore.getState("resource.users_list.status")).isEqualTo("loaded")

    fun invalidate(pattern: String) =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVALIDATE_RESOURCES)
        .setInvalidateResourcesParams(
          com.google.aetherux.protocol.InvalidateResourcesParams.newBuilder()
            .setTagPattern(pattern)
            .build()
        )
        .build()

    // An untrusted route may only invalidate its own tags: no wildcard, no other route's tags, no
    // regex that widens a route-prefixed pattern.
    viewportState.isTrusted = false
    viewportState.currentRoute = "/explore/plugin"
    for (pattern in listOf("*", ".*", "users_.*", "explore_plugin|.*", "^users_.*")) {
      handleProtoCommand(invalidate(pattern), stateStore, scope, viewportState = viewportState)
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("users_list")).isNotNull()
    }
    assertThat(isUntrustedInvalidationAllowed("explore_plugin", "/explore/plugin")).isTrue()
    assertThat(isUntrustedInvalidationAllowed("explore_plugin_feed", "/explore/plugin")).isTrue()
    assertThat(isUntrustedInvalidationAllowed("route:explore_plugin_*", "/explore/plugin")).isTrue()
    assertThat(isUntrustedInvalidationAllowed("explore_plugin_feed", "/")).isFalse()
    // The prefix must end at a separator: `/explore/plugin` cannot reach `explore_plugins_*`.
    assertThat(isUntrustedInvalidationAllowed("explore_plugin*", "/explore/plugin")).isFalse()
    assertThat(isUntrustedInvalidationAllowed("explore_plugins_x", "/explore/plugin")).isFalse()
    assertThat(isUntrustedInvalidationAllowed("route:explore_plugin*", "/explore/plugin")).isFalse()
    // Patterns are anchored literal globs, so the route prefix confines the match.
    assertThat(stateStore.invalidationMatchesResource("explore_plugin_*", "explore_plugin_feed"))
      .isTrue()
    assertThat(stateStore.invalidationMatchesResource("explore_plugin_*", "x_explore_plugin_feed"))
      .isFalse()

    // A trusted route uses the same matcher: a regex is just literal text that matches nothing.
    viewportState.isTrusted = true
    handleProtoCommand(invalidate("^users_.*"), stateStore, scope, viewportState = viewportState)
    assertThat(com.google.aetherux.render.ResourceCacheManager.get("users_list")).isNotNull()
    handleProtoCommand(invalidate("users_*"), stateStore, scope, viewportState = viewportState)
    assertThat(com.google.aetherux.render.ResourceCacheManager.get("users_list")).isNull()

    // Uncached screen resources registered on a mounted UIScreen are also matched and resolved.
    val screenWithResource =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("res_screen")
        .setRoot(uiNode("res_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX))
        .addResources(
          com.google.aetherux.protocol.Resource.newBuilder()
            .setId("unseeded_profile")
            .setFetchUrl("/api/profile")
            .addTags("profile_tag")
            .build()
        )
        .build()
    applySerializedLayout(TestLinker.linked(screenWithResource), viewportState, stateStore)
    assertThat(stateStore.matchedRegisteredResourceIds("profile_*"))
      .containsExactly("unseeded_profile")
    assertThat(stateStore.resolveRegisteredResourceUrl("unseeded_profile"))
      .isEqualTo("/api/profile")

    // Protocol-relative URLs fail closed in urlSchemeOf, while colons after '/' are relative.
    assertThat(com.google.aetherux.render.urlSchemeOf("//evil.example/path")).isNull()
    assertThat(com.google.aetherux.render.urlSchemeOf("/items/id:123")).isEqualTo("")
    viewportState.close()

    // Forward history stack navigation
    var navigatedTarget: String? = null
    val navListener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigatedTarget = url
        }

        override fun onTitleChanged(title: String) {}
      }

    // Push /profile -> back -> forward
    dispatch(stateStore, scope, navigateCmd("/profile"), navigationListener = navListener)
    assertThat(navigatedTarget).isEqualTo("/profile")

    dispatch(stateStore, scope, navigateCmd(historyDelta = -1), navigationListener = navListener)
    assertThat(com.google.aetherux.render.NavigationHistoryStack.getForwardStack())
      .contains("/profile")

    navigatedTarget = null
    dispatch(stateStore, scope, navigateCmd(historyDelta = 1), navigationListener = navListener)
    assertThat(navigatedTarget).isEqualTo("/profile")
    assertThat(stateStore.getState("sys.active_route")).isEqualTo("/profile")
  }

  /**
   * Gate G4 (`no_json_test`): every source file in `client/android/compose/sdk/src` is free of
   * `org.json`, `JSONObject`, and `JSONArray`.
   */
  @Test
  fun testAndroidSdkContainsZeroOrgJsonUsage() {
    val suffix = "client/android/compose/sdk/src"
    val directCandidates = listOf(File(suffix), File("sdk/src"), File("../sdk/src"))
    val sdkRoot =
      directCandidates.firstOrNull { it.isDirectory }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isDirectory && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    assertThat(sdkRoot.exists()).isTrue()
    val ktFiles = sdkRoot.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
    assertThat(ktFiles).isNotEmpty()
    val forbidden = listOf("org." + "json", "JSON" + "Object", "JSON" + "Array")
    val violations = mutableListOf<String>()
    for (file in ktFiles) {
      val content = file.readText()
      for (token in forbidden) {
        if (content.contains(token)) {
          violations.add("${file.relativeTo(sdkRoot).path}: contains '$token'")
        }
      }
    }
    assertThat(violations).isEmpty()
  }

  /**
   * Gate G6 (`ViewportRuntimeScope` isolation): two `AetherHostState` instances with colliding node
   * IDs isolate focus, scroll, and media registries in their respective `runtimeScope`s, and
   * closing one viewport clears its registries without affecting the other.
   */
  @Test
  fun testViewportRuntimeScopeIsolatesMultiViewportRegistries() {
    val vp1 = trustedViewportState()
    val vp2 = trustedViewportState()
    var vp1MediaPlayed = 0
    var vp2MediaPlayed = 0
    var vp1BlurredTarget = ""
    var vp2BlurredTarget = ""
    val vp1ScrollState = androidx.compose.foundation.ScrollState(10)
    val vp2ScrollState = androidx.compose.foundation.ScrollState(99)

    com.google.aetherux.render.MediaRegistry.register(
      "shared_media",
      com.google.aetherux.render.MediaControllerHandle(onPlay = { vp1MediaPlayed++ }),
      vp1,
    )
    com.google.aetherux.render.MediaRegistry.register(
      "shared_media",
      com.google.aetherux.render.MediaControllerHandle(onPlay = { vp2MediaPlayed++ }),
      vp2,
    )
    ScrollRegistry.registerNodeScrollState("shared_scroll", vp1ScrollState, viewportState = vp1)
    ScrollRegistry.registerNodeScrollState("shared_scroll", vp2ScrollState, viewportState = vp2)
    FocusRegistry.registerBlurHandler(vp1) { vp1BlurredTarget = it }
    FocusRegistry.registerBlurHandler(vp2) { vp2BlurredTarget = it }

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch(
          "shared_media",
          "play",
          viewportState = vp1,
        )
      )
      .isTrue()
    assertThat(vp1MediaPlayed).isEqualTo(1)
    assertThat(vp2MediaPlayed).isEqualTo(0)

    assertThat(
        com.google.aetherux.render.MediaRegistry.dispatch(
          "shared_media",
          "play",
          viewportState = vp2,
        )
      )
      .isTrue()
    assertThat(vp1MediaPlayed).isEqualTo(1)
    assertThat(vp2MediaPlayed).isEqualTo(1)

    assertThat(ScrollRegistry.getNodeScrollTarget("shared_scroll", vp1)?.scrollState)
      .isSameInstanceAs(vp1ScrollState)
    assertThat(ScrollRegistry.getNodeScrollTarget("shared_scroll", vp2)?.scrollState)
      .isSameInstanceAs(vp2ScrollState)

    FocusRegistry.blur("shared_input", vp1)
    assertThat(vp1BlurredTarget).isEqualTo("shared_input")
    assertThat(vp2BlurredTarget).isEmpty()

    vp1.close()
    assertThat(ScrollRegistry.getNodeScrollTarget("shared_scroll", vp1)).isNull()
    assertThat(ScrollRegistry.getNodeScrollTarget("shared_scroll", vp2)?.scrollState)
      .isSameInstanceAs(vp2ScrollState)
    vp2.close()
  }

  @Test
  fun testScreenFrameRetainsOutgoingUpbTreeAcrossLayoutLoad() {
    val store = StateStore()
    val vp = trustedViewportState()
    try {
      val screenABytes =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            TestNode(
                id = "root",
                nodeType = ClientNodeType.STACK,
                children =
                  listOf(
                    TestNode(
                      id = "label_a",
                      nodeType = ClientNodeType.TEXT,
                      transientProps = mapOf("text" to "Outgoing Screen A"),
                    )
                  ),
              )
              .toUiNode()
          )
          .build()
          .toByteArray()
      val screenBBytes =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            TestNode(
                id = "root",
                nodeType = ClientNodeType.STACK,
                children =
                  listOf(
                    TestNode(
                      id = "label_b",
                      nodeType = ClientNodeType.TEXT,
                      transientProps = mapOf("text" to "Incoming Screen B"),
                    )
                  ),
              )
              .toUiNode()
          )
          .build()
          .toByteArray()

      applySerializedLayout(screenABytes, vp, store)
      val frameA =
        com.google.aetherux.render.ScreenFrame("/a", "root", "slide-left").apply {
          layoutBytes = screenABytes
        }
      val nodeA = com.google.aetherux.render.upbFindById(vp.getRawHandleOrZero(), "label_a")
      assertThat(nodeA.isValid).isTrue()

      // Retain Screen A's UPB tree before replacing the live viewport's layout with Screen B.
      frameA.retainFrom(vp)
      val snapHandle = frameA.retainedViewportHandle
      assertThat(snapHandle).isNotEqualTo(0L)
      assertThat(snapHandle).isNotEqualTo(vp.getRawHandleOrZero())

      applySerializedLayout(screenBBytes, vp, store)

      // Live viewport now serves Screen B and no longer has `label_a`.
      assertThat(com.google.aetherux.render.upbFindById(vp.getRawHandleOrZero(), "label_b").isValid)
        .isTrue()
      assertThat(com.google.aetherux.render.upbFindById(vp.getRawHandleOrZero(), "label_a").isValid)
        .isFalse()

      // Retained snapshot viewport handle still resolves Screen A's nodes, and `nodeA.id`
      // (which calls `nodeA.resolveVp()`) still maps Screen A's tree generation to `snapHandle`.
      val retainedRootA = com.google.aetherux.render.upbFindById(snapHandle, "root")
      assertThat(retainedRootA.isValid).isTrue()
      assertThat(nodeA.resolves(snapHandle)).isTrue()
      assertThat(nodeA.resolveVp()).isEqualTo(snapHandle)
      assertThat(nodeA.id).isEqualTo("label_a")
      assertThat(nodeA.componentPropOr(snapHandle, "text", "")).isEqualTo("Outgoing Screen A")

      // Releasing the retained handle unregisters that generation and frees the snapshot slot.
      frameA.releaseRetained()
      assertThat(frameA.retainedViewportHandle).isEqualTo(0L)
      assertThat(nodeA.resolveVp()).isEqualTo(0L)
      assertThat(com.google.aetherux.render.upbFindById(snapHandle, "root").isValid).isFalse()
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testM17AcceptLanguageAndRootDirectionAndDeviceLocale() {
    val store = StateStore()
    val vp = trustedViewportState()
    val sysConfig = android.content.res.Resources.getSystem().configuration
    val origSysLocales = sysConfig.locales
    val origDefaultLocales = android.os.LocaleList.getDefault()
    val origAppLocales = com.google.aetherux.render.getAppCompatApplicationLocales()
    try {
      // 1. Accept-Language header uses LocaleList.getDefault() unless AppCompatDelegate overrides
      // it.
      android.os.LocaleList.setDefault(android.os.LocaleList.forLanguageTags("ar-EG,en-US"))
      com.google.aetherux.render.setAppCompatApplicationLocales(
        LocaleListCompat.getEmptyLocaleList()
      )
      assertThat(com.google.aetherux.render.resolveAcceptLanguageHeader()).isEqualTo("ar-EG,en-US")

      com.google.aetherux.render.setAppCompatApplicationLocales(
        LocaleListCompat.forLanguageTags("fr-CA")
      )
      assertThat(com.google.aetherux.render.resolveAcceptLanguageHeader()).isEqualTo("fr-CA")

      // 2. Simulate an ar-EG system device locale even when per-app locale is overridden.
      sysConfig.setLocales(android.os.LocaleList.forLanguageTags("ar-EG"))

      val rowScreen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            TestNode(
                id = "root_row",
                nodeType = ClientNodeType.STACK,
                transientProps = mapOf("direction" to "horizontal", "width" to "300"),
                children =
                  listOf(
                    TestNode(
                      id = "item_first",
                      testId = "item_first",
                      nodeType = ClientNodeType.TEXT,
                      transientProps = mapOf("value" to "First", "width" to "80"),
                    ),
                    TestNode(
                      id = "item_second",
                      testId = "item_second",
                      nodeType = ClientNodeType.TEXT,
                      transientProps = mapOf("value" to "Second", "width" to "80"),
                    ),
                  ),
              )
              .toUiNode()
          )
          .build()

      // 2a. Older server (no locale in LayoutResponse): sys.locale falls back to sys.deviceLocale.
      val legacyResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rowScreen))
          )
          .build()
      applySerializedLayout(legacyResp.toByteArray(), vp, store)

      val englishResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rowScreen))
          )
          .setLocale("en")
          .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_LTR)
          .build()

      val arabicResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rowScreen))
          )
          .setLocale("ar")
          .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL)
          .build()

      composeTestRule.setContent {
        // Host provides Rtl (as an ar-EG device Activity would), verifying AetherHost
        // overrides LocalLayoutDirection from sys.dir rather than inheriting the host's direction.
        CompositionLocalProvider(
          androidx.compose.ui.platform.LocalLayoutDirection provides LayoutDirection.Rtl
        ) {
          AetherHost(viewportState = vp, stateStore = store)
        }
      }
      composeTestRule.waitForIdle()

      // With legacyResp (no server locale), sys.locale fell back to sys.deviceLocale ("ar-EG").
      assertThat(store.getState("sys.locale")).isEqualTo("ar-EG")
      assertThat(store.getState("sys.deviceLocale")).isEqualTo("ar-EG")

      // 2b. English-only app on an ar-EG device: server negotiates locale="en", dir=LTR.
      composeTestRule.runOnIdle { applySerializedLayout(englishResp.toByteArray(), vp, store) }
      composeTestRule.waitForIdle()

      assertThat(store.getState("sys.locale")).isEqualTo("en")
      assertThat(store.getState("sys.deviceLocale")).isEqualTo("ar-EG")
      assertThat(store.getState("sys.dir")).isEqualTo("ltr")

      val firstLtrLeft =
        composeTestRule.onNodeWithTag("item_first").fetchSemanticsNode().boundsInRoot.left
      val secondLtrLeft =
        composeTestRule.onNodeWithTag("item_second").fetchSemanticsNode().boundsInRoot.left
      assertThat(firstLtrLeft).isLessThan(secondLtrLeft)

      // 3. Arabic preference gives an RTL root.
      composeTestRule.runOnIdle { applySerializedLayout(arabicResp.toByteArray(), vp, store) }
      composeTestRule.waitForIdle()

      assertThat(store.getState("sys.locale")).isEqualTo("ar")
      assertThat(store.getState("sys.deviceLocale")).isEqualTo("ar-EG")
      assertThat(store.getState("sys.dir")).isEqualTo("rtl")

      val firstRtlLeft =
        composeTestRule.onNodeWithTag("item_first").fetchSemanticsNode().boundsInRoot.left
      val secondRtlLeft =
        composeTestRule.onNodeWithTag("item_second").fetchSemanticsNode().boundsInRoot.left
      assertThat(firstRtlLeft).isGreaterThan(secondRtlLeft)
    } finally {
      sysConfig.setLocales(origSysLocales)
      android.os.LocaleList.setDefault(origDefaultLocales)
      com.google.aetherux.render.setAppCompatApplicationLocales(origAppLocales)
      vp.close()
      store.close()
    }
  }

  @Test
  fun testGridBoxAlignItemsCenterStretchesWidthAndCentersTextHorizontallyAndVertically() {
    // `.ae-box` is a 1x1 CSS Grid (overlay.rs): `align-items: center` centers vertically while
    // `justify-items` defaults to `normal` (horizontal stretch), so a child `TEXT` with
    // `text-align: center` stretches across the box width and centers both horizontally and
    // vertically inside a circular thumb box (as in `06_gestures_animations.tsx`).
    val root =
      uiNode("thumb_circle", nt("BOX")) { box ->
        box.setTestId("thumb_circle")
        box.setLayoutStyle(
          layoutStyle()
            .setWidth(dpDim(48f))
            .setHeight(dpDim(48f))
            .setAlignItems(com.google.aetherux.protocol.CssAlign.CSS_ALIGN_CENTER)
            .setTextStyle(
              textStyle()
                .setTextAlign(com.google.aetherux.protocol.CssTextAlign.CSS_TEXT_ALIGN_CENTER)
            )
        )
        box.addChildren(
          uiNode("thumb_arrow", nt("TEXT")) { t ->
            t.setTestId("thumb_arrow")
            t.setTextValue("⇄")
            t.setLayoutStyle(
              layoutStyle()
                .setTextStyle(
                  textStyle()
                    .setFontSize(dpDim(14f))
                    .setFontWeight(700)
                    .setTextAlign(com.google.aetherux.protocol.CssTextAlign.CSS_TEXT_ALIGN_CENTER)
                )
            )
          }
        )
      }
    renderRoot(root)
    val circle = boundsOf("thumb_circle")
    val arrow = boundsOf("thumb_arrow")
    // Child TEXT stretches to the full 48dp width of the 1x1 grid BOX while centering vertically.
    assertThat(arrow.width).isWithin(1f).of(circle.width)
    val circleCenterX = (circle.left + circle.right) * 0.5f
    val arrowCenterX = (arrow.left + arrow.right) * 0.5f
    val circleCenterY = (circle.top + circle.bottom) * 0.5f
    val arrowCenterY = (arrow.top + arrow.bottom) * 0.5f
    assertThat(arrowCenterX).isWithin(1f).of(circleCenterX)
    assertThat(arrowCenterY).isWithin(2f).of(circleCenterY)
  }

  /**
   * A button's label stays on one line (the web's `button { white-space: nowrap }`): a flex row too
   * narrow for its buttons does not shrink one below its label, so the label never wraps inside the
   * button's fixed height.
   */
  @Test
  fun testButtonLabelsDoNotWrapInANarrowRow() {
    fun text(id: String) =
      uiNode(id, nt("TEXT")) { t ->
        t.setTestId(id)
        t.setTextValue("Increase yellow")
      }
    fun button(id: String, labelId: String) =
      uiNode(id, nt("BUTTON")) { b ->
        b.setTestId(id)
        b.setLayoutStyle(layoutStyle().setFlexGrow(1f))
        b.addChildren(text(labelId))
      }
    val root =
      uiNode("nowrap_root", nt("STACK")) {
        // In a row, so it is its own (one-line) width rather than stretched.
        it.addChildren(
          uiNode("reference_row", nt("STACK")) { r ->
            r.setLayoutStyle(
              layoutStyle()
                .setDirection(
                  com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                )
            )
            r.addChildren(text("reference"))
          }
        )
        it.addChildren(
          uiNode("narrow_row", nt("STACK")) { r ->
            r.setLayoutStyle(
              layoutStyle()
                .setDirection(
                  com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                )
                .setWidth(dpDim(150f))
                .setGap(dpDim(16f))
            )
            r.addChildren(button("first", "first_label"))
            r.addChildren(button("second", "second_label"))
          }
        )
      }
    renderRoot(root)
    val reference = boundsOf("reference")
    for (id in listOf("first_label", "second_label")) {
      val label = boundsOf(id)
      assertWithMessage(id).that(label.height).isWithin(1f).of(reference.height)
      assertWithMessage(id).that(label.width).isAtLeast(reference.width - 1f)
    }
  }

  /** Saturated (non-grey) pixels of [bitmap]: what an SVG's coloured shapes paint. */
  private fun saturatedPixels(bitmap: Bitmap): Int {
    var n = 0
    for (y in 0 until bitmap.height) {
      for (x in 0 until bitmap.width) {
        val c = bitmap.getPixel(x, y)
        val r = (c shr 16) and 0xFF
        val g = (c shr 8) and 0xFF
        val b = c and 0xFF
        if (maxOf(r, g, b) - minOf(r, g, b) > 80) n++
      }
    }
    return n
  }

  /** Renders the box [boxId] of Lesson 7 (an SVG in a sized card) and counts its colored pixels. */
  private fun probeGoldenSvgBox(boxId: String): Int {
    val store = StateStore()
    val vs = trustedViewportState()
    applySerializedLayout(
      TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/07_vector_canvas.pb"),
      vs,
      store,
    )
    composeTestRule.mainClock.autoAdvance = false
    composeTestRule.setContent {
      RenderComposeNode(nodeId = boxId, viewportState = vs, stateStore = store)
    }
    composeTestRule.mainClock.advanceTimeBy(200)
    return saturatedPixels(composeTestRule.onRoot().captureToBitmap())
  }

  // Lesson 7's SVGs fill and stroke with hex colors (`#3b82f6`), which the SVG compiler used to
  // read
  // as `#id` paint server references and drop, so neither drew anything on mobile.
  @Test
  fun testGoldenBarChartSvgPaints() {
    assertThat(probeGoldenSvgBox("n_nykXai")).isGreaterThan(100)
  }

  @Test
  fun testGoldenPulseSvgPaints() {
    assertThat(probeGoldenSvgBox("n_EWooal")).isGreaterThan(100)
  }

  /**
   * Lesson 13's `<ActivityIndicator size="small">` beside its label in a row. A circular progress
   * must not match the linked `progress { width: 100%; height: 8px; overflow: hidden }` rule: that
   * squeezed the label to nothing (a very tall row) and clipped the ring to an 8dp sliver.
   */
  @Test
  fun testGallerySpinnerKeepsItsRingSizeBesideItsLabel() {
    val store = StateStore()
    val vs = trustedViewportState()
    applySerializedLayout(
      TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb"),
      vs,
      store,
    )
    val rawVp = vs.getRawHandle()
    var rowId: String? = null
    fun findSpinnerRow(n: com.google.aetherux.render.UpbNode, parentId: String?) {
      if (
        n.nodeTypeVal(rawVp) == ClientNodeType.PROGRESS &&
          n.progressStyleVal(rawVp) ==
            com.google.aetherux.render.ProgressStyle.PROGRESS_STYLE_CIRCULAR
      ) {
        rowId = parentId
      }
      n.forEachChild(rawVp) { c -> findSpinnerRow(c, n.id(rawVp)) }
    }
    findSpinnerRow(com.google.aetherux.render.upbRoot(rawVp), null)
    val row = checkNotNull(rowId) { "no <ActivityIndicator> in the lesson 13 golden" }
    composeTestRule.mainClock.autoAdvance = false
    composeTestRule.setContent {
      RenderComposeNode(nodeId = row, viewportState = vs, stateStore = store)
    }
    composeTestRule.mainClock.advanceTimeBy(500)

    val ring =
      composeTestRule
        .onNode(
          SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo),
          useUnmergedTree = true,
        )
        .fetchSemanticsNode()
        .boundsInRoot
    val label =
      composeTestRule
        .onNode(hasText("Spinner (<ActivityIndicator>)"), useUnmergedTree = true)
        .fetchSemanticsNode()
        .boundsInRoot
    // `size="small"`: a 20dp ring (60px at xxhdpi), square and unclipped.
    assertThat(ring.width).isWithin(2f).of(60f)
    assertThat(ring.height).isWithin(2f).of(60f)
    // The label keeps its single line and the ring sits after it, at the row's end.
    assertThat(label.width).isGreaterThan(300f)
    assertThat(label.height).isLessThan(90f)
    assertThat(ring.left).isAtLeast(label.right)
  }

  @Test
  fun testStretchedPickerFillsContainerWidthWithoutNestedPaddingBox() {
    val root =
      uiNode("col", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            .setWidth(dpDim(240f))
        )
        it.addChildren(
          uiNode("tier_picker", nt("PICKER")) { p ->
            p.setTestId("tier_picker")
            p.setTextValue("pro")
            p.setLayoutStyle(
              layoutStyle()
                .setMinHeight(dpDim(44f))
                .setPadding(
                  com.google.aetherux.protocol.EdgeInsets.newBuilder()
                    .setLeft(dpDim(12f))
                    .setRight(dpDim(12f))
                    .setTop(dpDim(8f))
                    .setBottom(dpDim(8f))
                )
            )
            p.addSelectOptions(
              com.google.aetherux.protocol.SelectOption.newBuilder()
                .setLabel("Pro ($29/mo)")
                .setValue("pro")
            )
          }
        )
      }
    renderRoot(root)
    val buttonBounds =
      composeTestRule.onNode(hasText("Pro ($29/mo)")).fetchSemanticsNode().boundsInRoot
    val outerBounds = boundsOf("tier_picker")
    assertThat(buttonBounds.width).isWithin(1f).of(outerBounds.width)
    // `minHeight = 44dp` (132px @ xxhdpi) propagates into the Button's surface without being
    // reduced by outer box padding (which previously shrank it to 36dp = 108px).
    assertThat(buttonBounds.height).isAtLeast(132f)
  }

  @Test
  fun testRightDrawerInsideVStackAlignsToRightEdge() {
    val root =
      uiNode("page_col", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            .setWidth(dpDim(360f))
            .setHeight(dpDim(640f))
        )
        it.addChildren(
          uiNode("inspector_drawer", nt("DRAWER")) { d ->
            d.setDrawerVisibleKey("inspector_open")
            d.setDrawerDirection("right")
            d.setDrawerModal(true)
            d.setLayoutStyle(layoutStyle().setWidth(dpDim(200f)))
            d.addChildren(
              uiNode("drawer_body", nt("BOX")) { b ->
                b.setTestId("drawer_body")
                b.setLayoutStyle(layoutStyle().setWidth(dpDim(180f)).setHeight(dpDim(40f)))
              }
            )
          }
        )
      }
    val stateStore = StateStore()
    stateStore.setState("inspector_open", "true")
    val viewportState = trustedViewportState()
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = "page_col", viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    val bodyBounds = boundsOf("drawer_body")
    // A 200dp right-edge drawer in a 360dp-wide screen starts at x = 160dp (480px at xxhdpi), not
    // 0.
    assertThat(bodyBounds.left).isWithin(2f).of(480f)
  }

  @Test
  fun testRightDrawerHonorsPercentageWidth() {
    val root =
      uiNode("pct_col", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            .setWidth(dpDim(360f))
            .setHeight(dpDim(640f))
        )
        it.addChildren(
          uiNode("pct_drawer", nt("DRAWER")) { d ->
            d.setDrawerVisibleKey("pct_open")
            d.setDrawerDirection("right")
            d.setLayoutStyle(layoutStyle().setWidth(pctDim(0.5f)))
            d.addChildren(
              uiNode("pct_body", nt("BOX")) { b ->
                b.setTestId("pct_body")
                b.setLayoutStyle(layoutStyle().setWidth(dpDim(40f)).setHeight(dpDim(40f)))
              }
            )
          }
        )
      }
    val stateStore = StateStore()
    stateStore.setState("pct_open", "true")
    val viewportState = trustedViewportState()
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = "pct_col", viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    // `width: 50%` of a 360dp screen: the panel (and its first child) starts at 180dp = 540px.
    assertThat(boundsOf("pct_body").left).isWithin(2f).of(540f)
  }

  /**
   * Lesson 15's catalog row: `[column(title, row(id, badge)), spacer(flex-grow), price]`. The left
   * column is content-sized, so its block-level `row(id, badge)` child (which carries
   * `fillMaxWidth()` as a stretched item) must stretch to the column's max-content width, not to
   * the whole row: otherwise the spacer gets nothing and the price is pushed past the card edge.
   */
  @Test fun lesson15CatalogRowKeepsPriceInsideCard() = assertLesson15RowFits(dropTitle = false)

  /**
   * The same row with the title removed, so the content-sized left column holds a single stretched
   * block-level child, `row(id, badge)`: it must take its own content width too.
   */
  @Test
  fun lesson15CatalogRowWithSingleChildColumnKeepsPriceInsideCard() =
    assertLesson15RowFits(dropTitle = true)

  private fun assertLesson15RowFits(dropTitle: Boolean) {
    // Every node of the row is tagged: a test id keeps a node out of the stack flattening, so the
    // row keeps its authored shape.
    val ids =
      setOf(
        "n_TJ3vME",
        "n_WDH1b2",
        "n_iNZL6z",
        "n_EYiv26",
        "n_18BeXD",
        "n_niTYTa",
        "n_5DvsKe",
        "n_rNOcFL",
      )
    fun tag(n: com.google.aetherux.protocol.UINode): com.google.aetherux.protocol.UINode {
      val b = n.toBuilder()
      if (n.id in ids) b.setTestId(n.id)
      b.clearChildren()
      for (c in n.childrenList) {
        if (dropTitle && c.id == "n_iNZL6z") continue
        b.addChildren(tag(c))
      }
      return b.build()
    }
    val golden =
      com.google.aetherux.protocol.UIScreen.parseFrom(
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/15_async_resources.pb")
      )
    val store = StateStore()
    val vs = trustedViewportState()
    try {
      applySerializedLayout(
        golden.toBuilder().setRoot(tag(golden.root)).build().toByteArray(),
        vs,
        store,
      )
      store.applyResourceResponse(
        "inventory_items",
        "application/json",
        ("""[{"id":"item_1","title":"Coffee Maker Pro","price":"$79.99","status":"In Stock"},""" +
            """{"id":"item_2","title":"Wireless Noise-Canceling Earbuds","price":"$129.99","status":"Low Stock"}]""")
          .toByteArray(),
        true,
      )
      composeTestRule.setContent { AetherHost(viewportState = vs, stateStore = store) }
      composeTestRule.waitForIdle()
      fun laidOutBounds(id: String): List<androidx.compose.ui.geometry.Rect> =
        composeTestRule
          .onAllNodes(androidx.compose.ui.test.hasTestTag(id), useUnmergedTree = true)
          .fetchSemanticsNodes()
          .map { it.boundsInRoot }
          .filter { it.width > 0f }
          .sortedBy { it.top }
      fun allBounds(id: String): List<androidx.compose.ui.geometry.Rect> {
        val all = laidOutBounds(id)
        check(all.isNotEmpty()) { "$id has no laid-out node" }
        return all
      }
      // The rows the assertions read, each of which must be on screen (the second row only with
      // its title).
      val rowsNeeded = if (dropTitle) 1 else 2
      val checkedIds = listOf("n_TJ3vME", "n_WDH1b2", "n_EYiv26", "n_rNOcFL")
      // The catalog is below the fold: scroll the screen's ScrollView to its end. Content above it
      // can still grow after the first pass (an image or a resource settling), which moves the end:
      // scroll again until the scroll range stops changing, or the row is left cut off at the
      // viewport's bottom edge.
      val scroll = checkNotNull(ScrollRegistry.getNodeScrollTarget("n_r7TVJd", vs))
      var lastExtent = -1
      for (attempt in 0 until 10) {
        var extent = 0
        composeTestRule.runOnIdle {
          kotlinx.coroutines.runBlocking {
            scroll.scrollState?.let {
              it.scrollTo(it.maxValue)
              extent = it.maxValue
            }
            scroll.lazyListState?.let {
              it.scrollToItem(it.layoutInfo.totalItemsCount - 1)
              extent = it.layoutInfo.totalItemsCount
            }
          }
          scroll.flatListState?.scrollBy(100_000f)
        }
        composeTestRule.waitForIdle()
        // A stable range is not enough: a node above can still settle after the last pass and push
        // the rows down. Stop once the rows the assertions read are laid out on screen too.
        if (extent == lastExtent && checkedIds.all { laidOutBounds(it).size >= rowsNeeded }) break
        lastExtent = extent
      }
      val rows = allBounds("n_TJ3vME")
      val lefts = allBounds("n_WDH1b2")
      val idBadgeRows = allBounds("n_EYiv26")
      val prices = allBounds("n_rNOcFL")
      val row = rows[0]
      val left = lefts[0]
      val idBadgeRow = idBadgeRows[0]
      val price = prices[0]
      // Row 0 ("Coffee Maker Pro"): price sits inside the row, right-aligned by the spacer.
      assertThat(price.right).isWithin(2f).of(row.right)
      assertThat(price.left).isGreaterThan(left.right)
      // The left column and its stretched row are their content's width, well short of the row.
      assertThat(idBadgeRow.width).isWithin(1f).of(left.width)
      assertThat(left.width).isLessThan(row.width - price.width - 50f)

      if (!dropTitle) {
        // Row 1 ("Wireless Noise-Canceling Earbuds"): the single-line title + price + gaps exceed
        // the row width, so the left column shrinks to fit beside the nowrap price, wrapping the
        // title onto two lines and keeping "$129.99" flush inside the card.
        val titles = allBounds("n_iNZL6z")
        assertThat(prices[1].right).isWithin(2f).of(rows[1].right)
        assertThat(prices[1].left).isAtLeast(lefts[1].right)
        assertThat(titles[1].height).isGreaterThan(titles[0].height * 1.5f)
      }
    } finally {
      vs.close()
      store.close()
    }
  }
}
