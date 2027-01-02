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

import android.util.Log as AndroidLog
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import com.google.aetherux.protocol.ComponentVariant
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.SemanticTag
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.LazyViewHttp
import com.google.aetherux.render.Log as RenderLog
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.TokenResolver
import com.google.aetherux.render.activeViewportHandle
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.classSelectors
import com.google.aetherux.render.decodeDataUriBitmap
import com.google.aetherux.render.hidingSuspenseId
import com.google.aetherux.render.isNearViewport
import com.google.aetherux.render.isOverlayBackdropScrimColor
import com.google.aetherux.render.loadImageSource
import com.google.aetherux.render.nextSuspenseSources
import com.google.aetherux.render.parseIsoDateToMillis
import com.google.aetherux.render.resolveAndroidDialogCardSurface
import com.google.aetherux.render.resolveAndroidDrawerPanelBackground
import com.google.aetherux.render.unseededSuspenseSources
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.viewportHandleByTreeGeneration
import com.google.common.truth.Truth.assertThat
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.runBlocking
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLog

/**
 * Proto action dispatch, diagnostics for failures that used to be swallowed, and the lazy view's
 * connection and sub-viewport.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryActionAndLazyViewTest : ComponentRegistryTestBase() {

  // --- Proto action dispatch --------------------------------------------------

  /**
   * A rendered component must reach `handleProtoAction` from a real gesture.
   *
   * This replaces `handleProtoCommandExecutesAllCommandTypesWithoutJsonConversion`, which called
   * `handleProtoCommand` directly for 2 of the 22 command types and asserted `sys.screen_title` and
   * `class.box1.active` -- keys with no production reader. Per-command behaviour now lives in
   * `AetherHostTest`, where each command asserts its real terminal effect. What belongs here, and
   * what nothing covered before, is the registry's own job: turning a tap on a node into typed
   * dispatch without going through an action string.
   */
  @Test
  fun buttonTapDispatchesItsTypedCommandsWithoutJsonConversion() {
    val stateStore =
      render(
        uiNode("submit", NodeType.NODE_TYPE_BUTTON) {
          it.setTextValue("Submit")
          it.addActions(
            com.google.aetherux.protocol.Action.newBuilder()
              .setTrigger("onTap")
              .addCommands(
                com.google.aetherux.protocol.Command.newBuilder()
                  .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
                  .setSetStateParams(
                    com.google.aetherux.protocol.SetStateParams.newBuilder()
                      .setKey("submitted")
                      .setValue(lit("yes"))
                  )
              )
          )
        }
      )

    assertThat(stateStore.getState("submitted")).isNull()
    composeTestRule.onNode(hasClickAction() and hasText("Submit")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("submitted")).isEqualTo("yes")
  }

  /**
   * Regression test: a `TEXT` node with an `active_style` (such as a doc nav drawer link styled
   * with `.ae-button.ae-button-ghost`, or an active style that changes text color) must fire its
   * `onTap` action on the very first touch tap, even when a frame recomposes between pointer-down
   * and pointer-up.
   */
  @Test
  fun textNodeWithActiveStyleDispatchesOnFirstTouchClick() {
    val stateStore =
      render(
        uiNode("nav_link", NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("Getting Started")
          it.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setTextStyle(
                com.google.aetherux.protocol.TextStyle.newBuilder()
                  .setColor(
                    com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF0F172A.toInt())
                  )
                  .setFontSize(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(14f))
              )
          )
          it.setActiveStyle(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setBackgroundColor(
                    com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFFE2E8F0.toInt())
                  )
                  .setTextStyle(
                    com.google.aetherux.protocol.TextStyle.newBuilder()
                      .setColor(
                        com.google.aetherux.protocol.ColorValue.newBuilder()
                          .setArgb(0xFF2563EB.toInt())
                      )
                  )
              )
          )
          it.addActions(typedSetState("onTap", "navigated", "/docs/getting_started"))
        }
      )

    assertThat(stateStore.getState("navigated")).isNull()
    val nodeInteraction = composeTestRule.onNodeWithText("Getting Started")
    nodeInteraction.performTouchInput { down(center) }
    composeTestRule.waitForIdle()
    nodeInteraction.performTouchInput { up() }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("navigated")).isEqualTo("/docs/getting_started")
  }

  /**
   * §31.4: lifting one of two fingers ends nothing; when the last pointer lifts a scale past its
   * limit springs back and `onPinchEnd` and `onRotateEnd` each run once.
   */
  @Test
  fun pinchEndActionsRunOnceWhenTheLastPointerLifts() {
    val stateStore =
      render(
        uiNode("photo", NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("Photo")
          it.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpValue(200f))
              .setHeight(dpValue(200f))
          )
          it.setGesture(
            com.google.aetherux.protocol.GestureConfig.newBuilder()
              .setScaleKey("zoom")
              .setMinScale(1f)
              .setMaxScale(4f)
              .setTransformBehavior(com.google.aetherux.protocol.BoundsBehavior.BOUNDS_BEHAVIOR_CLAMP)
          )
          it.addActions(typedSetState("onPinchEnd", "pinchEnded", "yes"))
          it.addActions(typedSetState("onRotateEnd", "rotateEnded", "yes"))
        }
      )
    val photo = composeTestRule.onNodeWithText("Photo")
    photo.performTouchInput {
      down(0, center - Offset(20f, 0f))
      down(1, center + Offset(20f, 0f))
    }
    composeTestRule.waitForIdle()
    photo.performTouchInput {
      moveTo(0, center - Offset(80f, 0f))
      moveTo(1, center + Offset(80f, 0f))
    }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("zoom")?.toDouble()).isWithin(1e-3).of(4.0)

    photo.performTouchInput { up(1) }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("pinchEnded")).isNull()
    assertThat(stateStore.getState("rotateEnded")).isNull()

    photo.performTouchInput { up(0) }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("pinchEnded")).isEqualTo("yes")
    assertThat(stateStore.getState("rotateEnded")).isEqualTo("yes")
  }

  // The form controls below used to read only the string map. Each test drives the widget's own
  // gesture and asserts the state its typed `onChange` handler was supposed to write, alongside
  // the value the widget itself bound -- the same terminal effects a user would observe.

  @Test
  fun checkboxToggleDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("cb", NodeType.NODE_TYPE_CHECKBOX) {
          it.setInputStateKey("cb_val")
          it.addActions(typedSetState("onChange", "cb_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("cb_changed")).isNull()
    composeTestRule.onNode(isToggleable()).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("cb_val")).isEqualTo("true")
    assertThat(stateStore.getState("cb_changed")).isEqualTo("yes")
  }

  @Test
  fun radioButtonClickDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("rb", NodeType.NODE_TYPE_RADIO_BUTTON) {
          it.setTextValue("a")
          it.setInputStateKey("rb_val")
          // `onChange` is the last of this widget's trigger fallbacks (onClick, onPress, onChange);
          // resolving it proves the typed lookup walks the same order the string map read did.
          it.addActions(typedSetState("onChange", "rb_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("rb_changed")).isNull()
    composeTestRule.onNode(hasClickAction()).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("rb_val")).isEqualTo("a")
    assertThat(stateStore.getState("rb_changed")).isEqualTo("yes")
  }

  @Test
  fun switchToggleDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("sw", NodeType.NODE_TYPE_SWITCH) {
          it.setInputStateKey("sw_val")
          it.addActions(typedSetState("onChange", "sw_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("sw_changed")).isNull()
    composeTestRule.onNode(isToggleable()).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sw_val")).isEqualTo("true")
    assertThat(stateStore.getState("sw_changed")).isEqualTo("yes")
  }

  @Test
  fun sliderTapDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("sl", NodeType.NODE_TYPE_SLIDER) {
          it.setInputStateKey("sl_val")
          it.addActions(typedSetState("onInput", "sl_input", "yes"))
          it.addActions(typedSetState("onChange", "sl_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("sl_input")).isNull()
    assertThat(stateStore.getState("sl_changed")).isNull()
    // A tap on the track routes through `onValueChange` (onInput) and `onValueChangeFinished` (onChange).
    composeTestRule
      .onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
      .performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sl_val")).isNotNull()
    assertThat(stateStore.getState("sl_input")).isEqualTo("yes")
    assertThat(stateStore.getState("sl_changed")).isEqualTo("yes")
  }

  @Test
  fun sliderDragFiresOnInputDuringDragAndOnChangeOnRelease() {
    val stateStore =
      render(
        uiNode("sl_drag", NodeType.NODE_TYPE_SLIDER) {
          it.setInputStateKey("sl_drag_val")
          it.addActions(typedSetState("onInput", "sl_drag_input", "live"))
          it.addActions(typedSetState("onChange", "sl_drag_changed", "committed"))
        }
      )
    val slider =
      composeTestRule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
    slider.performTouchInput {
      val y = centerY
      val startX = left + width * 0.2f
      down(Offset(startX, y))
      for (step in 1..10) moveTo(Offset(startX + width * 0.06f * step, y))
    }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sl_drag_val")).isNotNull()
    assertThat(stateStore.getState("sl_drag_input")).isEqualTo("live")
    assertThat(stateStore.getState("sl_drag_changed")).isNull()

    slider.performTouchInput { up() }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sl_drag_changed")).isEqualTo("committed")
  }

  @Test
  fun dropdownSelectionDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("dd", NodeType.NODE_TYPE_PICKER) {
          it.setInputStateKey("dd_val")
          it.addSelectOptions(option("Alpha", "a"))
          it.addSelectOptions(option("Beta", "b"))
          it.addActions(typedSetState("onChange", "dd_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("dd_changed")).isNull()
    composeTestRule.onNode(hasClickAction() and hasText("Select Option")).performClick()
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasClickAction() and hasText("Beta")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("dd_val")).isEqualTo("b")
    assertThat(stateStore.getState("dd_changed")).isEqualTo("yes")
  }

  @Test
  fun docLanguagePickerSelectionDispatchesSetLocaleWithEventValue() {
    val origAppLocales = com.google.aetherux.render.getAppCompatApplicationLocales()
    try {
      com.google.aetherux.render.setAppCompatApplicationLocales(
        androidx.core.os.LocaleListCompat.getEmptyLocaleList()
      )
      // Mirrors the Markdown doc shell's navbar picker: untrusted, no state key, the selected
      // value in `text_value`, and `onChange` -> SET_LOCALE($event.value).
      val stateStore =
        render(
          uiNode("ae_doc_lang_picker", NodeType.NODE_TYPE_PICKER) {
            it.setTextValue("en")
            it.setVariant(ComponentVariant.COMPONENT_VARIANT_GHOST)
            it.addSelectOptions(option("🌐 EN", "en"))
            it.addSelectOptions(option("🌐 ES", "es"))
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onChange")
                .addCommands(
                  com.google.aetherux.protocol.Command.newBuilder()
                    .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
                    .setSetLocaleParams(
                      com.google.aetherux.protocol.SetLocaleParams.newBuilder()
                        .setLocaleExpr(
                          com.google.api.expr.v1alpha1.Expr.newBuilder()
                            .setIdentExpr(
                              com.google.api.expr.v1alpha1.Expr.Ident.newBuilder()
                                .setName("\$event.value")
                            )
                        )
                    )
                )
                .build()
            )
          }
        )
      composeTestRule.onNode(hasClickAction() and hasText("🌐 EN")).performClick()
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasClickAction() and hasText("🌐 ES")).performClick()
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().toLanguageTags())
        .isEqualTo("es")
      assertThat(stateStore.getState("sys.locale")).isEqualTo("es")
      // The picker reflects the choice immediately, before any reload lands.
      composeTestRule.onNode(hasClickAction() and hasText("🌐 ES")).assertExists()
    } finally {
      com.google.aetherux.render.setAppCompatApplicationLocales(origAppLocales)
    }
  }

  @Test
  fun listItemWithInlineRunsAndNestedListRendersBoth() {
    fun text(id: String, value: String, bold: Boolean = false) =
      uiNode(id, NodeType.NODE_TYPE_TEXT) {
        it.setTextValue(value)
        if (bold) {
          it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_STRONG)
          it.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setTextStyle(com.google.aetherux.protocol.TextStyle.newBuilder().setFontWeight(700))
          )
        }
      }
    fun li(id: String, vararg children: com.google.aetherux.protocol.UINode) =
      uiNode(id, NodeType.NODE_TYPE_BOX) {
        it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_LI)
        it.setA11YRole("listitem")
        children.forEach(it::addChildren)
      }
    fun ul(id: String, vararg items: com.google.aetherux.protocol.UINode) =
      uiNode(id, NodeType.NODE_TYPE_STACK) {
        it.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_UL)
        it.setA11YRole("list")
        it.setListMarker(
          com.google.aetherux.protocol.ListMarkerInfo.newBuilder()
            .setStyle(com.google.aetherux.protocol.ListMarkerStyle.LIST_MARKER_STYLE_DISC)
        )
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        items.forEach(it::addChildren)
      }
    // The Markdown compiler's shape for `* **Native rendering**:` followed by an indented list.
    render(
      ul(
        "outer",
        li("li_ir", text("ir_b", "Cross-platform IR", bold = true), text("ir_t", ": compiles.")),
        li(
          "li_native",
          text("native_b", "Native rendering", bold = true),
          text("native_colon", ":"),
          ul(
            "inner",
            li(
              "li_android",
              text("android_b", "Android", bold = true),
              text("android_t", ": Compose."),
            ),
            li("li_web", text("web_b", "Web", bold = true), text("web_t", ": HTML.")),
          ),
        ),
      )
    )
    composeTestRule.onNode(hasText("Native rendering", substring = true)).assertExists()
    composeTestRule.onNode(hasText("Android", substring = true)).assertExists()
    composeTestRule.onNode(hasText("Web", substring = true)).assertExists()
  }

  /**
   * The same list shape as the Markdown compiler really emits it (`02_lists_and_tables.md`: a
   * bullet with inline runs, inline code, and an indented sub-list), linked through
   * `route_goldens_native` (`aether-base.css` + `aether-components.css` + `aether-docs.css` +
   * `global.css`) and rendered on the lean path the harness uses. Also verifies that the doc shell
   * state keys (`__ae_doc_drawer_open`, `__ae_doc_search_modal_open`) work on untrusted routes and
   * that `ae_doc_main` registers its scroll state via `aether-docs.css` (`overflow-y: auto`).
   */
  @Test
  fun markdownGoldenNestedListItemRendersItsTextAndSubList() {
    val linked = TestLinker.goldenRoute("compilers/md/testdata/golden/02_lists_and_tables.pb")
    val store = StateStore()
    // Leave `isTrusted = false` (default) to verify `__ae_doc_*` doc-shell state keys work on
    // untrusted routes without needing `sys.*` privilege.
    val vs = AetherHostState()
    applySerializedLayout(linked, vs, store)
    try {
      composeTestRule.setContent {
        RenderComposeNode(
          nodeId = checkNotNull(vs.getRootNodeId()),
          viewportState = vs,
          stateStore = store,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_drawer_open")).isEqualTo("false")
      assertThat(store.getState("__ae_doc_search_modal_open")).isEqualTo("false")
      assertThat(com.google.aetherux.render.ScrollRegistry.getNodeScrollTarget("ae_doc_main", vs))
        .isNotNull()
      composeTestRule.onNode(hasText("First item", substring = true)).assertExists()
      composeTestRule.onNode(hasText("Second item with", substring = true)).assertExists()
      composeTestRule.onNode(hasText("Nested item", substring = true)).assertExists()
      composeTestRule.onNode(hasText("Another nested item", substring = true)).assertExists()
      composeTestRule.onNode(hasText("Third item", substring = true)).assertExists()
    } finally {
      vs.close()
    }
  }

  /**
   * Cross-platform Markdown doc shell parity test (`07_doc_shell_navigation.pb`, mirroring iOS
   * `FlexLayoutBoundsTest.testMarkdownRichNestedListExpandsFullWidthWithoutOverlap` and
   * `testMarkdownDocShellHeaderButtonsAndDrawerChevronsHitTestAndDispatch`):
   * 1. Nested `<ul>` multi-line items under `* **Native rendering**:` span the full available row
   *    width (not clamped to `"Native rendering:"`) and stack vertically without overlap onto each
   *    other or onto `* **Extensibility**:`.
   * 2. Header icon buttons (`Copy`, `Theme`, `Search`, `Hamburger`) and drawer accordion chevron
   *    hit targets dispatch their actions cleanly inside `AetherHost`.
   */
  @Test
  fun markdownDocShellNestedListsHeaderControlsAndDrawerParity() {
    val linked = TestLinker.goldenRoute("compilers/md/testdata/golden/07_doc_shell_navigation.pb")
    val resolver = composeTestRule.activity.contentResolver
    val prevAnimScale =
      android.provider.Settings.Global.getFloat(
        resolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
        1f,
      )
    android.provider.Settings.Global.putFloat(
      resolver,
      android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
      0f,
    )
    val store = StateStore()
    val vs = AetherHostState()
    vs.isTrusted = true
    vs.serverBaseUrl = "http://127.0.0.1:1"
    applySerializedLayout(linked, vs, store)
    val recompositions = java.util.concurrent.ConcurrentHashMap<String, Int>()
    try {
      composeTestRule.setContent {
        androidx.compose.runtime.CompositionLocalProvider(
          com.google.aetherux.render.LocalRecompositionProbe provides
            { n ->
              recompositions.merge(n.id(vs.getRawHandleOrZero()).ifEmpty { "<anon>" }, 1, Int::plus)
            }
        ) {
          AetherHost(
            viewportState = vs,
            stateStore = store,
            modifier = Modifier.size(width = 360.dp, height = 1200.dp),
          )
        }
      }
      composeTestRule.waitForIdle()

      val density = composeTestRule.density.density
      fun textBoundsDp(prefix: String): Pair<Float, Float> {
        val node =
          composeTestRule
            .onNode(hasText(prefix, substring = true), useUnmergedTree = true)
            .fetchSemanticsNode()
        return (node.positionInRoot.y / density) to (node.size.height / density)
      }
      fun textWidthDp(prefix: String): Float =
        composeTestRule
          .onNode(hasText(prefix, substring = true), useUnmergedTree = true)
          .fetchSemanticsNode()
          .size
          .width / density

      val outerLeadWidth = textWidthDp("AI-first authoring:")
      val nestedSnippets =
        listOf(
          "Android: Native Jetpack Compose",
          "iOS: Native SwiftUI",
          "Web: Semantic HTML",
          "Windows: Native WinUI 3",
          "Flutter: Native Flutter widgets",
        )
      var prevBottomDp: Float? = null
      for (snippet in nestedSnippets) {
        val wDp = textWidthDp(snippet)
        val (topDp, hDp) = textBoundsDp(snippet)
        assertThat(wDp).isAtLeast(outerLeadWidth * 0.75f)
        assertThat(hDp).isAtLeast(32f)
        prevBottomDp?.let { assertThat(topDp).isAtLeast(it - 1f) }
        prevBottomDp = topDp + hDp
      }
      val (extTopDp, _) = textBoundsDp("Extensibility: Build custom components")
      assertThat(extTopDp).isAtLeast(checkNotNull(prevBottomDp) - 1f)

      // 1. Header Copy Markdown URL button
      composeTestRule.onNodeWithContentDescription("Copy Markdown URL").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_copied_page_md")).isEqualTo("true")

      // 2. Header Theme toggle updates sys.theme and synchronizes sys.is_dark. The toggle writes
      // sys.theme inline, but AetherHost mirrors it into sys.is_dark from a
      // `LaunchedEffect(isDark)` on Dispatchers.IO, which waitForIdle() does not wait for: wait for
      // the mirror to land instead of reading it the moment the UI goes idle.
      composeTestRule.onNodeWithContentDescription("Toggle color theme").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("sys.theme")).isEqualTo("dark")
      pumpUntil { store.getState("sys.is_dark") == "true" }
      assertThat(store.getState("sys.is_dark")).isEqualTo("true")
      composeTestRule.onNodeWithContentDescription("Toggle color theme").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("sys.theme")).isEqualTo("light")
      pumpUntil { store.getState("sys.is_dark") == "false" }
      assertThat(store.getState("sys.is_dark")).isEqualTo("false")

      // 3. Header Search trigger opens modal cleanly under standard waitForIdle() (including in
      // dark mode), ignores taps on the card body, and dismisses when tapping the modal scrim.
      composeTestRule.onNodeWithContentDescription("Toggle color theme").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("sys.theme")).isEqualTo("dark")

      recompositions.clear()
      composeTestRule.onNodeWithContentDescription("Search documentation").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_search_modal_open")).isEqualTo("true")
      assertThat(recompositions["ae_doc_search_card"]).isAtLeast(1)
      assertThat(recompositions["ae_search_input"]).isAtLeast(1)
      composeTestRule.onNode(hasText("ESC Close", substring = true)).assertExists()

      // Tapping inside the search card must not bleed through to the scrim behind it.
      composeTestRule.onNode(hasText("ESC Close", substring = true)).performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_search_modal_open")).isEqualTo("true")

      // Tapping the scrim below the top-aligned search card dismisses the modal.
      composeTestRule.onAllNodes(isRoot())[1].performTouchInput {
        click(Offset(width / 2f, height - 12f))
      }
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_search_modal_open")).isEqualTo("false")
      composeTestRule.onNode(hasText("ESC Close", substring = true)).assertDoesNotExist()

      composeTestRule.onNodeWithContentDescription("Toggle color theme").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("sys.theme")).isEqualTo("light")

      // 4. Hamburger opens mobile drawer; tapping right-side chevron collapses accordion group 0
      composeTestRule.onNodeWithContentDescription("Toggle navigation menu").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_drawer_open")).isEqualTo("true")
      composeTestRule.onNodeWithText("Recipes").assertExists()
      assertThat(store.getState("__ae_doc_sidebar_group_0")).isEqualTo("true")

      composeTestRule.onNodeWithContentDescription("Getting Started").performTouchInput {
        click(Offset(width - 10f, height / 2f))
      }
      composeTestRule.waitForIdle()
      assertThat(store.getState("__ae_doc_sidebar_group_0")).isEqualTo("false")
      composeTestRule.onNodeWithText("Recipes").assertDoesNotExist()
    } finally {
      com.google.aetherux.render.OpenDialogStack.clear()
      vs.close()
      android.provider.Settings.Global.putFloat(
        resolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
        prevAnimScale,
      )
    }
  }

  @Test
  fun dialogAndDrawerOverlaySurfacesHonorThemeAndIgnoreBackdropScrimTokens() {
    val lightScheme = TokenResolver.resolveColorScheme(isDark = false, highContrast = false)
    val darkScheme = TokenResolver.resolveColorScheme(isDark = true, highContrast = false)

    // 1. Self-styled dialog cards (`ae_search_modal` -> `ae_doc_search_card`, and
    // `.ae-dialog-overlay` -> `.ae-dialog-card`) resolve no redundant outer card surface, while a
    // bare DIALOG resolves to the active theme's `colorScheme.surface` (never hardcoded White).
    val docLinked =
      TestLinker.goldenRoute("compilers/md/testdata/golden/07_doc_shell_navigation.pb")
    val docVs = AetherHostState()
    val docStore = StateStore()
    applySerializedLayout(docLinked, docVs, docStore)
    try {
      docVs.applyColorSchemeSync(true)
      val vp = docVs.getRawHandle()
      val searchModal = upbFindById(vp, "ae_search_modal")
      val searchCard = upbFindById(vp, "ae_doc_search_card")
      assertThat(searchModal.isValid).isTrue()
      assertThat(searchCard.isValid).isTrue()
      assertThat(
          resolveAndroidDialogCardSurface(
            node = searchModal,
            singleChild = searchCard,
            vp = vp,
            isModal = true,
            hasSemanticActions = false,
            viewportState = docVs,
            colorScheme = darkScheme,
          )
        )
        .isNull()
    } finally {
      docVs.close()
    }

    // 2. `.ae-drawer` (`background-color: var(--color-surface-overlay)`) carries a translucent
    // backdrop scrim in both light (`rgba(15, 23, 42, 0.45)`) and dark (`rgba(0, 0, 0, 0.75)`)
    // themes; `resolveAndroidDrawerPanelBackground` must ignore that scrim fill in favor of the
    // panel child's surface or `colorScheme.surface`, while preserving an explicit opaque fill.
    val overlayRoot =
      uiNode("overlay_test_root", NodeType.NODE_TYPE_STACK) { root ->
        root.addChildren(
          uiNode("bare_dialog", NodeType.NODE_TYPE_DIALOG, mapOf("confirmText" to "Confirm")) { dlg
            ->
            dlg.setDialogVisibleKey("bare_open")
            dlg.addChildren(
              uiNode("bare_dialog_body", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Dark modal body")
              }
            )
            dlg.addActions(typedSetState("onConfirm", "confirmed", "yes"))
          }
        )
        root.addChildren(
          uiNode("scrim_drawer", NodeType.NODE_TYPE_DRAWER) { drw ->
            drw.addClassSelectors("ae-drawer")
            drw.setDrawerVisibleKey("drawer_open")
            drw.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder()
                    .setTokenKey("color-surface-overlay")
                )
            )
            drw.addChildren(
              uiNode("scrim_drawer_label", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Drawer item")
              }
            )
          }
        )
        root.addChildren(
          uiNode("baked_light_scrim_drawer", NodeType.NODE_TYPE_DRAWER) { drw ->
            drw.addClassSelectors("ae-drawer")
            drw.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0x730F172A)
                )
            )
          }
        )
        root.addChildren(
          uiNode("baked_dark_scrim_drawer", NodeType.NODE_TYPE_DRAWER) { drw ->
            drw.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xBF000000.toInt())
                )
            )
          }
        )
        root.addChildren(
          uiNode("opaque_drawer", NodeType.NODE_TYPE_DRAWER) { drw ->
            drw.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF1E293B.toInt())
                )
            )
          }
        )
      }
    val store = StateStore()
    store.setState("bare_open", "true")
    store.setState("drawer_open", "false")
    val vs = AetherHostState()
    applyTestScreen(vs, store, overlayRoot)
    try {
      val vp = vs.getRawHandle()
      val bareDialog = upbFindById(vp, "bare_dialog")
      val bareBody = upbFindById(vp, "bare_dialog_body")
      val scrimDrawer = upbFindById(vp, "scrim_drawer")
      val scrimDrawerChild = upbFindById(vp, "scrim_drawer_label")
      val bakedLightScrimDrawer = upbFindById(vp, "baked_light_scrim_drawer")
      val bakedDarkScrimDrawer = upbFindById(vp, "baked_dark_scrim_drawer")
      val opaqueDrawer = upbFindById(vp, "opaque_drawer")

      // Both token-key (`var(--color-surface-overlay)`) and baked ARGB (`rgba(15, 23, 42, 0.45)` =
      // `0x730F172A`, `rgba(0, 0, 0, 0.75)` = `0xBF000000`) backdrop scrims are filtered out.
      assertThat(isOverlayBackdropScrimColor(scrimDrawer, vp, scrimDrawer.classSelectors)).isTrue()
      assertThat(
          isOverlayBackdropScrimColor(
            bakedLightScrimDrawer,
            vp,
            bakedLightScrimDrawer.classSelectors,
          )
        )
        .isTrue()
      assertThat(
          isOverlayBackdropScrimColor(bakedDarkScrimDrawer, vp, bakedDarkScrimDrawer.classSelectors)
        )
        .isTrue()
      val lightDrawerBg =
        resolveAndroidDrawerPanelBackground(
          node = scrimDrawer,
          firstChild = scrimDrawerChild,
          vp = vp,
          isModal = true,
          viewportState = vs,
          colorScheme = lightScheme,
        )
      assertThat(lightDrawerBg).isEqualTo(lightScheme.surface)
      assertThat(lightDrawerBg.alpha).isEqualTo(1f)

      // Dark mode: `.ae-drawer` bakes `rgba(0, 0, 0, 0.75)` (`0xBF000000`), and `bare_dialog`
      // resolves to `darkScheme.surface` instead of hardcoded `Color.White`.
      vs.applyColorSchemeSync(true)
      assertThat(isOverlayBackdropScrimColor(scrimDrawer, vp, scrimDrawer.classSelectors)).isTrue()
      val darkDrawerBg =
        resolveAndroidDrawerPanelBackground(
          node = scrimDrawer,
          firstChild = scrimDrawerChild,
          vp = vp,
          isModal = true,
          viewportState = vs,
          colorScheme = darkScheme,
        )
      assertThat(darkDrawerBg).isEqualTo(darkScheme.surface)
      assertThat(darkDrawerBg.alpha).isEqualTo(1f)

      val bareDialogDarkBg =
        resolveAndroidDialogCardSurface(
          node = bareDialog,
          singleChild = bareBody,
          vp = vp,
          isModal = true,
          hasSemanticActions = true,
          viewportState = vs,
          colorScheme = darkScheme,
        )
      assertThat(bareDialogDarkBg).isEqualTo(darkScheme.surface)
      assertThat(bareDialogDarkBg).isNotEqualTo(Color.White)

      // An explicit opaque author background (`0xFF1E293B`) is not mistaken for a backdrop scrim.
      assertThat(isOverlayBackdropScrimColor(opaqueDrawer, vp, opaqueDrawer.classSelectors))
        .isFalse()
      assertThat(
          resolveAndroidDrawerPanelBackground(
            node = opaqueDrawer,
            firstChild = null,
            vp = vp,
            isModal = true,
            viewportState = vs,
            colorScheme = lightScheme,
          )
        )
        .isEqualTo(Color(0xFF1E293B))

      // Mount in dark mode and verify semantic action dispatch + modal lifecycle settle cleanly.
      composeTestRule.setContent {
        Theme(isDark = true) {
          RenderComposeNode(nodeId = overlayRoot.id, viewportState = vs, stateStore = store)
        }
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("Dark modal body").assertExists()
      composeTestRule.onNodeWithText("Confirm").performClick()
      composeTestRule.waitForIdle()
      assertThat(store.getState("confirmed")).isEqualTo("yes")
      assertThat(store.getState("bare_open")).isEqualTo("false")
      composeTestRule.onNodeWithText("Dark modal body").assertDoesNotExist()
    } finally {
      com.google.aetherux.render.OpenDialogStack.clear()
      vs.close()
    }
  }

  @Test
  fun datePickerConfirmDispatchesItsTypedOnChangeCommands() {
    val stateStore =
      render(
        uiNode("dp", NodeType.NODE_TYPE_DATE_PICKER) {
          it.setInputStateKey("dp_val")
          it.addActions(typedSetState("onChange", "dp_changed", "yes"))
        }
      )
    assertThat(stateStore.getState("dp_changed")).isNull()
    composeTestRule.onNode(hasClickAction() and hasText("Select Date")).performClick()
    composeTestRule.waitForIdle()
    // Confirming the platform dialog is the gesture that commits a date.
    val dialog = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
    assertThat(dialog).isInstanceOf(android.app.DatePickerDialog::class.java)
    dialog.getButton(android.content.DialogInterface.BUTTON_POSITIVE).performClick()
    Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("dp_val")).matches("\\d{4}-\\d{2}-\\d{2}")
    assertThat(stateStore.getState("dp_changed")).isEqualTo("yes")
  }

  // --- Diagnostics: failures that used to be swallowed --------------------------

  /** The SDK's own entries at [level] whose message contains [substring]. */
  private fun aetherLogs(level: Int, substring: String) =
    ShadowLog.getLogs().filter {
      it.tag == "AetherUX" && it.type == level && it.msg.contains(substring)
    }

  /** Everything the SDK wrote at WARN or above, which the hot paths below must not use. */
  private fun aetherLogsAtWarnOrAbove() =
    ShadowLog.getLogs().filter { it.tag == "AetherUX" && it.type >= AndroidLog.WARN }

  /**
   * Runs [body] with tracing on and the log buffer empty, then puts tracing back.
   *
   * [RenderLog.verbose] is process-wide, so leaving it on would change what every later test in
   * this JVM records.
   */
  private fun <T> withTracing(body: () -> T): T {
    ShadowLog.clear()
    RenderLog.verbose = true
    try {
      return body()
    } finally {
      RenderLog.verbose = false
    }
  }

  /**
   * [withTracing] and [aetherLogs] really do observe a trace.
   *
   * Without this, every assertion below that expects a log could be passing on an empty list for
   * reasons that have nothing to do with the code under test.
   */
  @Test
  fun tracingHelperCapturesAKnownGoodLine() {
    withTracing {
      RenderLog.v { "helper self check" }
      assertThat(aetherLogs(AndroidLog.DEBUG, "helper self check")).hasSize(1)
    }
    // And the flag really does gate it, which is what makes `v` free on the hot paths.
    ShadowLog.clear()
    RenderLog.v { "must not be recorded" }
    assertThat(aetherLogs(AndroidLog.DEBUG, "must not be recorded")).isEmpty()
  }

  /**
   * An unreadable OTA asset is traced instead of vanishing.
   *
   * A directory standing where a file is expected is the cheapest read that really throws:
   * `exists()` is true, so the loader commits to reading it, and `readBytes()` fails. The verdict
   * (`failed`) is the same as before the fix -- the difference the fix makes is that the reason is
   * now recoverable from the log -- so the trace is what this asserts.
   */
  @Test
  fun unreadableOtaAssetIsTracedRatherThanSwallowed() {
    val ctx = RuntimeEnvironment.getApplication()
    val assetName = "ota_broken_${System.nanoTime()}.png"
    assertThat(java.io.File(ctx.filesDir, "aether_ota_assets/$assetName").mkdirs()).isTrue()

    val loaded = withTracing {
      val result = runBlocking { loadImageSource("asset://$assetName", "img_ota", ctx, null) }
      assertThat(aetherLogs(AndroidLog.DEBUG, "OTA asset read failed")).isNotEmpty()
      // `loadImageSource` runs per image node, so nothing here may be louder than a trace.
      assertThat(aetherLogsAtWarnOrAbove()).isEmpty()
      result
    }
    assertThat(loaded.failed).isTrue()
  }

  /** The same read one level up, through a `LayoutCache`-resolved path. */
  @Test
  fun unreadableLayoutCacheAssetIsTracedRatherThanSwallowed() {
    val ctx = RuntimeEnvironment.getApplication()
    val assetName = "cached_broken_${System.nanoTime()}.png"
    val assetDir = java.io.File(ctx.filesDir, "cached_asset_${System.nanoTime()}")
    assertThat(assetDir.mkdirs()).isTrue()

    LayoutCache().use { cache ->
      cache.initialize(ctx)
      cache.registerAsset(assetName, assetDir.absolutePath, "test-hash")
      // If the native cache ever stops round-tripping the mapping the loader would skip this
      // branch entirely, so assert the precondition rather than let the test pass on nothing.
      assertThat(cache.resolveAsset(assetName)).isEqualTo(assetDir.absolutePath)

      val loaded = withTracing {
        val result = runBlocking { loadImageSource("asset://$assetName", "img_cache", ctx, cache) }
        assertThat(aetherLogs(AndroidLog.DEBUG, "Layout-cache asset read failed")).isNotEmpty()
        assertThat(aetherLogsAtWarnOrAbove()).isEmpty()
        result
      }
      assertThat(loaded.failed).isTrue()
    }
  }

  /**
   * A `data:` URI whose base64 payload cannot be decoded.
   *
   * The payload is a single character on purpose. This decoder skips characters that are not in the
   * base64 alphabet, so `"****"` decodes happily to nothing; a leftover character is a padding
   * error, which it does reject.
   */
  @Test
  fun malformedDataUriBitmapIsTracedRatherThanSwallowed() {
    withTracing {
      assertThat(decodeDataUriBitmap("data:image/png;base64,Q")).isNull()
      assertThat(aetherLogs(AndroidLog.DEBUG, "Data URI image decode failed")).isNotEmpty()
      assertThat(aetherLogsAtWarnOrAbove()).isEmpty()
    }
  }

  /** A DATE_PICKER bound that is shaped like a date but is not one. */
  @Test
  fun unparsableIsoDateBoundIsTracedRatherThanSwallowed() {
    withTracing {
      assertThat(parseIsoDateToMillis("2026-13-45")).isNull()
      assertThat(aetherLogs(AndroidLog.DEBUG, "Unparsable ISO date bound")).isNotEmpty()
      assertThat(aetherLogsAtWarnOrAbove()).isEmpty()
    }
  }

  // --- The lazy view's connection ------------------------------------------------

  /**
   * An `HttpURLConnection` that records its own release.
   *
   * [status] of null makes the response code throw, which is the path an unreachable host takes.
   * [gate], if given, parks the fetching thread inside `getInputStream` until the test opens it,
   * which is how a test gets to act while the coroutine is mid-fetch. Everything else is the
   * minimum the abstract class demands.
   */
  private class RecordingHttpConnection(
    url: java.net.URL,
    private val status: Int?,
    private val body: ByteArray = ByteArray(0),
    private val gate: java.util.concurrent.CountDownLatch? = null,
  ) : java.net.HttpURLConnection(url) {
    val disconnects = java.util.concurrent.atomic.AtomicInteger(0)

    /** Opened once the fetching thread has asked for the body. */
    val bodyRequested = java.util.concurrent.CountDownLatch(1)

    override fun connect() {}

    override fun disconnect() {
      disconnects.incrementAndGet()
    }

    override fun usingProxy(): Boolean = false

    override fun getResponseCode(): Int = status ?: throw java.io.IOException("unreachable")

    override fun getInputStream(): java.io.InputStream {
      bodyRequested.countDown()
      gate?.await()
      return java.io.ByteArrayInputStream(body)
    }
  }

  /**
   * Renders a LAZY_VIEW whose fetch is served by a connection this test can interrogate, and
   * returns it once the fetch has run.
   */
  private fun fetchLazyViewWith(status: Int?): RecordingHttpConnection {
    val opened = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), status).also { opened.add(it) }
    }
    try {
      render(
        uiNode("lv", NodeType.NODE_TYPE_LAZY_VIEW) {
          // Absolute, so `RuntimeEnv.resolve` hands it back without needing a configured host.
          it.setUrl("http://127.0.0.1:1/lazy_${System.nanoTime()}")
        }
      )
      composeTestRule.waitUntil(timeoutMillis = 10_000) {
        opened.isNotEmpty() && opened[0].disconnects.get() > 0
      }
    } finally {
      LazyViewHttp.opener = null
    }
    assertThat(opened).hasSize(1)
    return opened[0]
  }

  /**
   * A lazy view that is answered with a non-200 still releases its connection.
   *
   * `inputStream.use` is not enough on its own -- and on this path there is no stream to close at
   * all -- so without the `finally` the socket stays in the keep-alive pool.
   */
  @Test
  fun lazyViewFetchReleasesItsConnectionOnANon200() {
    assertThat(fetchLazyViewWith(404).disconnects.get()).isEqualTo(1)
  }

  /** And so does one whose fetch throws before there is any response at all. */
  @Test
  fun lazyViewFetchReleasesItsConnectionWhenTheFetchThrows() {
    assertThat(fetchLazyViewWith(null).disconnects.get()).isEqualTo(1)
  }

  /**
   * A lazy view that fails to load shows its nearest ERROR_BOUNDARY's FALLBACK instead of the
   * boundary's children, as Web's `lazy_views.ts` triggers its boundary. Both layout paths read the
   * mark from `sys.error_boundaries`.
   */
  @Test
  fun lazyViewLoadFailureShowsTheErrorBoundaryFallback() {
    LazyViewHttp.opener = { urlStr -> RecordingHttpConnection(java.net.URL(urlStr), 500) }
    try {
      val stateStore =
        render(
          uiNode("eb_root", NodeType.NODE_TYPE_STACK) { root ->
            root.addChildren(
              uiNode("eb", NodeType.NODE_TYPE_ERROR_BOUNDARY) { eb ->
                eb.addChildren(
                  uiNode("eb_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                    fb.addChildren(
                      uiNode("eb_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Oops") }
                    )
                  }
                )
                eb.addChildren(
                  uiNode("eb_lv", NodeType.NODE_TYPE_LAZY_VIEW) { lv ->
                    lv.setUrl("http://127.0.0.1:1/lazy_eb_${System.nanoTime()}")
                    lv.addChildren(
                      uiNode("eb_lv_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Loading") }
                    )
                  }
                )
              }
            )
          }
        )
      composeTestRule.waitUntil(timeoutMillis = 10_000) {
        composeTestRule.onAllNodesWithText("Oops").fetchSemanticsNodes().isNotEmpty()
      }
      assertThat(stateStore.getState("sys.error_boundaries")).isEqualTo("eb")
      composeTestRule.onNodeWithText("Loading").assertDoesNotExist()
    } finally {
      LazyViewHttp.opener = null
    }
  }

  // --- The lazy view's sub-viewport ----------------------------------------------

  /**
   * A lazy view's first load is a suspension source: its nearest SUSPENSE shows its FALLBACK while
   * the load is in flight (`sys.suspense_pending`), the content stays composed (the fetch runs),
   * and the content replaces the FALLBACK once it settles (README §7 rule 4d).
   */
  @Test
  fun lazyViewFirstLoadHoldsTheNearestSuspensePending() {
    val gate = java.util.concurrent.CountDownLatch(1)
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Lazy content"), gate).also {
        conns.add(it)
      }
    }
    try {
      val stateStore =
        render(
          uiNode("sus_root", NodeType.NODE_TYPE_STACK) { root ->
            root.addChildren(
              uiNode("sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
                sus.addChildren(
                  uiNode("sus_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                    fb.addChildren(
                      uiNode("sus_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Waiting") }
                    )
                  }
                )
                sus.addChildren(
                  uiNode("sus_lv", NodeType.NODE_TYPE_LAZY_VIEW) { lv ->
                    lv.setUrl("http://127.0.0.1:1/lazy_sus_${System.nanoTime()}")
                  }
                )
              }
            )
          }
        )
      // The fetch started although the content is hidden, and the FALLBACK shows meanwhile.
      composeTestRule.waitUntil(timeoutMillis = 10_000) { conns.isNotEmpty() }
      composeTestRule.waitUntil(timeoutMillis = 10_000) {
        composeTestRule.onAllNodesWithText("Waiting").fetchSemanticsNodes().isNotEmpty()
      }
      assertThat(stateStore.getState("sys.suspense_pending")).isEqualTo("sus")

      gate.countDown()
      composeTestRule.waitUntil(timeoutMillis = 10_000) {
        composeTestRule.onAllNodesWithText("Lazy content").fetchSemanticsNodes().isNotEmpty()
      }
      composeTestRule.onNodeWithText("Waiting").assertDoesNotExist()
      assertThat(stateStore.getState("sys.suspense_pending")).isEmpty()
      assertThat(stateStore.getState("sys.suspense_sources")).isEmpty()
    } finally {
      LazyViewHttp.opener = null
    }
  }

  /** A SUSPENSE with no FALLBACK is skipped: a load under it shows its content as it loads. */
  @Test
  fun aSuspenseWithoutAFallbackNeverGoesPending() {
    LazyViewHttp.opener = { urlStr -> RecordingHttpConnection(java.net.URL(urlStr), 500) }
    try {
      val stateStore =
        render(
          uiNode("nf_root", NodeType.NODE_TYPE_STACK) { root ->
            root.addChildren(
              uiNode("nf_sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
                sus.addChildren(
                  uiNode("nf_lv", NodeType.NODE_TYPE_LAZY_VIEW) { lv ->
                    lv.setUrl("http://127.0.0.1:1/lazy_nf_${System.nanoTime()}")
                    lv.addChildren(
                      uiNode("nf_lv_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Inline") }
                    )
                  }
                )
              }
            )
          }
        )
      composeTestRule.waitUntil(timeoutMillis = 10_000) {
        composeTestRule.onAllNodesWithText("Inline").fetchSemanticsNodes().isNotEmpty()
      }
      assertThat(stateStore.getState("sys.suspense_pending").orEmpty()).isEmpty()
    } finally {
      LazyViewHttp.opener = null
    }
  }

  // --- No first-frame flash (STATE_SEMANTICS.md §27 rule 5) ------------------------

  /**
   * A SUSPENSE whose content holds a lazy view is pending from the layout apply, before anything is
   * composed: its first frame is its FALLBACK. The view's own registration then replaces the core's
   * seed.
   */
  @Test
  fun aSuspenseHoldingALazyViewIsPendingFromTheLayoutApply() {
    val gate = java.util.concurrent.CountDownLatch(1)
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Lazy content"), gate).also {
        conns.add(it)
      }
    }
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val root =
      uiNode("seed_root", NodeType.NODE_TYPE_STACK) { r ->
        r.addChildren(
          uiNode("seed_sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
            sus.addChildren(
              uiNode("seed_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                fb.addChildren(
                  uiNode("seed_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Waiting") }
                )
              }
            )
            sus.addChildren(
              uiNode("seed_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
                it.setUrl("http://127.0.0.1:1/lazy_seed_${System.nanoTime()}")
              }
            )
          }
        )
      }
    try {
      applyTestScreen(viewportState, stateStore, root)
      assertThat(stateStore.getState("sys.suspense_pending")).isEqualTo("seed_sus")
      assertThat(stateStore.getState("sys.suspense_sources"))
        .isEqualTo("seed_sus|seed:${viewportState.getRawHandleOrZero()}")

      composeTestRule.mainClock.autoAdvance = false
      composeTestRule.setContent {
        RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
      }
      // The first frame already shows the FALLBACK.
      composeTestRule.mainClock.advanceTimeByFrame()
      composeTestRule.onNodeWithText("Waiting").assertExists()
      composeTestRule.mainClock.autoAdvance = true

      // The view registered its own source, which replaced the seed.
      pumpUntil { conns.isNotEmpty() }
      val sources = stateStore.getState("sys.suspense_sources").orEmpty()
      assertThat(sources).startsWith("seed_sus|lv:")
      assertThat(sources).doesNotContain("|seed")
      gate.countDown()
      pumpUntil {
        composeTestRule.onAllNodesWithText("Lazy content").fetchSemanticsNodes().isNotEmpty()
      }
      assertThat(stateStore.getState("sys.suspense_pending")).isEmpty()
    } finally {
      gate.countDown()
      LazyViewHttp.opener = null
    }
  }

  /** A seed no source claims (its lazy view never mounts) is dropped after the first frames. */
  @Test
  fun aSeedNoSourceClaimsIsDroppedAfterTheFirstFrames() {
    LazyViewHttp.opener = { urlStr -> RecordingHttpConnection(java.net.URL(urlStr), 404) }
    try {
      val stateStore =
        render(
          uiNode("unc_root", NodeType.NODE_TYPE_STACK) { r ->
            r.addChildren(
              uiNode("unc_sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
                sus.addChildren(
                  uiNode("unc_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                    fb.addChildren(
                      uiNode("unc_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Later") }
                    )
                  }
                )
                sus.addChildren(
                  // Hidden: the lazy view under it never mounts.
                  uiNode("unc_box", NodeType.NODE_TYPE_BOX) { box ->
                    box.setHidden(true)
                    box.addChildren(
                      uiNode("unc_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
                        it.setUrl("http://127.0.0.1:1/lazy_unc_${System.nanoTime()}")
                      }
                    )
                  }
                )
                sus.addChildren(
                  uiNode("unc_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Content") }
                )
              }
            )
          }
        )
      pumpUntil { stateStore.getState("sys.suspense_pending").isNullOrEmpty() }
      assertThat(stateStore.getState("sys.suspense_sources").orEmpty()).isEmpty()
      pumpUntil { composeTestRule.onAllNodesWithText("Content").fetchSemanticsNodes().isNotEmpty() }
    } finally {
      LazyViewHttp.opener = null
    }
  }

  /**
   * A real source replaces its suspense's seed, whichever viewport seeded it; a viewport drops only
   * its own seeds, so a nested lazy view's seeds survive its owner's settle.
   */
  @Test
  fun aRealSourceReplacesItsSuspensesSeedAndViewportsDropOnlyTheirOwn() {
    assertThat(nextSuspenseSources("a|seed:1 b|seed:1 a|seed:2", "a", "lv:1"))
      .containsExactly("b|seed:1", "a|lv:1")
      .inOrder()
    assertThat(unseededSuspenseSources("b|seed:1 a|lv:1 c|seed:2 d|seed", "1"))
      .containsExactly("a|lv:1", "c|seed:2")
      .inOrder()
  }

  /**
   * A lazy view's sub-viewport seeds its own suspenses, and its owner's settle leaves them: the
   * nested SUSPENSE's FALLBACK holds until the nested lazy view loads.
   */
  @Test
  fun aNestedLazyViewsSeedsSurviveItsOwnersSettle() {
    val gate = java.util.concurrent.CountDownLatch(1)
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    val nested =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setRoot(
          uiNode("n_root", NodeType.NODE_TYPE_STACK) { r ->
            r.addChildren(
              uiNode("n_sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
                sus.addChildren(
                  uiNode("n_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                    fb.addChildren(
                      uiNode("n_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Inner") }
                    )
                  }
                )
                sus.addChildren(
                  uiNode("n_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
                    it.setUrl("http://127.0.0.1:1/lazy_inner_${System.nanoTime()}")
                  }
                )
              }
            )
          }
        )
        .build()
        .toByteArray()
    LazyViewHttp.opener = { urlStr ->
      val inner = urlStr.contains("lazy_inner_")
      RecordingHttpConnection(
          java.net.URL(urlStr),
          200,
          if (inner) lazyPayload("Inner content") else nested,
          if (inner) gate else null,
        )
        .also { conns.add(it) }
    }
    try {
      val stateStore =
        render(
          uiNode("o_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
            it.setUrl("http://127.0.0.1:1/lazy_outer_${System.nanoTime()}")
          }
        )
      // The outer view loaded the nested layout, whose lazy view is fetching (gated).
      pumpUntil { conns.any { it.url.toString().contains("lazy_inner_") } }
      repeat(10) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        composeTestRule.waitForIdle()
      }
      assertThat(stateStore.getState("sys.suspense_pending")).isEqualTo("n_sus")
      composeTestRule.onNodeWithText("Inner").assertExists()
      gate.countDown()
      pumpUntil {
        composeTestRule.onAllNodesWithText("Inner content").fetchSemanticsNodes().isNotEmpty()
      }
    } finally {
      gate.countDown()
      LazyViewHttp.opener = null
    }
  }

  // --- When a lazy view loads (STATE_SEMANTICS.md "Lazy view loading") -------------

  /** A box this tall puts whatever follows it far more than a viewport below the screen. */
  private fun farSpacer(id: String) =
    uiNode(id, NodeType.NODE_TYPE_BOX) {
      it.setLayoutStyle(
        com.google.aetherux.protocol.LayoutStyle.newBuilder()
          .setHeight(dpValue(20_000f))
          .setFlexShrink(0f)
      )
    }

  /**
   * A collapsing header (§13) is a Material 3 large top app bar over the container's scroll view:
   * the title and action render in the bar, the header renders once, and a swipe up collapses it
   * (the collapsed fraction reaches the state key), while a swipe back down expands it again.
   */
  @Test
  fun collapsingHeaderIsAMaterialLargeTopAppBarThatCollapsesWithTheScroll() {
    val stateStore =
      render(
        uiNode("inbox_screen", NodeType.NODE_TYPE_BOX) { box ->
          box.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(600f))
          )
          box.setCollapsingHeader(
            com.google.aetherux.protocol.CollapsingHeader.newBuilder()
              .setVariant(
                com.google.aetherux.protocol.CollapsingHeaderVariant
                  .COLLAPSING_HEADER_VARIANT_LARGE
              )
              .setCollapsedFractionKey("inboxCollapsed")
              .setSnap(false)
          )
          box.addChildren(
            uiNode("inbox_bar", NodeType.NODE_TYPE_APP_BAR) { bar ->
              bar.addChildren(uiNode("inbox_title", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Inbox") })
              bar.addChildren(
                uiNode("inbox_search", NodeType.NODE_TYPE_BUTTON) { it.setTextValue("Search") }
              )
            }
          )
          box.addChildren(
            uiNode("inbox_list", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
              sv.setLayoutStyle(verticalStyle())
              for (i in 0 until 40) {
                sv.addChildren(
                  uiNode("inbox_row_$i", NodeType.NODE_TYPE_TEXT) {
                    it.setTextValue("Message $i")
                    it.setLayoutStyle(
                      com.google.aetherux.protocol.LayoutStyle.newBuilder()
                        .setHeight(dpValue(60f))
                        .setFlexShrink(0f)
                    )
                  }
                )
              }
            }
          )
        }
      )
    composeTestRule.onNodeWithText("Inbox").assertExists()
    composeTestRule.onNodeWithText("Search").assertExists()
    assertThat(composeTestRule.onAllNodesWithText("Search").fetchSemanticsNodes()).hasSize(1)
    assertThat(stateStore.getState("inboxCollapsed")).isEqualTo("0")
    composeTestRule.onNodeWithText("Message 3").performTouchInput { swipeUp() }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("inboxCollapsed")?.toFloat()).isGreaterThan(0f)
    repeat(3) { composeTestRule.onRoot().performTouchInput { swipeUp() } }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("inboxCollapsed")?.toFloat()).isEqualTo(1f)
    repeat(6) { composeTestRule.onRoot().performTouchInput { swipeDown() } }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("inboxCollapsed")).isEqualTo("0")
  }

  /**
   * A lazy view far below the screen waits; an `eager` one beside it loads at mount. Scrolling the
   * lazy one to within a viewport of the screen starts its load.
   */
  @Test
  fun offscreenLazyViewWaitsUntilScrolledNearWhileAnEagerOneLoadsAtOnce() {
    val base = "http://127.0.0.1:1/lazy_near_${System.nanoTime()}"
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Loaded")).also {
        conns.add(it)
      }
    }
    val scrollId = "lazy_near_sv_${System.nanoTime()}"
    val root =
      uiNode(scrollId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setLayoutStyle(verticalStyle())
        sv.addChildren(farSpacer("near_spacer"))
        sv.addChildren(
          uiNode("near_eager", NodeType.NODE_TYPE_LAZY_VIEW) {
            it.setUrl("${base}_eager")
            it.setLoadingStrategy(
              com.google.aetherux.protocol.LoadingStrategy.LOADING_STRATEGY_EAGER
            )
          }
        )
        sv.addChildren(
          uiNode("near_lazy", NodeType.NODE_TYPE_LAZY_VIEW) { it.setUrl("${base}_lazy") }
        )
      }
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, stateStore, root)
    val original = PerfFlags.lazyScrollByDefault
    try {
      PerfFlags.lazyScrollByDefault = false
      composeTestRule.setContent {
        RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
      }
      pumpUntil { conns.any { it.url.toString().endsWith("_eager.pb") } }
      repeat(20) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        composeTestRule.waitForIdle()
      }
      assertThat(conns.map { it.url.toString() }.filter { it.endsWith("_lazy.pb") }).isEmpty()

      val scrollState = ScrollRegistry.getNodeScrollTarget(scrollId)?.scrollState
      assertThat(scrollState).isNotNull()
      composeTestRule.runOnUiThread { scrollState!!.dispatchRawDelta(1_000_000f) }
      pumpUntil { conns.any { it.url.toString().endsWith("_lazy.pb") } }
    } finally {
      PerfFlags.lazyScrollByDefault = original
      ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      LazyViewHttp.opener = null
    }
  }

  /**
   * In a pending SUSPENSE's hidden content a lazy view has no box: the FALLBACK's position decides.
   * Far below the screen, the view does not load, and its first load still holds the SUSPENSE
   * pending from mount.
   */
  @Test
  fun lazyViewUnderAFarPendingSuspenseWaitsAndHoldsItsFallback() {
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Lazy content")).also {
        conns.add(it)
      }
    }
    try {
      val stateStore =
        render(
          uiNode("far_root", NodeType.NODE_TYPE_STACK) { root ->
            root.setLayoutStyle(verticalStyle())
            root.addChildren(farSpacer("far_spacer"))
            root.addChildren(
              uiNode("far_sus", NodeType.NODE_TYPE_SUSPENSE) { sus ->
                sus.addChildren(
                  uiNode("far_fb", NodeType.NODE_TYPE_FALLBACK) { fb ->
                    fb.addChildren(
                      uiNode("far_fb_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Later") }
                    )
                  }
                )
                sus.addChildren(
                  uiNode("far_lv", NodeType.NODE_TYPE_LAZY_VIEW) { lv ->
                    lv.setUrl("http://127.0.0.1:1/lazy_far_${System.nanoTime()}")
                  }
                )
              }
            )
          }
        )
      pumpUntil { stateStore.getState("sys.suspense_pending") == "far_sus" }
      repeat(20) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        composeTestRule.waitForIdle()
      }
      assertThat(conns).isEmpty()
      assertThat(stateStore.getState("sys.suspense_pending")).isEqualTo("far_sus")
    } finally {
      LazyViewHttp.opener = null
    }
  }

  /** The near test itself: one viewport of margin on every side, edges touching included. */
  @Test
  fun aViewportResizeAloneBringsAWaitingLazyViewNear() {
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 404).also { conns.add(it) }
    }
    val container = mutableStateOf(androidx.compose.ui.unit.IntSize(360, 300))
    val windowInfo =
      object : androidx.compose.ui.platform.WindowInfo {
        override val isWindowFocused: Boolean = true
        override val containerSize: androidx.compose.ui.unit.IntSize
          get() = container.value
      }
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val root =
      uiNode("rs_root", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(verticalStyle())
        stack.addChildren(
          uiNode("rs_spacer", NodeType.NODE_TYPE_BOX) {
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setHeight(dpValue(700f))
                .setFlexShrink(0f)
            )
          }
        )
        stack.addChildren(
          uiNode("rs_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
            it.setUrl("http://127.0.0.1:1/lazy_rs_${System.nanoTime()}")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    try {
      composeTestRule.setContent {
        androidx.compose.runtime.CompositionLocalProvider(
          androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(1f),
          androidx.compose.ui.platform.LocalWindowInfo provides windowInfo,
        ) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = viewportState,
            stateStore = stateStore,
          )
        }
      }
      // 700px down: beyond a 300px-tall viewport's 600px margin.
      repeat(20) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        composeTestRule.waitForIdle()
      }
      assertThat(conns).isEmpty()

      // Taller, the same box is within a viewport: nothing moved but the viewport's size.
      composeTestRule.runOnUiThread { container.value = androidx.compose.ui.unit.IntSize(360, 400) }
      pumpUntil { conns.isNotEmpty() }
    } finally {
      LazyViewHttp.opener = null
    }
  }

  /** The near test itself: one viewport of margin on every side, edges touching included. */
  @Test
  fun nearMeansWithinOneViewportOfTheScreen() {
    // On screen, and just inside / just outside the margin below and to the right.
    assertThat(isNearViewport(10f, 10f, 5f, 5f, 100f, 200f)).isTrue()
    assertThat(isNearViewport(0f, 400f, 5f, 5f, 100f, 200f)).isTrue()
    assertThat(isNearViewport(0f, 401f, 5f, 5f, 100f, 200f)).isFalse()
    assertThat(isNearViewport(201f, 0f, 5f, 5f, 100f, 200f)).isFalse()
    // Above and to the left: the far edge must reach the margin.
    assertThat(isNearViewport(0f, -205f, 5f, 5f, 100f, 200f)).isTrue()
    assertThat(isNearViewport(0f, -206f, 5f, 5f, 100f, 200f)).isFalse()
    assertThat(isNearViewport(-105f, 0f, 5f, 5f, 100f, 200f)).isTrue()
    // A zero-size box on the margin's edge counts, as an IntersectionObserver's does.
    assertThat(isNearViewport(0f, 400f, 0f, 0f, 100f, 200f)).isTrue()
  }

  /** The outermost pending SUSPENSE hides the view: its FALLBACK is the one on screen. */
  @Test
  fun theOutermostPendingSuspenseStandsInForAHiddenLazyView() {
    val nearestFirst = listOf("inner", "middle", "outer")
    assertThat(hidingSuspenseId("inner middle", nearestFirst)).isEqualTo("middle")
    assertThat(hidingSuspenseId("inner", nearestFirst)).isEqualTo("inner")
    assertThat(hidingSuspenseId("outer inner", nearestFirst)).isEqualTo("outer")
    assertThat(hidingSuspenseId("other", nearestFirst)).isNull()
    assertThat(hidingSuspenseId(null, nearestFirst)).isNull()
  }

  // --- The lazy view's sub-viewport ----------------------------------------------

  /**
   * Every viewport handle the SDK still considers live.
   *
   * `AetherHostState.close()` calls `unregisterViewportHandle`, which empties both of these for
   * that handle, so a handle that is still in here after the fetch has finished is one that was
   * never closed. 0 is not a handle; it is what `activeViewportHandle` is reset to.
   */
  private fun registeredViewportHandles(): Set<Long> =
    (viewportHandleByTreeGeneration.values + activeViewportHandle).filter { it != 0L }.toSet()

  /**
   * A one-node screen, serialized the way the lazy-view fetch expects to receive it.
   *
   * Deliberately no `screen_id`: the fetch also reads these bytes as a `LayoutResponse`, where
   * field 1 is `lfh`, and a non-blank one would push a bogus entry into the process-wide `LfhCache`
   * and follow every later test around.
   */
  private fun lazyPayload(text: String): ByteArray =
    com.google.aetherux.protocol.UIScreen.newBuilder()
      .setRoot(uiNode("lazy_root", NodeType.NODE_TYPE_TEXT) { it.setTextValue(text) })
      .build()
      .toByteArray()

  /**
   * A lazy view cancelled while its handoff is still pending closes the viewport it built.
   *
   * The viewport is constructed on the IO thread and only becomes the DisposableEffect's
   * responsibility once it has been assigned on the main thread. Cancelling in between used to
   * orphan its native arena, with no finalizer to collect it.
   *
   * The gate is what makes this deterministic rather than a race: the fetch is parked with the body
   * unread, the composition is torn down while it is parked, and only then is it let go -- so the
   * `withContext(Main)` it reaches next is guaranteed to be running under a cancelled job.
   */
  @Test
  fun lazyViewClosesItsViewportWhenCancelledBeforeTheHandoff() {
    val gate = java.util.concurrent.CountDownLatch(1)
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Lazy content"), gate).also {
        conns.add(it)
      }
    }
    val visible = androidx.compose.runtime.mutableStateOf(true)
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val root =
      uiNode("lv_cancel", NodeType.NODE_TYPE_LAZY_VIEW) {
        it.setUrl("http://127.0.0.1:1/lazy_cancel_${System.nanoTime()}")
      }
    applyTestScreen(viewportState, stateStore, root)

    withTracing {
      try {
        composeTestRule.setContent {
          if (visible.value) {
            RenderComposeNode(
              nodeId = root.id,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
        }
        composeTestRule.waitUntil(timeoutMillis = 10_000) { conns.isNotEmpty() }
        assertThat(conns[0].bodyRequested.await(10, java.util.concurrent.TimeUnit.SECONDS)).isTrue()

        // Taken here on purpose: the outer viewport is registered by now and the sub-viewport
        // cannot exist yet, so anything new after this point is the sub-viewport.
        val before = registeredViewportHandles()

        // Tear the lazy view out of the composition. This cancels the LaunchedEffect while the
        // fetch is parked, so the handoff it reaches next will not run.
        visible.value = false
        composeTestRule.waitForIdle()

        gate.countDown()
        // The fetch disconnects as soon as it has read the body, before it parses the layout and
        // reaches the handoff, so the disconnect settles nothing. Wait for the subcomponent to be
        // built -- without it the set below would be empty for the uninteresting reason that there
        // was never anything to leak -- and then for the unpublished viewport to be closed: a
        // leak never empties the set, and the wait fails.
        pumpUntil { aetherLogs(AndroidLog.DEBUG, "Lazy view parsed subcomponent").isNotEmpty() }
        pumpUntil { registeredViewportHandles().minus(before).isEmpty() }
      } finally {
        gate.countDown()
        LazyViewHttp.opener = null
      }
    }
  }

  /**
   * Pumps the main looper until [condition] holds.
   *
   * `composeTestRule.waitUntil` drives Compose's own clock but does not run main-looper work posted
   * from another thread, so a `withContext(Dispatchers.Main)` handoff made by a background fetch
   * never executes under it and the wait just times out.
   */
  private fun pumpUntil(timeoutMillis: Long = 10_000, condition: () -> Boolean) {
    val deadline = System.currentTimeMillis() + timeoutMillis
    while (System.currentTimeMillis() < deadline && !condition()) {
      Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      composeTestRule.waitForIdle()
      Thread.sleep(5)
    }
    assertThat(condition()).isTrue()
  }

  /**
   * The viewport a lazy view successfully published is left open.
   *
   * This is the other half of the fix, and the obvious way to get it wrong: `withContext` throws on
   * cancellation even when its block has already completed, so a naive "close it if the coroutine
   * was cancelled" would destroy the arena the composition is rendering from. The assertion is the
   * rendered text, which can only come through a live handle -- a closed viewport reports handle 0,
   * whose root is invalid, and the builder falls back to the lazy view's own children, of which
   * there are none.
   */
  @Test
  fun lazyViewKeepsTheViewportItPublished() {
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyPayload("Lazy content")).also {
        conns.add(it)
      }
    }
    try {
      render(
        uiNode("lv_ok", NodeType.NODE_TYPE_LAZY_VIEW) {
          it.setUrl("http://127.0.0.1:1/lazy_ok_${System.nanoTime()}")
        }
      )
      // The fetch disconnects before it parses and publishes the layout, so wait for what the
      // published viewport renders, not for the disconnect.
      pumpUntil {
        composeTestRule.onAllNodes(hasText("Lazy content")).fetchSemanticsNodes().isNotEmpty()
      }
    } finally {
      LazyViewHttp.opener = null
    }
    composeTestRule.onNode(hasText("Lazy content")).assertExists()
  }

  // --- A bound url (a dynamic `src`) ---------------------------------------------

  /**
   * A new value of a LAZY_VIEW's bound `url` loads the new layout. The old layout stays on screen
   * while the new one loads (no flash), and once the new one is published the old sub-viewport is
   * closed: its subtree (keyed on the url it was loaded for) leaves the composition with it.
   */
  @Test
  fun lazyViewReloadsWhenItsBoundUrlChanges() {
    val base = "http://127.0.0.1:1/lazy_bound_${System.nanoTime()}"
    val gateA = java.util.concurrent.CountDownLatch(1)
    val gate = java.util.concurrent.CountDownLatch(1)
    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      val isB = urlStr.endsWith("_b.pb")
      RecordingHttpConnection(
          java.net.URL(urlStr),
          200,
          lazyPayload(if (isB) "Second route" else "First route"),
          if (isB) gate else gateA,
        )
        .also { conns.add(it) }
    }
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    stateStore.setState("lv_url", "${base}_a")
    val root =
      uiNode("lv_bound", NodeType.NODE_TYPE_LAZY_VIEW) {
        it.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("url")
            .setAst(
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setIdentExpr(
                  com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("lv_url")
                )
            )
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    try {
      composeTestRule.setContent {
        RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
      }
      pumpUntil { conns.isNotEmpty() }
      // Taken while the first fetch is parked: every viewport after this is a lazy sub-viewport.
      val beforeLoad = registeredViewportHandles()
      gateA.countDown()
      pumpUntil {
        composeTestRule.onAllNodes(hasText("First route")).fetchSemanticsNodes().isNotEmpty()
      }
      val firstSubViewport = registeredViewportHandles() - beforeLoad
      assertThat(firstSubViewport).isNotEmpty()

      composeTestRule.runOnUiThread {
        stateStore.setState("lv_url", "${base}_b")
        viewportState.applyDataUpdate(mapOf("lv_url" to "${base}_b"))
      }
      pumpUntil { conns.size == 2 }
      assertThat(conns[1].url.toString()).endsWith("_b.pb")
      assertThat(conns[1].bodyRequested.await(10, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      // The old layout is still up while the new one loads.
      composeTestRule.onNode(hasText("First route")).assertExists()

      gate.countDown()
      pumpUntil {
        composeTestRule.onAllNodes(hasText("Second route")).fetchSemanticsNodes().isNotEmpty()
      }
      composeTestRule.onNode(hasText("First route")).assertDoesNotExist()
      // The first layout's sub-viewport was closed when the second replaced it.
      pumpUntil { registeredViewportHandles().intersect(firstSubViewport).isEmpty() }
    } finally {
      gateA.countDown()
      gate.countDown()
      LazyViewHttp.opener = null
    }
  }

  /**
   * Regression test for LazyView trust & origin-session isolation:
   * - In a dev_host origin session, LazyView resolves against session.serverBaseUrl without
   *   RuntimeEnv.basePath, omits host credentials and X-Aether-LFHs, and copies sessionOrigin,
   *   serverBaseUrl, nativeAssetScope, and capabilityConsent to the sub-viewport so host-only
   *   commands inside the lazy subtree stay blocked.
   * - On an untrusted host route, LazyView suppresses host credentials as well.
   */
  @Test
  fun lazyViewIsolatesOriginSessionAndUntrustedRoutes() {
    val hostBase = "https://host.example"
    val sessionOrigin = "https://session.example"
    val prevBaseUrl = com.google.aetherux.render.RuntimeEnv.baseUrl
    val prevBasePath = com.google.aetherux.render.RuntimeEnv.basePath
    val prevAuthPolicy = com.google.aetherux.render.Auth.policy
    val prevAuthProvider = com.google.aetherux.render.Auth.provider
    val providerCalls = java.util.concurrent.atomic.AtomicInteger(0)
    val hostFnCalls = java.util.concurrent.atomic.AtomicInteger(0)
    com.google.aetherux.render.RuntimeEnv.baseUrl = hostBase
    com.google.aetherux.render.RuntimeEnv.basePath = "/host_prefix"
    com.google.aetherux.render.Auth.policy =
      com.google.aetherux.render.AuthPolicy(enabled = true, mode = 2, origins = listOf(hostBase))
    com.google.aetherux.render.Auth.provider =
      object : com.google.aetherux.render.CredentialProvider {
        override fun credentialFor(
          request: com.google.aetherux.render.CredentialRequest
        ): com.google.aetherux.render.Credential? {
          providerCalls.incrementAndGet()
          return com.google.aetherux.render.Credential.bearer("host-secret")
        }
      }
    com.google.aetherux.render.HostFunctionRegistry.register("test.lazyHostOnly") {
      hostFnCalls.incrementAndGet()
      ByteArray(0)
    }

    val lazyButtonPayload =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setRoot(
          uiNode("lazy_btn", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setTextValue("Invoke Host Fn")
            b.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onTap")
                .addCommands(
                  com.google.aetherux.protocol.Command.newBuilder()
                    .setType(
                      com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION
                    )
                    .setInvokeHostFunctionParams(
                      com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
                        .setFunctionId("test.lazyHostOnly")
                    )
                )
            )
          }
        )
        .build()
        .toByteArray()

    val conns = CopyOnWriteArrayList<RecordingHttpConnection>()
    LazyViewHttp.opener = { urlStr ->
      RecordingHttpConnection(java.net.URL(urlStr), 200, lazyButtonPayload).also { conns.add(it) }
    }

    val sessionStore = StateStore()
    val sessionVp =
      AetherHostState().apply {
        isTrusted = true
        serverBaseUrl = sessionOrigin
        this.sessionOrigin = sessionOrigin
        nativeAssetScope = 77L
      }
    val sessionRoot =
      uiNode("session_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
        it.setUrl("/lazy_sub")
        it.setLoadingStrategy(
          com.google.aetherux.protocol.LoadingStrategy.LOADING_STRATEGY_EAGER
        )
      }
    applyTestScreen(sessionVp, sessionStore, sessionRoot)

    val untrustedStore = StateStore()
    val untrustedVp =
      AetherHostState().apply {
        isTrusted = false
        serverBaseUrl = hostBase
      }
    val untrustedRoot =
      uiNode("untrusted_lv", NodeType.NODE_TYPE_LAZY_VIEW) {
        it.setUrl("$hostBase/lazy_untrusted")
        it.setLoadingStrategy(
          com.google.aetherux.protocol.LoadingStrategy.LOADING_STRATEGY_EAGER
        )
      }
    applyTestScreen(untrustedVp, untrustedStore, untrustedRoot)

    val showUntrusted = mutableStateOf(false)
    try {
      composeTestRule.setContent {
        if (!showUntrusted.value) {
          RenderComposeNode(
            nodeId = sessionRoot.id,
            viewportState = sessionVp,
            stateStore = sessionStore,
          )
        } else {
          RenderComposeNode(
            nodeId = untrustedRoot.id,
            viewportState = untrustedVp,
            stateStore = untrustedStore,
          )
        }
      }
      pumpUntil {
        composeTestRule.onAllNodes(hasText("Invoke Host Fn")).fetchSemanticsNodes().isNotEmpty()
      }
      assertThat(conns).hasSize(1)
      assertThat(conns[0].url.toString()).isEqualTo("$sessionOrigin/lazy_sub.pb")
      assertThat(conns[0].getRequestProperty("Authorization")).isNull()
      assertThat(conns[0].useCaches).isFalse()
      assertThat(conns[0].instanceFollowRedirects).isFalse()
      assertThat(providerCalls.get()).isEqualTo(0)

      // Clicking the button inside the lazy subtree must still enforce subViewport.sessionOrigin.
      composeTestRule.onNodeWithText("Invoke Host Fn").performClick()
      repeat(10) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        composeTestRule.waitForIdle()
      }
      assertThat(hostFnCalls.get()).isEqualTo(0)

      // Untrusted host route LazyView must also suppress host credentials.
      composeTestRule.runOnUiThread { showUntrusted.value = true }
      pumpUntil { conns.size >= 2 }
      assertThat(conns[1].url.toString()).isEqualTo("$hostBase/lazy_untrusted.pb")
      assertThat(conns[1].getRequestProperty("Authorization")).isNull()
      assertThat(providerCalls.get()).isEqualTo(0)
    } finally {
      LazyViewHttp.opener = null
      com.google.aetherux.render.HostFunctionRegistry.unregister("test.lazyHostOnly")
      com.google.aetherux.render.Auth.provider = prevAuthProvider
      com.google.aetherux.render.Auth.policy = prevAuthPolicy
      com.google.aetherux.render.RuntimeEnv.basePath = prevBasePath
      com.google.aetherux.render.RuntimeEnv.baseUrl = prevBaseUrl
      sessionVp.close()
      untrustedVp.close()
      sessionStore.close()
      untrustedStore.close()
    }
  }
}
