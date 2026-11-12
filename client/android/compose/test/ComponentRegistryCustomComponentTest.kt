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

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import com.google.aetherux.protocol.ComponentVariant
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.render.ComponentRegistry
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.RenderComposeNodeSingle
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.child
import com.google.aetherux.render.forEachChild
import com.google.aetherux.render.textValueStr
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Canvas 2D and animated SVG, registry lookups, recomposition counts, custom components, native
 * views and semantic icons.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryCustomComponentTest : ComponentRegistryTestBase() {

  /**
   * `get` resolves a built-in by its enum name only, and a type that matches nothing is a plain
   * `null` -- it used to go through `ClientNodeType.valueOf`, which throws.
   */
  @Test
  fun registryGetResolvesEnumNamesAndMissesUnknownTypesWithoutThrowing() {
    val registry = com.google.aetherux.render.ComponentRegistry
    assertThat(registry.get("SLIDER")).isNotNull()
    // One key per built-in, its enum name: no tag-name or lower-case aliases.
    assertThat(registry.get("Slider")).isNull()
    assertThat(registry.get("slider")).isNull()
    assertThat(registry.get("NODE_TYPE_SLIDER")).isNull()
    assertThat(registry.get("SegmentedControlX")).isNull()
    assertThat(registry.get("")).isNull()
  }

  /**
   * TableBench on a linked screen: each row selects a `StyleSet` and binds its background with a
   * typed `StyleOverride`, as the JSX compiler emits it.
   */
  @Test
  fun tableBenchRemoveAndSwapRecompositionCount() {
    PerfFlags.repeaterWindow = 0
    val vp = UiViewportState()
    val store = StateStore()
    try {
      val rowStyle =
        com.google.aetherux.protocol.LayoutStyle.newBuilder()
          .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
          .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(288f))
          .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(28f))
          .build()
      val rowTemplate =
        uiNode("node_0", NodeType.NODE_TYPE_STACK) { row ->
          val bg =
            com.google.api.expr.v1alpha1.Expr.newBuilder()
              .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("row.bg"))
          row.setLayoutStyle(rowStyle)
          row.addStyleOverrides(
            com.google.aetherux.protocol.StyleOverride.newBuilder()
              .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_BACKGROUND)
              .setValue(bg)
          )
          row.addChildren(
            uiNode("", NodeType.NODE_TYPE_BOX) { box ->
              box.addChildren(
                uiNode("node_1", NodeType.NODE_TYPE_TEXT) { txt ->
                  txt.addStateBindings(
                    com.google.aetherux.protocol.StateBinding.newBuilder()
                      .setKey("value")
                      .setAst(
                        com.google.api.expr.v1alpha1.Expr.newBuilder()
                          .setIdentExpr(
                            com.google.api.expr.v1alpha1.Expr.Ident.newBuilder()
                              .setName("row.label")
                          )
                      )
                  )
                }
              )
            }
          )
        }
      val eachNode =
        uiNode("tb_each", NodeType.NODE_TYPE_EACH) { each ->
          each.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
          )
          each.setRepeater(
            com.google.aetherux.protocol.RepeaterInfo.newBuilder()
              .setItemsStateKey("set:rows")
              .setItemVariableName("row")
              .setKey(
                com.google.api.expr.v1alpha1.Expr.newBuilder()
                  .setIdentExpr(
                    com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("row.id")
                  )
              )
          )
          each.addChildren(rowTemplate)
        }
      val scrollNode =
        uiNode("tb_scroll", NodeType.NODE_TYPE_SCROLL_VIEW) { scroll ->
          scroll.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
              .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(288f))
              .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(224f))
          )
          scroll.setScrollVirtualized(false)
          scroll.addChildren(eachNode)
        }
      val root = uiNode("tb_root", NodeType.NODE_TYPE_STACK) { it.addChildren(scrollNode) }
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("tb_test")
          .setRoot(root)
          .build()

      fun buildDelta(ids: List<Int>, includeEntities: Boolean): ByteArray {
        val db = com.google.aetherux.protocol.StateDelta.newBuilder()
        val sb =
          com.google.aetherux.protocol.StatePatchOperation.newBuilder()
            .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
            .setSetId("set:rows")
        for (id in ids) {
          val eid = "row:$id"
          if (includeEntities) {
            db.addOperations(
              com.google.aetherux.protocol.StatePatchOperation.newBuilder()
                .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
                .setEntityType("row")
                .setEntityId(id.toString())
                .putEntityProperties(
                  "id",
                  com.google.aetherux.protocol.LiteralValue.newBuilder()
                    .setStringValue(id.toString())
                    .build(),
                )
                .putEntityProperties(
                  "label",
                  com.google.aetherux.protocol.LiteralValue.newBuilder()
                    .setStringValue("Label $id")
                    .build(),
                )
                .putEntityProperties(
                  "bg",
                  com.google.aetherux.protocol.LiteralValue.newBuilder()
                    .setStringValue("#00000000")
                    .build(),
                )
            )
          }
          sb.addEntityIds(eid)
        }
        db.addOperations(sb)
        return db.build().toByteArray()
      }

      val initialIds = (1..20).toList()
      val respBuilder =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(TestLinker.linked(screen))
          .setInitialEntities(buildDelta(initialIds, includeEntities = true))
      val resp = respBuilder.build()
      applySerializedLayout(resp.toByteArray(), vp, store)

      val recomposed = ArrayList<String>()
      composeTestRule.setContent {
        androidx.compose.runtime.CompositionLocalProvider(
          com.google.aetherux.render.LocalRecompositionProbe provides
            { n ->
              recomposed.add("${n.id(vp.getRawHandle())}#${n.handle}")
            }
        ) {
          RenderComposeNode(nodeId = "tb_root", viewportState = vp, stateStore = store)
        }
      }
      composeTestRule.waitForIdle()
      val mountCount = recomposed.size
      recomposed.clear()

      // S1: select row 3
      store.applyStateDelta(
        com.google.aetherux.protocol.StateDelta.newBuilder()
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
              .setEntityType("row")
              .setEntityId("3")
              .putEntityProperties(
                "bg",
                com.google.aetherux.protocol.LiteralValue.newBuilder()
                  .setStringValue("#FEE2E2")
                  .build(),
              )
          )
          .build()
          .toByteArray()
      )
      vp.applyChangedKeys(listOf("set:rows"))
      composeTestRule.waitForIdle()
      val selectCount = recomposed.size
      recomposed.clear()

      // S2: partial update row 1 and row 11
      store.applyStateDelta(
        com.google.aetherux.protocol.StateDelta.newBuilder()
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
              .setEntityType("row")
              .setEntityId("1")
              .putEntityProperties(
                "label",
                com.google.aetherux.protocol.LiteralValue.newBuilder()
                  .setStringValue("Label 1 !!!")
                  .build(),
              )
          )
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
              .setEntityType("row")
              .setEntityId("11")
              .putEntityProperties(
                "label",
                com.google.aetherux.protocol.LiteralValue.newBuilder()
                  .setStringValue("Label 11 !!!")
                  .build(),
              )
          )
          .build()
          .toByteArray()
      )
      vp.applyChangedKeys(listOf("set:rows"))
      composeTestRule.waitForIdle()
      val partialCount = recomposed.size
      recomposed.clear()

      // S3: swap row index 1 (id=2) and index 18 (id=19)
      val s3Ids =
        initialIds.toMutableList().also {
          val tmp = it[1]
          it[1] = it[18]
          it[18] = tmp
        }
      store.applyStateDelta(buildDelta(s3Ids, includeEntities = false))
      vp.applyChangedKeys(listOf("set:rows"))
      composeTestRule.waitForIdle()
      val swapCount = recomposed.size
      val swapList = recomposed.toList()
      recomposed.clear()

      // S4: remove row index 2 (id=3)
      val s4Ids = s3Ids.toMutableList().also { it.removeAt(2) }
      store.applyStateDelta(buildDelta(s4Ids, includeEntities = false))
      vp.applyChangedKeys(listOf("set:rows"))
      composeTestRule.waitForIdle()
      val removeCount = recomposed.size
      val removeList = recomposed.toList()
      recomposed.clear()

      // S4 -> S3: re-insert row index 2 (id=3)
      store.applyStateDelta(buildDelta(s3Ids, includeEntities = false))
      vp.applyChangedKeys(listOf("set:rows"))
      composeTestRule.waitForIdle()
      val reinsertCount = recomposed.size
      val reinsertList = recomposed.toList()
      recomposed.clear()

      org.junit.Assert.assertEquals(63, mountCount)
      org.junit.Assert.assertEquals(1, selectCount)
      org.junit.Assert.assertEquals(2, partialCount)
      org.junit.Assert.assertEquals("swapList=$swapList", 2, swapCount)
      org.junit.Assert.assertEquals("removeList=$removeList", 2, removeCount)
      org.junit.Assert.assertEquals("reinsertList=$reinsertList", 5, reinsertCount)
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testCustomComponentRegistrationPreservesLeanBuiltInFastPath() {
    val defaultBoxBuilder = ComponentRegistry.get("BOX")!!
    var observedInnerParentId: String? = null
    try {
      ComponentRegistry.register("TestOuterCustom") { node, modifier, context ->
        val vp = context.viewportState.getRawHandleOrZero()
        androidx.compose.foundation.layout.Box(modifier = modifier) {
          node.forEachChild(vp) { child ->
            RenderComposeNodeSingle(node = child, context = context, parent = node)
          }
        }
      }
      ComponentRegistry.register("TestInnerCustom") { node, _, context ->
        val vp = context.viewportState.getRawHandleOrZero()
        observedInnerParentId = context.parent?.id(vp)
        val label = node.textValueStr(vp) ?: ""
        androidx.compose.material3.Text(text = label)
      }

      assertThat(ComponentRegistry.hasAnyCustomOverride()).isTrue()
      assertThat(ComponentRegistry.hasAnyBuiltInOverride()).isFalse()

      ComponentRegistry.override("BOX") { node, modifier, context ->
        defaultBoxBuilder(node, modifier, context)
      }
      assertThat(ComponentRegistry.hasAnyBuiltInOverride()).isTrue()

      ComponentRegistry.register("BOX", defaultBoxBuilder)
      assertThat(ComponentRegistry.hasAnyBuiltInOverride()).isFalse()

      val root =
        uiNode("root_stack", NodeType.NODE_TYPE_STACK) { stack ->
          stack.addChildren(
            uiNode("outer_custom", NodeType.NODE_TYPE_CUSTOM) { outer ->
              outer.setCustomType("TestOuterCustom")
              outer.addChildren(
                uiNode("mid_box", NodeType.NODE_TYPE_BOX) { box ->
                  box.addChildren(
                    uiNode("inner_custom", NodeType.NODE_TYPE_CUSTOM) { inner ->
                      inner.setCustomType("TestInnerCustom")
                      inner.setTextValue("NestedCustomLeaf")
                    }
                  )
                }
              )
            }
          )
        }

      val vp = UiViewportState()
      val store = StateStore()
      try {
        applyTestScreen(vp, store, root)
        composeTestRule.setContent {
          RenderComposeNode(nodeId = "root_stack", viewportState = vp, stateStore = store)
        }
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithText("NestedCustomLeaf").assertIsDisplayed()
        assertThat(observedInnerParentId).isEqualTo("mid_box")
      } finally {
        vp.close()
        store.close()
      }
    } finally {
      ComponentRegistry.register("BOX", defaultBoxBuilder)
    }
  }

  @Test
  fun testNativeViewCustomTypeDispatchAndStructuredComponentPropsEnumeration() {
    var observedProps: Map<String, String> = emptyMap()
    com.google.aetherux.render.CustomComponentRegistry.register("yt.EditableText") { props, _, _ ->
      observedProps = props
      val placeholder = props["placeholderText"] ?: ""
      androidx.compose.material3.Text(text = "NativeView:$placeholder")
    }

    val styleStruct =
      com.google.aetherux.protocol.LiteralValue.newBuilder()
        .setStructValue(
          com.google.aetherux.protocol.LiteralStruct.newBuilder()
            .putFields(
              "maxLines",
              com.google.aetherux.protocol.LiteralValue.newBuilder().setIntValue(3).build(),
            )
            .putFields(
              "autofocus",
              com.google.aetherux.protocol.LiteralValue.newBuilder().setBoolValue(true).build(),
            )
        )
        .build()

    val root =
      uiNode("root_stack", NodeType.NODE_TYPE_STACK) { stack ->
        stack.addChildren(
          uiNode("yt_input", NodeType.NODE_TYPE_NATIVE_VIEW) { nv ->
            nv.setCustomType("yt.EditableText")
            nv.putComponentProps(
              "placeholderText",
              com.google.aetherux.protocol.LiteralValue.newBuilder()
                .setStringValue("Add a comment...")
                .build(),
            )
            nv.putComponentProps("styleConfig", styleStruct)
          }
        )
      }

    val vp = UiViewportState()
    val store = StateStore()
    try {
      applyTestScreen(vp, store, root)
      composeTestRule.setContent {
        RenderComposeNode(nodeId = "root_stack", viewportState = vp, stateStore = store)
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("NativeView:Add a comment...").assertIsDisplayed()
      assertThat(observedProps["placeholderText"]).isEqualTo("Add a comment...")
      assertThat(observedProps["styleConfig"]).contains("\"maxLines\":3")
      assertThat(observedProps["styleConfig"]).contains("\"autofocus\":true")
    } finally {
      com.google.aetherux.render.CustomComponentRegistry.unregister("yt.EditableText")
      vp.close()
      store.close()
    }
  }

  @Test
  fun testUnregisteredNativeViewRendersFallbackOrNothing() {
    val root =
      uiNode("root_stack", NodeType.NODE_TYPE_STACK) { stack ->
        stack.addChildren(
          uiNode("unregistered_with_fallback", NodeType.NODE_TYPE_NATIVE_VIEW) { nv ->
            nv.setCustomType("UnregisteredRiveView")
            nv.addChildren(
              uiNode("fb_node", NodeType.NODE_TYPE_FALLBACK) { fb ->
                fb.addChildren(
                  uiNode("fb_text", NodeType.NODE_TYPE_TEXT) { txt ->
                    txt.setTextValue("Rive fallback content")
                  }
                )
              }
            )
          }
        )
        stack.addChildren(
          uiNode("unregistered_without_fallback", NodeType.NODE_TYPE_NATIVE_VIEW) { nv ->
            nv.setCustomType("UnregisteredVideoPlayerView")
          }
        )
      }

    val vp = UiViewportState()
    val store = StateStore()
    try {
      applyTestScreen(vp, store, root)
      composeTestRule.setContent {
        RenderComposeNode(nodeId = "root_stack", viewportState = vp, stateStore = store)
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("Rive fallback content").assertIsDisplayed()
      composeTestRule.onNodeWithText("🔌 NATIVE ESCAPE HATCH: NativeView").assertDoesNotExist()
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testCrossPlatformSemanticIconsAndAdaptiveSlots() {
    // The shared table: `overflow` is the `more` icon, Material `more_horiz`, as on the web (an
    // app's `sys.icon.overflow` token can still pick `more_vert`).
    assertThat(com.google.aetherux.render.SemanticIcons.resolveIconName("overflow"))
      .isEqualTo("more_horiz")
    assertThat(com.google.aetherux.render.SemanticIcons.resolveIconName("var(--sys-icon-share)"))
      .isEqualTo("share")
    assertThat(com.google.aetherux.render.SemanticIcons.resolveIconName("sys.icon.back"))
      .isEqualTo("arrow_back")

    val root =
      uiNode("root_screen", NodeType.NODE_TYPE_SCREEN) { screen ->
        screen.putComponentProps(
          "primaryActionIcon",
          com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("add").build(),
        )
        screen.putComponentProps(
          "primaryActionLabel",
          com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("New Item").build(),
        )
        screen.addChildren(
          uiNode("dlg_actions", NodeType.NODE_TYPE_DIALOG_ACTIONS) { da ->
            da.addChildren(
              uiNode("btn_confirm", NodeType.NODE_TYPE_BUTTON) { b ->
                b.setVariant(
                  com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_PRIMARY
                )
                b.setTextValue("ConfirmAction")
              }
            )
            da.addChildren(
              uiNode("btn_cancel", NodeType.NODE_TYPE_BUTTON) { b ->
                b.setVariant(
                  com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_SECONDARY
                )
                b.setTextValue("CancelAction")
              }
            )
          }
        )
      }

    val vp = UiViewportState()
    val store = StateStore()
    try {
      applyTestScreen(vp, store, root)
      composeTestRule.setContent {
        RenderComposeNode(nodeId = "root_screen", viewportState = vp, stateStore = store)
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("New Item").assertIsDisplayed()
      composeTestRule.onNodeWithText("CancelAction").assertIsDisplayed()
      composeTestRule.onNodeWithText("ConfirmAction").assertIsDisplayed()
    } finally {
      vp.close()
      store.close()
    }
  }
}
