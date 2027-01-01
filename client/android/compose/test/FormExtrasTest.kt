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

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.FilePickerAdapter
import com.google.aetherux.adapter.FilePickerOptions
import com.google.aetherux.adapter.PickedFile
import com.google.aetherux.protocol.CssPointerEvents
import com.google.aetherux.protocol.InputType
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.SemanticTag
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.PopoverLightDismiss
import com.google.aetherux.render.PopoverMode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.acceptedMediaTypesToMimeTypes
import com.google.aetherux.render.columnFieldWidthDp
import com.google.aetherux.render.datalistOptionValues
import com.google.aetherux.render.datalistSuggestions
import com.google.aetherux.render.fileInputButtonLabel
import com.google.aetherux.render.fileInputSelection
import com.google.aetherux.render.fileInputStatusLabel
import com.google.aetherux.render.initiallySelectedOptionValue
import com.google.aetherux.render.isContentEditableValue
import com.google.aetherux.render.isPointerEventsNone
import com.google.aetherux.render.nextPopoverOpenState
import com.google.aetherux.render.popoverModeOf
import com.google.aetherux.render.popoverOpenStateKey
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * HTML form and popover features without a node type of their own (FormExtras.kt): `<datalist>`
 * suggestions, `size` / `cols` widths, `contenteditable`, `<input type=file>`, `<option selected>`
 * and the popover API. Each has an iOS twin in `AetherHostFormAndRouterTest.swift`.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class FormExtrasTest : ComponentRegistryTestBase() {

  private fun arenaNode(
    root: com.google.aetherux.protocol.UINode,
    id: String,
  ): Pair<Long, com.google.aetherux.render.UpbNode> {
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, StateStore(), root)
    val vp = viewportState.getRawHandle()
    val n = com.google.aetherux.render.upbFindById(vp, id)
    assertThat(n.isValid).isTrue()
    return vp to n
  }

  private fun textNode(id: String, text: String) =
    uiNode(id, NodeType.NODE_TYPE_TEXT) { it.setTextValue(text) }

  private fun datalistScreen() =
    uiNode("root", NodeType.NODE_TYPE_STACK) {
      it.addChildren(
        uiNode("fruit_in", NodeType.NODE_TYPE_INPUT) { i ->
          i.setDatalistId("fruits")
          i.setInputStateKey("fruit")
          i.addActions(typedSetState("onChange", "changed", "yes"))
        }
      )
      it.addChildren(
        uiNode("fruits", NodeType.NODE_TYPE_BOX) { d ->
          d.setSemanticTag(SemanticTag.SEMANTIC_TAG_DATALIST)
          d.addChildren(textNode("o1", "Apple"))
          d.addChildren(textNode("o2", "Banana"))
          d.addChildren(textNode("o3", "Blackberry"))
        }
      )
    }

  // --- <datalist> ---------------------------------------------------------------------------

  @Test
  fun datalistSuggestionsFilterCaseInsensitively() {
    val options = listOf("Apple", "Banana", "Blackberry", "Banana")
    assertThat(datalistSuggestions(options, "")).containsExactly("Apple", "Banana", "Blackberry")
    assertThat(datalistSuggestions(options, "AN")).containsExactly("Banana")
    assertThat(datalistSuggestions(options, "b")).containsExactly("Banana", "Blackberry").inOrder()
    // The field already holds the only match: nothing left to suggest.
    assertThat(datalistSuggestions(options, "Banana")).isEmpty()
    assertThat(datalistSuggestions(options, "kiwi")).isEmpty()
  }

  @Test
  fun datalistOptionsComeFromTheListNodeChildren() {
    val (vp, input) = arenaNode(datalistScreen(), "fruit_in")
    assertThat(input.datalistOptionValues(vp))
      .containsExactly("Apple", "Banana", "Blackberry")
      .inOrder()
  }

  @Test
  fun pickingADatalistSuggestionCommitsItLikeAnEdit() {
    val store = render(datalistScreen())
    val field = composeTestRule.onNode(hasSetTextAction())
    field.performClick()
    field.performTextInput("an")
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Banana") and hasClickAction()).performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("fruit")).isEqualTo("Banana")
    assertThat(store.getState("changed")).isEqualTo("yes")
    composeTestRule.onNode(hasSetTextAction() and hasText("Banana")).assertExists()
  }

  // --- size / cols --------------------------------------------------------------------------

  @Test
  fun columnWidthIsColumnsTimesZeroWidthPlusPadding() {
    assertThat(columnFieldWidthDp(10, 8f, 24f)).isEqualTo(104f)
    assertThat(columnFieldWidthDp(0, 8f, 24f)).isNull()
    assertThat(columnFieldWidthDp(-3, 8f, 24f)).isNull()
  }

  @Test
  fun sizedInputIsNarrowerThanAnUnsizedOne() {
    render(
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("narrow", NodeType.NODE_TYPE_INPUT) { i ->
            i.setVisibleColumnCount(4)
            i.setTextValue("n")
          }
        )
        it.addChildren(uiNode("wide", NodeType.NODE_TYPE_INPUT) { i -> i.setTextValue("w") })
      }
    )
    val narrow = composeTestRule.onNode(hasSetTextAction() and hasText("n")).getBoundsInRoot()
    val wide = composeTestRule.onNode(hasSetTextAction() and hasText("w")).getBoundsInRoot()
    val narrowWidth = narrow.right - narrow.left
    // 4ch of 14sp text plus the default box's 24dp of side padding.
    assertThat(narrowWidth).isGreaterThan(30.dp)
    assertThat(narrowWidth).isLessThan(120.dp)
    assertThat(narrowWidth).isLessThan(wide.right - wide.left)
  }

  // --- contenteditable ----------------------------------------------------------------------

  @Test
  fun contentEditableValues() {
    assertThat(isContentEditableValue("true")).isTrue()
    assertThat(isContentEditableValue("TRUE")).isTrue()
    assertThat(isContentEditableValue("plaintext-only")).isTrue()
    assertThat(isContentEditableValue("false")).isFalse()
    assertThat(isContentEditableValue("")).isFalse()
  }

  @Test
  fun contentEditableTextEditsWriteTheBoundKeyAndFireOnInput() {
    val store =
      render(
        uiNode("ce", NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("Hello")
          it.setContentEditable("true")
          it.setInputStateKey("ce_val")
          it.addActions(typedSetState("onInput", "typed", "yes"))
        }
      )
    val editable = composeTestRule.onNode(hasSetTextAction() and hasText("Hello"))
    editable.performClick()
    editable.performTextReplacement("World")
    composeTestRule.waitForIdle()
    assertThat(store.getState("ce_val")).isEqualTo("World")
    assertThat(store.getState("typed")).isEqualTo("yes")
  }

  @Test
  fun textWithoutContentEditableIsNotEditable() {
    render(uiNode("plain", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Static") })
    composeTestRule.onNode(hasText("Static")).assertExists()
    composeTestRule.onNode(hasSetTextAction()).assertDoesNotExist()
  }

  // --- <input type=file> --------------------------------------------------------------------

  @Test
  fun acceptedMediaTypesMapExtensionsAndDropUnknowns() {
    val table = mapOf("pdf" to "application/pdf", "png" to "image/png")
    assertThat(
        acceptedMediaTypesToMimeTypes(
          listOf("image/*", ".PDF", " .png ", ".nope", "", "image/*", "bogus"),
          table::get,
        )
      )
      .containsExactly("image/*", "application/pdf", "image/png")
      .inOrder()
    assertThat(acceptedMediaTypesToMimeTypes(emptyList(), table::get)).isEmpty()
  }

  @Test
  fun fileSelectionJoinsUrisAndNames() {
    val sel =
      fileInputSelection(
        listOf(PickedFile("content://a", "a.pdf"), PickedFile("content://b", "b.png"))
      )
    assertThat(sel.value).isEqualTo("content://a\ncontent://b")
    assertThat(sel.names).isEqualTo("a.pdf, b.png")
    assertThat(fileInputButtonLabel(false)).isEqualTo("Choose file")
    assertThat(fileInputButtonLabel(true)).isEqualTo("Choose files")
    assertThat(fileInputStatusLabel("")).isEqualTo("No file chosen")
  }

  @Test
  fun fileInputPicksThroughTheHostPickerAndWritesItsKeys() {
    var seenOptions: FilePickerOptions? = null
    val previous = DeviceHardware.filePickerAdapter
    DeviceHardware.filePickerAdapter =
      object : FilePickerAdapter {
        override fun showFilePicker(
          options: FilePickerOptions,
          onResult: (List<PickedFile>?) -> Unit,
        ) {
          seenOptions = options
          onResult(listOf(PickedFile("content://docs/1", "report.pdf")))
        }
      }
    try {
      val store =
        render(
          uiNode("doc", NodeType.NODE_TYPE_INPUT) {
            it.setInputType(InputType.INPUT_TYPE_FILE)
            it.setInputStateKey("doc")
            it.addAcceptedMediaTypes("application/pdf")
            it.addAcceptedMediaTypes("image/*")
            it.addActions(typedSetState("onChange", "picked", "yes"))
          },
          trusted = true,
        )
      composeTestRule.onNode(hasText("No file chosen")).assertExists()
      composeTestRule.onNode(hasText("Choose file") and hasClickAction()).performClick()
      composeTestRule.waitForIdle()
      assertThat(seenOptions?.mimeTypes).containsExactly("application/pdf", "image/*").inOrder()
      assertThat(seenOptions?.multiple).isFalse()
      assertThat(store.getState("doc")).isEqualTo("content://docs/1")
      assertThat(store.getState("doc.name")).isEqualTo("report.pdf")
      assertThat(store.getState("picked")).isEqualTo("yes")
      composeTestRule.onNode(hasText("report.pdf")).assertExists()
    } finally {
      DeviceHardware.filePickerAdapter = previous
    }
  }

  @Test
  fun fileInputIsDisabledOnUntrustedRoutes() {
    render(
      uiNode("doc", NodeType.NODE_TYPE_INPUT) {
        it.setInputType(InputType.INPUT_TYPE_FILE)
        it.setAllowsMultipleSelection(true)
      },
      trusted = false,
    )
    composeTestRule.onNode(hasText("Choose files") and hasClickAction()).assertIsNotEnabled()
  }

  @Test
  fun fileInputIsEnabledOnTrustedRoutes() {
    render(
      uiNode("doc", NodeType.NODE_TYPE_INPUT) { it.setInputType(InputType.INPUT_TYPE_FILE) },
      trusted = true,
    )
    composeTestRule.onNode(hasText("Choose file") and hasClickAction()).assertIsEnabled()
  }

  // --- <option selected> --------------------------------------------------------------------

  private fun pickerWithSelected(multiple: Boolean) =
    uiNode("pk", NodeType.NODE_TYPE_PICKER) {
      it.setAllowsMultipleSelection(multiple)
      it.addSelectOptions(option("One", "1"))
      it.addSelectOptions(option("Two", "2").setIsSelected(true))
      it.addSelectOptions(option("Three", "3").setIsSelected(true))
    }

  @Test
  fun isSelectedOptionsGiveThePickerItsInitialValue() {
    val (vp, single) = arenaNode(pickerWithSelected(multiple = false), "pk")
    assertThat(single.initiallySelectedOptionValue(vp, multiple = false)).isEqualTo("2")
    val (vp2, multi) = arenaNode(pickerWithSelected(multiple = true), "pk")
    assertThat(multi.initiallySelectedOptionValue(vp2, multiple = true)).isEqualTo("2,3")
    val (vp3, none) =
      arenaNode(
        uiNode("pk", NodeType.NODE_TYPE_PICKER) { it.addSelectOptions(option("One", "1")) },
        "pk",
      )
    assertThat(none.initiallySelectedOptionValue(vp3, multiple = false)).isNull()
  }

  @Test
  fun pickerShowsTheIsSelectedOption() {
    render(pickerWithSelected(multiple = false))
    composeTestRule.onNode(hasText("Two") and hasClickAction()).assertExists()
  }

  @Test
  fun boundPickerWithAStoredValueIgnoresIsSelected() {
    val store = StateStore()
    val viewportState = AetherHostState()
    val root =
      uiNode("pk", NodeType.NODE_TYPE_PICKER) {
        it.setInputStateKey("choice")
        it.addSelectOptions(option("One", "1"))
        it.addSelectOptions(option("Two", "2").setIsSelected(true))
      }
    store.setState("choice", "1")
    applyTestScreen(viewportState, store, root)
    composeTestRule.setContent {
      com.google.aetherux.render.RenderComposeNode(
        nodeId = root.id,
        viewportState = viewportState,
        stateStore = store,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("One") and hasClickAction()).assertExists()
  }

  // --- Popover API --------------------------------------------------------------------------

  @Test
  fun popoverModesAndTargetActions() {
    assertThat(popoverModeOf("")).isNull()
    assertThat(popoverModeOf("auto")).isEqualTo(PopoverMode.AUTO)
    assertThat(popoverModeOf("Hint")).isEqualTo(PopoverMode.HINT)
    assertThat(popoverModeOf("manual")).isEqualTo(PopoverMode.MANUAL)
    assertThat(popoverModeOf("bogus")).isEqualTo(PopoverMode.MANUAL)
    assertThat(popoverOpenStateKey("menu")).isEqualTo("popover.menu.open")
    assertThat(nextPopoverOpenState("", isOpen = false)).isTrue()
    assertThat(nextPopoverOpenState("toggle", isOpen = true)).isFalse()
    assertThat(nextPopoverOpenState("show", isOpen = true)).isTrue()
    assertThat(nextPopoverOpenState("hide", isOpen = false)).isFalse()
  }

  @Test
  fun lightDismissSwallowsTheInvokerToggleWithinTheGraceWindow() {
    PopoverLightDismiss.markDismissed("p", nowMs = 1_000L)
    assertThat(PopoverLightDismiss.justDismissed("p", nowMs = 1_100L)).isTrue()
    // Consumed: a second toggle is a real one.
    assertThat(PopoverLightDismiss.justDismissed("p", nowMs = 1_150L)).isFalse()
    PopoverLightDismiss.markDismissed("p", nowMs = 1_000L)
    assertThat(PopoverLightDismiss.justDismissed("p", nowMs = 2_000L)).isFalse()
  }

  private fun popoverScreen(mode: String, action: String = "") =
    uiNode("root", NodeType.NODE_TYPE_STACK) {
      it.addChildren(
        uiNode("invoker", NodeType.NODE_TYPE_BUTTON) { b ->
          b.setTextValue("Open menu")
          b.setPopoverTargetId("menu")
          if (action.isNotEmpty()) b.setPopoverTargetAction(action)
        }
      )
      it.addChildren(
        uiNode("menu", NodeType.NODE_TYPE_BOX) { p ->
          p.setPopoverMode(mode)
          p.addChildren(textNode("menu_body", "Popover body"))
        }
      )
    }

  @Test
  fun popoverIsHiddenUntilItsInvokerTogglesIt() {
    val store = render(popoverScreen("manual"))
    composeTestRule.onNode(hasText("Popover body")).assertDoesNotExist()
    composeTestRule.onNode(hasText("Open menu") and hasClickAction()).performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("popover.menu.open")).isEqualTo("true")
    composeTestRule.onNode(hasText("Popover body")).assertExists()
    composeTestRule.onNode(hasText("Open menu") and hasClickAction()).performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("popover.menu.open")).isEqualTo("false")
    composeTestRule.onNode(hasText("Popover body")).assertDoesNotExist()
  }

  @Test
  fun showActionOnlyOpens() {
    val store = render(popoverScreen("auto", action = "show"))
    val invoker = composeTestRule.onNode(hasText("Open menu") and hasClickAction())
    invoker.performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("popover.menu.open")).isEqualTo("true")
    // A second "show" leaves it open, where a toggle would close it.
    invoker.performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("popover.menu.open")).isEqualTo("true")
  }

  @Test
  fun cssSizedControlsRespectCompact28dpHeight() {
    fun heightStyle(dpVal: Float) =
      com.google.aetherux.protocol.LayoutStyle.newBuilder()
        .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(dpVal))
        .build()

    render(
      uiNode("root", NodeType.NODE_TYPE_STACK) { root ->
        root.addChildren(
          uiNode("btn_28", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setTextValue("CompactBtn")
            b.setLayoutStyle(heightStyle(28f))
          }
        )
        root.addChildren(
          uiNode("pk_28", NodeType.NODE_TYPE_PICKER) { p ->
            p.setLayoutStyle(heightStyle(28f))
            p.addSelectOptions(option("CompactOpt", "1").setIsSelected(true))
          }
        )
        root.addChildren(
          uiNode("cb_28", NodeType.NODE_TYPE_CHECKBOX) { c ->
            c.setLabel("CompactCb")
            c.setLayoutStyle(heightStyle(28f))
          }
        )
      }
    )
    val btnBounds = composeTestRule.onNode(hasText("CompactBtn")).getBoundsInRoot()
    val pkBounds = composeTestRule.onNode(hasText("CompactOpt")).getBoundsInRoot()
    assertThat(btnBounds.bottom - btnBounds.top).isAtMost(29.dp)
    assertThat(pkBounds.bottom - pkBounds.top).isAtMost(29.dp)
  }

  @Test
  fun unstyledInputWithLabelRendersM3FloatingLabelAndStyledInputDoesNot() {
    render(
      uiNode("root", NodeType.NODE_TYPE_STACK) { root ->
        root.addChildren(
          uiNode("email_in", NodeType.NODE_TYPE_INPUT) { i ->
            i.setLabel("Email address")
            i.setInputPlaceholder("you@example.com")
            i.setInputStateKey("email")
          }
        )
        root.addChildren(
          uiNode("styled_in", NodeType.NODE_TYPE_INPUT) { i ->
            i.setLabel("Styled search")
            i.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setPadding(
                  com.google.aetherux.protocol.EdgeInsets.newBuilder()
                    .setTop(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f))
                    .setBottom(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f))
                    .setLeft(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f))
                    .setRight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f))
                )
                .build()
            )
          }
        )
      }
    )
    // Unstyled field renders its M3 floating label text merged into the editable node, while
    // hiding placeholder text until focused.
    composeTestRule.onNode(hasText("Email address")).assertExists()
    composeTestRule.onNode(hasText("you@example.com")).assertDoesNotExist()
    composeTestRule.onNode(hasText("Email address")).performClick()
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("you@example.com")).assertExists()

    // Styled field (`hasOwnBoxDecoration`) keeps its authored box without rendering a visible
    // M3 floating label Text child, while still exposing `label` as accessible contentDescription.
    composeTestRule.onNode(hasText("Styled search")).assertDoesNotExist()
    composeTestRule
      .onNode(androidx.compose.ui.test.hasContentDescription("Styled search"))
      .assertExists()
  }

  private fun pointerEventsStyle(pe: CssPointerEvents) =
    com.google.aetherux.protocol.LayoutStyle.newBuilder().setPointerEvents(pe).build()

  @Test
  fun pointerEventsNoneInheritsAndAllowsAutoOverride() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_BOX) { r ->
        r.setLayoutStyle(pointerEventsStyle(CssPointerEvents.CSS_POINTER_EVENTS_NONE))
        r.addChildren(uiNode("inherited_input", NodeType.NODE_TYPE_INPUT) {})
        r.addChildren(uiNode("inherited_canvas", NodeType.NODE_TYPE_CANVAS) {})
        r.addChildren(
          uiNode("auto_btn", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setTextValue("AutoBtn")
            b.setLayoutStyle(pointerEventsStyle(CssPointerEvents.CSS_POINTER_EVENTS_AUTO))
          }
        )
      }
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, StateStore(), root)
    val vp = viewportState.getRawHandle()
    assertThat(com.google.aetherux.render.upbFindById(vp, "root").isPointerEventsNone(vp)).isTrue()
    assertThat(com.google.aetherux.render.upbFindById(vp, "inherited_input").isPointerEventsNone(vp))
      .isTrue()
    assertThat(
        com.google.aetherux.render.upbFindById(vp, "inherited_canvas").isPointerEventsNone(vp)
      )
      .isTrue()
    assertThat(com.google.aetherux.render.upbFindById(vp, "auto_btn").isPointerEventsNone(vp))
      .isFalse()
  }

  @Test
  fun pointerEventsNoneDisablesFormControlsWhileAutoChildStaysInteractive() {
    val store =
      render(
        uiNode("hud", NodeType.NODE_TYPE_STACK) { hud ->
          hud.setLayoutStyle(pointerEventsStyle(CssPointerEvents.CSS_POINTER_EVENTS_NONE))
          hud.addChildren(
            uiNode("blocked_btn", NodeType.NODE_TYPE_BUTTON) { b ->
              b.setTextValue("BlockedBtn")
              b.addActions(typedSetState("onClick", "blocked", "yes"))
            }
          )
          hud.addChildren(
            uiNode("blocked_in", NodeType.NODE_TYPE_INPUT) { i ->
              i.setLabel("BlockedInput")
              i.setInputStateKey("blocked_text")
            }
          )
          hud.addChildren(
            uiNode("blocked_cb", NodeType.NODE_TYPE_CHECKBOX) { c ->
              c.setLabel("BlockedCb")
              c.setInputStateKey("cb_val")
            }
          )
          hud.addChildren(
            uiNode("blocked_sw", NodeType.NODE_TYPE_SWITCH) { sw ->
              sw.setLabel("BlockedSw")
              sw.setInputStateKey("sw_val")
            }
          )
          hud.addChildren(
            uiNode("blocked_pk", NodeType.NODE_TYPE_PICKER) { p ->
              p.setInputStateKey("pk_val")
              p.addSelectOptions(option("BlockedOpt", "a").setIsSelected(true))
            }
          )
          hud.addChildren(
            uiNode("blocked_seg", NodeType.NODE_TYPE_SEGMENTED_CONTROL) { s ->
              s.setInputStateKey("seg_val")
              s.addSelectOptions(option("SegA", "a"))
              s.addSelectOptions(option("SegB", "b"))
            }
          )
          hud.addChildren(
            uiNode("blocked_dp", NodeType.NODE_TYPE_DATE_PICKER) { d ->
              d.setInputPlaceholder("BlockedDate")
              d.setInputStateKey("dp_val")
            }
          )
          hud.addChildren(
            uiNode("auto_btn", NodeType.NODE_TYPE_BUTTON) { b ->
              b.setTextValue("InteractiveBtn")
              b.setLayoutStyle(pointerEventsStyle(CssPointerEvents.CSS_POINTER_EVENTS_AUTO))
              b.addActions(typedSetState("onClick", "allowed", "yes"))
            }
          )
        }
      )

    // Inherited `pointer-events: none` suppresses click/toggle/input handlers on form controls.
    assertThat(
        composeTestRule.onAllNodes(hasText("BlockedBtn").and(hasClickAction())).fetchSemanticsNodes()
      )
      .isEmpty()
    composeTestRule.onNode(hasText("BlockedInput")).assertIsNotEnabled()
    composeTestRule.onNode(hasText("BlockedOpt")).assertIsNotEnabled()
    composeTestRule.onNode(hasText("SegA")).assertIsNotEnabled()
    composeTestRule.onNode(hasText("BlockedDate")).assertIsNotEnabled()
    composeTestRule.onNode(hasText("BlockedCb")).performClick()
    composeTestRule.onNode(hasText("BlockedSw")).performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("cb_val")).isNotEqualTo("true")
    assertThat(store.getState("sw_val")).isNotEqualTo("true")

    // Child overriding `pointer-events: auto` inside the `none` container remains interactive.
    composeTestRule.onNode(hasText("InteractiveBtn")).assertIsEnabled().performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("allowed")).isEqualTo("yes")
  }
}
