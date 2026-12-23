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
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.ComponentSize
import com.google.aetherux.protocol.ComponentVariant
import com.google.aetherux.protocol.InputType
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.PrefetchStrategy
import com.google.aetherux.protocol.SemanticTag
import com.google.aetherux.protocol.TargetContext
import com.google.aetherux.protocol.TextCapitalization
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.RoutePrefetch
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.accentColorVal
import com.google.aetherux.render.inputTypeVal
import com.google.aetherux.render.keyboardCapitalizationFor
import com.google.aetherux.render.keyboardTypeForInput
import com.google.aetherux.render.listMarkerStyleVal
import com.google.aetherux.render.selectOptionsList
import com.google.aetherux.render.selectOptionsListKeepingEmptyLabels
import com.google.aetherux.render.textColorVal
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.validateInputValue
import com.google.aetherux.render.variantVal
import com.google.common.truth.Truth.assertThat
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Typed-field parity for the ComponentRegistry builders: inputs, toggles and sliders, pickers,
 * buttons and semantic typography.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryBuilderTest : ComponentRegistryTestBase() {

  private fun arenaNode(
    root: com.google.aetherux.protocol.UINode,
    id: String,
  ): Pair<Long, com.google.aetherux.render.UpbNode> {
    val viewportState = AetherHostState()
    val stateStore = StateStore()
    applyTestScreen(viewportState, stateStore, root)
    val vp = viewportState.getRawHandle()
    val n = com.google.aetherux.render.upbFindById(vp, id)
    assertThat(n.isValid).isTrue()
    return vp to n
  }

  /** The first `TextLayoutResult` a text node reports, i.e. what actually got laid out. */
  private fun SemanticsNodeInteraction.textLayout(): TextLayoutResult {
    val results = mutableListOf<TextLayoutResult>()
    val action = fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action
    assertThat(action).isNotNull()
    assertThat(action!!.invoke(results)).isTrue()
    return results.first()
  }

  // --- INPUT ------------------------------------------------------------------

  @Test
  fun passwordInputMasksItsValue() {
    render(
      uiNode("pw", NodeType.NODE_TYPE_INPUT) {
        it.setInputType(InputType.INPUT_TYPE_PASSWORD)
        it.setInputStateKey("pw_val")
      }
    )
    composeTestRule
      .onNode(hasSetTextAction() and SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
      .assertExists()
  }

  private fun keyboardTypeForInput(type: InputType): KeyboardType =
    com.google.aetherux.render.keyboardTypeForInput(
      com.google.aetherux.render.InputType.forNumber(type.number)!!
    )

  private fun keyboardCapitalizationFor(cap: TextCapitalization): KeyboardCapitalization =
    com.google.aetherux.render.keyboardCapitalizationFor(
      com.google.aetherux.render.TextCapitalization.forNumber(cap.number)!!
    )

  @Test
  fun emailInputUsesEmailKeyboard() {
    // The keyboard type is not part of semantics, so assert the mapping the builder feeds into
    // `KeyboardOptions` and that the typed field reaches the arena.
    assertThat(keyboardTypeForInput(InputType.INPUT_TYPE_EMAIL)).isEqualTo(KeyboardType.Email)
    assertThat(keyboardTypeForInput(InputType.INPUT_TYPE_PASSWORD)).isEqualTo(KeyboardType.Password)
    assertThat(keyboardTypeForInput(InputType.INPUT_TYPE_COLOR)).isEqualTo(KeyboardType.Text)
    assertThat(keyboardTypeForInput(InputType.INPUT_TYPE_FILE)).isEqualTo(KeyboardType.Text)
    val (vp, n) =
      arenaNode(
        uiNode("em", NodeType.NODE_TYPE_INPUT) { it.setInputType(InputType.INPUT_TYPE_EMAIL) },
        "em",
      )
    assertThat(n.inputTypeVal(vp).number).isEqualTo(InputType.INPUT_TYPE_EMAIL.number)
  }

  @Test
  fun readOnlyInputHasNoSetTextAction() {
    render(
      uiNode("ro", NodeType.NODE_TYPE_INPUT) {
        it.setReadOnly(true)
        it.setTextValue("fixed")
        it.setInputStateKey("ro_val")
      }
    )
    composeTestRule.onNode(hasText("fixed")).assertExists()
    composeTestRule.onNode(hasSetTextAction()).assertDoesNotExist()
  }

  @Test
  fun maxLengthClampsTypedText() {
    val store =
      render(
        uiNode("ml", NodeType.NODE_TYPE_INPUT) {
          it.setMaxLength(5)
          it.setInputStateKey("ml_val")
          it.setInputSyncTrigger(
            com.google.aetherux.protocol.SyncTriggerType.SYNC_TRIGGER_TYPE_ALWAYS
          )
        }
      )
    composeTestRule.onNode(hasSetTextAction()).performTextInput("abcdefgh")
    composeTestRule.waitForIdle()
    assertThat(store.getState("ml_val")).isEqualTo("abcde")
  }

  @Test
  fun onlyTheEditThatClearsAShownErrorRunsOnChangeEarly() {
    val store =
      render(
        uiNode("zip", NodeType.NODE_TYPE_INPUT) {
          it.setInputStateKey("zip")
          it.addValidationRules(
            com.google.aetherux.protocol.ValidationRule.newBuilder()
              .setRuleType("minlength")
              .setErrorMessage("Too short")
          )
          it.setMinLength(3)
          it.addActions(typedSetState("onChange", "changed", "yes"))
        }
      )
    val field = composeTestRule.onNode(hasSetTextAction())
    // Commit an invalid value: the field is touched and shows its error. (`performTextInput`
    // focuses the field itself; a click would open the selection magnifier, which Robolectric
    // cannot draw.)
    field.performTextInput("1")
    field.performImeAction()
    composeTestRule.waitForIdle()
    assertThat(store.getState("changed")).isEqualTo("yes")
    store.setState("changed", "")

    // Still invalid: no early commit.
    field.performTextInput("2")
    composeTestRule.waitForIdle()
    assertThat(store.getState("changed")).isEqualTo("")

    // The edit that makes it valid commits early.
    field.performTextInput("3")
    composeTestRule.waitForIdle()
    assertThat(store.getState("changed")).isEqualTo("yes")
    store.setState("changed", "")

    // Already valid: later keystrokes leave `onChange` to the commit, as web and iOS do.
    field.performTextInput("4")
    composeTestRule.waitForIdle()
    assertThat(store.getState("changed")).isEqualTo("")
    assertThat(store.getState("zip")).isEqualTo("1234")
  }

  @Test
  fun textCapitalizationMapsToKeyboardCapitalization() {
    assertThat(keyboardCapitalizationFor(TextCapitalization.TEXT_CAPITALIZATION_WORDS))
      .isEqualTo(KeyboardCapitalization.Words)
    assertThat(keyboardCapitalizationFor(TextCapitalization.TEXT_CAPITALIZATION_SENTENCES))
      .isEqualTo(KeyboardCapitalization.Sentences)
    assertThat(keyboardCapitalizationFor(TextCapitalization.TEXT_CAPITALIZATION_CHARACTERS))
      .isEqualTo(KeyboardCapitalization.Characters)
    assertThat(keyboardCapitalizationFor(TextCapitalization.TEXT_CAPITALIZATION_NONE))
      .isEqualTo(KeyboardCapitalization.None)
  }

  @Test
  fun inputDrawsInItsInheritedFontFamilyAndLineHeight() {
    // reset.css `input { font-family: inherit; line-height: inherit }`.
    render(
      uiNode("form", NodeType.NODE_TYPE_BOX) { box ->
        box.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setFontFamily("'Roboto Mono', monospace")
                .setLineHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(24f))
            )
        )
        box.addChildren(
          uiNode("typed_in", NodeType.NODE_TYPE_INPUT) {
            it.setTextValue("typed")
            it.setInputStateKey("typed_val")
          }
        )
      }
    )
    val style = composeTestRule.onNode(hasSetTextAction()).textLayout().layoutInput.style
    assertThat(style.fontFamily).isEqualTo(FontFamily.Monospace)
    assertThat(style.lineHeight.isSp).isTrue()
    assertThat(style.lineHeight.value).isEqualTo(24f)
  }

  // --- Toggles / slider ---------------------------------------------------------

  @Test
  fun disabledCheckboxSwitchAndSliderAreNotEnabled() {
    render(
      uiNode("row", NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("cb", NodeType.NODE_TYPE_CHECKBOX) { c ->
            c.setDisabled(true)
            c.setInputStateKey("cb_val")
          }
        )
        it.addChildren(
          uiNode("sw", NodeType.NODE_TYPE_SWITCH) { s ->
            s.setDisabled(true)
            s.setInputStateKey("sw_val")
          }
        )
        it.addChildren(
          uiNode("sl", NodeType.NODE_TYPE_SLIDER) { s ->
            s.setDisabled(true)
            s.setInputStateKey("sl_val")
          }
        )
      }
    )
    composeTestRule.onAllNodes(isToggleable()).assertCountEquals(2)
    composeTestRule.onAllNodes(isToggleable())[0].assertIsNotEnabled()
    composeTestRule.onAllNodes(isToggleable())[1].assertIsNotEnabled()
    composeTestRule
      .onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
      .assertIsNotEnabled()
  }

  @Test
  fun sliderDefaultsToZeroToOneHundred() {
    val store = render(uiNode("sl", NodeType.NODE_TYPE_SLIDER) { it.setInputStateKey("sl_val") })
    val info =
      composeTestRule
        .onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
        .fetchSemanticsNode()
        .config[SemanticsProperties.ProgressBarRangeInfo]
    assertThat(info.range.start).isEqualTo(0f)
    assertThat(info.range.endInclusive).isEqualTo(100f)
    assertThat(store.getState("sl_val")).isNull()
  }

  @Test
  fun sliderSpansANegativeMinimum() {
    val slider =
      uiNode("sl", NodeType.NODE_TYPE_SLIDER) {
        it.setInputStateKey("sl_val")
        it.setMinValue(com.google.aetherux.protocol.ValueBound.newBuilder().setNumber(-0.35))
        it.setMaxValue(com.google.aetherux.protocol.ValueBound.newBuilder().setNumber(0.35))
        it.setValueStep(0.01)
        for (type in listOf("min", "max")) {
          it.addValidationRules(
            com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType(type)
          )
        }
      }
    val store = render(slider)
    store.setState("sl_val", "0")
    composeTestRule.waitForIdle()
    val thumb =
      composeTestRule.onNode(
        SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo)
      )
    val info = thumb.fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo]
    assertThat(info.range.start).isEqualTo(-0.35f)
    assertThat(info.range.endInclusive).isEqualTo(0.35f)
    assertThat(info.current).isEqualTo(0f)

    // The new value snaps to the step counted from the negative minimum.
    thumb.performSemanticsAction(SemanticsActions.SetProgress) {
      it(-0.204f)
    }
    assertThat(store.getState("sl_val")!!.toFloat()).isWithin(1e-4f).of(-0.2f)

    val (vp, node) = arenaNode(slider, "sl")
    val state = StateStore()
    val viewport = AetherHostState()
    assertThat(node.validateInputValue(vp, "-0.36", state, viewport))
      .isEqualTo("Value must be at least -0.35")
    assertThat(node.validateInputValue(vp, "-0.35", state, viewport)).isNull()
  }

  @Test
  fun sliderWithAnInvertedOrEmptyRangeStillRenders() {
    // `<Slider max={-5} />`: the default minimum of 0 is above the maximum.
    val bound = { n: Double -> com.google.aetherux.protocol.ValueBound.newBuilder().setNumber(n) }
    val store =
      render(
        uiNode("row", NodeType.NODE_TYPE_STACK) {
          it.addChildren(
            uiNode("inverted", NodeType.NODE_TYPE_SLIDER) { s -> s.setMaxValue(bound(-5.0)) }
          )
          it.addChildren(
            uiNode("empty", NodeType.NODE_TYPE_SLIDER) { s ->
              s.setMinValue(bound(3.0))
              s.setMaxValue(bound(3.0))
            }
          )
        }
      )
    val ranges =
      composeTestRule
        .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
        .fetchSemanticsNodes()
        .map { it.config[SemanticsProperties.ProgressBarRangeInfo].range }
    // As iOS's `sanitizeNumericRange`: swapped, and widened by one.
    assertThat(ranges).containsExactly(-5f..0f, 3f..4f).inOrder()
    assertThat(store).isNotNull()
  }

  // --- Picker -----------------------------------------------------------------

  @Test
  fun pickerKeepsEmptyLabelOptions() {
    val (vp, n) =
      arenaNode(
        uiNode("pk", NodeType.NODE_TYPE_PICKER) {
          it.addSelectOptions(
            com.google.aetherux.protocol.SelectOption.newBuilder().setLabel("").setValue("")
          )
          it.addSelectOptions(
            com.google.aetherux.protocol.SelectOption.newBuilder().setLabel("One").setValue("1")
          )
        },
        "pk",
      )
    // The web renders every <option>, blank included (html.rs:4394-4419).
    val kept = n.selectOptionsListKeepingEmptyLabels(vp)
    assertThat(kept.map { it.label }).containsExactly("", "One").inOrder()
    // Whereas the legacy accessor drops the blank row.
    assertThat(n.selectOptionsList(vp).map { it.label }).containsExactly("One")
  }

  // --- BUTTON -----------------------------------------------------------------

  @Test
  fun buttonVariantsOutlineAndGhostAreDistinctAndClickable() {
    val (vp, outline) =
      arenaNode(
        uiNode("o", NodeType.NODE_TYPE_BUTTON) {
          it.setVariant(ComponentVariant.COMPONENT_VARIANT_OUTLINE)
        },
        "o",
      )
    assertThat(outline.variantVal(vp))
      .isEqualTo(com.google.aetherux.render.ComponentVariant.COMPONENT_VARIANT_OUTLINE)
    val (vp2, ghost) =
      arenaNode(
        uiNode("g", NodeType.NODE_TYPE_BUTTON) {
          it.setVariant(ComponentVariant.COMPONENT_VARIANT_GHOST)
        },
        "g",
      )
    assertThat(ghost.variantVal(vp2))
      .isEqualTo(com.google.aetherux.render.ComponentVariant.COMPONENT_VARIANT_GHOST)
    assertThat(ghost.variantVal(vp2)).isNotEqualTo(outline.variantVal(vp))

    render(
      uiNode("row", NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("ob", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setVariant(ComponentVariant.COMPONENT_VARIANT_OUTLINE)
            b.setTextValue("Outline")
          }
        )
        it.addChildren(
          uiNode("gb", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setVariant(ComponentVariant.COMPONENT_VARIANT_GHOST)
            b.setTextValue("Ghost")
          }
        )
      }
    )
    composeTestRule.onNode(hasClickAction() and hasText("Outline")).assertExists()
    composeTestRule.onNode(hasClickAction() and hasText("Ghost")).assertExists()
  }

  @Test
  fun typedButtonSizeWithoutAThemeIsThePlatformButton() {
    // The size scale is the theme's (`.ae-button-<size>` in `styles/theme.css`): without a
    // stylesheet, a sized button is Material 3's own, whatever its size.
    render(
      uiNode("row", NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("xs", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setSize(ComponentSize.COMPONENT_SIZE_XS)
            b.setTextValue("XS")
          }
        )
        it.addChildren(
          uiNode("xl", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setSize(ComponentSize.COMPONENT_SIZE_XL)
            b.setTextValue("XL")
          }
        )
      }
    )
    val xs = composeTestRule.onNode(hasClickAction() and hasText("XS")).getUnclippedBoundsInRoot()
    val xl = composeTestRule.onNode(hasClickAction() and hasText("XL")).getUnclippedBoundsInRoot()
    assertThat(xs.bottom - xs.top).isEqualTo(xl.bottom - xl.top)
  }

  @Test
  fun targetContextNewOpensExternallyInsteadOfInAppRouter() {
    var navigated: String? = null
    val listener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigated = url
        }

        override fun onTitleChanged(title: String) {}
      }
    render(
      uiNode("ext", NodeType.NODE_TYPE_BUTTON) {
        it.setTextValue("Open")
        it.setUrl("https://example.com/docs")
        it.setTargetContext(TargetContext.TARGET_CONTEXT_NEW)
      },
      navigationListener = listener,
    )
    composeTestRule.onNode(hasClickAction() and hasText("Open")).performClick()
    composeTestRule.waitForIdle()

    assertThat(navigated).isNull()
    val started = Shadows.shadowOf(RuntimeEnvironment.getApplication()).nextStartedActivity
    assertThat(started).isNotNull()
    assertThat(started!!.action).isEqualTo(Intent.ACTION_VIEW)
    assertThat(started.dataString).isEqualTo("https://example.com/docs")
  }

  @Test
  fun buttonUrlWithoutTargetPushesInAppRouter() {
    var navigated: String? = null
    var replaced: Boolean? = null
    val listener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigated = url
          replaced = replace
        }

        override fun onTitleChanged(title: String) {}
      }
    render(
      uiNode("lnk", NodeType.NODE_TYPE_BUTTON) {
        it.setTextValue("Go")
        it.setUrl("/details")
      },
      navigationListener = listener,
    )
    composeTestRule.onNode(hasClickAction() and hasText("Go")).performClick()
    composeTestRule.waitForIdle()
    assertThat(navigated).isEqualTo("/details")
    assertThat(replaced).isFalse()
  }

  @Test
  fun prefetchViewportWarmsRouteWhenVisible() {
    // `PrefetchCoordinator.claim` dedupes process-wide, so the route must be unique per test.
    val route = "/prefetch_${System.nanoTime()}"
    val seen = CopyOnWriteArrayList<String>()
    RoutePrefetch.observer = { seen.add(it) }
    try {
      render(
        uiNode("pf", NodeType.NODE_TYPE_BUTTON) {
          it.setTextValue("Prefetch me")
          it.setUrl(route)
          it.setPrefetchStrategy(PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT)
        }
      )
      // Warming runs on Dispatchers.IO; give it a moment to land.
      composeTestRule.waitUntil(timeoutMillis = 5_000) { seen.contains(route) }
      assertThat(seen).contains(route)
    } finally {
      RoutePrefetch.observer = null
    }
  }

  @Test
  fun prefetchNoneNeverWarms() {
    val route = "/never_${System.nanoTime()}"
    val seen = CopyOnWriteArrayList<String>()
    RoutePrefetch.observer = { seen.add(it) }
    try {
      render(
        uiNode("npf", NodeType.NODE_TYPE_BUTTON) {
          it.setTextValue("No prefetch")
          it.setUrl(route)
          it.setPrefetchStrategy(PrefetchStrategy.PREFETCH_STRATEGY_NONE)
        }
      )
      composeTestRule.waitForIdle()
      Thread.sleep(200)
      assertThat(seen).doesNotContain(route)
    } finally {
      RoutePrefetch.observer = null
    }
  }

  // --- Typography (semantic tags through the real TEXT builder) -----------------

  @Test
  fun h1SemanticTagRendersAtTwiceInheritedSize() {
    render(
      uiNode("h1", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Heading")
        it.setSemanticTag(SemanticTag.SEMANTIC_TAG_H1)
      }
    )
    val style = composeTestRule.onNode(hasText("Heading")).textLayout().layoutInput.style
    // UA stylesheet: h1 { font-size: 2em; font-weight: bold }, the `em` resolved against the
    // inherited size (here the 14sp default), as CSS and FastText resolve it (`resolveEmFontSize`).
    assertThat(style.fontSize.isSp).isTrue()
    assertThat(style.fontSize.value).isEqualTo(28f)
    assertThat(style.fontWeight).isEqualTo(FontWeight.Bold)
  }

  @Test
  fun textAlignJustifyReachesTheTextNode() {
    render(
      uiNode("j", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Justified")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setTextAlign(com.google.aetherux.protocol.CssTextAlign.CSS_TEXT_ALIGN_JUSTIFY)
            )
        )
      }
    )
    val style = composeTestRule.onNode(hasText("Justified")).textLayout().layoutInput.style
    assertThat(style.textAlign).isEqualTo(TextAlign.Justify)
  }

  @Test
  fun codeSemanticTagUsesMonospaceAndLanguageTagSetsLocale() {
    render(
      uiNode("code", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("let x = 1")
        it.setSemanticTag(SemanticTag.SEMANTIC_TAG_CODE)
        it.setLanguageTag("de-DE")
      }
    )
    val style = composeTestRule.onNode(hasText("let x = 1")).textLayout().layoutInput.style
    assertThat(style.fontFamily).isEqualTo(FontFamily.Monospace)
    assertThat(style.localeList?.firstOrNull()?.toLanguageTag()).isEqualTo("de-DE")
  }

  @Test
  fun hiddenTag146SuppressesNodeAndChildren() {
    render(
      uiNode("root", NodeType.NODE_TYPE_BOX) { root ->
        root.addChildren(
          uiNode("visible_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Visible child") }
        )
        root.addChildren(
          uiNode("hidden_txt", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Hidden child")
            it.setHidden(true)
          }
        )
      }
    )
    composeTestRule.onNode(hasText("Visible child")).assertExists()
    composeTestRule.onNode(hasText("Hidden child")).assertDoesNotExist()
  }

  @Test
  fun listMarkerTag141FormatsRomanAndReversedCounters() {
    assertThat(
        com.google.aetherux.render.formatListItemMarker(
          true,
          4,
          com.google.aetherux.protocol.ListMarkerStyle.LIST_MARKER_STYLE_UPPER_ROMAN_VALUE,
        )
      )
      .isEqualTo("IV.")
    assertThat(
        com.google.aetherux.render.formatListItemMarker(
          true,
          2,
          com.google.aetherux.protocol.ListMarkerStyle.LIST_MARKER_STYLE_LOWER_ALPHA_VALUE,
        )
      )
      .isEqualTo("b.")
    assertThat(
        com.google.aetherux.render.formatListItemMarker(
          false,
          1,
          com.google.aetherux.protocol.ListMarkerStyle.LIST_MARKER_STYLE_NONE_VALUE,
        )
      )
      .isEmpty()
  }

  @Test
  fun tokenResolverLoadsDimensionTokensAndResolvesViaJniFallback() {
    val bundle =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setType("dimension")
            .setKey("spacing-xl")
            .setFloatVal(32f)
        )
        .build()
    com.google.aetherux.render.TokenResolver.loadBundle(bundle.toByteArray())
    assertThat(com.google.aetherux.render.TokenResolver.resolveDimensionOrNull("spacing-xl")?.value)
      .isEqualTo(32f)
    assertThat(com.google.aetherux.render.DirectJniBridge.resolveDimensionToken("spacing-xl"))
      .isEqualTo(32f)
  }

  @Test
  fun scrollRegistryPerNodeRegistrationAndUnregistration() {
    val nodeId = "nested_scroll_${System.nanoTime()}"
    render(
      uiNode(nodeId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.addChildren(
          uiNode("child_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Scroll Item 1") }
        )
      }
    )
    composeTestRule.waitForIdle()
    val registered = com.google.aetherux.render.ScrollRegistry.getNodeScrollTarget(nodeId)
    assertThat(registered).isNotNull()
    assertThat(registered?.scrollState).isNotNull()
    com.google.aetherux.render.ScrollRegistry.unregisterNodeScrollTarget(nodeId)
    assertThat(com.google.aetherux.render.ScrollRegistry.getNodeScrollTarget(nodeId)).isNull()
  }

  @Test
  fun celConditionValidationRuleEvaluatesAgainstStateStore() {
    val celExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setCallExpr(
          com.google.api.expr.v1alpha1.Expr.Call.newBuilder()
            .setFunction("_==_")
            .addArgs(
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("value"))
            )
            .addArgs(
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setConstExpr(
                  com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue("valid-code")
                )
            )
        )
        .build()

    val inputProto =
      uiNode("cel_input", NodeType.NODE_TYPE_INPUT) { inp ->
        inp.addValidationRules(
          com.google.aetherux.protocol.ValidationRule.newBuilder()
            .setRuleType("custom")
            .setErrorMessage("CEL validation failed")
            .setCelCondition(celExpr)
        )
      }
    val viewportState = AetherHostState()
    val stateStore = StateStore()
    applyTestScreen(viewportState, stateStore, inputProto)
    val vp = viewportState.getRawHandleOrZero()
    val node = com.google.aetherux.render.upbFindById(vp, "cel_input")
    assertThat(node.validateInputValue(vp, "invalid-code", stateStore, viewportState))
      .isEqualTo("CEL validation failed")
    assertThat(node.validateInputValue(vp, "valid-code", stateStore, viewportState)).isNull()
  }

  @Test
  fun validationRulesDefaultEnglishMessagesWhenErrorMessageEmpty() {
    val rootProto =
      uiNode("root", NodeType.NODE_TYPE_BOX) { root ->
        root.addChildren(
          uiNode("req_input", NodeType.NODE_TYPE_INPUT) { inp ->
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("required")
            )
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder()
                .setRuleType("pattern")
                .setPattern("^[0-9]+$")
            )
          }
        )
        root.addChildren(
          uiNode("titled_input", NodeType.NODE_TYPE_INPUT) { inp ->
            inp.setNodeTitle("Enter a five-digit ZIP code")
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("required")
            )
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder()
                .setRuleType("pattern")
                .setPattern("^[0-9]{5}$")
            )
          }
        )
        root.addChildren(
          uiNode("len_input", NodeType.NODE_TYPE_INPUT) { inp ->
            inp.setMinLength(3)
            inp.setMaxLength(5)
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("minlength")
            )
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("maxlength")
            )
          }
        )
        root.addChildren(
          uiNode("num_input", NodeType.NODE_TYPE_INPUT) { inp ->
            inp.setMinValue(com.google.aetherux.protocol.ValueBound.newBuilder().setNumber(1.0))
            inp.setMaxValue(com.google.aetherux.protocol.ValueBound.newBuilder().setNumber(9.0))
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("min")
            )
            inp.addValidationRules(
              com.google.aetherux.protocol.ValidationRule.newBuilder().setRuleType("max")
            )
          }
        )
      }
    val viewportState = AetherHostState()
    val stateStore = StateStore()
    applyTestScreen(viewportState, stateStore, rootProto)
    val vp = viewportState.getRawHandleOrZero()

    val reqNode = com.google.aetherux.render.upbFindById(vp, "req_input")
    assertThat(reqNode.validateInputValue(vp, "", stateStore, viewportState))
      .isEqualTo("This field is required")
    assertThat(reqNode.validateInputValue(vp, "abc", stateStore, viewportState))
      .isEqualTo("Invalid format")
    assertThat(reqNode.validateInputValue(vp, "123", stateStore, viewportState)).isNull()

    val titledNode = com.google.aetherux.render.upbFindById(vp, "titled_input")
    assertThat(titledNode.validateInputValue(vp, "", stateStore, viewportState))
      .isEqualTo("Enter a five-digit ZIP code")
    assertThat(titledNode.validateInputValue(vp, "123", stateStore, viewportState))
      .isEqualTo("Enter a five-digit ZIP code")
    assertThat(titledNode.validateInputValue(vp, "12345", stateStore, viewportState)).isNull()

    val lenNode = com.google.aetherux.render.upbFindById(vp, "len_input")
    assertThat(lenNode.validateInputValue(vp, "", stateStore, viewportState)).isNull()
    assertThat(lenNode.validateInputValue(vp, "ab", stateStore, viewportState))
      .isEqualTo("Must be at least 3 characters")
    assertThat(lenNode.validateInputValue(vp, "abcdef", stateStore, viewportState))
      .isEqualTo("Must be at most 5 characters")
    assertThat(lenNode.validateInputValue(vp, "abcd", stateStore, viewportState)).isNull()

    val numNode = com.google.aetherux.render.upbFindById(vp, "num_input")
    assertThat(numNode.validateInputValue(vp, "0", stateStore, viewportState))
      .isEqualTo("Value must be at least 1")
    assertThat(numNode.validateInputValue(vp, "10", stateStore, viewportState))
      .isEqualTo("Value must not exceed 9")
    assertThat(numNode.validateInputValue(vp, "5", stateStore, viewportState)).isNull()
  }

  @Test
  fun inheritedTextDecorationAccentColorListStyleAndLazyViewLiveUpdate() {
    val rootProto =
      uiNode("root", NodeType.NODE_TYPE_BOX) { root ->
        root.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setAccentColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFFFF0000.toInt())
            )
            .setListStyleType(com.google.aetherux.protocol.ListStyleType.LIST_STYLE_TYPE_SQUARE)
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFFFF0000.toInt())
                )
                .setTextDecoration(
                  com.google.aetherux.protocol.TextDecoration.TEXT_DECORATION_UNDERLINE
                )
            )
        )
        root.addChildren(
          uiNode("child_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Underlined child") }
        )
        root.addChildren(uiNode("child_cb", NodeType.NODE_TYPE_CHECKBOX))
        root.addChildren(uiNode("child_radio", NodeType.NODE_TYPE_RADIO_BUTTON))
        root.addChildren(uiNode("child_slider", NodeType.NODE_TYPE_SLIDER))
        root.addChildren(uiNode("child_sw", NodeType.NODE_TYPE_SWITCH))
        root.addChildren(uiNode("child_prog", NodeType.NODE_TYPE_PROGRESS))
        root.addChildren(
          uiNode("child_ul", NodeType.NODE_TYPE_BOX) { ul ->
            ul.setSemanticTag(SemanticTag.SEMANTIC_TAG_UL)
            ul.addChildren(
              uiNode("child_li", NodeType.NODE_TYPE_BOX) {
                it.setSemanticTag(SemanticTag.SEMANTIC_TAG_LI)
              }
            )
          }
        )
        root.addChildren(uiNode("lazy_slot", NodeType.NODE_TYPE_LAZY_VIEW))
      }

    val parentViewport = AetherHostState()
    val stateStore = StateStore()
    applyTestScreen(parentViewport, stateStore, rootProto)
    val vp = parentViewport.getRawHandleOrZero()

    val childTxt = upbFindById(vp, "child_txt")
    assertThat(childTxt.layoutStyleTextStyleTextDecoration(vp)).isEqualTo(1)

    for (id in listOf("child_cb", "child_radio", "child_slider", "child_sw", "child_prog")) {
      val n = upbFindById(vp, id)
      assertThat(n.accentColorVal(vp, parentViewport))
        .isEqualTo(androidx.compose.ui.graphics.Color(0xFFFF0000))
    }

    val childLi = upbFindById(vp, "child_li")
    assertThat(childLi.listMarkerStyleVal(vp))
      .isEqualTo(com.google.aetherux.render.ListMarkerStyle.LIST_MARKER_STYLE_SQUARE)

    // Mount a lazy sub-viewport and verify later parent style updates reach it.
    val subViewport = AetherHostState()
    val lazyNode = upbFindById(vp, "lazy_slot")
    subViewport.inheritTextFrom(parentViewport, lazyNode)
    applyTestScreen(
      subViewport,
      stateStore,
      uiNode("sub_root", NodeType.NODE_TYPE_BOX) { sub ->
        sub.addChildren(uiNode("sub_txt", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Lazy text") })
      },
      screenId = "sub_screen",
    )
    val subVp1 = subViewport.getRawHandleOrZero()
    assertThat(upbFindById(subVp1, "sub_txt").textColorVal(subVp1, subViewport))
      .isEqualTo(androidx.compose.ui.graphics.Color(0xFFFF0000))

    // Update parent screen's color to blue and re-sync the already-mounted lazy sub-viewport.
    val updatedRootProto =
      rootProto
        .toBuilder()
        .setLayoutStyle(
          rootProto.layoutStyle
            .toBuilder()
            .setTextStyle(
              rootProto.layoutStyle.textStyle
                .toBuilder()
                .setColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF0000FF.toInt())
                )
            )
        )
        .build()
    applyTestScreen(parentViewport, stateStore, updatedRootProto)
    val vp2 = parentViewport.getRawHandleOrZero()
    val changed = subViewport.inheritTextFrom(parentViewport, upbFindById(vp2, "lazy_slot"))
    assertThat(changed).isNotEmpty()
    val subVp2 = subViewport.getRawHandleOrZero()
    assertThat(upbFindById(subVp2, "sub_txt").textColorVal(subVp2, subViewport))
      .isEqualTo(androidx.compose.ui.graphics.Color(0xFF0000FF))
  }
}
