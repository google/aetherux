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

package com.google.aetherux

import android.content.Intent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.ComponentSize
import com.google.aetherux.protocol.ComponentVariant
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.SemanticTag
import com.google.aetherux.protocol.UINode
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AppPolicy
import com.google.aetherux.render.CapabilityConsent
import com.google.aetherux.render.ComponentRegistry
import com.google.aetherux.render.FlatHostView
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.MediaPrewarm
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.ResolvedRoute
import com.google.aetherux.render.RouteMode
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.aetherBackdropContributor
import com.google.aetherux.render.aetherEmbeddedView
import com.google.aetherux.render.applyResolvedRoute
import com.google.aetherux.render.childCount
import com.google.aetherux.render.isStackLayout
import com.google.aetherux.render.nodeTypeVal
import com.google.aetherux.render.registryKey
import com.google.aetherux.render.renderFlags
import com.google.aetherux.render.renderFlagsNodeType
import com.google.aetherux.render.toClientNodeType
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Built-in NodeType values in the compilers' shapes (no custom_type). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryBuiltInNodeTypeTest : ComponentRegistryTestBase() {

  // --- Built-in NodeType values (the compilers' shapes: no custom_type) ----------------------

  /** [type] with [build] applied, as a stack child between the texts "Before" and "After". */
  private fun builtInInStack(
    type: NodeType,
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.UINode =
    uiNode("bi_root", NodeType.NODE_TYPE_STACK) { root ->
      root.setLayoutStyle(verticalStyle())
      root.addChildren(uiNode("bi_before", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Before") })
      root.addChildren(uiNode("bi_node", type, build = build))
      root.addChildren(uiNode("bi_after", NodeType.NODE_TYPE_TEXT) { it.setTextValue("After") })
    }

  private fun horizontalStyle(justify: com.google.aetherux.protocol.CssJustifyContent? = null) =
    com.google.aetherux.protocol.LayoutStyle.newBuilder()
      .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
      .setGap(dpValue(8f))
      .apply { if (justify != null) setJustifyContent(justify) }

  /** The box a node no builder renders shows ("Unresolved Node: ..." on a debuggable build). */
  private fun unresolvedPlaceholder() =
    composeTestRule.onNode(
      hasText("Unsupported content") or hasText("Unresolved Node", substring = true)
    )

  /** "Before" sits above "After", both shown: the built-in between them rendered in flow. */
  private fun assertRenderedBetweenBeforeAndAfter() {
    composeTestRule.onNodeWithText("Before").assertIsDisplayed()
    composeTestRule.onNodeWithText("After").assertIsDisplayed()
    assertThat(composeTestRule.onNodeWithText("Before").getBoundsInRoot().bottom)
      .isAtMost(composeTestRule.onNodeWithText("After").getBoundsInRoot().top)
  }

  @Test
  fun builtInNodeTypesMapToClientNodeTypes() {
    val expected =
      mapOf(
        NodeType.NODE_TYPE_AUDIO to com.google.aetherux.render.ClientNodeType.AUDIO,
        NodeType.NODE_TYPE_ICON to com.google.aetherux.render.ClientNodeType.ICON,
        NodeType.NODE_TYPE_SEGMENTED_CONTROL to
          com.google.aetherux.render.ClientNodeType.SEGMENTED_CONTROL,
        NodeType.NODE_TYPE_APP_BAR to com.google.aetherux.render.ClientNodeType.APP_BAR,
        NodeType.NODE_TYPE_DIALOG_ACTIONS to
          com.google.aetherux.render.ClientNodeType.DIALOG_ACTIONS,
        NodeType.NODE_TYPE_LAZY_VIEW to com.google.aetherux.render.ClientNodeType.LAZY_VIEW,
        NodeType.NODE_TYPE_ERROR_BOUNDARY to
          com.google.aetherux.render.ClientNodeType.ERROR_BOUNDARY,
        NodeType.NODE_TYPE_SCREEN to com.google.aetherux.render.ClientNodeType.SCREEN,
      )
    val root =
      uiNode("map_root", NodeType.NODE_TYPE_BOX) { r ->
        for ((type, _) in expected) r.addChildren(uiNode("map_${type.number}", type))
      }
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, StateStore(), root)
      val vp = viewportState.getRawHandle()
      for ((type, clientType) in expected) {
        assertThat(type.number.toClientNodeType()).isEqualTo(clientType)
        val n = com.google.aetherux.render.upbFindById(vp, "map_${type.number}")
        assertThat(n.isValid).isTrue()
        assertThat(n.nodeTypeVal(vp)).isEqualTo(clientType)
        // The packed render-flags type is 5 bits; types >= 33 pack as CUSTOM and resolve here.
        assertWithMessage("$type")
          .that(renderFlagsNodeType(n.renderFlags(vp), n, vp))
          .isEqualTo(clientType)
      }
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun appBarAndDialogActionsAreStackLayoutsAndEveryBuiltInHasOneRegistryKey() {
    val registry = com.google.aetherux.render.ComponentRegistry
    for (type in com.google.aetherux.render.ClientNodeType.entries) {
      val stackLike =
        type == com.google.aetherux.render.ClientNodeType.STACK ||
          type == com.google.aetherux.render.ClientNodeType.APP_BAR ||
          type == com.google.aetherux.render.ClientNodeType.DIALOG_ACTIONS
      assertWithMessage("$type").that(isStackLayout(type)).isEqualTo(stackLike)
      assertWithMessage("$type").that(type.registryKey).isEqualTo(type.name)
      // A custom_type naming a built-in resolves to nothing.
      assertWithMessage("$type").that(registry.getComponent(type.registryKey)).isNull()
    }
    assertThat(registry.get("APP_BAR")).isNotNull()
    assertThat(registry.get("DIALOG_ACTIONS")).isNotNull()
    assertThat(registry.get("AppBar")).isNull()
    assertThat(registry.get("DialogActions")).isNull()
  }

  @Test
  fun kindsInTreeCountsTypedAudioAsMedia() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_BOX) {
        it.addChildren(uiNode("a", NodeType.NODE_TYPE_AUDIO))
      }
    assertThat(kindsOf(root)).containsExactly(MediaPrewarm.Kind.MEDIA)
  }

  /** A CUSTOM node whose custom_type names a built-in is not that built-in. */
  @Test
  fun customTypeNamingABuiltInDoesNotReachItsBuilder() {
    render(
      uiNode("ct_root", NodeType.NODE_TYPE_STACK) { root ->
        root.setLayoutStyle(verticalStyle())
        root.addChildren(
          uiNode("ct_text", NodeType.NODE_TYPE_CUSTOM) {
            it.setCustomType("TEXT")
            it.setTextValue("Not a text node")
          }
        )
      }
    )
    composeTestRule.onNodeWithText("Not a text node").assertDoesNotExist()
    unresolvedPlaceholder().assertIsDisplayed()
  }

  @Test
  fun typedAudioRendersTheAudioPlayerInFlow() {
    render(builtInInStack(NodeType.NODE_TYPE_AUDIO) { it.setUrl("https://example.com/clip.mp3") })
    assertRenderedBetweenBeforeAndAfter()
    unresolvedPlaceholder().assertDoesNotExist()
  }

  @Test
  fun typedIconRendersTheIconInFlow() {
    render(builtInInStack(NodeType.NODE_TYPE_ICON) { it.setTextValue("add") })
    assertRenderedBetweenBeforeAndAfter()
    unresolvedPlaceholder().assertDoesNotExist()
  }

  /**
   * A pressable chip (a button with `.ae-chip`) keeps the chip's own size: the stylesheet's reset
   * (`height: auto; min-height: 0`, chip padding) wins over Material's 40dp minimum button height.
   * A button the stylesheet does not size keeps Material's minimum.
   */
  @Test
  fun pressableChipIsContentHeightNotAMaterialButton() {
    render(
      builtInInStack(NodeType.NODE_TYPE_BUTTON) {
        it.addClassSelectors("ae-chip")
        // What `.ae-chip` resolves to that matters here (the test linker links inline styles):
        // `min-height: 0`, chip padding, no fixed height.
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setMinHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(0f))
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dpValue(4f))
                .setBottom(dpValue(4f))
                .setLeft(dpValue(12f))
                .setRight(dpValue(12f))
            )
        )
        it.setTestId("chip")
        it.setA11YRole("button")
        it.addChildren(
          uiNode("chip_label", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Toggle") }
        )
        it.addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onClick")
            .setScriptPayload("x")
        )
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    val density = composeTestRule.density.density
    val bounds =
      composeTestRule
        .onNode(androidx.compose.ui.test.hasTestTag("chip"), useUnmergedTree = true)
        .fetchSemanticsNode()
        .boundsInRoot
    val heightDp = bounds.height / density
    assertWithMessage("chip height %sdp", heightDp).that(heightDp).isLessThan(36f)
    assertWithMessage("chip height %sdp", heightDp).that(heightDp).isGreaterThan(16f)
  }

  /**
   * A sized pressable chip (`Chip(size = Sm, onClick = …)`) keeps the chip's content height and
   * padding (`.ae-chip-sm`: 2px 8px): the button's typed-size geometry (32dp tall, 4/12 padding) is
   * only the fallback for a button no CSS sizes or pads.
   */
  @Test
  fun sizedPressableChipKeepsTheChipGeometry() {
    render(
      builtInInStack(NodeType.NODE_TYPE_BUTTON) {
        it.addClassSelectors("ae-chip")
        it.addClassSelectors("ae-chip-sm")
        it.setSize(ComponentSize.COMPONENT_SIZE_SM)
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setMinHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(0f))
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dpValue(2f))
                .setBottom(dpValue(2f))
                .setLeft(dpValue(8f))
                .setRight(dpValue(8f))
            )
        )
        it.setTestId("sized_chip")
        it.setA11YRole("button")
        it.addChildren(
          uiNode("sized_chip_label", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Sm") }
        )
        it.addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onClick")
            .setScriptPayload("x")
        )
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    val density = composeTestRule.density.density
    val heightDp =
      composeTestRule
        .onNode(androidx.compose.ui.test.hasTestTag("sized_chip"), useUnmergedTree = true)
        .fetchSemanticsNode()
        .boundsInRoot
        .height / density
    // Not the button's 32dp `.ae-button-sm` height: the label plus 2dp top and bottom.
    assertWithMessage("sized chip height %sdp", heightDp).that(heightDp).isLessThan(30f)
    assertWithMessage("sized chip height %sdp", heightDp).that(heightDp).isGreaterThan(12f)
  }

  /**
   * One cached core lookup gives the Material glyph and the table's flags: an outline alias implies
   * the outline fill, a pointing glyph mirrors in RTL, and a repeat lookup in the same token
   * generation is served from the cache.
   */
  @Test
  fun iconResolveCarriesTheTableFlags() {
    val icons = com.google.aetherux.render.SemanticIcons
    val heartOutline = icons.resolve("favorite_border")
    assertThat(heartOutline.material).isEqualTo("favorite")
    assertThat(heartOutline.impliesOutline).isTrue()
    assertThat(heartOutline.mirrorsInRtl).isFalse()
    val heart = icons.resolve("favorite")
    assertThat(heart.material).isEqualTo("favorite")
    assertThat(heart.impliesOutline).isFalse()
    val back = icons.resolve("back")
    assertThat(back.material).isEqualTo("arrow_back")
    assertThat(back.mirrorsInRtl).isTrue()
    assertThat(icons.mirrorsInRtl("  back ")).isTrue()
    assertThat(icons.resolve("back")).isSameInstanceAs(back)
    assertThat(icons.resolve("  ").material).isEmpty()
  }

  /** [SemanticIcons.ResolvedIcon] decodes the `aether_common::icons` flag bits. */
  @Test
  fun resolvedIconDecodesTheFlagBits() {
    val bits = com.google.aetherux.render.DirectJniBridge
    val both =
      com.google.aetherux.render.SemanticIcons.ResolvedIcon(
        "x",
        bits.ICON_FLAG_MIRROR_RTL or bits.ICON_FLAG_IMPLIES_OUTLINE,
      )
    assertThat(both.mirrorsInRtl).isTrue()
    assertThat(both.impliesOutline).isTrue()
    val none = com.google.aetherux.render.SemanticIcons.ResolvedIcon("x", 0)
    assertThat(none.mirrorsInRtl).isFalse()
    assertThat(none.impliesOutline).isFalse()
  }

  /** Icons in a column, each `id` with [build] applied (a column does not stretch heights). */
  private fun iconRow(
    vararg icons: Pair<String, (com.google.aetherux.protocol.UINode.Builder) -> Unit>
  ) =
    uiNode("icon_row", NodeType.NODE_TYPE_STACK) { row ->
      row.setLayoutStyle(verticalStyle())
      for ((id, build) in icons) row.addChildren(uiNode(id, NodeType.NODE_TYPE_ICON, build = build))
    }

  private fun iconTag(tag: String) =
    composeTestRule.onNode(androidx.compose.ui.test.hasTestTag(tag), useUnmergedTree = true)

  /**
   * `icon_fill` OUTLINE draws Material's outlined glyph where it differs (delete); FILLED and
   * UNSPECIFIED the baseline one.
   */
  @Test
  fun iconFillOutlinePicksTheOutlineGlyph() {
    render(
      iconRow(
        "outline" to
          {
            it
              .setTextValue("delete")
              .setIconFill(com.google.aetherux.protocol.IconFill.ICON_FILL_OUTLINE)
          },
        "filled" to
          {
            it
              .setTextValue("trash")
              .setIconFill(com.google.aetherux.protocol.IconFill.ICON_FILL_FILLED)
          },
        "plain_outline" to
          {
            it
              .setTextValue("add")
              .setIconFill(com.google.aetherux.protocol.IconFill.ICON_FILL_OUTLINE)
          },
      )
    )
    iconTag("aether_icon:delete:outline").assertExists()
    // `trash` is the SF name of the same icon: one Material glyph, the baseline path.
    iconTag("aether_icon:delete").assertExists()
    // No outline variant for `add`: the baseline path.
    iconTag("aether_icon:add").assertExists()
    assertThat(com.google.aetherux.render.SemanticIcons.resolveOutlineSvgPath("delete"))
      .isNotEqualTo(com.google.aetherux.render.SemanticIcons.resolveSvgPath("delete"))
    assertThat(com.google.aetherux.render.SemanticIcons.resolveOutlineSvgPath("add")).isNull()
    // Every catalog icon has a generated glyph (not just a hand-drawn few); outline aliases draw
    // their outline glyph, and a name outside the catalog draws none.
    assertThat(com.google.aetherux.render.SemanticIcons.resolveSvgPath("videocam")).isNotNull()
    assertThat(com.google.aetherux.render.SemanticIcons.resolveOutlineSvgPath("favorite"))
      .isNotEqualTo(com.google.aetherux.render.SemanticIcons.resolveSvgPath("favorite"))
    assertThat(com.google.aetherux.render.SemanticIcons.resolveSvgPath("not_an_icon")).isNull()
  }

  /**
   * The typed `ComponentSize` sizes an icon (XS…XL = 14/16/20/24/32 dp); an explicit width wins.
   */
  @Test
  fun iconTypedSizeSetsItsBox() {
    render(
      iconRow(
        "xl" to { it.setTextValue("add").setSize(ComponentSize.COMPONENT_SIZE_XL) },
        "xs" to { it.setTextValue("check").setSize(ComponentSize.COMPONENT_SIZE_XS) },
        "wide" to
          {
            it.setTextValue("close").setSize(ComponentSize.COMPONENT_SIZE_XS)
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(40f))
                .setHeight(dpValue(40f))
            )
          },
      )
    )
    iconTag("aether_icon:add").assertHeightIsEqualTo(32.dp)
    iconTag("aether_icon:check").assertHeightIsEqualTo(14.dp)
    iconTag("aether_icon:close").assertHeightIsEqualTo(40.dp)
  }

  /** An `sf:` name has no Material glyph: the icon draws nothing, not its name as text. */
  @Test
  fun sfIconNameDrawsNothingOnAndroid() {
    render(builtInInStack(NodeType.NODE_TYPE_ICON) { it.setTextValue("sf:heart.circle") })
    assertRenderedBetweenBeforeAndAfter()
    iconTag("aether_icon:").assertExists()
    composeTestRule.onNodeWithText("sf:heart.circle").assertDoesNotExist()
    composeTestRule.onNodeWithText("heart.circle").assertDoesNotExist()
    assertThat(com.google.aetherux.render.SemanticIcons.resolveIconName("sf:heart.circle"))
      .isEmpty()
    assertThat(com.google.aetherux.render.SemanticIcons.resolveIconName("material:star"))
      .isEqualTo("star")
  }

  /**
   * `IconBundle` glyphs render `material:<name>` and multi-color custom SVGs without text fallback.
   */
  @Test
  fun iconBundleRendersMaterialSymbolsAndCustomMultiColorSvgs() {
    val bundle =
      com.google.aetherux.protocol.IconBundle.newBuilder()
        .setBundleHash("test1234")
        .addGlyphs(
          com.google.aetherux.protocol.IconGlyph.newBuilder()
            .setName("material:rocket_launch")
            .setFill(com.google.aetherux.protocol.IconFill.ICON_FILL_FILLED)
            .addPaths(com.google.aetherux.protocol.IconPath.newBuilder().setD("M2 2L22 12L2 22Z"))
        )
        .addGlyphs(
          com.google.aetherux.protocol.IconGlyph.newBuilder()
            .setName("brand_mark")
            .setViewBox("0 0 32 32")
            .addPaths(
              com.google.aetherux.protocol.IconPath.newBuilder()
                .setD("M0 0H16V16H0Z")
                .setArgb(0xFF4285F4.toInt())
                .setEvenOdd(true)
            )
            .addPaths(
              com.google.aetherux.protocol.IconPath.newBuilder()
                .setD("M16 16H32V32H16Z")
                .setArgb(0xFF34A853.toInt())
                .setOpacity(0.8f)
            )
        )
        .build()
    try {
      assertThat(com.google.aetherux.render.SemanticIcons.loadIconBundleBytes(bundle.toByteArray()))
        .isTrue()
      render(
        iconRow(
          "rocket" to { it.setTextValue("material:rocket_launch") },
          "brand" to { it.setTextValue("app:brand_mark") },
        )
      )
      iconTag("aether_icon:rocket_launch").assertExists()
      iconTag("aether_icon:brand_mark").assertExists()
      composeTestRule.onNodeWithText("rocket_launch").assertDoesNotExist()
      composeTestRule.onNodeWithText("brand_mark").assertDoesNotExist()
      val resolvedBrand =
        com.google.aetherux.render.SemanticIcons.resolveBundleGlyph(
          "app:brand_mark",
          com.google.aetherux.render.IconFill.ICON_FILL_UNSPECIFIED,
          0,
        )
      assertThat(resolvedBrand).isNotNull()
      assertThat(resolvedBrand!!.viewBoxW).isEqualTo(32f)
      assertThat(resolvedBrand.paths).hasSize(2)
      assertThat(resolvedBrand.paths[0].evenOdd).isTrue()
      assertThat(resolvedBrand.paths[0].argb).isEqualTo(0xFF4285F4.toInt())
    } finally {
      com.google.aetherux.render.SemanticIcons.clearIconBundle()
    }
  }

  /**
   * Without core (JVM tests), a name loses its token spelling and passes through; no alias table.
   */
  @Test
  fun iconNameFallbackWithoutCoreStripsTheTokenSpelling() {
    val unresolved = com.google.aetherux.render.SemanticIcons::unresolvedIconName
    assertThat(unresolved("\$back")).isEqualTo("back")
    assertThat(unresolved("var(--sys-icon-share)")).isEqualTo("share")
    assertThat(unresolved("sys.icon.more")).isEqualTo("more")
    assertThat(unresolved("sys-icon-close")).isEqualTo("close")
    assertThat(unresolved("trash")).isEqualTo("trash")
    assertThat(unresolved("sf:heart")).isEmpty()
    assertThat(unresolved("material:star")).isEqualTo("star")
  }

  /**
   * A labelled icon is announced by its label; an unlabelled or hidden one is not announced at all,
   * not even its name.
   */
  @Test
  fun iconSemanticsAreItsLabelOrNothing() {
    render(
      iconRow(
        "labelled" to { it.setTextValue("favorite").setA11YLabel("Like") },
        "decorative" to { it.setTextValue("favorite") },
        "hidden" to { it.setTextValue("add").setA11YLabel("Add").setA11YHidden(true) },
      )
    )
    // The merged tree is what accessibility services read.
    composeTestRule.onNode(androidx.compose.ui.test.hasContentDescription("Like")).assertExists()
    composeTestRule.onNodeWithText("favorite").assertDoesNotExist()
    // A hidden icon is hidden by the generic a11y layer (`hideFromAccessibility`), label or not.
    composeTestRule
      .onNode(
        androidx.compose.ui.test.hasContentDescription("Add") and
          SemanticsMatcher.keyIsDefined(SemanticsProperties.HideFromAccessibility)
      )
      .assertExists()
  }

  /**
   * A typed SegmentedControl renders Material 3 SingleChoiceSegmentedButtonRow segments (supporting
   * both `select_options` and child segment buttons) and writes the selected value on tap.
   */
  @Test
  fun typedSegmentedControlRendersNativeSegmentsAndUpdatesState() {
    val stateStore =
      render(
        builtInInStack(NodeType.NODE_TYPE_SEGMENTED_CONTROL) {
          it.setInputStateKey("speed")
          it.setTextValue("1.0x")
          it.addSelectOptions(
            com.google.aetherux.protocol.SelectOption.newBuilder().setLabel("0.5x").setValue("0.5x")
          )
          it.addSelectOptions(
            com.google.aetherux.protocol.SelectOption.newBuilder().setLabel("1.0x").setValue("1.0x")
          )
          it.addSelectOptions(
            com.google.aetherux.protocol.SelectOption.newBuilder().setLabel("1.5x").setValue("1.5x")
          )
        }
      )
    assertRenderedBetweenBeforeAndAfter()
    unresolvedPlaceholder().assertDoesNotExist()
    composeTestRule.onNodeWithText("0.5x").assertIsDisplayed()
    composeTestRule.onNodeWithText("1.0x").assertIsDisplayed()
    composeTestRule.onNodeWithText("1.5x").assertIsDisplayed()
    composeTestRule.onNodeWithText("1.5x").performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("speed")).isEqualTo("1.5x")
  }

  @Test
  fun typedSegmentedControlSynthesizesSegmentsFromChildLabels() {
    render(
      builtInInStack(NodeType.NODE_TYPE_SEGMENTED_CONTROL) {
        it.addChildren(uiNode("seg_a", NodeType.NODE_TYPE_BUTTON) { b -> b.setTextValue("Day") })
        it.addChildren(uiNode("seg_b", NodeType.NODE_TYPE_BUTTON) { b -> b.setTextValue("Week") })
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    unresolvedPlaceholder().assertDoesNotExist()
    composeTestRule.onNodeWithText("Day").assertIsDisplayed()
    composeTestRule.onNodeWithText("Week").assertIsDisplayed()
  }

  @Test
  fun typedLazyViewShowsItsPlaceholderChildrenUntilLoaded() {
    render(
      builtInInStack(NodeType.NODE_TYPE_LAZY_VIEW) {
        it.addChildren(uiNode("lv_ph", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Loading") })
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    composeTestRule.onNodeWithText("Loading").assertIsDisplayed()
  }

  @Test
  fun typedErrorBoundaryRootShowsItsPrimaryChildrenWithoutAnError() {
    render(
      uiNode("eb_root", NodeType.NODE_TYPE_ERROR_BOUNDARY) { eb ->
        eb.addChildren(
          uiNode("eb_primary", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Primary") }
        )
        eb.addChildren(
          uiNode("eb_fallback", NodeType.NODE_TYPE_FALLBACK) { fb ->
            fb.addChildren(
              uiNode("eb_fb_text", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Oops") }
            )
          }
        )
      }
    )
    composeTestRule.onNodeWithText("Primary").assertIsDisplayed()
    composeTestRule.onNodeWithText("Oops").assertDoesNotExist()
  }

  @Test
  fun typedScreenRendersItsChildrenAndPrimaryAction() {
    render(
      uiNode("scr_root", NodeType.NODE_TYPE_SCREEN) { screen ->
        screen.putComponentProps("primaryActionLabel", lit("New Item"))
        screen.addChildren(
          uiNode("scr_body", NodeType.NODE_TYPE_STACK) { s ->
            s.setLayoutStyle(verticalStyle())
            s.addChildren(uiNode("scr_t", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Body") })
          }
        )
      }
    )
    composeTestRule.onNodeWithText("Body").assertIsDisplayed()
    composeTestRule.onNodeWithText("New Item").assertIsDisplayed()
  }

  /** APP_BAR lays its children out as the node's STACK: horizontal, in order. */
  @Test
  fun typedAppBarLaysOutItsChildrenAsAStack() {
    render(
      builtInInStack(NodeType.NODE_TYPE_APP_BAR) {
        it.setLayoutStyle(horizontalStyle())
        it.addChildren(uiNode("ab_title", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Title") })
        it.addChildren(uiNode("ab_action", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Edit") })
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    val title = composeTestRule.onNodeWithText("Title").getBoundsInRoot()
    val edit = composeTestRule.onNodeWithText("Edit").getBoundsInRoot()
    assertThat(edit.left).isAtLeast(title.right)
    assertThat(edit.top).isLessThan(title.bottom)
  }

  /** The node's own direction wins: a vertical APP_BAR stacks its children. */
  @Test
  fun typedAppBarHonoursAVerticalDirection() {
    render(
      builtInInStack(NodeType.NODE_TYPE_APP_BAR) {
        it.setLayoutStyle(verticalStyle())
        it.addChildren(uiNode("ab_title", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Title") })
        it.addChildren(
          uiNode("ab_sub", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Subtitle") }
        )
      }
    )
    val title = composeTestRule.onNodeWithText("Title").getBoundsInRoot()
    val sub = composeTestRule.onNodeWithText("Subtitle").getBoundsInRoot()
    assertThat(sub.top).isAtLeast(title.bottom)
  }

  /** APP_BAR's primary-action slot renders as the last item of the row, as on the web. */
  @Test
  fun typedAppBarRendersThePrimaryActionAfterItsChildren() {
    render(
      builtInInStack(NodeType.NODE_TYPE_APP_BAR) {
        it.setLayoutStyle(horizontalStyle())
        it.putComponentProps("primaryActionLabel", lit("New"))
        it.addChildren(uiNode("ab_title", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Title") })
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    composeTestRule.onNodeWithText("New").assertIsDisplayed()
    val title = composeTestRule.onNodeWithText("Title").getBoundsInRoot()
    val action = composeTestRule.onNodeWithText("New").getBoundsInRoot()
    assertThat(action.left).isAtLeast(title.right)
  }

  /** `<meter>` (a BOX with SemanticTag METER) renders the gauge bar, reading meter_thresholds. */
  @Test
  fun typedMeterBoxRendersAGaugeBar() {
    render(
      builtInInStack(NodeType.NODE_TYPE_BOX) {
        it.setSemanticTag(SemanticTag.SEMANTIC_TAG_METER)
        it.setA11YRole("meter")
        it.setProgressValue(70.0)
        it.setMeterThresholds(
          com.google.aetherux.protocol.MeterThresholds.newBuilder()
            .setLow(30.0)
            .setHigh(60.0)
            .setOptimum(80.0)
        )
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    composeTestRule
      .onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
      .assertIsDisplayed()
  }

  /** `<details>` / `<summary>` (BOXes with those semantic tags): the summary toggles the body. */
  @Test
  fun typedDetailsBoxTogglesItsBodyFromItsSummary() {
    render(
      builtInInStack(NodeType.NODE_TYPE_BOX) { details ->
        details.setSemanticTag(SemanticTag.SEMANTIC_TAG_DETAILS)
        details.setA11YRole("group")
        details.addChildren(
          uiNode("det_summary", NodeType.NODE_TYPE_BOX) { summary ->
            summary.setSemanticTag(SemanticTag.SEMANTIC_TAG_SUMMARY)
            summary.setA11YRole("button")
            summary.addChildren(
              uiNode("det_summary_text", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("More") }
            )
          }
        )
        details.addChildren(
          uiNode("det_body", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Hidden body") }
        )
      }
    )
    composeTestRule.onNodeWithText("More").assertIsDisplayed()
    composeTestRule.onNodeWithText("Hidden body").assertDoesNotExist()
    composeTestRule.onNodeWithText("More").performClick()
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("Hidden body").assertIsDisplayed()
  }

  private fun dialogActions(justify: com.google.aetherux.protocol.CssJustifyContent? = null) =
    builtInInStack(NodeType.NODE_TYPE_DIALOG_ACTIONS) {
      it.setLayoutStyle(horizontalStyle(justify))
      it.addChildren(
        uiNode("da_ok", NodeType.NODE_TYPE_BUTTON) { b ->
          b.setVariant(com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_PRIMARY)
          b.setTextValue("Confirm")
        }
      )
      it.addChildren(
        uiNode("da_cancel", NodeType.NODE_TYPE_BUTTON) { b ->
          b.setVariant(com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_SECONDARY)
          b.setTextValue("Cancel")
        }
      )
    }

  /**
   * DIALOG_ACTIONS is the node's plain STACK (start-aligned here), with the primary button last.
   */
  @Test
  fun typedDialogActionsIsAPlainStackWithThePrimaryButtonLast() {
    render(dialogActions())
    assertRenderedBetweenBeforeAndAfter()
    val confirm = composeTestRule.onNodeWithText("Confirm").getBoundsInRoot()
    val cancel = composeTestRule.onNodeWithText("Cancel").getBoundsInRoot()
    assertThat(confirm.left).isAtLeast(cancel.right)
    assertThat(cancel.left.value).isLessThan(24f)
  }

  /** An authored justify_content lays the row out as on any STACK. */
  @Test
  fun typedDialogActionsHonoursAnAuthoredJustifyContent() {
    render(
      dialogActions(com.google.aetherux.protocol.CssJustifyContent.CSS_JUSTIFY_CONTENT_FLEX_END)
    )
    val rootRight = composeTestRule.onRoot().getBoundsInRoot().right
    val confirm = composeTestRule.onNodeWithText("Confirm").getBoundsInRoot()
    val cancel = composeTestRule.onNodeWithText("Cancel").getBoundsInRoot()
    assertThat(confirm.left).isAtLeast(cancel.right)
    assertThat((rootRight - confirm.right).value).isLessThan(24f)
  }

  /** Inside a row, APP_BAR is sized like a STACK there: it does not take the whole row. */
  @Test
  fun typedAppBarInARowIsSizedLikeAStack() {
    render(
      uiNode("row_root", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(horizontalStyle())
        row.addChildren(
          uiNode("row_bar", NodeType.NODE_TYPE_APP_BAR) { bar ->
            bar.setLayoutStyle(horizontalStyle())
            bar.addChildren(
              uiNode("row_title", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Title") }
            )
          }
        )
        row.addChildren(uiNode("row_side", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Side") })
      }
    )
    val rootRight = composeTestRule.onRoot().getBoundsInRoot().right
    val title = composeTestRule.onNodeWithText("Title").getBoundsInRoot()
    val side = composeTestRule.onNodeWithText("Side").getBoundsInRoot()
    assertThat(side.left).isAtLeast(title.right)
    assertThat(side.right).isAtMost(rootRight)
    assertThat((side.right - side.left).value).isGreaterThan(0f)
    assertThat(side.left.value).isLessThan(rootRight.value / 2)
  }

  /** A standalone `<summary>` is a plain box (no row): its children are not laid side by side. */
  @Test
  fun typedSummaryBoxIsAPlainBox() {
    render(
      builtInInStack(NodeType.NODE_TYPE_BOX) { summary ->
        summary.setSemanticTag(SemanticTag.SEMANTIC_TAG_SUMMARY)
        summary.setA11YRole("button")
        summary.addChildren(
          uiNode("sum_a", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("First") }
        )
        summary.addChildren(
          uiNode("sum_b", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("Second") }
        )
      }
    )
    assertRenderedBetweenBeforeAndAfter()
    val first = composeTestRule.onNodeWithText("First").getBoundsInRoot()
    val second = composeTestRule.onNodeWithText("Second").getBoundsInRoot()
    assertThat(second.left).isLessThan(first.right)
  }

  /** An override under a built-in's other spelling is stored under the built-in's key. */
  @Test
  fun overrideUnderABuiltInsOtherSpellingTargetsItsKey() {
    val registry = com.google.aetherux.render.ComponentRegistry
    val defaultText = registry.get("TEXT")!!
    val custom: com.google.aetherux.render.ComposeComponentBuilder = { _, modifier, _ ->
      androidx.compose.material3.Text("Overridden text", modifier = modifier)
    }
    try {
      registry.override("Text", custom)
      assertThat(registry.get("TEXT")).isSameInstanceAs(custom)
      assertThat(registry.get("Text")).isNull()
      assertThat(registry.hasCustomOverride("TEXT")).isTrue()
      assertThat(registry.hasCustomOverride("text")).isTrue()
      assertThat(registry.builtInKeyFor("ScrollView")).isEqualTo("SCROLL_VIEW")
      assertThat(registry.builtInKeyFor("app_bar")).isEqualTo("APP_BAR")
      assertThat(registry.builtInKeyFor("RatingStars")).isEqualTo("RatingStars")
    } finally {
      registry.register("TEXT", defaultText)
    }
    assertThat(registry.hasCustomOverride("TEXT")).isFalse()
  }

  /** A native view whose name case-folds to a built-in's key never takes the built-in over. */
  @Test
  fun nativeViewNamedLikeABuiltInDoesNotOverrideIt() {
    val registry = com.google.aetherux.render.ComponentRegistry
    val defaultIcon = registry.get("ICON")!!
    com.google.aetherux.render.NativeViews.register("Icon") { _ -> }
    assertThat(registry.get("ICON")).isSameInstanceAs(defaultIcon)
    assertThat(registry.hasCustomOverride("ICON")).isFalse()
    assertThat(registry.getComponent("Icon")).isNotNull()
  }

  @Test
  fun flatScreenViewMountsEagerFlatScrollViewWhenScrollVirtualizedIsFalse() {
    val scrollId = "flat_eager_scroll_${System.nanoTime()}"
    val bindingExprA =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("row0_label_a"))
        .build()
    val bindingExprB =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("row0_label_b"))
        .build()
    val tapRow =
      uiNode("${scrollId}_tap", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(verticalStyle())
        row.addActions(typedSetState("onTap", "eager_row_tapped", "yes"))
        row.addChildren(
          uiNode("${scrollId}_tap_a", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Row 0A")
            it.addStateBindings(
              com.google.aetherux.protocol.StateBinding.newBuilder()
                .setKey("value")
                .setAst(bindingExprA)
            )
          }
        )
        row.addChildren(
          uiNode("${scrollId}_tap_b", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Row 0B")
            it.addStateBindings(
              com.google.aetherux.protocol.StateBinding.newBuilder()
                .setKey("value")
                .setAst(bindingExprB)
            )
          }
        )
      }
    val screenRoot =
      uiNode("${scrollId}_root", NodeType.NODE_TYPE_STACK) { root ->
        root.setLayoutStyle(verticalStyle())
        root.addChildren(
          uiNode("${scrollId}_header", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Header") }
        )
        root.addChildren(
          paddedPage(scrollId, rows = 39, rowHeightDp = 0f, leadingChildren = listOf(tapRow)) {
            it.setScrollVirtualized(false)
            it.setLayoutStyle(verticalStyle().setWidth(dpValue(360f)).setHeight(dpValue(400f)))
          }
        )
      }
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      stateStore.setState("row0_label_a", "Initial Row 0A")
      stateStore.setState("row0_label_b", "Initial Row 0B")
      applyTestScreen(viewportState, stateStore, screenRoot)
      composeTestRule.runOnUiThread {
        val context = RuntimeEnvironment.getApplication()
        val view = com.google.aetherux.render.FlatScreenView(context)
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        assertThat(view.lastFallbackReasons).isEqualTo(0)
        assertThat(view.isFlat).isTrue()
        val host = view.flatHostForTest!!
        val scene = host.scene!!
        assertThat(scene.hybridMountCount).isEqualTo(1)
        val mounted = host.mountView(0)
        assertThat(mounted).isInstanceOf(com.google.aetherux.render.FlatScrollView::class.java)
        val scrollView = mounted as com.google.aetherux.render.FlatScrollView
        assertThat(scrollView.eagerItemCount).isEqualTo(40)
        assertThat(scrollView.columnView.measuredHeight).isGreaterThan(scrollView.measuredHeight)
        // Layout-only measurement populates all 40 row bounds without building all 40 FlatScenes.
        assertThat(scrollView.rowSceneBuildsForTest).isLessThan(40)

        // Updating a single binding in row 0 rebuilds only row 0's scene.
        val buildsBeforeUpdate = scrollView.rowSceneBuildsForTest
        viewportState.applyStateString("row0_label_a", "Updated Row 0A")
        assertThat(scrollView.rowSceneBuildsForTest).isEqualTo(buildsBeforeUpdate + 1)

        // Updating multiple bindings in row 0 in the same batch deduplicates the row rebuild to 1.
        val buildsBeforeMultiUpdate = scrollView.rowSceneBuildsForTest
        stateStore.setState("row0_label_a", "Batch Row 0A")
        stateStore.setState("row0_label_b", "Batch Row 0B")
        viewportState.applyChangedKeys(listOf("row0_label_a", "row0_label_b"))
        assertThat(scrollView.rowSceneBuildsForTest).isEqualTo(buildsBeforeMultiUpdate + 1)

        val down =
          android.view.MotionEvent.obtain(0L, 0L, android.view.MotionEvent.ACTION_DOWN, 10f, 5f, 0)
        val up =
          android.view.MotionEvent.obtain(0L, 10L, android.view.MotionEvent.ACTION_UP, 10f, 5f, 0)
        scrollView.columnView.dispatchTouchEvent(down)
        scrollView.columnView.dispatchTouchEvent(up)
        down.recycle()
        up.recycle()
        assertThat(stateStore.getState("eager_row_tapped")).isEqualTo("yes")

        // Drawing at the top builds scenes only for visible rows; scrolling to the bottom and
        // drawing materializes the newly visible bottom rows on demand.
        val drawCanvas =
          android.graphics.Canvas(
            android.graphics.Bitmap.createBitmap(
              1080,
              1920,
              android.graphics.Bitmap.Config.ARGB_8888,
            )
          )
        view.draw(drawCanvas)
        val buildsAfterTopDraw = scrollView.rowSceneBuildsForTest
        assertThat(buildsAfterTopDraw).isGreaterThan(0)
        assertThat(buildsAfterTopDraw).isLessThan(40)
        scrollView.scrollTo(0, (scrollView.columnView.measuredHeight - 400).coerceAtLeast(0))
        view.draw(drawCanvas)
        assertThat(scrollView.rowSceneBuildsForTest).isGreaterThan(buildsAfterTopDraw)

        view.release()
        assertThat(view.childCount).isEqualTo(0)
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewReusesPooledRecyclerViewHostAndRowScenesAcrossMounts() {
    val scrollIdA = "flat_screen_pool_a_${System.nanoTime()}"
    val scrollIdB = "flat_screen_pool_b_${System.nanoTime()}"
    val storeA = StateStore()
    val vpA = AetherHostState()
    val storeB = StateStore()
    val vpB = AetherHostState()
    try {
      applyTestScreen(vpA, storeA, headerAndSizedList(scrollIdA, rows = 25))
      applyTestScreen(vpB, storeB, headerAndSizedList(scrollIdB, rows = 25))
      composeTestRule.runOnUiThread {
        val context = RuntimeEnvironment.getApplication()
        val viewA = com.google.aetherux.render.FlatScreenView(context)
        viewA.bindViewport(vpA, storeA)
        measureAndLayout(viewA)
        val hostA = viewA.flatHostForTest!!
        val listA = hostA.mountView(0) as com.google.aetherux.render.FlatRecyclerView
        assertThat(listA.childCount).isGreaterThan(0)
        val firstRowA = listA.getChildAt(0) as com.google.aetherux.render.FlatHostView
        val firstSceneA = firstRowA.scene!!
        val firstPaintOpsA = firstSceneA.paintOps
        assertThat(firstRowA.env.viewportState).isSameInstanceAs(vpA)
        assertThat(firstRowA.env.stateStore).isSameInstanceAs(storeA)

        viewA.release()

        val viewB = com.google.aetherux.render.FlatScreenView(context)
        viewB.bindViewport(vpB, storeB)
        measureAndLayout(viewB)
        val hostB = viewB.flatHostForTest!!
        val listB = hostB.mountView(0) as com.google.aetherux.render.FlatRecyclerView
        assertThat(hostB).isSameInstanceAs(hostA)
        assertThat(listB).isSameInstanceAs(listA)
        assertThat(listB.childCount).isGreaterThan(0)
        val rowViewsB = (0 until listB.childCount).map { listB.getChildAt(it) }
        assertThat(rowViewsB).contains(firstRowA)
        val reusedRow = firstRowA
        assertThat(reusedRow.env.viewportState).isSameInstanceAs(vpB)
        assertThat(reusedRow.env.stateStore).isSameInstanceAs(storeB)
        val scenesB = rowViewsB.mapNotNull {
          (it as? com.google.aetherux.render.FlatHostView)?.scene
        }
        assertThat(scenesB).contains(firstSceneA)
        assertThat(firstSceneA.paintOps).isSameInstanceAs(firstPaintOpsA)
        viewB.release()
      }
    } finally {
      vpA.close()
      storeA.close()
      vpB.close()
      storeB.close()
    }
  }

  @Test
  fun dragAndDropDispatchesEnterDropAndEndAcrossTargets() {
    val stateStore =
      render(
        uiNode("dnd_root", NodeType.NODE_TYPE_STACK) { root ->
          root.setLayoutStyle(verticalStyle().setWidth(dpValue(240f)))
          root.addChildren(
            uiNode("dnd_card_0", NodeType.NODE_TYPE_BOX) { c0 ->
              c0.setDraggable(true)
              c0.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(200f))
                  .setHeight(dpValue(60f))
              )
              c0.addActions(typedSetState("onDragStart", "dragged", "card_0"))
              c0.addActions(typedSetState("onDragEnter", "hovered", "card_0"))
              c0.addActions(typedSetState("onDrop", "droppedOn", "card_0"))
              c0.addActions(typedSetState("onDragEnd", "ended", "card_0"))
              c0.addChildren(
                uiNode("dnd_text_0", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Card Zero") }
              )
            }
          )
          root.addChildren(
            uiNode("dnd_card_1", NodeType.NODE_TYPE_BOX) { c1 ->
              c1.setDraggable(true)
              c1.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(200f))
                  .setHeight(dpValue(60f))
              )
              c1.addActions(typedSetState("onDragEnter", "hovered", "card_1"))
              c1.addActions(typedSetState("onDrop", "droppedOn", "card_1"))
              c1.addChildren(
                uiNode("dnd_text_1", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Card One") }
              )
            }
          )
        }
      )

    composeTestRule.waitForIdle()
    val card0Bounds = composeTestRule.onNodeWithText("Card Zero").getBoundsInRoot()
    val card1Bounds = composeTestRule.onNodeWithText("Card One").getBoundsInRoot()
    val dyPx = with(composeTestRule.density) { (card1Bounds.top - card0Bounds.top).toPx() }

    composeTestRule.onNodeWithText("Card Zero").performTouchInput {
      down(center)
      moveBy(androidx.compose.ui.geometry.Offset(0f, dyPx / 2f))
      moveBy(androidx.compose.ui.geometry.Offset(0f, dyPx / 2f))
      up()
    }
    composeTestRule.waitForIdle()

    assertThat(stateStore.getState("dragged")).isEqualTo("card_0")
    assertThat(stateStore.getState("hovered")).isEqualTo("card_1")
    assertThat(stateStore.getState("droppedOn")).isEqualTo("card_1")
    assertThat(stateStore.getState("ended")).isEqualTo("card_0")
  }

  @Test
  fun pointerSwipeAndDragEndDispatchDirectionalEventPayload() {
    val dirIdent =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(
          com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("\$event.direction")
        )
        .build()
    fun dirEqualsCond(expected: String, stateVal: String): com.google.aetherux.protocol.Command {
      val condExpr =
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setCallExpr(
            com.google.api.expr.v1alpha1.Expr.Call.newBuilder()
              .setFunction("_==_")
              .addArgs(dirIdent)
              .addArgs(
                com.google.api.expr.v1alpha1.Expr.newBuilder()
                  .setConstExpr(
                    com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(expected)
                  )
              )
          )
          .build()
      val setCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
          .setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("swiped")
              .setValue(lit(stateVal))
          )
          .build()
      return com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CONDITIONAL)
        .setConditionalParams(
          com.google.aetherux.protocol.ConditionalParams.newBuilder()
            .setCondition(condExpr)
            .addThenCommands(setCmd)
        )
        .build()
    }

    val stateStore =
      render(
        uiNode("swipe_root", NodeType.NODE_TYPE_STACK) { root ->
          root.setLayoutStyle(verticalStyle().setWidth(dpValue(240f)))
          root.addChildren(
            uiNode("swipe_card", NodeType.NODE_TYPE_BOX) { c ->
              c.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(200f))
                  .setHeight(dpValue(80f))
              )
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onDragEnd")
                  .addCommands(dirEqualsCond("left", "swiped_left"))
                  .addCommands(dirEqualsCond("right", "swiped_right"))
                  .build()
              )
              c.addChildren(
                uiNode("swipe_label", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Swipe Card") }
              )
            }
          )
        }
      )

    composeTestRule.waitForIdle()
    val dxPx = with(composeTestRule.density) { 80f * density }

    composeTestRule.onNodeWithText("Swipe Card").performTouchInput {
      down(center)
      moveBy(androidx.compose.ui.geometry.Offset(-dxPx, 0f))
      up()
    }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("swiped")).isEqualTo("swiped_left")

    composeTestRule.onNodeWithText("Swipe Card").performTouchInput {
      down(center)
      moveBy(androidx.compose.ui.geometry.Offset(dxPx, 0f))
      up()
    }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("swiped")).isEqualTo("swiped_right")
  }

  @Test
  fun tapCommitsTheFocusedInputAndFiresItsOnChange() {
    val stateStore =
      render(
        uiNode("root", NodeType.NODE_TYPE_STACK) { root ->
          root.addChildren(
            uiNode("url", NodeType.NODE_TYPE_INPUT) {
              it.setInputStateKey("draft")
              it.setInputSyncTrigger(
                com.google.aetherux.protocol.SyncTriggerType.SYNC_TRIGGER_TYPE_ON_COMMIT
              )
              it.addActions(typedSetState("onChange", "changed", "yes"))
            }
          )
          root.addChildren(
            uiNode("go", NodeType.NODE_TYPE_BUTTON) {
              it.setTextValue("Go")
              it.addActions(typedSetState("onTap", "tapped", "yes"))
            }
          )
        }
      )
    composeTestRule.onNode(hasSetTextAction()).performClick()
    composeTestRule.onNode(hasSetTextAction()).performTextInput("hello")
    composeTestRule.waitForIdle()
    // The field commits on blur (ON_COMMIT), and tapping a button does not blur it in Compose.
    assertThat(stateStore.getState("draft")).isNull()
    assertThat(stateStore.getState("changed")).isNull()

    composeTestRule.onNode(hasClickAction() and hasText("Go")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("draft")).isEqualTo("hello")
    assertThat(stateStore.getState("changed")).isEqualTo("yes")
    assertThat(stateStore.getState("tapped")).isEqualTo("yes")
    // The field kept focus: the commit came from the tap, not from losing focus.
    assertThat(
        composeTestRule
          .onNode(hasSetTextAction())
          .fetchSemanticsNode()
          .config[SemanticsProperties.Focused]
      )
      .isTrue()
  }

  /**
   * A layout response from [url]: [statusCode], [body], `X-Aether-Trust: [trust]`, and optional
   * [contentType].
   */
  private class FakeLayoutConnection(
    url: java.net.URL,
    private val body: ByteArray,
    private val trust: String?,
    private val statusCode: Int = 200,
    private val contentType: String? = null,
  ) : java.net.HttpURLConnection(url) {
    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy() = false

    override fun getResponseCode() = statusCode

    override fun getInputStream(): java.io.InputStream = java.io.ByteArrayInputStream(body)

    override fun getHeaderField(name: String?): String? =
      when {
        name.equals(RouteResolver.HEADER_TRUST, ignoreCase = true) -> trust
        name.equals("Content-Type", ignoreCase = true) -> contentType
        else -> null
      }
  }

  @Test
  fun serverRoutesAreTrustedOnlyWhenTheAppServerSaysSo() {
    val prevFactory = urlConnectionFactory
    try {
      for ((trust, expected) in listOf("1" to true, "0" to false, null to false)) {
        urlConnectionFactory = { url -> FakeLayoutConnection(url, byteArrayOf(1), trust) }
        val route = RouteResolver.fetch("/a", "http://app.test", null)
        assertWithMessage("X-Aether-Trust: $trust").that(route?.isTrusted).isEqualTo(expected)
      }
      urlConnectionFactory = { url -> FakeLayoutConnection(url, byteArrayOf(1), "1") }
      // The same origin spelled with its default port is still the app server.
      assertThat(RouteResolver.fetch("http://app.test:80/a", "http://app.test", null)?.isTrusted)
        .isTrue()
      // Another scheme, host or port is another origin, whatever it claims.
      for (foreign in listOf("https://app.test/a", "http://evil.test/a", "http://app.test:81/a")) {
        assertWithMessage(foreign)
          .that(RouteResolver.fetch(foreign, "http://app.test", null)?.isTrusted)
          .isFalse()
      }
      assertThat(RouteResolver.fetch("javascript:alert(1)", "http://app.test", null)).isNull()

      // Static CDN fallback: when X-Aether-Trust is absent, LayoutResponse.is_trusted is honored
      // for the app server origin, while an explicit X-Aether-Trust: 0 header still wins, and a
      // bare UIScreen (whose field 18 is prefetch_default) is never treated as trusted.
      val trustedEnvelope =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setLfh("lfh_static_cdn")
          .setIsTrusted(true)
          .build()
          .toByteArray()
      urlConnectionFactory = { url -> FakeLayoutConnection(url, trustedEnvelope, null) }
      assertThat(RouteResolver.fetch("/a", "http://app.test", null)?.isTrusted).isTrue()
      assertThat(RouteResolver.fetch("http://evil.test/a", "http://app.test", null)?.isTrusted)
        .isFalse()
      urlConnectionFactory = { url -> FakeLayoutConnection(url, trustedEnvelope, "0") }
      assertThat(RouteResolver.fetch("/a", "http://app.test", null)?.isTrusted).isFalse()

      val bareScreenWithField18 =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("screen_main")
          .setPrefetchDefault(com.google.aetherux.protocol.PrefetchStrategy.PREFETCH_STRATEGY_NONE)
          .build()
          .toByteArray()
      urlConnectionFactory = { url -> FakeLayoutConnection(url, bareScreenWithField18, null) }
      assertThat(RouteResolver.fetch("/a", "http://app.test", null)?.isTrusted).isFalse()

      // A static CDN: every route is fetched as its explicit `.pb` page, in one request (a
      // directory route as `<dir>.pb`, which the bundler writes beside `<dir>/index.pb`). A page
      // naming a `base_path` puts later routes under it.
      val staticRequests = java.util.Collections.synchronizedList(mutableListOf<String>())
      val prevBasePath = RuntimeEnv.basePath
      urlConnectionFactory = { url ->
        staticRequests.add(url.path)
        when (url.path) {
          "/jsx/01_hello_world.pb",
          "/docs.pb",
          "/site/next.pb" -> FakeLayoutConnection(url, trustedEnvelope, null)
          else -> FakeLayoutConnection(url, ByteArray(0), null, statusCode = 404)
        }
      }
      try {
        RuntimeEnv.basePath = ""
        val fileRoute = RouteResolver.fetch("/jsx/01_hello_world", "http://app.test", null)
        assertThat(fileRoute).isNotNull()
        assertThat(fileRoute?.isTrusted).isTrue()
        val dirRoute = RouteResolver.fetch("/docs", "http://app.test", null)
        assertThat(dirRoute).isNotNull()
        assertThat(dirRoute?.isTrusted).isTrue()
        assertThat(staticRequests).containsExactly("/jsx/01_hello_world.pb", "/docs.pb").inOrder()
        RuntimeEnv.basePath = "/site"
        assertThat(RouteResolver.fetch("/next", "http://app.test", null)).isNotNull()
        assertThat(staticRequests.last()).isEqualTo("/site/next.pb")
      } finally {
        RuntimeEnv.basePath = prevBasePath
      }
    } finally {
      urlConnectionFactory = prevFactory
    }
  }

  /**
   * The AetherUX landing page: its buttons navigate through the SDK's route resolution (the app
   * server here, as there is no installed copy) under each route's own trust; the URL field keeps
   * focus when `:focus` styles it; tapping Launch commits the typed URL; and a page from another
   * origin is untrusted even when it claims trust.
   */
  @Test
  fun indexLandingPageNavigatesUnderEachRoutesTrust() {
    val prevLazyMin = PerfFlags.lazyScrollMinItems
    val prevFlat = PerfFlags.flatCanvasLists
    val prevMode = RouteResolver.mode
    val prevFactory = urlConnectionFactory
    PerfFlags.lazyScrollMinItems = 1
    PerfFlags.flatCanvasLists = true
    RouteResolver.mode = RouteMode.PRODUCTION
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    vs.serverBaseUrl = "http://app.test"
    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    try {
      // Load design tokens so `:focus { color: var(--color-text) }` resolves to a non-null Color,
      // matching `MainActivity.loadBundledNativeSeed` in the real app.
      val tokens =
        com.google.aetherux.protocol.DesignTokens.newBuilder()
          .addTokens(
            com.google.aetherux.protocol.DesignToken.newBuilder()
              .setType("color")
              .setKey("color-text")
              .setStringVal("#0f172a")
          )
          .addTokens(
            com.google.aetherux.protocol.DesignToken.newBuilder()
              .setType("color")
              .setKey("color-primary")
              .setStringVal("#4f46e5")
          )
          .addTokens(
            com.google.aetherux.protocol.DesignToken.newBuilder()
              .setType("color")
              .setKey("color-surface")
              .setStringVal("#ffffff")
          )
          .build()
      com.google.aetherux.render.TokenResolver.loadBundle(tokens.toByteArray())
      val bytes = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      // Every route serves the landing page's layout; every response claims trust.
      urlConnectionFactory = { url ->
        requested.add(url.toString())
        FakeLayoutConnection(url, bytes, trust = "1")
      }
      applyResolvedRoute(
        ResolvedRoute("/index", "index", bytes, true, emptyList(), ResolvedRoute.Source.LOCAL),
        vs,
        store,
      )
      assertThat(vs.isTrusted).isTrue()
      val shownPaths = java.util.Collections.synchronizedList(mutableListOf<String>())
      composeTestRule.setContent {
        com.google.aetherux.render.AetherHost(
          viewportState = vs,
          stateStore = store,
          activePath = "/index",
          onActivePathChanged = { shownPaths.add(it) },
        )
      }
      composeTestRule.waitForIdle()
      fun idleUntil(condition: () -> Boolean) {
        composeTestRule.waitUntil(5_000) {
          Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
          condition()
        }
        composeTestRule.waitForIdle()
      }

      // 1. "Start tutorial ➔" defaults to JSX (`storage.tutorialLanguage = "jsx"`), a NAVIGATE
      // the router has no template for: resolved from the app server under its `X-Aether-Trust`.
      composeTestRule.onNodeWithText("Start tutorial ➔").performClick()
      idleUntil { shownPaths.lastOrNull() == "/jsx/00_overview_hub" }
      assertThat(requested).contains("http://app.test/jsx/00_overview_hub.pb")
      assertThat(vs.currentRoute).isEqualTo("/jsx/00_overview_hub")
      assertThat(vs.isTrusted).isTrue()

      // 2. Back returns to the landing page the host installed (the stack was seeded with it).
      composeTestRule.runOnUiThread {
        composeTestRule.activity.onBackPressedDispatcher.onBackPressed()
      }
      idleUntil { shownPaths.lastOrNull() == "/index" }
      assertThat(vs.currentRoute).isEqualTo("/index")
      assertThat(vs.isTrusted).isTrue()

      // 2b. Selecting another language in the segmented control opens that dialect's own home page
      // in place (`router.replace('/compose/index')` in apps/aetherux/src/index.tsx), resolved from
      // the app server under its trust. The fake server answers it with this same landing page.
      composeTestRule.onNodeWithText("Compose").performClick()
      idleUntil { shownPaths.lastOrNull() == "/compose/index" }
      assertThat(requested).contains("http://app.test/compose/index.pb")
      assertThat(vs.currentRoute).isEqualTo("/compose/index")
      assertThat(vs.isTrusted).isTrue()

      // 3. The URL field keeps focus once `:focus` styles it, takes the typed URL, and Launch
      // commits it before its handler reads it.
      composeTestRule.onNodeWithText("Interactive tutorial").performTouchInput {
        down(center)
        moveBy(androidx.compose.ui.geometry.Offset(0f, -900f))
        up()
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasSetTextAction()).performTouchInput {
        down(center)
        up()
      }
      composeTestRule.waitForIdle()
      assertThat(
          composeTestRule
            .onNode(hasSetTextAction())
            .fetchSemanticsNode()
            .config[SemanticsProperties.Focused]
        )
        .isTrue()
      composeTestRule.onNode(hasSetTextAction()).performTextInput("https://example.com/hello")
      composeTestRule.waitForIdle()

      // 4. With the default policy (`external_routes.allow: []`), another origin opens in the
      // system browser, not in-app.
      val app = Shadows.shadowOf(composeTestRule.activity.application)
      app.clearNextStartedActivities()
      composeTestRule.onNodeWithText("Launch ➔").performClick()
      idleUntil { app.peekNextStartedActivity() != null }
      assertThat(app.nextStartedActivity.dataString).isEqualTo("https://example.com/hello")
      assertThat(requested).doesNotContain("https://example.com/hello")
      // Launch clears the URL field (`handleLaunchUrl` in apps/aetherux/src/index.tsx).
      assertThat(
          composeTestRule
            .onNode(hasSetTextAction())
            .fetchSemanticsNode()
            .config[SemanticsProperties.EditableText]
            .text
        )
        .isEmpty()

      // 5. Allowed in-app (`allow: ["https://example.com"]`), Launch reads the committed URL and
      // shows it in place, untrusted though its response claims trust.
      RouteResolver.appPolicy = AppPolicy(false, false, listOf("https://example.com"))
      composeTestRule.onNode(hasSetTextAction()).performTouchInput {
        down(center)
        up()
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasSetTextAction()).performTextInput("https://example.com/hello")
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("Launch ➔").performClick()
      idleUntil { shownPaths.lastOrNull() == "https://example.com/hello" }
      assertThat(requested).contains("https://example.com/hello")
      assertThat(vs.isTrusted).isFalse()
    } finally {
      urlConnectionFactory = prevFactory
      RouteResolver.mode = prevMode
      RouteResolver.appPolicy = AppPolicy.CLOSED
      vs.close()
      PerfFlags.lazyScrollMinItems = prevLazyMin
      PerfFlags.flatCanvasLists = prevFlat
    }
  }

  /**
   * Protobuf bytes for a `ProtoRepositoryBundle` holding [layouts] (route to tree), all trusted.
   */
  private fun installedBundle(layouts: Map<String, ByteArray>): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    fun varint(v: Long) {
      var x = v
      while (x and 0x7FL.inv() != 0L) {
        out.write(((x and 0x7F) or 0x80).toInt())
        x = x ushr 7
      }
      out.write(x.toInt())
    }
    fun bytesField(field: Int, bytes: ByteArray) {
      varint(((field shl 3) or 2).toLong())
      varint(bytes.size.toLong())
      out.write(bytes)
    }
    fun nested(build: () -> Unit): ByteArray {
      val saved = out.toByteArray()
      out.reset()
      build()
      val inner = out.toByteArray()
      out.reset()
      out.write(saved)
      return inner
    }
    bytesField(1, "installed".toByteArray())
    for ((route, tree) in layouts) {
      val template = nested {
        bytesField(1, "lfh_${route.replace('/', '_')}".toByteArray())
        bytesField(3, tree)
        varint((8 shl 3).toLong())
        varint(1)
      }
      val entry = nested {
        bytesField(1, route.toByteArray())
        bytesField(2, template)
      }
      bytesField(4, entry)
    }
    return out.toByteArray()
  }

  /**
   * The AetherUX app as it ships: routes installed from its bundle, a dev build (server first), and
   * a dev server it cannot reach. Its buttons still navigate, to the installed copies.
   */
  @Test
  fun installedRoutesNavigateWhenTheDevServerIsUnreachable() {
    val prevLazyMin = PerfFlags.lazyScrollMinItems
    val prevFlat = PerfFlags.flatCanvasLists
    val prevMode = RouteResolver.mode
    val prevFactory = urlConnectionFactory
    PerfFlags.lazyScrollMinItems = 1
    PerfFlags.flatCanvasLists = true
    RouteResolver.mode = RouteMode.DEV
    val context =
      androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
    val cache = LayoutCache().apply { initialize(context) }
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    vs.serverBaseUrl = "http://unreachable.test:8080"
    try {
      val index = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      val hub =
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb")
      com.google.aetherux.render.aetheruxClientIngestDeltaBundle(
        installedBundle(mapOf("index" to index, "jsx/00_overview_hub" to hub)),
        cache,
      )
      urlConnectionFactory = { url -> throw java.net.ConnectException("Failed to connect to $url") }
      val installed = RouteResolver.resolveLocal("/", cache)
      assertThat(installed).isNotNull()
      applyResolvedRoute(installed!!, vs, store, cache)
      assertThat(vs.isTrusted).isTrue()
      composeTestRule.setContent {
        com.google.aetherux.render.AetherHost(
          viewportState = vs,
          stateStore = store,
          layoutCache = cache,
          activePath = "/",
        )
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("Start tutorial ➔").performClick()
      // The route the viewport shows; the host's path callback is not what this covers.
      composeTestRule.waitUntil(15_000) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        vs.currentRoute == "/jsx/00_overview_hub" &&
          composeTestRule
            .onAllNodes(androidx.compose.ui.test.hasText("Tutorial overview"))
            .fetchSemanticsNodes()
            .isNotEmpty()
      }
      assertThat(vs.currentRoute).isEqualTo("/jsx/00_overview_hub")
      assertThat(vs.isTrusted).isTrue()

      // The hub's logo links home (`router.push('/')` on the row around it): the installed copy,
      // again offline. The logo image's own `url` is its source, not a link to follow. The logo
      // has no semantics of its own, so the tap lands left of the label beside it.
      val label =
        composeTestRule
          .onAllNodes(androidx.compose.ui.test.hasText("Tutorial overview"))
          .onFirst()
          .fetchSemanticsNode()
          .boundsInRoot
      composeTestRule.onRoot().performTouchInput {
        click(androidx.compose.ui.geometry.Offset(label.left / 2f, label.center.y))
      }
      try {
        composeTestRule.waitUntil(15_000) {
          Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
          vs.currentRoute == "/"
        }
      } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
        throw AssertionError(
          "Not home: currentRoute=${vs.currentRoute} local=${RouteResolver.resolveLocal("/", cache)?.routeKey}",
          e,
        )
      }
      assertThat(vs.isTrusted).isTrue()
    } finally {
      urlConnectionFactory = prevFactory
      RouteResolver.mode = prevMode
      vs.close()
      cache.close()
      PerfFlags.lazyScrollMinItems = prevLazyMin
      PerfFlags.flatCanvasLists = prevFlat
    }
  }

  /**
   * A screen the router shows from a template nothing vouched for (registered without trust, and
   * pushed without a navigation that resolved it) runs untrusted, not under the trust of the screen
   * it replaces.
   */
  @Test
  fun aRouterTemplateWithoutTrustRunsUntrusted() {
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    try {
      val index = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      val hub =
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb")
      applyResolvedRoute(
        ResolvedRoute("/", "index", index, true, emptyList(), ResolvedRoute.Source.LOCAL),
        vs,
        store,
      )
      assertThat(vs.isTrusted).isTrue()
      // Queued before the canvas starts, which applies what the router already holds.
      val router = vs.getOrCreateEngine(store, null).getRouter()
      router.registerRoute("/unvouched", hub)
      router.seedRoot("/")
      router.push("/unvouched", emptyList())
      composeTestRule.setContent {
        com.google.aetherux.render.AetherHost(
          viewportState = vs,
          stateStore = store,
          activePath = "/",
        )
      }
      composeTestRule.waitUntil(15_000) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        vs.currentRoute == "/unvouched"
      }
      assertThat(vs.isTrusted).isFalse()
    } finally {
      vs.close()
    }
  }

  /**
   * A route shown from the layout navigation resolved for it keeps that trust when the router shows
   * it again from the template it kept (a later visit, or a script's `router.push`).
   */
  @Test
  fun aResolvedRouteKeepsItsTrustWhenShownAgainFromItsTemplate() {
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    try {
      val index = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      val hub =
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb")
      applyResolvedRoute(
        ResolvedRoute("/", "index", index, true, emptyList(), ResolvedRoute.Source.LOCAL),
        vs,
        store,
      )
      // Queued before the canvas starts, which applies what the router already holds, in order.
      val router = vs.getOrCreateEngine(store, null).getRouter()
      router.seedRoot("/")
      router.pushLayout("/hub", hub, trust = AetherHostState.RouteTrust(true, emptyList(), "/hub"))
      router.registerRoute("/unvouched", index)
      router.push("/unvouched", emptyList())
      router.push("/hub", emptyList())
      composeTestRule.setContent {
        com.google.aetherux.render.AetherHost(
          viewportState = vs,
          stateStore = store,
          activePath = "/",
        )
      }
      composeTestRule.waitUntil(15_000) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        vs.currentRoute == "/hub"
      }
      assertThat(vs.isTrusted).isTrue()
    } finally {
      vs.close()
    }
  }

  /**
   * Tappable rows and cards are visible to accessibility services: one node each with a click
   * action that runs what a touch runs, so TalkBack can find and activate them.
   */
  @Test
  fun tappableNodesAreActivatableByAccessibilityServices() {
    val prevMode = RouteResolver.mode
    val prevFactory = urlConnectionFactory
    RouteResolver.mode = RouteMode.PRODUCTION
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    vs.serverBaseUrl = "http://app.test"
    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    try {
      val hub =
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb")
      urlConnectionFactory = { url ->
        requested.add(url.toString())
        FakeLayoutConnection(url, hub, trust = "1")
      }
      applyResolvedRoute(
        ResolvedRoute(
          "/jsx/00_overview_hub",
          "jsx/00_overview_hub",
          hub,
          true,
          emptyList(),
          ResolvedRoute.Source.LOCAL,
        ),
        vs,
        store,
      )
      composeTestRule.setContent {
        com.google.aetherux.render.AetherHost(
          viewportState = vs,
          stateStore = store,
          activePath = "/jsx/00_overview_hub",
        )
      }
      composeTestRule.waitForIdle()

      // Each card is one clickable node that reads its title and summary.
      composeTestRule
        .onNode(
          androidx.compose.ui.test.hasClickAction() and
            androidx.compose.ui.test.hasText("1. Layout and primitives", substring = true)
        )
        .assertExists()
      // The logo row: clickable, named by the logo's alt text; activating it goes home.
      composeTestRule
        .onNode(
          androidx.compose.ui.test.hasClickAction() and
            androidx.compose.ui.test.hasContentDescription("AetherUX")
        )
        .performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick)
      composeTestRule.waitUntil(15_000) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        // The route's explicit `.pb` page: `/` is `index.pb`.
        requested.contains("http://app.test/index.pb")
      }
    } finally {
      urlConnectionFactory = prevFactory
      RouteResolver.mode = prevMode
      vs.close()
    }
  }

  @Test
  fun aDeveloperHostHandsOtherOriginsToTheHost() {
    val prevPolicy = RouteResolver.appPolicy
    val prevFactory = urlConnectionFactory
    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    urlConnectionFactory = { url ->
      requested.add(url.toString())
      FakeLayoutConnection(url, byteArrayOf(1), "1")
    }
    RouteResolver.appPolicy = AppPolicy(true, true, listOf("*"))
    val opened = mutableListOf<String>()
    try {
      val stateStore =
        render(
          uiNode("open", NodeType.NODE_TYPE_BUTTON) {
            it.setTextValue("Open")
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onTap")
                .addCommands(
                  com.google.aetherux.protocol.Command.newBuilder()
                    .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE)
                    .setNavigateParams(
                      com.google.aetherux.protocol.NavigateParams.newBuilder()
                        .setScreenId("http://192.168.1.20:8080/index")
                    )
                )
            )
          },
          navigationListener =
            object : NavigationListener {
              override fun onNavigate(url: String, replace: Boolean) {}

              override fun onOpenOrigin(url: String): Boolean {
                opened.add(url)
                return true
              }
            },
          trusted = true,
        )
      assertThat(stateStore).isNotNull()
      composeTestRule.onNode(hasClickAction() and hasText("Open")).performClick()
      composeTestRule.waitForIdle()
      assertThat(opened).containsExactly("http://192.168.1.20:8080/index")
      // The host opens it in a session of its own; nothing loaded it here.
      assertThat(requested).isEmpty()
    } finally {
      RouteResolver.appPolicy = prevPolicy
      urlConnectionFactory = prevFactory
    }
  }

  /**
   * A per-origin URL no host opens leaves the app: shown in place it would share this app's screen,
   * styles, history and caches.
   */
  @Test
  fun aPerOriginUrlTheHostDeclinesGoesToTheSystemBrowser() =
    assertPerOriginUrlLeavesTheApp(
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {}

        override fun onOpenOrigin(url: String): Boolean = false
      }
    )

  /** The same for a host that doesn't implement `onOpenOrigin` at all. */
  @Test
  fun aPerOriginUrlWithoutAnOriginHookGoesToTheSystemBrowser() =
    assertPerOriginUrlLeavesTheApp(
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {}
      }
    )

  private fun assertPerOriginUrlLeavesTheApp(listener: NavigationListener) {
    val prevPolicy = RouteResolver.appPolicy
    val prevFactory = urlConnectionFactory
    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    urlConnectionFactory = { url ->
      requested.add(url.toString())
      FakeLayoutConnection(url, byteArrayOf(1), "1")
    }
    RouteResolver.appPolicy = AppPolicy(true, true, listOf("*"))
    val app =
      androidx.test.core.app.ApplicationProvider.getApplicationContext<android.app.Application>()
    try {
      render(
        uiNode("open", NodeType.NODE_TYPE_BUTTON) {
          it.setTextValue("Open")
          it.addActions(
            com.google.aetherux.protocol.Action.newBuilder()
              .setTrigger("onTap")
              .addCommands(
                com.google.aetherux.protocol.Command.newBuilder()
                  .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE)
                  .setNavigateParams(
                    com.google.aetherux.protocol.NavigateParams.newBuilder()
                      .setScreenId("http://192.168.1.20:8080/index")
                  )
              )
          )
        },
        navigationListener = listener,
        trusted = true,
      )
      Shadows.shadowOf(app).clearNextStartedActivities()
      composeTestRule.onNode(hasClickAction() and hasText("Open")).performClick()
      composeTestRule.waitForIdle()
      val started = Shadows.shadowOf(app).nextStartedActivity
      assertThat(started?.action).isEqualTo(android.content.Intent.ACTION_VIEW)
      assertThat(started?.data?.toString()).isEqualTo("http://192.168.1.20:8080/index")
      // Nothing loaded it in place.
      assertThat(requested).isEmpty()
    } finally {
      RouteResolver.appPolicy = prevPolicy
      urlConnectionFactory = prevFactory
    }
  }

  @Test
  fun anOriginSessionAsksBeforeSensitiveCapabilities() {
    val vs = AetherHostState()
    try {
      fun outcome(): String {
        var result = "pending"
        vs.withCapabilityConsent(
          CapabilityConsent.CAPABILITY_CAMERA,
          denied = { result = "denied" },
          granted = { result = "granted" },
        )
        return result
      }
      // The host's own routes: no prompt.
      assertThat(outcome()).isEqualTo("granted")
      // A session's app with nobody to ask: refused.
      vs.sessionOrigin = "http://192.168.1.20:8080"
      assertThat(outcome()).isEqualTo("denied")
      // The developer decides, per origin and capability.
      val asked = mutableListOf<String>()
      var allow = false
      vs.capabilityConsent = CapabilityConsent { origin, capability, onResult ->
        asked.add("$origin $capability")
        onResult(allow)
      }
      assertThat(outcome()).isEqualTo("denied")
      allow = true
      assertThat(outcome()).isEqualTo("granted")
      assertThat(asked)
        .containsExactly("http://192.168.1.20:8080 camera", "http://192.168.1.20:8080 camera")
    } finally {
      vs.close()
    }
  }

  @Test
  fun aSessionOpenedUntrustedKeepsEveryRouteUntrusted() {
    val vs = AetherHostState()
    val store = StateStore()
    vs.setStateStore(store)
    try {
      val bytes = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      val trusted =
        ResolvedRoute("/index", "/index", bytes, true, emptyList(), ResolvedRoute.Source.SERVER)
      applyResolvedRoute(trusted, vs, store)
      assertThat(vs.isTrusted).isTrue()
      vs.trustCeiling = false
      applyResolvedRoute(trusted, vs, store)
      assertThat(vs.isTrusted).isFalse()
    } finally {
      vs.close()
    }
  }

  @Test
  fun applyResolvedRouteIsolatesUntrustedInitialEntitiesEvenBeforeSetStateStore() {
    val entityType = "android_trust_order_prod"
    fun routeBytes(rootId: String, entityId: String, price: String?): ByteArray {
      val root =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId(rootId)
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .build()
      val binding =
        com.google.aetherux.protocol.EntityBinding.newBuilder()
          .setStateKey("entities.prod")
          .setEntityType(entityType)
          .setEntityIdExpr(
            com.google.api.expr.v1alpha1.Expr.newBuilder()
              .setConstExpr(
                com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(entityId)
              )
          )
          .build()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("screen_$rootId")
          .setRoot(root)
          .addEntityBindings(binding)
          .build()
      val resp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(screen.toByteString())
      if (price != null) {
        val entOp =
          com.google.aetherux.protocol.StatePatchOperation.newBuilder()
            .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
            .setEntityType(entityType)
            .setEntityId(entityId)
            .putEntityProperties(
              "price",
              com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(price).build(),
            )
            .build()
        val delta = com.google.aetherux.protocol.StateDelta.newBuilder().addOperations(entOp).build()
        resp.setInitialEntities(delta.toByteString())
      }
      return resp.build().toByteArray()
    }

    val hostVp = AetherHostState()
    val hostStore = StateStore()
    val untrustedVp = AetherHostState()
    val untrustedStore = StateStore()
    // Deliberately omit `untrustedVp.setStateStore(untrustedStore)` to prove `applyResolvedRoute`
    // pushes trust to `stateStore` before `applySerializedLayout`.
    try {
      applyResolvedRoute(
        ResolvedRoute(
          "/trusted",
          "/trusted",
          routeBytes("host_seed", "sku_1", "$10"),
          true,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        ),
        hostVp,
        hostStore,
      )
      assertThat(hostStore.getState("entities.prod.price")).isEqualTo("$10")

      // Untrusted route with no initial_entities must not read the host arena's entity.
      applyResolvedRoute(
        ResolvedRoute(
          "/untrusted-read",
          "/untrusted-read",
          routeBytes("untrusted_read", "sku_1", null),
          false,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        ),
        untrustedVp,
        untrustedStore,
      )
      assertThat(untrustedStore.getState("entities.prod.price")).isNull()

      // Untrusted route with initial_entities under the same id must not overwrite the host arena.
      applyResolvedRoute(
        ResolvedRoute(
          "/untrusted-write",
          "/untrusted-write",
          routeBytes("untrusted_write", "sku_1", "$999"),
          false,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        ),
        untrustedVp,
        untrustedStore,
      )
      assertThat(untrustedStore.getState("entities.prod.price")).isEqualTo("$999")

      // Re-reading on a trusted host route sees "$10" untouched.
      applyResolvedRoute(
        ResolvedRoute(
          "/trusted-check",
          "/trusted-check",
          routeBytes("host_check", "sku_1", null),
          true,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        ),
        hostVp,
        hostStore,
      )
      assertThat(hostStore.getState("entities.prod.price")).isEqualTo("$10")
    } finally {
      hostVp.close()
      untrustedVp.close()
    }
  }

  @Test
  fun trustedRouteRemountPreservesAndReadsStorageInApplyResolvedRoute() {
    val vs = AetherHostState()
    val store = StateStore()
    val cache = com.google.aetherux.render.LayoutCache()
    vs.setStateStore(store)
    try {
      val todoBytes =
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb")
      val indexBytes = TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/index.pb")
      val todoRoute =
        ResolvedRoute(
          "/jsx/09_todomvc",
          "/jsx/09_todomvc",
          todoBytes,
          true,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        )
      val indexRoute =
        ResolvedRoute(
          "/index",
          "/index",
          indexBytes,
          true,
          emptyList(),
          ResolvedRoute.Source.SERVER,
        )

      applyResolvedRoute(todoRoute, vs, store, cache)
      assertThat(UINode.parseFrom(vs.getNodeProto("todo_footer")).hidden).isFalse()
      assertThat(UINode.parseFrom(vs.getNodeProto("lbl_items_left")).textValue)
        .isEqualTo("2 items left")
      assertThat(UINode.parseFrom(vs.getNodeProto("btn_filter_all")).variant)
        .isEqualTo(ComponentVariant.COMPONENT_VARIANT_PRIMARY)
      assertThat(UINode.parseFrom(vs.getNodeProto("btn_filter_active")).variant)
        .isEqualTo(ComponentVariant.COMPONENT_VARIANT_GHOST)
      assertThat(UINode.parseFrom(vs.getNodeProto("btn_filter_completed")).variant)
        .isEqualTo(ComponentVariant.COMPONENT_VARIANT_GHOST)

      // Navigate away to another route and return: `storage.todoList` must still be readable
      // during `applySerializedLayout` on the return visit so the list and footer stay populated.
      applyResolvedRoute(indexRoute, vs, store, cache)
      applyResolvedRoute(todoRoute, vs, store, cache)
      assertThat(UINode.parseFrom(vs.getNodeProto("todo_footer")).hidden).isFalse()
      assertThat(UINode.parseFrom(vs.getNodeProto("lbl_items_left")).textValue)
        .isEqualTo("2 items left")
    } finally {
      cache.close()
      vs.close()
    }
  }

  @Test
  fun theAppPolicyDefaultsClosed() {
    val closed = AppPolicy.fromBundle(byteArrayOf(1, 2, 3))
    assertThat(closed.devHost).isFalse()
    assertThat(closed.accessFor("https://example.com/")).isEqualTo(AppPolicy.ExternalAccess.REFUSE)
    val partner = AppPolicy(false, false, listOf("https://*.partner.example"))
    assertThat(partner.accessFor("https://a.partner.example/x"))
      .isEqualTo(AppPolicy.ExternalAccess.UNTRUSTED)
    assertThat(partner.accessFor("https://evil.example/"))
      .isEqualTo(AppPolicy.ExternalAccess.REFUSE)
    // Per-origin trust without a developer host is untrusted.
    assertThat(AppPolicy(false, true, listOf("*")).accessFor("https://x.example/"))
      .isEqualTo(AppPolicy.ExternalAccess.UNTRUSTED)
  }

  @Test
  fun backdropBlurAndSurfaceMaterialResolveAndSubscribeInMultiChildBox() {
    val colorScheme = com.google.aetherux.render.ColorScheme()
    assertThat(
        com.google.aetherux.render.resolveSurfaceMaterialBlurRadiusDp(
          com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_THIN,
          null,
        )
      )
      .isEqualTo(12.dp)
    assertThat(
        com.google.aetherux.render.resolveSurfaceMaterialBlurRadiusDp(
          com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
          18.dp,
        )
      )
      .isEqualTo(18.dp)

    val translucentTint = androidx.compose.ui.graphics.Color(0x33121212)
    val effectiveBg =
      com.google.aetherux.render.resolveEffectiveSurfaceBgColor(
        baseBgColor = translucentTint,
        surfaceMaterial = com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
        backdropBlur = 16.dp,
        colorScheme = colorScheme,
      )
    assertThat(effectiveBg.alpha).isGreaterThan(translucentTint.alpha)

    val blurredTint =
      com.google.aetherux.render.resolveBlurredSurfaceTintColor(
        baseBgColor = translucentTint,
        surfaceMaterial = com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
        backdropBlur = 16.dp,
        colorScheme = colorScheme,
      )
    assertThat(blurredTint).isEqualTo(translucentTint)

    // An animated background on a blurred surface resolves per frame to the same translucent tint
    // as at rest, never to the opaque fallback that would hide the blur.
    val tint =
      com.google.aetherux.render.SurfaceTint.forSurface(
        com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
        16.dp,
        colorScheme,
      )
    assertThat(tint).isNotNull()
    assertThat(tint!!.blurred(translucentTint)).isEqualTo(blurredTint)
    assertThat(tint.effective(translucentTint)).isEqualTo(effectiveBg)
    assertThat(
        com.google.aetherux.render.SurfaceTint.forSurface(
          com.google.aetherux.render.SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
          null,
          colorScheme,
        )
      )
      .isNull()

    val screenRoot =
      uiNode("blur_root", NodeType.NODE_TYPE_BOX) { root ->
        root.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(200f))
            .setHeight(dpValue(120f))
        )
        root.addChildren(
          uiNode("bg_layer", NodeType.NODE_TYPE_BOX) { bg ->
            bg.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(200f))
                .setHeight(dpValue(120f))
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF3366FF.toInt())
                )
            )
          }
        )
        root.addChildren(
          uiNode("fg_frosted", NodeType.NODE_TYPE_BOX) { fg ->
            fg.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(160f))
                .setHeight(dpValue(60f))
                .setBackdropBlur(dpValue(16f))
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0x40FFFFFF)
                )
            )
            fg.addChildren(
              uiNode("fg_label", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Blurred Overlay") }
            )
          }
        )
      }

    val stateStore = StateStore()
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, stateStore, screenRoot)
    composeTestRule.setContent {
      com.google.aetherux.render.RenderComposeNode(
        nodeId = screenRoot.id,
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("Blurred Overlay").assertIsDisplayed()
    assertThat(viewportState.backdropBlurScope.hasSubscribers).isTrue()
    assertThat(viewportState.backdropBlurScope.contributors.size).isEqualTo(2)
  }

  /** Drawing a `SurfaceView` into a blur moves its picture on screen, so it is left out. */
  @Test
  fun backdropBlurLeavesOutSurfaceViews() {
    val scope = com.google.aetherux.render.BackdropBlurScope()
    var showSurface by mutableStateOf(false)
    composeTestRule.setContent {
      androidx.compose.foundation.layout.Box(Modifier.size(200.dp)) {
        for (i in 0..1) {
          androidx.compose.foundation.layout.Box(
            Modifier.size(if (i == 0) 100.dp else 40.dp)
              .aetherBackdropContributor(scope, parentHandle = 1L, childIndex = i)
          ) {
            if (i == 0) {
              androidx.compose.foundation.layout.Box(
                Modifier.fillMaxSize().aetherEmbeddedView(scope)
              ) {
                androidx.compose.runtime.key(showSurface) {
                  androidx.compose.ui.viewinterop.AndroidView(
                    factory = {
                      if (showSurface) android.view.SurfaceView(it) else android.view.View(it)
                    },
                    modifier = Modifier.fillMaxSize(),
                  )
                }
              }
            }
          }
        }
      }
    }
    fun leftOut(): List<Int> {
      composeTestRule.waitForIdle()
      val out = ArrayList<com.google.aetherux.render.BackdropContributorNode>()
      composeTestRule.runOnIdle { scope.collectSurfaceContributors(out) }
      return out.map { it.childIndex }
    }
    assertThat(leftOut()).isEmpty()
    showSurface = true
    assertThat(leftOut()).containsExactly(0)
  }

  private fun withCapabilityTestView(
    block:
      (
        componentName: String,
        buildScreen: () -> com.google.aetherux.protocol.UINode,
        lastScope: () -> com.google.aetherux.render.NativeViewScope?,
      ) -> Unit
  ) {
    val componentName = "TestCapThreeView_${System.nanoTime()}"
    val registeredPolicy =
      com.google.aetherux.render.NativeViewPolicy(
        declaredCapabilities = setOf("scripts", "network", "camera", "sensors"),
        untrustedAllow = setOf("scripts"),
        untrustedBlocked = false,
        networkSchemes = setOf("https", "wss"),
        gatedProps =
          mapOf(
            "code" to setOf("scripts"),
            "ar" to setOf("camera"),
            "sharedRoom" to setOf("network"),
            "xrHands" to setOf("sensors"),
          ),
        gatedEvents = mapOf("onGesture" to setOf("sensors"), "onPeerJoin" to setOf("network")),
      )

    var capturedScope: com.google.aetherux.render.NativeViewScope? = null
    com.google.aetherux.render.NativeViews.register(componentName, policy = registeredPolicy) {
      modifier ->
      capturedScope = this
      androidx.compose.material3.Text(
        text =
          "CapView:${capabilitySpec()}:${props.string("code") ?: "none"}:${props.string("ar") ?: "no-ar"}",
        modifier = modifier,
      )
    }

    val buildScreen = {
      uiNode("cap_root", NodeType.NODE_TYPE_STACK) { stack ->
        stack.addChildren(
          uiNode(
            "cap_nv",
            NodeType.NODE_TYPE_NATIVE_VIEW,
            props =
              mapOf(
                "code" to "scene.add(cube);",
                "ar" to "true",
                "sharedRoom" to "lobby",
                "xrHands" to "gestures",
                "capabilities" to "all",
                "data-ae-capabilities" to "all",
              ),
          ) { nv ->
            nv.setCustomType(componentName)
            nv.addActions(typedSetState("onMeshClick", "sandbox.mesh", "cube"))
            nv.addActions(typedSetState("onGesture", "sandbox.gesture", "pinch"))
            nv.addChildren(
              uiNode("cap_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                fb.addChildren(
                  uiNode("cap_fb_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("CapFallback") }
                )
              }
            )
          }
        )
      }
    }

    try {
      block(componentName, buildScreen, { capturedScope })
    } finally {
      com.google.aetherux.render.NativeViews.clearConfiguredPolicies()
      com.google.aetherux.render.CustomComponentRegistry.unregister(componentName)
    }
  }

  @Test
  fun nativeViewCapabilityPolicyStripsUngrantedPropsAndEventsOnUntrustedRoutes() {
    withCapabilityTestView { _, buildScreen, lastScope ->
      val untrustedStore = render(buildScreen(), trusted = false)
      composeTestRule.onNodeWithText("CapView:scripts:scene.add(cube);:no-ar").assertIsDisplayed()

      val scope = checkNotNull(lastScope())
      assertThat(scope.capabilities).containsExactly("scripts")
      assertThat(scope.hasCapability("scripts")).isTrue()
      assertThat(scope.hasCapability("camera")).isFalse()
      assertThat(scope.props.has("sharedRoom")).isFalse()
      assertThat(scope.props.has("xrHands")).isFalse()
      assertThat(scope.props.has("capabilities")).isFalse()
      assertThat(scope.props.has("data-ae-capabilities")).isFalse()
      assertThat(scope.isNetworkUrlAllowed("/assets/scene.glb")).isTrue()
      assertThat(scope.isNetworkUrlAllowed("data:model/gltf-binary;base64,AA==")).isTrue()
      assertThat(scope.isNetworkUrlAllowed("https://cdn.example/scene.glb")).isFalse()

      composeTestRule.runOnIdle {
        scope.dispatch("onMeshClick")
        scope.dispatch("onGesture")
      }
      composeTestRule.waitForIdle()
      assertThat(untrustedStore.getState("sandbox.mesh")).isEqualTo("cube")
      assertThat(untrustedStore.getState("sandbox.gesture")).isNull()
    }
  }

  @Test
  fun nativeViewConfigurePolicyWidensCapabilitiesAndPreservesRegisteredGates() {
    withCapabilityTestView { componentName, buildScreen, lastScope ->
      com.google.aetherux.render.NativeViews.configurePolicy(
        componentName,
        com.google.aetherux.render.NativeViewPolicy(
          declaredCapabilities = setOf("scripts", "network", "camera", "sensors"),
          untrustedAllow = setOf("scripts", "sensors", "network"),
          untrustedBlocked = false,
          networkSchemes = setOf("https", "wss"),
          untrustedOrigins = setOf("https://cdn.example", "wss://live.example"),
        ),
      )

      val widenedStore = render(buildScreen(), trusted = false)
      val scope = checkNotNull(lastScope())
      assertThat(scope.capabilities).containsExactly("scripts", "sensors", "network")
      assertThat(scope.capabilitySpec())
        .isEqualTo("network:https,wss@https://cdn.example,wss://live.example scripts sensors")
      assertThat(scope.props.string("xrHands")).isEqualTo("gestures")
      assertThat(scope.props.string("sharedRoom")).isEqualTo("lobby")
      assertThat(scope.props.has("ar")).isFalse()
      assertThat(scope.isNetworkUrlAllowed("https://cdn.example/scene.glb")).isTrue()
      assertThat(scope.isNetworkUrlAllowed("https://other.example/scene.glb")).isFalse()
      assertThat(scope.isNetworkUrlAllowed("http://cdn.example/scene.glb")).isFalse()

      composeTestRule.runOnIdle { scope.dispatch("onGesture") }
      composeTestRule.waitForIdle()
      assertThat(widenedStore.getState("sandbox.gesture")).isEqualTo("pinch")
    }
  }

  @Test
  fun nativeViewCapabilityPolicyGrantsAllDeclaredCapabilitiesOnTrustedRoutes() {
    withCapabilityTestView { _, buildScreen, lastScope ->
      render(buildScreen(), trusted = true)
      val trustedScope = checkNotNull(lastScope())
      assertThat(trustedScope.capabilitySpec()).isEqualTo("all")
      assertThat(trustedScope.capabilities)
        .containsExactly("scripts", "network", "camera", "sensors")
      assertThat(trustedScope.props.string("ar")).isEqualTo("true")
      assertThat(trustedScope.isNetworkUrlAllowed("https://other.example/scene.glb")).isTrue()
    }
  }

  @Test
  fun nativeViewContract4RendersChildrenSeparatelyFromFallbackAndRespectsUntrustedBlock() {
    val componentName = "Contract4TestContainer"
    var capturedHasChildren = false
    com.google.aetherux.render.NativeViews.register(
      component = componentName,
      policy = com.google.aetherux.render.NativeViewPolicy.BLOCK_UNTRUSTED,
    ) { modifier ->
      capturedHasChildren = hasChildren
      androidx.compose.foundation.layout.Column(modifier) {
        androidx.compose.material3.Text("HostHeader:${props.string("title")}")
        Children()
      }
    }

    val buildScreen = {
      uiNode("c4_root", NodeType.NODE_TYPE_STACK) { stack ->
        stack.addChildren(
          uiNode("c4_panel", NodeType.NODE_TYPE_NATIVE_VIEW, props = mapOf("title" to "HUD")) { nv ->
            nv.setCustomType(componentName)
            nv.addChildren(
              uiNode("c4_child", NodeType.NODE_TYPE_TEXT) { it.setTextValue("PanelChildBody") }
            )
            nv.addChildren(
              uiNode("c4_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                fb.addChildren(
                  uiNode("c4_fb_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("PanelFallback") }
                )
              }
            )
          }
        )
      }
    }

    try {
      render(buildScreen(), trusted = true)
      assertThat(capturedHasChildren).isTrue()
      composeTestRule.onNodeWithText("HostHeader:HUD").assertIsDisplayed()
      composeTestRule.onNodeWithText("PanelChildBody").assertIsDisplayed()
      composeTestRule.onNodeWithText("PanelFallback").assertDoesNotExist()
    } finally {
      com.google.aetherux.render.CustomComponentRegistry.unregister(componentName)
    }

    // Re-register to verify untrusted block shows ONLY fallback and never children.
    com.google.aetherux.render.NativeViews.register(
      component = componentName,
      policy = com.google.aetherux.render.NativeViewPolicy.BLOCK_UNTRUSTED,
    ) { modifier ->
      Children(modifier)
    }
    try {
      render(buildScreen(), trusted = false)
      composeTestRule.onNodeWithText("PanelFallback").assertIsDisplayed()
      composeTestRule.onNodeWithText("PanelChildBody").assertDoesNotExist()
    } finally {
      com.google.aetherux.render.CustomComponentRegistry.unregister(componentName)
    }
  }
}
