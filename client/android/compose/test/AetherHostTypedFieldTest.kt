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

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.Telemetry
import com.google.aetherux.adapter.TelemetryAdapter
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.OpenDialogStack
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.a11yIsContainerVal
import com.google.aetherux.render.animationTracksList
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.textColorTransitionSource
import com.google.aetherux.render.backgroundGradientVal
import com.google.aetherux.render.borderSidesVal
import com.google.aetherux.render.boxShadowsList
import com.google.aetherux.render.capitalizeWords
import com.google.aetherux.render.child
import com.google.aetherux.render.dialogAutoDismissMsVal
import com.google.aetherux.render.dialogDismissibleVal
import com.google.aetherux.render.dialogModalVal
import com.google.aetherux.render.dialogPresentationVal
import com.google.aetherux.render.dialogScrimOpacityVal
import com.google.aetherux.render.dialogSheetPeekFractionVal
import com.google.aetherux.render.drawerModalVal
import com.google.aetherux.render.heightFraction
import com.google.aetherux.render.id
import com.google.aetherux.render.inputSyncTriggerStr
import com.google.aetherux.render.insetLeftDp
import com.google.aetherux.render.insetTopDp
import com.google.aetherux.render.lineHeightEm
import com.google.aetherux.render.lineHeightFromToken
import com.google.aetherux.render.overflowVal
import com.google.aetherux.render.positionVal
import com.google.aetherux.render.registryKey
import com.google.aetherux.render.resolvedFontStyle
import com.google.aetherux.render.toAnimatedPropertyType
import com.google.aetherux.render.transformVal
import com.google.aetherux.render.transitionDurationMsVal
import com.google.aetherux.render.urlConnectionFactory
import com.google.aetherux.render.widthDp
import com.google.aetherux.render.widthFraction
import com.google.common.truth.Truth.assertThat
import com.google.thirdparty.robolectric.screendiffing.captureToBitmap
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Typed-field parity regressions (B1..B18): dimensions, line height, shadows, transitions and
 * layout-bounds animation, inputs, dialogs and node builders.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostTypedFieldTest : AetherHostTestBase() {

  @Test
  fun testPercentageWidthIsAFractionNotDoubleScaled() {
    // B1: `DimensionValue.percentage` is already 0..1 (web: `p * 100`%); Android must not
    // divide it by 100 a second time.
    val node =
      uiNode("pct", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(pctDim(0.5f))
            .setHeight(pctDim(1.0f))
        )
      }
    val (vp, n) = arenaNode(node, "pct")
    assertThat(n.widthFraction(vp)).isEqualTo(0.5f)
    assertThat(n.heightFraction(vp)).isEqualTo(1.0f)
    // A percentage is never a dp width.
    assertThat(n.widthDp(vp)).isNull()
  }

  @Test
  fun testLineHeightUnitsMatchWeb() {
    // B3: percentage -> em multiplier (web `line-height: 1.5`), dp -> sp (web `24px`).
    val emNode =
      uiNode("lh_em", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder().setLineHeight(pctDim(1.5f))
            )
        )
      }
    val (vp1, n1) = arenaNode(emNode, "lh_em")
    assertThat(n1.lineHeightEm(vp1)).isEqualTo(1.5.em)

    val spNode =
      uiNode("lh_sp", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("x")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder().setLineHeight(dpDim(24f))
            )
        )
      }
    val (vp2, n2) = arenaNode(spNode, "lh_sp")
    assertThat(n2.lineHeightEm(vp2)).isEqualTo(24.sp)
  }

  @Test
  fun testResolvedLineHeightTokenUsesTheCoreRule() {
    // Same rule as Rust `line_height_token_is_em`: a `leading*` key up to 4 is an em multiple,
    // anything else an sp length.
    assertThat(lineHeightFromToken("--leading-snug", 1.375f)).isEqualTo(1.375f.em)
    assertThat(lineHeightFromToken("leading.loose", 4f)).isEqualTo(4f.em)
    assertThat(lineHeightFromToken("--leading-body", 20f)).isEqualTo(20f.sp)
    assertThat(lineHeightFromToken("--line-height-body", 1.5f)).isEqualTo(1.5f.sp)
  }

  @Test
  fun testBoxShadowKeepsSpreadAndSingleAlpha() {
    // B5: spread must survive, and the colour's alpha IS the opacity (no squared alpha).
    val node =
      uiNode("shadow", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .addBoxShadows(
              com.google.aetherux.protocol.BoxShadowInfo.newBuilder()
                .setOffsetX(dpDim(1f))
                .setOffsetY(dpDim(2f))
                .setBlurRadius(dpDim(3f))
                .setSpreadRadius(dpDim(4f))
                .setColor(argb(0x80000000L))
            )
        )
      }
    val (vp, n) = arenaNode(node, "shadow")
    val shadows = n.boxShadowsList(vp)
    assertThat(shadows).hasSize(1)
    val s = shadows[0]
    assertThat(s.offsetX).isEqualTo(1.dp)
    assertThat(s.offsetY).isEqualTo(2.dp)
    assertThat(s.blurRadius).isEqualTo(3.dp)
    assertThat(s.spreadRadius).isEqualTo(4.dp)
    assertThat(s.color.alpha).isWithin(0.01f).of(0.5f)
    // The typed shadow carries no separate opacity multiplier any more.
    assertThat(s.color).isEqualTo(Color(0x80000000))
  }

  /**
   * An outer box shadow draws only outside the box, as CSS does: a translucent background shows the
   * page behind it, not the shadow's fill.
   */
  @Test
  fun testOuterBoxShadowIsNotDrawnUnderTheBox() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode("tinted", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpDim(100f))
            .setHeight(dpDim(100f))
            // rgba(99, 102, 241, 0.14), the tutorial overview's card tint.
            .setBackgroundColor(argb(0x246366F1L))
            .addBoxShadows(
              com.google.aetherux.protocol.BoxShadowInfo.newBuilder()
                .setOffsetY(dpDim(4f))
                .setBlurRadius(dpDim(6f))
                .setColor(argb(0xFF000000L))
            )
        )
      }
    applyTestScreen(viewportState, stateStore, node)
    composeTestRule.setContent {
      Box(Modifier.size(200.dp).background(Color.White), contentAlignment = Alignment.Center) {
        RenderComposeNode(nodeId = "tinted", viewportState = viewportState, stateStore = stateStore)
      }
    }
    composeTestRule.waitForIdle()
    val bitmap = composeTestRule.onRoot().captureToBitmap()
    val center = bitmap.getPixel(bitmap.width / 2, bitmap.height / 2)
    // The tint over white: about rgb(233, 233, 253). Filled under it, the shadow made it black.
    assertThat(android.graphics.Color.red(center)).isAtLeast(225)
    assertThat(android.graphics.Color.blue(center)).isAtLeast(245)
    // Below the box, the shadow still shows.
    val density = composeTestRule.density.density
    val below = bitmap.getPixel(bitmap.width / 2, (bitmap.height / 2 + 52 * density).toInt())
    assertThat(android.graphics.Color.red(below)).isLessThan(200)
  }

  /** Transition tracks carry their timing and phases to the typed track (§17). */
  @Test
  fun testTransitionTrackFieldsDecode() {
    val node =
      uiNode("tx", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .setAnimateOnMount(true)
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY
                )
                .setDurationMs(300)
                .setDelayMs(40)
                .setCurve("cubic-bezier(0.4, 0, 0.2, 1)")
                .setTransitionOnChange(true)
                .setAnimateOnMount(true)
                .setEnterFrom(0.25f)
            )
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_Y
                )
                .setTransitionOnChange(true)
            )
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_SCALE
                )
                .addStops(
                  com.google.aetherux.protocol.KeyframeStop.newBuilder()
                    .setOffset(1f)
                    .setFloatValue(2f)
                )
            )
        )
      }
    val (vp, n) = arenaNode(node, "tx")
    val tracks = n.animationTracksList(vp)
    assertThat(tracks).hasSize(3)
    val op = tracks[0]
    assertThat(op.isTransition).isTrue()
    assertThat(op.durationMs).isEqualTo(300)
    assertThat(op.delayMs).isEqualTo(40)
    assertThat(op.curve).isEqualTo("cubic-bezier(0.4, 0, 0.2, 1)")
    assertThat(op.animateOnMount).isTrue()
    assertThat(op.enterFrom).isEqualTo(0.25f)
    assertThat(op.exitTo).isNull()
    assertThat(tracks[1].isTransition).isTrue()
    assertThat(tracks[1].enterFrom).isNull()
    // A keyframe track stays a keyframe track.
    assertThat(tracks[2].isTransition).isFalse()
    // CSS keyword curves, not Material ones (D1).
    val easeInOut = com.google.aetherux.render.resolveComposeEasing("ease-in-out")
    assertThat(easeInOut.transform(0.25f).toDouble()).isWithin(1e-4).of(0.129162)
  }

  /**
   * A `color` change track on a node that sets a text color also animates the texts that inherit
   * it (§17.3): [textColorTransitionSource] finds the node; a text with its own color, or below a
   * nearer color setter without a track, finds none. Fraction slide endpoints decode (§17.3).
   */
  @Test
  fun testTextColorTransitionSourceAndFractionEndpointsDecode() {
    fun colored(argb: Int) =
      com.google.aetherux.protocol.LayoutStyle.newBuilder()
        .setTextStyle(
          com.google.aetherux.protocol.TextStyle.newBuilder()
            .setColor(com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(argb))
        )
    fun text(id: String, style: com.google.aetherux.protocol.LayoutStyle.Builder? = null) =
      uiNode(id, com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue(id)
        if (style != null) it.setLayoutStyle(style)
      }
    val colorTrack =
      com.google.aetherux.protocol.AnimationConfig.newBuilder()
        .addTracks(
          com.google.aetherux.protocol.AnimationTrack.newBuilder()
            .setProperty(
              com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_TEXT_COLOR
            )
            .setDurationMs(200)
            .setTransitionOnChange(true)
        )
    val root =
      uiNode("card", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { card ->
        card.setLayoutStyle(colored(0xFFFF0000.toInt()))
        card.setAnimation(colorTrack)
        card.addChildren(text("inherits"))
        card.addChildren(text("own", colored(0xFF0000FF.toInt())))
        card.addChildren(
          uiNode("inner", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { inner ->
            inner.setLayoutStyle(colored(0xFF00FF00.toInt()))
            inner.addChildren(text("nested"))
          }
        )
        card.addChildren(
          uiNode("sheet", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { sheet ->
            sheet.setAnimation(
              com.google.aetherux.protocol.AnimationConfig.newBuilder()
                .setAnimateOnMount(true)
                .addTracks(
                  com.google.aetherux.protocol.AnimationTrack.newBuilder()
                    .setProperty(
                      com.google.aetherux.protocol.AnimatedPropertyType
                        .ANIMATED_PROPERTY_TRANSLATION_Y
                    )
                    .setAnimateOnMount(true)
                    .setEnterFrom(1f)
                    .setEnterFromFraction(true)
                    .setAnimateOnUnmount(true)
                    .setExitTo(-0.5f)
                    .setExitToFraction(true)
                )
            )
          }
        )
      }
    val (vp, card) = arenaNode(root, "card")
    fun source(id: String) =
      com.google.aetherux.render.upbFindById(vp, id).textColorTransitionSource(vp)?.handle
    assertThat(source("inherits")).isEqualTo(card.handle)
    assertThat(source("card")).isEqualTo(card.handle)
    assertThat(source("own")).isNull()
    assertThat(source("nested")).isNull()
    val slide = com.google.aetherux.render.upbFindById(vp, "sheet").animationTracksList(vp)[0]
    assertThat(slide.enterFromFraction).isTrue()
    assertThat(slide.exitToFraction).isTrue()
    assertThat(slide.enterFrom).isEqualTo(1f)
    assertThat(slide.exitTo).isEqualTo(-0.5f)
  }

  /**
   * A mount transition runs once and then dispatches `onTransitionComplete` (§17.4, §17.5), and an
   * entrance track no longer loops through the keyframe path forever.
   */
  @Test
  fun testMountTransitionDispatchesTransitionComplete() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val card =
      uiNode(
        "card",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX,
        protoActions = listOf(protoAction("onTransitionComplete", setStateCmd("tx_done", "yes"))),
      ) { n ->
        n.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .setName("transition")
            .setAnimateOnMount(true)
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY
                )
                .setDurationMs(200)
                .setCurve("cubic-bezier(0.4, 0, 0.2, 1)")
                .setTransitionOnChange(true)
                .setAnimateOnMount(true)
                .setEnterFrom(0f)
            )
        )
        n.addChildren(
          uiNode("card_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
            l.setTextValue("Fading in")
          }
        )
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(card)
      }
    applyTestScreen(viewportState, stateStore, root)

    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Fading in")).assertExists()
    assertThat(stateStore.getState("tx_done")).isEqualTo("yes")
    viewportState.close()
  }

  /**
   * Applies each `(key, value)` pair to [stateStore] and waits until `AetherHost` has drained it
   * into [viewportState] and invalidated [nodeId]'s version state on the main thread.
   *
   * `AetherHost` drains `StateStore` updates on the main looper when `stateApplyMutex` is
   * uncontended, and otherwise defers to `Dispatchers.IO` and posts `invalidateNodes` back to the
   * main looper. Idling the main looper once races the background drain whenever a prior drain is
   * still holding the mutex. Waiting on `versionOf(handle)` synchronizes with whichever path
   * applied the update without advancing `composeTestRule.mainClock`.
   */
  private fun setStateAndAwaitInvalidation(
    stateStore: StateStore,
    viewportState: com.google.aetherux.render.AetherHostState,
    nodeId: String,
    vararg updates: Pair<String, String>,
    timeoutMillis: Long = 5_000,
  ) {
    val node = com.google.aetherux.render.upbFindById(viewportState.getRawHandle(), nodeId)
    assertThat(node.isValid).isTrue()
    val version = viewportState.versionOf(node.handle)
    for ((key, value) in updates) {
      val before = version.intValue
      stateStore.setState(key, value)
      val deadline = System.currentTimeMillis() + timeoutMillis
      while (version.intValue <= before && System.currentTimeMillis() < deadline) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        if (version.intValue <= before) {
          Thread.sleep(10)
        }
      }
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      assertThat(version.intValue).isGreaterThan(before)
    }
  }

  /**
   * An `animate_on_unmount` transition retains the node while animating to `exit_to`, suppresses
   * pointer/a11y interactions during exit, cancels exit retention if re-shown mid-exit, and removes
   * the node + dispatches `onTransitionComplete` with `$event.phase = "unmount"` when the exit
   * batch settles (§17.4, §17.5).
   */
  @Test
  fun testUnmountTransitionRetainsExitingNodeAndCancelsOnReShow() {
    val stateStore = StateStore()
    stateStore.setState("hide_card", "false")
    val viewportState = trustedViewportState()
    val setPhaseCmd =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("tx_phase")
            .setValueExpr(identExpr("\$event.phase"))
        )
      }
    val card =
      uiNode(
        "unmount_card",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX,
        protoActions =
          listOf(
            protoAction("onTransitionComplete", setPhaseCmd),
            protoAction("onTap", setStateCmd("tapped", "yes")),
          ),
      ) { n ->
        n.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("hidden")
            .setAst(identExpr("hide_card"))
        )
        n.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .setName("transition")
            .setAnimateOnUnmount(true)
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY
                )
                .setDurationMs(300)
                .setCurve("linear")
                .setAnimateOnUnmount(true)
                .setExitTo(0f)
            )
        )
        n.addChildren(
          uiNode("unmount_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
            l.setTextValue("Toast exiting")
          }
        )
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(card)
      }
    applyTestScreen(viewportState, stateStore, root)

    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Toast exiting")).assertExists()
    assertThat(stateStore.getState("tx_phase")).isNull()

    try {
      composeTestRule.mainClock.autoAdvance = false

      // 1. Trigger hide and advance 100ms (mid-exit of 300ms unmount track).
      setStateAndAwaitInvalidation(stateStore, viewportState, "unmount_card", "hide_card" to "true")
      composeTestRule.mainClock.advanceTimeBy(100)
      composeTestRule.onNode(hasText("Toast exiting")).assertExists()
      composeTestRule.onNode(hasText("Toast exiting")).performTouchInput { click() }
      assertThat(stateStore.getState("tapped")).isNull()
      assertThat(stateStore.getState("tx_phase")).isNull()

      // 2. Re-show mid-exit (`hide_card = false`): cancels exit retention and pending unmount
      // completion.
      setStateAndAwaitInvalidation(
        stateStore,
        viewportState,
        "unmount_card",
        "hide_card" to "false",
      )
      composeTestRule.mainClock.advanceTimeBy(400)
      assertThat(stateStore.getState("tx_phase")).isNotEqualTo("unmount")
      composeTestRule.onNode(hasText("Toast exiting")).assertExists()

      // 3. Hide again and let the 300ms unmount batch run to completion.
      setStateAndAwaitInvalidation(stateStore, viewportState, "unmount_card", "hide_card" to "true")
      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(stateStore.getState("tx_phase")).isEqualTo("unmount")
      composeTestRule.onNode(hasText("Toast exiting")).assertDoesNotExist()
    } finally {
      composeTestRule.mainClock.autoAdvance = true
      viewportState.close()
    }
  }

  /**
   * Layout bounds transitions (`ANIMATED_PROPERTY_BOUNDS_WIDTH`, `BOUNDS_HEIGHT`, `BOUNDS_X`,
   * `BOUNDS_Y`, §17.7) interpolate the node's layout bounds across mount, change, and unmount and
   * dispatch `onTransitionComplete` with the batch's phase.
   */
  @Test
  fun testLayoutBoundsTransitionAnimatesSizeAndPositionAndDispatchesCompletion() {
    val stateStore = StateStore()
    stateStore.setState("w", "100")
    stateStore.setState("h", "60")
    stateStore.setState("hide_bounds", "false")
    val viewportState = trustedViewportState()
    val setPhaseCmd =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("bounds_phase")
            .setValueExpr(identExpr("\$event.phase"))
        )
      }
    val card =
      uiNode(
        "bounds_card",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX,
        protoActions = listOf(protoAction("onTransitionComplete", setPhaseCmd)),
      ) { n ->
        n.setTestId("bounds_card_tag")
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(100f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(60f))
        )
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_WIDTH)
            .setValue(identExpr("w"))
        )
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_HEIGHT)
            .setValue(identExpr("h"))
        )
        n.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("hidden")
            .setAst(identExpr("hide_bounds"))
        )
        n.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .setName("transition")
            .setAnimateOnMount(true)
            .setAnimateOnUnmount(true)
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_WIDTH
                )
                .setDurationMs(200)
                .setCurve("linear")
                .setTransitionOnChange(true)
                .setAnimateOnMount(true)
                .setEnterFrom(20f)
                .setAnimateOnUnmount(true)
                .setExitTo(10f)
            )
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_HEIGHT
                )
                .setDurationMs(200)
                .setCurve("linear")
                .setTransitionOnChange(true)
                .setAnimateOnMount(true)
                .setEnterFrom(10f)
                .setAnimateOnUnmount(true)
                .setExitTo(0f)
            )
        )
        n.addChildren(
          uiNode("bounds_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
            l.setTextValue("Bounds box")
          }
        )
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(card)
      }
    applyTestScreen(viewportState, stateStore, root)

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      assertThat(stateStore.getState("bounds_phase")).isEqualTo("mount")
      val density = composeTestRule.density.density
      val settledMountBounds =
        composeTestRule
          .onNodeWithTag("bounds_card_tag", useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
      assertThat(settledMountBounds.width / density).isWithin(1f).of(100f)
      assertThat(settledMountBounds.height / density).isWithin(1f).of(60f)

      // Trigger a change transition (100x60 -> 200x120 over 200ms linear).
      composeTestRule.mainClock.autoAdvance = false
      setStateAndAwaitInvalidation(
        stateStore,
        viewportState,
        "bounds_card",
        "w" to "200",
        "h" to "120",
      )
      composeTestRule.mainClock.advanceTimeBy(100)
      val midChangeBounds =
        composeTestRule
          .onNodeWithTag("bounds_card_tag", useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
      assertThat(midChangeBounds.width / density).isGreaterThan(110f)
      assertThat(midChangeBounds.width / density).isLessThan(190f)
      assertThat(midChangeBounds.height / density).isGreaterThan(65f)
      assertThat(midChangeBounds.height / density).isLessThan(115f)

      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(stateStore.getState("bounds_phase")).isEqualTo("change")
      val settledChangeBounds =
        composeTestRule
          .onNodeWithTag("bounds_card_tag", useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
      assertThat(settledChangeBounds.width / density).isWithin(1f).of(200f)
      assertThat(settledChangeBounds.height / density).isWithin(1f).of(120f)

      // Trigger an unmount transition (`hide_bounds = true` -> exit_to 10x0 over 200ms).
      setStateAndAwaitInvalidation(
        stateStore,
        viewportState,
        "bounds_card",
        "hide_bounds" to "true",
      )
      composeTestRule.waitForIdle()
      assertThat(stateStore.getState("bounds_phase")).isEqualTo("unmount")
      composeTestRule.onNode(hasText("Bounds box")).assertDoesNotExist()
    } finally {
      composeTestRule.mainClock.autoAdvance = true
      viewportState.close()
    }
  }

  /**
   * A `BOUNDS_WIDTH` change transition animates the border box while the node's margins stay
   * outside it: the settled margin box is the border box plus the margins (§17.7).
   */
  @Test
  fun testLayoutBoundsWidthTransitionKeepsMarginsOutsideTheAnimatedBorderBox() {
    val stateStore = StateStore()
    stateStore.setState("mw", "100")
    val viewportState = trustedViewportState()
    val card =
      uiNode("margin_card", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
        n.setTestId("margin_card_tag")
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(100f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(40f))
            .setMargin(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setLeft(dpDim(10f))
                .setRight(dpDim(10f))
                .setTop(dpDim(5f))
                .setBottom(dpDim(5f))
            )
        )
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_WIDTH)
            .setValue(identExpr("mw"))
        )
        n.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .setName("transition")
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_WIDTH
                )
                .setDurationMs(200)
                .setCurve("linear")
                .setTransitionOnChange(true)
            )
        )
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(card)
      }
    applyTestScreen(viewportState, stateStore, root)

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun cardBounds() =
        composeTestRule
          .onNodeWithTag("margin_card_tag", useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
      // The tagged frame is the margin box: 100 + 2 * 10 wide, 40 + 2 * 5 tall.
      assertThat(cardBounds().width / density).isWithin(1f).of(120f)
      assertThat(cardBounds().height / density).isWithin(1f).of(50f)

      stateStore.setState("mw", "200")
      // The write reaches the tree through the canvas's background state drain, which Compose's
      // idling does not track, so wait for the transition to land instead of for idle.
      composeTestRule.waitUntil(timeoutMillis = 5_000) {
        kotlin.math.abs(cardBounds().width / density - 220f) <= 1f
      }
      assertThat(cardBounds().width / density).isWithin(1f).of(220f)
      assertThat(cardBounds().height / density).isWithin(1f).of(50f)
    } finally {
      viewportState.close()
    }
  }

  /**
   * A node with `BOUNDS_X` / `BOUNDS_Y` change tracks of [origin], a text child [label] (whose
   * bounds include the node's FLIP offset), and an `onTransitionComplete` action writing the phase
   * to [phaseKey].
   */
  private fun boundsGlider(
    id: String,
    label: String,
    phaseKey: String,
    origin: com.google.aetherux.protocol.BoundsOrigin,
  ): com.google.aetherux.protocol.UINode {
    val setPhaseCmd =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey(phaseKey)
            .setValueExpr(identExpr("\$event.phase"))
        )
      }
    fun track(property: com.google.aetherux.protocol.AnimatedPropertyType) =
      com.google.aetherux.protocol.AnimationTrack.newBuilder()
        .setProperty(property)
        .setDurationMs(200)
        .setCurve("linear")
        .setTransitionOnChange(true)
        .setBoundsOrigin(origin)
    return uiNode(
      id,
      com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX,
      protoActions = listOf(protoAction("onTransitionComplete", setPhaseCmd)),
    ) { n ->
      n.setLayoutStyle(
        com.google.aetherux.protocol.LayoutStyle.newBuilder()
          .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(80f))
          .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(30f))
      )
      n.setAnimation(
        com.google.aetherux.protocol.AnimationConfig.newBuilder()
          .setName("transition")
          .addTracks(
            track(com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_X)
          )
          .addTracks(
            track(com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_Y)
          )
      )
      n.addChildren(
        uiNode("${id}_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
          l.setTextValue(label)
        }
      )
    }
  }

  /**
   * A screen whose 100dp `grow` box (hidden while state `hide_grow` is true) sits above a plain
   * `wrap` STACK holding the glider, so showing `grow` moves the glider's parent down 100dp but not
   * the glider within it.
   */
  private fun ancestorMoveScreen(
    glider: com.google.aetherux.protocol.UINode
  ): com.google.aetherux.protocol.UINode {
    val grow =
      uiNode("grow", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(50f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(100f))
        )
        n.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("hidden")
            .setAst(identExpr("hide_grow"))
        )
        n.addChildren(
          uiNode("grow_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
            l.setTextValue("Grow")
          }
        )
      }
    val wrap =
      uiNode("wrap", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { w ->
        w.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        w.addChildren(glider)
      }
    return uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
      s.setLayoutStyle(
        com.google.aetherux.protocol.LayoutStyle.newBuilder()
          .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
      )
      s.addChildren(grow)
      s.addChildren(wrap)
    }
  }

  /**
   * A `BOUNDS_ORIGIN_ROOT` X/Y track animates when an ancestor moves (§17.7): a sibling above the
   * parent grows, the parent moves down, and the node glides from its old root position.
   */
  @Test
  fun testLayoutBoundsRootOriginAnimatesWhenAnAncestorMoves() {
    val stateStore = StateStore()
    stateStore.setState("hide_grow", "true")
    val viewportState = trustedViewportState()
    val glider =
      boundsGlider(
        "root_glider",
        "Root glider",
        "root_glider_phase",
        com.google.aetherux.protocol.BoundsOrigin.BOUNDS_ORIGIN_ROOT,
      )
    applyTestScreen(viewportState, stateStore, ancestorMoveScreen(glider))

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun labelTop() =
        composeTestRule
          .onNode(hasText("Root glider"), useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
          .top / density
      val startTop = labelTop()
      assertThat(stateStore.getState("root_glider_phase")).isNull()

      // The parent moves down 100dp (`grow` appears above it); the glider follows over 200ms.
      composeTestRule.mainClock.autoAdvance = false
      setStateAndAwaitInvalidation(stateStore, viewportState, "grow", "hide_grow" to "false")
      composeTestRule.mainClock.advanceTimeBy(100)
      val midTop = labelTop()
      assertThat(midTop).isGreaterThan(startTop + 10f)
      assertThat(midTop).isLessThan(startTop + 90f)

      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(labelTop()).isWithin(1f).of(startTop + 100f)
      assertThat(stateStore.getState("root_glider_phase")).isEqualTo("change")
    } finally {
      composeTestRule.mainClock.autoAdvance = true
      viewportState.close()
    }
  }

  /**
   * A `BOUNDS_ORIGIN_PARENT` X/Y track keeps Phase 3 semantics (§17.7): the parent's move is not a
   * move of the node within it, so the node jumps with its parent.
   */
  @Test
  fun testLayoutBoundsParentOriginIgnoresAnAncestorMove() {
    val stateStore = StateStore()
    stateStore.setState("hide_grow", "true")
    val viewportState = trustedViewportState()
    val glider =
      boundsGlider(
        "parent_glider",
        "Parent glider",
        "parent_glider_phase",
        com.google.aetherux.protocol.BoundsOrigin.BOUNDS_ORIGIN_PARENT,
      )
    applyTestScreen(viewportState, stateStore, ancestorMoveScreen(glider))

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun labelTop() =
        composeTestRule
          .onNode(hasText("Parent glider"), useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
          .top / density
      val startTop = labelTop()

      composeTestRule.mainClock.autoAdvance = false
      setStateAndAwaitInvalidation(stateStore, viewportState, "grow", "hide_grow" to "false")
      composeTestRule.mainClock.advanceTimeBy(100)
      assertThat(labelTop()).isWithin(1f).of(startTop + 100f)

      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(labelTop()).isWithin(1f).of(startTop + 100f)
      assertThat(stateStore.getState("parent_glider_phase")).isNull()
    } finally {
      composeTestRule.mainClock.autoAdvance = true
      viewportState.close()
    }
  }

  /**
   * Scrolling an eager scroll view never starts a `BOUNDS_ORIGIN_ROOT` transition: root positions
   * are measured in the scrolled content (§17.7).
   */
  @Test
  fun testLayoutBoundsRootOriginIgnoresScrolling() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scrollId = "bounds_scroll_${System.nanoTime()}"
    val glider =
      boundsGlider(
        "scroll_glider",
        "Scroll glider",
        "scroll_glider_phase",
        com.google.aetherux.protocol.BoundsOrigin.BOUNDS_ORIGIN_ROOT,
      )
    fun filler(i: Int) =
      uiNode("filler_$i", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(50f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(150f))
        )
      }
    val scroll =
      uiNode(scrollId, com.google.aetherux.protocol.NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(300f))
        )
        sv.addChildren(filler(0))
        sv.addChildren(glider)
        sv.addChildren(filler(1))
        sv.addChildren(filler(2))
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(scroll)
      }
    applyTestScreen(viewportState, stateStore, root)

    val originalLazy = com.google.aetherux.render.PerfFlags.lazyScrollByDefault
    com.google.aetherux.render.PerfFlags.lazyScrollByDefault = false
    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun labelTop() =
        composeTestRule
          .onNode(hasText("Scroll glider"), useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
          .top / density
      val scrollState = ScrollRegistry.getNodeScrollTarget(scrollId, viewportState)?.scrollState
      assertThat(scrollState).isNotNull()
      val startTop = labelTop()

      composeTestRule.mainClock.autoAdvance = false
      composeTestRule.runOnUiThread { scrollState!!.dispatchRawDelta(100f * density) }
      composeTestRule.mainClock.advanceTimeBy(16)
      // The node moves with the content at once: no FLIP offset holds it back.
      assertThat(labelTop()).isWithin(1f).of(startTop - 100f)
      composeTestRule.mainClock.advanceTimeBy(100)
      assertThat(labelTop()).isWithin(1f).of(startTop - 100f)

      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(labelTop()).isWithin(1f).of(startTop - 100f)
      assertThat(stateStore.getState("scroll_glider_phase")).isNull()
    } finally {
      com.google.aetherux.render.PerfFlags.lazyScrollByDefault = originalLazy
      composeTestRule.mainClock.autoAdvance = true
      ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      viewportState.close()
    }
  }

  /**
   * In a lazy list, a `BOUNDS_ORIGIN_ROOT` item glides when its position in the list changes (an
   * item above it appears), because the list's scrolled content is its bounds root (§17.7).
   */
  @Test
  fun testLayoutBoundsRootOriginLazyItemGlidesWhenAnItemAboveAppears() {
    val stateStore = StateStore()
    stateStore.setState("hide_lazy_grow", "true")
    val viewportState = trustedViewportState()
    val scrollId = "bounds_lazy_${System.nanoTime()}"
    val glider =
      boundsGlider(
        "lazy_glider",
        "Lazy glider",
        "lazy_glider_phase",
        com.google.aetherux.protocol.BoundsOrigin.BOUNDS_ORIGIN_ROOT,
      )
    val grow =
      uiNode("lazy_grow", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(50f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(100f))
        )
        n.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("hidden")
            .setAst(identExpr("hide_lazy_grow"))
        )
      }
    val scroll =
      uiNode(scrollId, com.google.aetherux.protocol.NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(400f))
        )
        // Author-virtualized: rendered as a LazyColumn whatever its item count.
        sv.setScrollVirtualized(true)
        // A first item that stays put, so the list keeps its scroll anchor.
        sv.addChildren(
          uiNode("lazy_top", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
            n.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(50f))
                .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(40f))
            )
          }
        )
        sv.addChildren(grow)
        sv.addChildren(glider)
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(scroll)
      }
    applyTestScreen(viewportState, stateStore, root)

    val originalLazy = com.google.aetherux.render.PerfFlags.lazyScrollByDefault
    com.google.aetherux.render.PerfFlags.lazyScrollByDefault = true
    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun labelTop() =
        composeTestRule
          .onNode(hasText("Lazy glider"), useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
          .top / density
      val startTop = labelTop()

      composeTestRule.mainClock.autoAdvance = false
      setStateAndAwaitInvalidation(
        stateStore,
        viewportState,
        "lazy_grow",
        "hide_lazy_grow" to "false",
      )
      composeTestRule.mainClock.advanceTimeBy(100)
      val midTop = labelTop()
      assertThat(midTop).isGreaterThan(startTop + 5f)
      assertThat(midTop).isLessThan(startTop + 95f)

      composeTestRule.mainClock.autoAdvance = true
      composeTestRule.waitForIdle()
      assertThat(labelTop()).isWithin(1f).of(startTop + 100f)
    } finally {
      com.google.aetherux.render.PerfFlags.lazyScrollByDefault = originalLazy
      composeTestRule.mainClock.autoAdvance = true
      viewportState.close()
    }
  }

  /**
   * A state-bound size override on a fixed-size stack child resizes it: the stack's cached flex
   * item data must not keep the static size.
   */
  @Test
  fun testStackChildSizeOverrideResizesFixedSizeChild() {
    val stateStore = StateStore()
    stateStore.setState("child_h", "50")
    stateStore.setState("child_w", "60")
    val viewportState = trustedViewportState()
    val child =
      uiNode("sized_child", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { n ->
        n.setTestId("sized_child_tag")
        n.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(60f))
            .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(50f))
        )
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_HEIGHT)
            .setValue(identExpr("child_h"))
        )
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_WIDTH)
            .setValue(identExpr("child_w"))
        )
      }
    val below =
      uiNode("below_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { l ->
        l.setTextValue("Below")
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        s.addChildren(child)
        s.addChildren(below)
      }
    applyTestScreen(viewportState, stateStore, root)

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      val density = composeTestRule.density.density
      fun childBounds() =
        composeTestRule
          .onNodeWithTag("sized_child_tag", useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
      fun belowTop() =
        composeTestRule
          .onNode(hasText("Below"), useUnmergedTree = true)
          .fetchSemanticsNode()
          .boundsInRoot
          .top / density
      assertThat(childBounds().height / density).isWithin(1f).of(50f)
      val startBelow = belowTop()

      stateStore.setState("child_h", "150")
      stateStore.setState("child_w", "90")
      composeTestRule.waitForIdle()
      assertThat(childBounds().height / density).isWithin(1f).of(150f)
      assertThat(childBounds().width / density).isWithin(1f).of(90f)
      // The sibling below moves down with it (the parent re-measures).
      assertThat(belowTop()).isWithin(1f).of(startBelow + 100f)
    } finally {
      viewportState.close()
    }
  }

  /**
   * `display: none` removes a node as `hidden` does, and lets it back in when the style changes: the
   * desktop and mobile shells of one screen, of which `@media` rules show one at a time.
   */
  @Test
  fun testDisplayNoneIsNotRenderedAndFollowsStyleChanges() {
    val stateStore = StateStore()
    stateStore.setState("desktop_display", "none")
    stateStore.setState("mobile_display", "flex")
    val viewportState = trustedViewportState()
    fun shell(name: String) =
      uiNode(name, com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { n ->
        n.setTestId("${name}_tag")
        n.setLayoutStyle(layoutStyle().setHeight(dpDim(200f)))
        n.addStyleOverrides(
          com.google.aetherux.protocol.StyleOverride.newBuilder()
            .setField(com.google.aetherux.protocol.StyleField.STYLE_FIELD_DISPLAY)
            .setValue(identExpr("${name}_display"))
        )
        n.addChildren(
          uiNode("${name}_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("$name shell")
          }
        )
      }
    val always =
      uiNode("static_none", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("never shown")
        it.setLayoutStyle(
          layoutStyle().setDisplay(com.google.aetherux.protocol.CssDisplay.CSS_DISPLAY_NONE)
        )
      }
    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        s.addChildren(always)
        s.addChildren(shell("desktop"))
        s.addChildren(shell("mobile"))
      }
    applyTestScreen(viewportState, stateStore, root)

    fun assertOnlyShell(shown: String, gone: String) {
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasText("never shown"), useUnmergedTree = true).assertDoesNotExist()
      composeTestRule.onNode(hasText("$gone shell"), useUnmergedTree = true).assertDoesNotExist()
      composeTestRule.onNodeWithTag("${gone}_tag", useUnmergedTree = true).assertDoesNotExist()
      composeTestRule.onNode(hasText("$shown shell"), useUnmergedTree = true).assertExists()
      // The hidden shell takes no room, so the other one starts at the top.
      assertThat(boundsOf("${shown}_tag").top).isWithin(1f).of(0f)
    }

    try {
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      assertOnlyShell(shown = "mobile", gone = "desktop")

      stateStore.setState("desktop_display", "flex")
      stateStore.setState("mobile_display", "none")
      assertOnlyShell(shown = "desktop", gone = "mobile")

      stateStore.setState("desktop_display", "none")
      stateStore.setState("mobile_display", "flex")
      assertOnlyShell(shown = "mobile", gone = "desktop")
    } finally {
      viewportState.close()
    }
  }

  /**
   * A layout applied before the host mounts answers its `@media` queries for an unknown window
   * size. The first composition already shows the answer for the real one, so a tablet never draws
   * the phone layout first. The same holds when the store kept the size of an earlier window, as
   * one that outlives a rotated activity does.
   */
  @Test
  fun testMediaQueriesUseTheWindowSizeInTheFirstFrame() {
    assertFirstFrameUsesTheWindowSize(storedSize = null)
  }

  @Test
  fun testMediaQueriesUseTheWindowSizeInTheFirstFrameOverAStaleOne() {
    assertFirstFrameUsesTheWindowSize(storedSize = "200")
  }

  private fun assertFirstFrameUsesTheWindowSize(storedSize: String?) {
    val key = "sys.media.first_frame"
    fun expr() = com.google.api.expr.v1alpha1.Expr.newBuilder()
    val atLeast300 =
      expr()
        .setCallExpr(
          com.google.api.expr.v1alpha1.Expr.Call.newBuilder()
            .setFunction("_>=_")
            .addArgs(identExpr("sys.viewportWidth"))
            .addArgs(
              expr()
                .setConstExpr(
                  com.google.api.expr.v1alpha1.Constant.newBuilder().setDoubleValue(300.0)
                )
            )
        )
        .build()
    val label =
      uiNode("wide_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder()
            .setKey("text")
            .setAst(identExpr(key))
        )
      }
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("first_frame")
        .setRoot(label)
        .addMediaQueries(
          com.google.aetherux.protocol.MediaQuery.newBuilder()
            .setKey(key)
            .setQuery("(min-width: 300px)")
            .setFallback(atLeast300)
        )
        .build()
    val stateStore = StateStore()
    if (storedSize != null) {
      stateStore.setState("sys.viewportWidth", storedSize)
      stateStore.setState("sys.viewportHeight", storedSize)
    }
    val viewportState = trustedViewportState()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
    val vp = viewportState.getRawHandle()
    fun labelText() = com.google.aetherux.render.upbFindById(vp, "wide_label").textValue(vp)
    assertThat(labelText()).isEqualTo("false")

    try {
      var firstFrame: String? = null
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
        androidx.compose.runtime.SideEffect { if (firstFrame == null) firstFrame = labelText() }
      }
      assertThat(firstFrame).isEqualTo("true")
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasText("true"), useUnmergedTree = true).assertExists()
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun testAnimatedPropertyTypeDecodesFromProtoEnum() {
    // B7: 7 is SCALE_Y and 8 is ROTATION_DEG (the old switch had them shifted by one).
    val node =
      uiNode("anim", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setAnimation(
          com.google.aetherux.protocol.AnimationConfig.newBuilder()
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y
                )
                .addStops(
                  com.google.aetherux.protocol.KeyframeStop.newBuilder()
                    .setOffset(1f)
                    .setFloatValue(2f)
                )
            )
            .addTracks(
              com.google.aetherux.protocol.AnimationTrack.newBuilder()
                .setProperty(
                  com.google.aetherux.protocol.AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG
                )
                .addStops(
                  com.google.aetherux.protocol.KeyframeStop.newBuilder()
                    .setOffset(1f)
                    .setRawValue("90deg")
                )
            )
        )
      }
    val (vp, n) = arenaNode(node, "anim")
    val tracks = n.animationTracksList(vp)
    assertThat(tracks).hasSize(2)
    assertThat(tracks[0].propertyCode).isEqualTo(7)
    assertThat(tracks[0].property)
      .isEqualTo(com.google.aetherux.render.AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y)
    assertThat(tracks[0].stops[0].floatOr(0f)).isEqualTo(2f)
    assertThat(tracks[1].propertyCode).isEqualTo(8)
    assertThat(tracks[1].property)
      .isEqualTo(com.google.aetherux.render.AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG)
    assertThat(tracks[1].stops[0].floatOr(0f)).isEqualTo(90f)
    assertThat(7.toAnimatedPropertyType())
      .isEqualTo(com.google.aetherux.render.AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y)
    assertThat(8.toAnimatedPropertyType())
      .isEqualTo(com.google.aetherux.render.AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG)
    assertThat(99.toAnimatedPropertyType())
      .isEqualTo(com.google.aetherux.render.AnimatedPropertyType.ANIMATED_PROPERTY_UNSPECIFIED)
  }

  @Test
  fun testInputSyncTriggerAlwaysFlushesOnEveryChange() {
    // B8: SYNC_TRIGGER_TYPE_ALWAYS syncs per keystroke (the old code compared against tokens
    // the typed helper never produced, so it silently degraded to commit-on-blur).
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val inputNode =
      uiNode("input_always", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) {
        it.setInputStateKey("live_input")
        it.setInputSyncTrigger(
          com.google.aetherux.protocol.SyncTriggerType.SYNC_TRIGGER_TYPE_ALWAYS
        )
      }
    applyTestScreen(viewportState, stateStore, inputNode)
    val vp = viewportState.getRawHandle()
    val n = com.google.aetherux.render.upbFindById(vp, "input_always")
    assertThat(n.inputSyncTriggerStr(vp)).isEqualTo("always")

    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "input_always",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasSetTextAction()).performTextInput("abc")
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("live_input")).isEqualTo("abc")
  }

  @Test
  fun testInputSyncTriggerDefaultsToAlwaysAndSupportsOnCommit() {
    // B8: an unset trigger is ALWAYS (proto default 0) -> per-keystroke sync; ON_COMMIT (1)
    // defers until blur/commit.
    val defaultNode =
      uiNode("input_default", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) {
        it.setInputStateKey("k")
      }
    val (vpDefault, nDefault) = arenaNode(defaultNode, "input_default")
    assertThat(nDefault.inputSyncTriggerStr(vpDefault)).isEqualTo("always")

    val commitNode =
      uiNode("input_commit", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) {
        it.setInputStateKey("k")
        it.setInputSyncTrigger(
          com.google.aetherux.protocol.SyncTriggerType.SYNC_TRIGGER_TYPE_ON_COMMIT
        )
      }
    val (vpCommit, nCommit) = arenaNode(commitNode, "input_commit")
    assertThat(nCommit.inputSyncTriggerStr(vpCommit)).isEqualTo("onCommit")
  }

  @Test
  fun testDialogAndDrawerFlagsAreTypedOnly() {
    // `dialog_modal`, `dialog_dismissible` and `drawer_modal` are optional bools with presence:
    // unset defaults to true on both Web and Android, and untyped componentProps are ignored.
    val unset =
      uiNode(
        "dlg",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_DIALOG,
        mapOf("dismissible" to "false", "modal" to "false"),
      )
    val (vp1, n1) = arenaNode(unset, "dlg")
    assertThat(n1.dialogModalVal(vp1)).isTrue()
    assertThat(n1.dialogDismissibleVal(vp1)).isTrue()
    assertThat(n1.drawerModalVal(vp1)).isTrue()

    val setFalse =
      uiNode("dlg2", com.google.aetherux.protocol.NodeType.NODE_TYPE_DIALOG) {
        it.setDialogModal(false)
        it.setDialogDismissible(false)
        it.setDrawerModal(false)
      }
    val (vp2, n2) = arenaNode(setFalse, "dlg2")
    assertThat(n2.dialogModalVal(vp2)).isFalse()
    assertThat(n2.dialogDismissibleVal(vp2)).isFalse()
    assertThat(n2.drawerModalVal(vp2)).isFalse()
  }

  @Test
  fun testDialogSheetAccessorsAndCloseTopMostCommand() {
    val sheetNode =
      uiNode("sheet1", com.google.aetherux.protocol.NodeType.NODE_TYPE_DIALOG) {
        it.setDialogPresentation(
          com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
        )
        it.setDialogAutoDismissMs(2500)
        it.setDialogScrimOpacity(0.6f)
        it.setDialogSheetPeekFraction(0.5f)
      }
    val (vp, n) = arenaNode(sheetNode, "sheet1")
    assertThat(n.dialogPresentationVal(vp)).isEqualTo(2)
    assertThat(n.dialogAutoDismissMsVal(vp)).isEqualTo(2500)
    assertThat(n.dialogScrimOpacityVal(vp)).isWithin(1e-4f).of(0.6f)
    assertThat(n.dialogSheetPeekFractionVal(vp)).isWithin(1e-4f).of(0.5f)

    OpenDialogStack.clear()
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setTargetNodeId("sheet_a")
              .setOpen(true)
              .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setTargetNodeId("sheet_b")
              .setOpen(true)
              .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(stateStore.getState("dialog.sheet_a.open")).isEqualTo("true")
    assertThat(stateStore.getState("dialog.sheet_b.open")).isEqualTo("true")

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setOpen(false)
              .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(stateStore.getState("dialog.sheet_b.open")).isEqualTo("false")
    assertThat(stateStore.getState("dialog.sheet_a.open")).isEqualTo("true")

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setOpen(false)
              .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(stateStore.getState("dialog.sheet_a.open")).isEqualTo("false")
    OpenDialogStack.clear()

    // Programmatic close commands invoke the dismiss hook for value-driven dialogs.
    OpenDialogStack.clear()
    var dismissedModal = false
    var dismissedSheet = false
    OpenDialogStack.onOpen(
      nodeId = "val_modal",
      presentation = 1,
      stateKey = null,
      onDismiss = { dismissedModal = true },
    )
    OpenDialogStack.onOpen(
      nodeId = "val_sheet",
      presentation = 2,
      stateKey = null,
      onDismiss = { dismissedSheet = true },
    )
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setOpen(false)
              .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_BOTTOM_SHEET
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(dismissedSheet).isTrue()
    assertThat(dismissedModal).isFalse()
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setTargetNodeId("val_modal")
              .setOpen(false)
          )
        },
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(dismissedModal).isTrue()
    OpenDialogStack.clear()

    // `dispatchAndroidOverlayDismissActions` fires `onOpenChange` (`$event.value = false`) and
    // `onClose`, returning true iff a handler is declared.
    val dismissDlg =
      com.google.aetherux.protocol.UINode.newBuilder()
        .setId("dlg_cb")
        .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_DIALOG)
        .setDialogVisibleKey("true")
        .addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onOpenChange")
            .addCommands(
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
                it.setSetStateParams(
                  com.google.aetherux.protocol.SetStateParams.newBuilder()
                    .setKey("seenOpen")
                    .setValueExpr(
                      com.google.api.expr.v1alpha1.Expr.newBuilder()
                        .setIdentExpr(
                          com.google.api.expr.v1alpha1.Expr.Ident.newBuilder()
                            .setName("\$event.value")
                        )
                    )
                )
              }
            )
        )
        .addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onClose")
            .addCommands(
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
                it.setSetStateParams(
                  com.google.aetherux.protocol.SetStateParams.newBuilder()
                    .setKey("closed")
                    .setValue(
                      com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("yes")
                    )
                )
              }
            )
        )
        .build()
    val dlgVpState = trustedViewportState()
    applyTestScreen(dlgVpState, stateStore, dismissDlg)
    val dlgVp = dlgVpState.getRawHandle()
    val dlgNode = com.google.aetherux.render.upbFindById(dlgVp, "dlg_cb")
    assertThat(dlgNode.isValid).isTrue()
    val dlgCtx =
      com.google.aetherux.render.ComposeComponentContext(
        viewportState = dlgVpState,
        stateStore = stateStore,
        scope = scope,
        layoutCache = null,
        navigationListener = null,
      )
    assertThat(
        com.google.aetherux.render.dispatchAndroidOverlayDismissActions(
          node = dlgNode,
          vp = dlgVp,
          context = dlgCtx,
          coroutineScope = scope,
        )
      )
      .isTrue()
    assertThat(stateStore.getState("seenOpen")).isEqualTo("false")
    assertThat(stateStore.getState("closed")).isEqualTo("yes")

  }

  @Test
  fun testNewTypedStyleFieldsEndToEnd() {
    val node =
      uiNode("styled_node", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setA11YIsContainer(true)
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setOverflow(com.google.aetherux.protocol.OverflowMode.OVERFLOW_MODE_HIDDEN)
            .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_ABSOLUTE)
            .setInset(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setLeft(dpDim(12f))
                .setTop(dpDim(24f))
            )
            .setTransform(
              com.google.aetherux.protocol.TransformInfo.newBuilder()
                .setTranslateX(dpDim(10f))
                .setTranslateY(dpDim(20f))
                .setScaleX(1.5f)
                .setScaleY(1.5f)
                .setRotateDeg(45f)
            )
            .setTransitionDurationMs(250)
            .setBorderSides(
              com.google.aetherux.protocol.BorderInfo.newBuilder()
                .setTop(
                  com.google.aetherux.protocol.BorderSide.newBuilder()
                    .setWidthDim(dpDim(2f))
                    .setStyle(com.google.aetherux.protocol.BorderStyle.BORDER_STYLE_DASHED)
                    .setColor(
                      com.google.aetherux.protocol.ColorValue.newBuilder()
                        .setArgb(0xFFFF0000.toInt())
                    )
                )
            )
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setFontStyle(com.google.aetherux.protocol.FontStyle.FONT_STYLE_ITALIC)
            )
        )
      }
    val (vp, n) = arenaNode(node, "styled_node")
    assertThat(n.a11yIsContainerVal(vp)).isTrue()
    assertThat(n.overflowVal(vp)).isEqualTo(2)
    assertThat(n.positionVal(vp)).isEqualTo(2)
    assertThat(n.insetLeftDp(vp)).isEqualTo(12.dp)
    assertThat(n.insetTopDp(vp)).isEqualTo(24.dp)
    val transform = n.transformVal(vp)
    assertThat(transform).isNotNull()
    assertThat(transform!!.translateXDp).isEqualTo(10.dp)
    assertThat(transform.translateYDp).isEqualTo(20.dp)
    assertThat(transform.scaleX).isEqualTo(1.5f)
    assertThat(transform.rotateDeg).isEqualTo(45f)
    assertThat(n.transitionDurationMsVal(vp)).isEqualTo(250)
    val sides = n.borderSidesVal(vp, null, null)
    assertThat(sides).isNotNull()
    assertThat(sides!!.top).isNotNull()
    assertThat(sides.top!!.width).isEqualTo(2.dp)
    assertThat(sides.top.styleCode).isEqualTo(2)
    assertThat(n.resolvedFontStyle(vp)).isEqualTo(androidx.compose.ui.text.font.FontStyle.Italic)
  }

  @Test
  fun testEveryNodeTypeResolvesToABuilder() {
    // B13: dispatch uses `ClientNodeType.registryKey` (the enum name); each must resolve
    // (SUB_LAYOUT_REF is a known gap: Android has no runtime LFH fragment resolver, see report).
    val registry = com.google.aetherux.render.ComponentRegistry
    val unresolved =
      ClientNodeType.values()
        .filter { it != ClientNodeType.CUSTOM && it != ClientNodeType.SUB_LAYOUT_REF }
        .filter { registry.get(it.registryKey) == null }
    assertThat(unresolved).isEmpty()
    assertThat(registry.get("SCREEN")).isNotNull()
    assertThat(registry.get("NATIVE_VIEW")).isNotNull()
    assertThat(registry.get("CAMERA_VIEW")).isNotNull()
    assertThat(registry.get("PROGRESS")).isNotNull()
    assertThat(registry.get("SEGMENTED_CONTROL")).isNotNull()
  }

  @Test
  fun testA11yRoleIsExactMatchNotSubstring() {
    // B14: "table" contains "tab" but is NOT Role.Tab; "tab" is.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode("a11y_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.addChildren(
          uiNode("a11y_table", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { b ->
            b.setA11YLabel("table-node")
            b.setA11YRole("table")
          }
        )
        it.addChildren(
          uiNode("a11y_tab", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { b ->
            b.setA11YLabel("tab-node")
            b.setA11YRole("tab")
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
      .onNode(
        hasContentDescription("table-node") and
          SemanticsMatcher.keyIsDefined(SemanticsProperties.Role)
      )
      .assertDoesNotExist()
    composeTestRule
      .onNode(
        hasContentDescription("tab-node") and
          SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
      )
      .assertExists()
  }

  @Test
  fun testTextTransformCapitalizeIsPerWord() {
    // B15: CSS `text-transform: capitalize` capitalises every word, not just the first char.
    assertThat(com.google.aetherux.render.capitalizeWords("hello big world"))
      .isEqualTo("Hello Big World")
    assertThat(com.google.aetherux.render.capitalizeWords("don't stop")).isEqualTo("Don't Stop")
    assertThat(com.google.aetherux.render.capitalizeWords("  two  spaces"))
      .isEqualTo("  Two  Spaces")
    assertThat(com.google.aetherux.render.capitalizeWords("ALREADY Upper"))
      .isEqualTo("ALREADY Upper")

    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode("cap_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("hello big world")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setTextTransform(
                  com.google.aetherux.protocol.TextTransform.TEXT_TRANSFORM_CAPITALIZE
                )
            )
        )
      }
    applyTestScreen(viewportState, stateStore, node)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = "cap_text", viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Hello Big World")).assertExists()
  }

  @Test
  fun testSliderDefaultsMatchWebRange() {
    // B18: an unset `max_value` defaults to 100 (HTML range input), not 1.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val node =
      uiNode("slider_default", com.google.aetherux.protocol.NodeType.NODE_TYPE_SLIDER) {
        it.setInputStateKey("slider_val")
      }
    applyTestScreen(viewportState, stateStore, node)
    stateStore.setState("slider_val", "50")
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "slider_default",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    val info =
      composeTestRule
        .onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
        .fetchSemanticsNode()
        .config[SemanticsProperties.ProgressBarRangeInfo]
    assertThat(info.range.start).isEqualTo(0f)
    assertThat(info.range.endInclusive).isEqualTo(100f)
    assertThat(info.current).isEqualTo(50f)
  }

  @Test
  fun testRichMapComponentInflation() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
  }

  @Test
  fun testTelemetryPipeline() {
    // 1. Define and Register Mock Adapter
    val impressionsList = mutableListOf<String>()
    val clicksList = mutableListOf<String>()
    var renderStartCalled = false
    var renderCompleteCalled = false
    var renderCompleteSuccess = false
    var renderCompleteSurface: String? = null

    val mockAdapter =
      object : TelemetryAdapter {
        override fun onElementImpression(elementId: String, metadata: Map<String, String>) {
          impressionsList.add(elementId)
        }

        override fun onElementClick(elementId: String, metadata: Map<String, String>) {
          clicksList.add(elementId)
        }

        override fun onRenderStart(surfaceId: String) {
          renderStartCalled = true
        }

        override fun onRenderComplete(surfaceId: String, durationMs: Long, success: Boolean) {
          renderCompleteCalled = true
          renderCompleteSuccess = success
          renderCompleteSurface = surfaceId
        }
      }

    Telemetry.register(mockAdapter)

    // 2. Construct Viewport State with impression-producing elements and tap elements
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // A tracked element (impression) and a tracked, tappable element (click).
    insertTestNodeIntoRustCore(
      viewportState,
      "",
      TestNode(
        id = "root_telemetry",
        nodeType = ClientNodeType.STACK,
        transientProps = mapOf("direction" to "vertical"),
        children =
          listOf(
            TestNode(
              id = "element_impression_ve",
              nodeType = ClientNodeType.BOX,
              transientProps = mapOf("ve" to "10001", "padding" to "10"),
            ),
            TestNode(
              id = "element_clickable",
              nodeType = ClientNodeType.TEXT,
              transientProps =
                mapOf("value" to "Click Me", "onTap" to "const test = 1;", "ve" to "10002"),
            ),
          ),
      ),
    )

    // 3. Mount the viewport layout!
    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }

    // Wait for Compose to idle
    composeTestRule.waitForIdle()

    // 4. Verify Render Tracing latency calls (wait for asynchronous background thread)
    composeTestRule.waitUntil(timeoutMillis = 3000) { renderStartCalled && renderCompleteCalled }
    assertThat(renderCompleteSuccess).isTrue()
    assertThat(renderCompleteSurface).isEqualTo("root_telemetry")

    // 5. Verify Element Impressions were logged!
    Telemetry.flushForTest()
    assertThat(impressionsList).containsExactly("element_impression_ve", "element_clickable")

    // 6. Simulate a Tap gesture on the clickable element
    composeTestRule.onNode(hasText("Click Me")).performClick()
    composeTestRule.waitForIdle()
    Telemetry.flushForTest()

    // Verify click was tracked!
    assertThat(clicksList).containsExactly("element_clickable")
  }

  @Test
  fun testProtobufLayoutApplication() {
    val viewportState = trustedViewportState()
    val stateStore = StateStore()

    val bytes = TestLinker.goldenRoute("core/test/search_dashboard.pb")
    applySerializedLayout(bytes, viewportState, stateStore)

    val rootId = viewportState.getRootNodeId()
    assertThat(rootId).isEqualTo("dashboard_root")

    val vp = viewportState.getRawHandle()
    val rootNode = com.google.aetherux.render.upbRoot(vp)
    assertThat(rootNode.isValid).isTrue()
    assertThat(rootNode.id(vp)).isEqualTo("dashboard_root")
  }

  @Test
  fun testServerActionDispatchesAndUpdatesState() {
    val stateStore = StateStore()
    stateStore.setState("source_text", "hello")

    // A relative action URL is resolved against the server the host application
    // configured, which is the only path a release build has. (The emulator
    // loopback fallback in RuntimeEnv is debuggable-only, and Robolectric's
    // application is not debuggable, so leaving this unset would drop the
    // request rather than send it -- see the companion test below.)
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"

    val serverAction =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
        it.setServerActionParams(
          com.google.aetherux.protocol.ServerActionParams.newBuilder()
            .setUrl("/api/translate")
            .putParams("text", lit("state.source_text"))
            .setTargetStateKey("translated_text")
        )
      }

    val expectedResponse = "TRANSLATED: HELLO"

    // Manual mock of HttpURLConnection to avoid Mockito dependency issues if not present
    class MockConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      val bos = java.io.ByteArrayOutputStream()
      val bis = java.io.ByteArrayInputStream(expectedResponse.toByteArray())

      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getOutputStream(): java.io.OutputStream = bos

      override fun getInputStream(): java.io.InputStream = bis

      override fun getResponseCode(): Int = 200
    }

    var capturedUrl: java.net.URL? = null
    var mockConn: MockConnection? = null

    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      capturedUrl = url
      val conn = MockConnection(url)
      mockConn = conn
      conn
    }

    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, serverAction, viewportState = viewportState)

      // Wait for async action to complete (poll state store)
      val start = System.currentTimeMillis()
      var completed = false
      while (System.currentTimeMillis() - start < 5000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        if (stateStore.getState("translated_text") == expectedResponse) {
          completed = true
          break
        }
        Thread.sleep(10)
      }

      assertThat(completed).isTrue()
      assertThat(stateStore.getState("translated_text")).isEqualTo(expectedResponse)

      assertThat(capturedUrl).isNotNull()
      assertThat(capturedUrl!!.path).isEqualTo("/api/translate")
      // The configured server, not a hardcoded default.
      assertThat(capturedUrl.host).isEqualTo("actions.example.test")

      // JSON both ways, the shape the web runtime sends: a server-action URL is the app
      // developer's HTTP endpoint. Params are literals on every platform (as on web and
      // iOS): "state.source_text" is sent as written, not looked up in the store.
      val sentBytes = mockConn!!.bos.toByteArray()
      assertThat(sentBytes.toString(Charsets.UTF_8)).isEqualTo("""{"text":"state.source_text"}""")
      assertThat(mockConn.getRequestProperty("Content-Type")).startsWith("application/json")
      assertThat(mockConn.getRequestProperty("Accept")).isEqualTo("application/json")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  /**
   * The nine values where this system's number formatting used to diverge, and the canonical text
   * for each.
   *
   * Shared by the `SET_STATE` and `SERVER_ACTION` tests below so the two paths are held to one
   * table rather than two copies of it -- two independently-maintained expectations is how the
   * producers drifted apart in the first place.
   */
  private val canonicalNumberSpellings =
    listOf(
      3.0 to "3",
      -0.0 to "0",
      0.5 to "0.5",
      1e21 to "1e+21",
      1e16 to "10000000000000000",
      1e-7 to "1e-7",
      Double.NaN to "NaN",
      Double.POSITIVE_INFINITY to "Infinity",
      (0.1 + 0.2) to "0.30000000000000004",
    )

  /**
   * A numeric `SET_STATE` stores the canonical `Number.prototype.toString()` text.
   *
   * `1e21` is the row that mattered, and it is not a formatting complaint. The old path was `if (d
   * % 1.0 == 0.0) d.toLong().toString() else d.toString()`; `1e21 % 1.0 == 0.0` is true and
   * `Double.toLong()` saturates, so what got stored was `9223372036854775807` -- a different
   * number, silently, on the ordinary state-write path.
   *
   * `Double.toString()` was wrong on the other rows too, just less alarmingly: `"3.0"` for 3,
   * `"1.0E-7"` for 1e-7.
   */
  @Test
  fun numericSetStateStoresTheCanonicalJavaScriptSpelling() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    for ((index, case) in canonicalNumberSpellings.withIndex()) {
      val (value, expected) = case
      val key = "num_$index"
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
            it.setSetStateParams(
              com.google.aetherux.protocol.SetStateParams.newBuilder()
                .setKey(key)
                .setValue(
                  com.google.aetherux.protocol.LiteralValue.newBuilder()
                    .setDoubleValue(value)
                    .build()
                )
            )
          },
        stateStore = stateStore,
        scope = scope,
      )
      assertThat(stateStore.getState(key)).isEqualTo(expected)
    }

    // And the text came from the shared native, not from a Kotlin spelling that
    // happens to agree on this table. A divergence here would mean the helper
    // had been reimplemented locally again.
    for ((value, expected) in canonicalNumberSpellings) {
      assertThat(com.google.aetherux.render.DirectJniBridge.nativeJsNumberToString(value))
        .isEqualTo(expected)
    }
  }

  /**
   * A `SERVER_ACTION` puts the *same* text on the wire that `SET_STATE` puts in the store.
   *
   * These two were the divergent pair: `SET_STATE` sent `3.0` as `"3"` while `SERVER_ACTION` sent
   * it as `"3.0"`, because each had its own hand-written `when` over `LiteralValue`. They now share
   * `LiteralValues.literalValueToStateString`, and this test asserts the body a server actually
   * receives.
   */
  @Test
  fun serverActionParamsUseTheSameNumberSpellingAsSetState() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"

    val expectedResponse = "OK"

    class MockConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      val bos = java.io.ByteArrayOutputStream()
      val bis = java.io.ByteArrayInputStream(expectedResponse.toByteArray())

      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getOutputStream(): java.io.OutputStream = bos

      override fun getInputStream(): java.io.InputStream = bis

      override fun getResponseCode(): Int = 200
    }

    var mockConn: MockConnection? = null
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      val conn = MockConnection(url)
      mockConn = conn
      conn
    }

    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
            it.setServerActionParams(
              com.google.aetherux.protocol.ServerActionParams.newBuilder()
                .setUrl("/api/echo")
                .putParams(
                  "count",
                  com.google.aetherux.protocol.LiteralValue.newBuilder().setDoubleValue(3.0).build(),
                )
                .setTargetStateKey("echo_result")
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )

      val start = System.currentTimeMillis()
      var completed = false
      while (System.currentTimeMillis() - start < 5000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        if (stateStore.getState("echo_result") == expectedResponse) {
          completed = true
          break
        }
        Thread.sleep(10)
      }
      assertThat(completed).isTrue()

      val sentBytes = mockConn?.bos?.toByteArray()
      assertThat(sentBytes).isNotNull()
      // `"3"`, not `"3.0"`: the same text `SET_STATE` would have stored.
      assertThat(sentBytes!!.toString(Charsets.UTF_8)).isEqualTo("""{"count":"3"}""")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  @Test
  fun testBackgroundSizeTilesTheGradient() {
    // A gradient has no intrinsic size: `cover` / `contain` / `auto` fill the box.
    for (fill in listOf("", "cover", "contain", "auto", "auto auto", "bogus", "1px 2px 3px")) {
      assertThat(com.google.aetherux.render.parseBackgroundTile(fill)).isNull()
    }
    val tile = com.google.aetherux.render.parseBackgroundTile("20px 50%")!!
    assertThat(tile.resolve(200f, 100f, density = 2f)).isEqualTo(40f to 50f)
    // One length: the height is `auto`, the box's.
    assertThat(com.google.aetherux.render.parseBackgroundTile("25%, 10px")!!.resolve(80f, 60f, 1f))
      .isEqualTo(20f to 60f)

    val node =
      uiNode("tiled", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setBackgroundSize("10px 10px")
            .setBackgroundGradient(
              com.google.aetherux.protocol.GradientInfo.newBuilder()
                .setAngleDeg(90f)
                .addStops(
                  com.google.aetherux.protocol.GradientStop.newBuilder()
                    .setColor(argb(0xFFFF0000L))
                    .setOffset(0f)
                )
                .addStops(
                  com.google.aetherux.protocol.GradientStop.newBuilder()
                    .setColor(argb(0xFF0000FFL))
                    .setOffset(1f)
                )
            )
        )
      }
    val (vp, n) = arenaNode(node, "tiled")
    val gradient = n.backgroundGradientVal(vp)
    assertThat(gradient).isNotNull()
    assertThat(gradient!!.tile)
      .isEqualTo(
        com.google.aetherux.render.BackgroundTile(
          com.google.aetherux.render.BackgroundTileLength.Dp(10f),
          com.google.aetherux.render.BackgroundTileLength.Dp(10f),
        )
      )
  }

  @Test
  fun testInlineAttachmentLengthsResolveLikeTheirUnits() {
    fun axis(
      isWidth: Boolean = true,
      dp: Float = 0f,
      pct: Float? = null,
      vw: Float? = null,
      vh: Float? = null,
      auto: Boolean = false,
    ) =
      com.google.aetherux.render.attachmentAxisDp(
        isWidth = isWidth,
        dp = dp,
        hasPercentage = pct != null,
        percentage = pct ?: 0f,
        hasVw = vw != null,
        vw = vw ?: 0f,
        hasVh = vh != null,
        vh = vh ?: 0f,
        tokenKey = "",
        isAuto = auto,
        viewportWidthDp = 400f,
        viewportHeightDp = 800f,
        viewportState = null,
      )
    assertThat(axis(dp = 24f)).isEqualTo(24f)
    assertThat(axis(vw = 0.1f)).isEqualTo(40f)
    assertThat(axis(isWidth = false, vh = 0.05f)).isEqualTo(40f)
    // A percentage is of the (outermost) containing block on that axis.
    assertThat(axis(pct = 0.5f)).isEqualTo(200f)
    assertThat(axis(isWidth = false, pct = 0.5f)).isEqualTo(400f)
    assertThat(axis(auto = true, dp = 24f)).isNull()
    assertThat(axis()).isNull()
    // An `auto` axis takes the other's length.
    assertThat(com.google.aetherux.render.attachmentSizeDp(32f, null))
      .isEqualTo(com.google.aetherux.render.AttachmentSizeDp(32f, 32f))
    assertThat(com.google.aetherux.render.attachmentSizeDp(null, null))
      .isEqualTo(com.google.aetherux.render.AttachmentSizeDp(0f, 0f))
  }

  @Test
  fun testTextOverflowDecidesHowAClampedTextEnds() {
    val clip = androidx.compose.ui.text.style.TextOverflow.Clip
    val ellipsis = androidx.compose.ui.text.style.TextOverflow.Ellipsis
    assertThat(com.google.aetherux.render.textOverflowFor(0, 2)).isEqualTo(ellipsis)
    assertThat(com.google.aetherux.render.textOverflowFor(2, 2)).isEqualTo(ellipsis)
    assertThat(com.google.aetherux.render.textOverflowFor(1, 2)).isEqualTo(clip)
    assertThat(com.google.aetherux.render.textOverflowFor(2, Int.MAX_VALUE)).isEqualTo(clip)
  }

  @Test
  fun testSemanticTagsAndAriaAttributesBecomeAccessibilitySemantics() {
    val tag = { t: com.google.aetherux.render.SemanticTag ->
      com.google.aetherux.render.semanticTagA11yRole(t)
    }
    assertThat(tag(com.google.aetherux.render.SemanticTag.SEMANTIC_TAG_BUTTON))
      .isEqualTo(com.google.aetherux.render.SemanticTagA11yRole.BUTTON)
    assertThat(tag(com.google.aetherux.render.SemanticTag.SEMANTIC_TAG_TH))
      .isEqualTo(com.google.aetherux.render.SemanticTagA11yRole.HEADER_CELL)
    assertThat(tag(com.google.aetherux.render.SemanticTag.SEMANTIC_TAG_DIV))
      .isEqualTo(com.google.aetherux.render.SemanticTagA11yRole.NONE)
    assertThat(com.google.aetherux.render.ariaCurrentDescription(" Page "))
      .isEqualTo("Current page")
    assertThat(com.google.aetherux.render.ariaCurrentDescription("false")).isNull()
    assertThat(com.google.aetherux.render.ariaCurrentDescription("yes")).isEqualTo("Current")
    assertThat(com.google.aetherux.render.tableHeaderScopeDescription(2)).isEqualTo("Column header")

    val root =
      uiNode("aria_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.addChildren(
          uiNode("heading", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { h ->
            h.setTextValue("Quantity")
          }
        )
        it.addChildren(
          uiNode("panel", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { p ->
            p.setA11YLabel("Details")
          }
        )
        it.addChildren(
          uiNode("stepper", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { s ->
            s.setA11YLabelledBy("heading")
            s.setA11YValueText("3 of 5")
            s.setA11YCurrent("step")
            s.setA11YControls("panel")
          }
        )
      }
    val (vp, stepper) = arenaNode(root, "stepper")
    val aria =
      com.google.aetherux.render.resolveAriaExtras(stepper, vp, hasExplicitRole = false) { 0L }
    assertThat(aria.labelledBy).isEqualTo("Quantity")
    assertThat(aria.stateParts).containsExactly("Current step", "3 of 5").inOrder()
    assertThat(aria.hintParts).containsExactly("Controls Details")
  }

  @Test
  fun testUntrustedDialogOpenAndCloseGatesVisibleKeyThroughWriteGatedState() {
    OpenDialogStack.clear()
    try {
      val stateStore = StateStore()
      val viewportState = com.google.aetherux.render.AetherHostState().apply { isTrusted = false }
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
            it.setDialogParams(
              com.google.aetherux.protocol.DialogParams.newBuilder()
                .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.CUSTOM)
                .setTargetNodeId("storage.pwned")
                .setOpen(true)
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )
      assertThat(stateStore.getState("storage.pwned_visible")).isNull()
      assertThat(stateStore.getState("sandbox.storage.pwned_visible")).isEqualTo("true")

      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
            it.setDialogParams(
              com.google.aetherux.protocol.DialogParams.newBuilder()
                .setOpen(false)
                .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_MODAL
              )
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )
      assertThat(stateStore.getState("storage.pwned_visible")).isNull()
      assertThat(stateStore.getState("sandbox.storage.pwned_visible")).isEqualTo("false")

      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
            it.setDialogParams(
              com.google.aetherux.protocol.DialogParams.newBuilder()
                .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.CUSTOM)
                .setTargetNodeId("sys.auth.token")
                .setOpen(true)
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )
      assertThat(stateStore.getState("sys.auth.token_visible")).isNull()

      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
            it.setDialogParams(
              com.google.aetherux.protocol.DialogParams.newBuilder()
                .setOpen(false)
                .setPresentation(
                com.google.aetherux.protocol.DialogPresentation.DIALOG_PRESENTATION_MODAL
              )
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )
      assertThat(stateStore.getState("sys.auth.token_visible")).isNull()
    } finally {
      OpenDialogStack.clear()
    }
  }

  /**
   * Regression test for `AetherHostState.finalizeChangedSlice` / `write_handles_into_jlongarray`
   * when a single-key `applyState*` or `applyDataUpdate` call invalidates more than the 64-entry
   * initial scratch buffer: every affected child node must still be invalidated on both the
   * overflow turn and subsequent turns.
   */
  @Test
  fun testApplyStateAndDataUpdateInvalidateOver64Nodes() {
    val nodeCount = 70
    val identExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("k"))
        .build()

    fun runOverflowCase(mutate: (com.google.aetherux.render.AetherHostState) -> LongArray) {
      val store = StateStore()
      val viewport = trustedViewportState()
      try {
        val root =
          uiNode("overflow_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { r ->
            for (i in 0 until nodeCount) {
              r.addChildren(
                uiNode("item_$i", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { child ->
                  child.setTextValue("init")
                  child.addStateBindings(
                    com.google.aetherux.protocol.StateBinding.newBuilder()
                      .setKey("value")
                      .setAst(identExpr)
                  )
                }
              )
            }
          }
        applyTestScreen(viewport, store, root)
        val vpHandle = viewport.getRawHandle()
        val handles =
          (0 until nodeCount).map { i ->
            val h = com.google.aetherux.render.UpbTreeBridge.nativeTreeFindById(vpHandle, "item_$i")
            assertThat(h).isGreaterThan(0L)
            h
          }
        val versions = handles.map { h -> viewport.versionOf(h) }
        versions.forEach { assertThat(it.intValue).isEqualTo(0) }

        val listenerEvents = mutableListOf<LongArray>()
        val listener: (LongArray) -> Unit = { changed -> listenerEvents.add(changed.copyOf()) }
        viewport.addNodeChangeListener(listener)
        try {
          val returned = mutate(viewport)
          assertThat(returned.size).isEqualTo(nodeCount)
          assertThat(returned.toSet()).containsExactlyElementsIn(handles)
          versions.forEach { assertThat(it.intValue).isEqualTo(1) }
          assertThat(listenerEvents).hasSize(1)
          assertThat(listenerEvents[0].toSet()).containsExactlyElementsIn(handles)
        } finally {
          viewport.removeNodeChangeListener(listener)
        }
      } finally {
        viewport.close()
        store.close()
      }
    }

    runOverflowCase { vp -> vp.applyStateString("k", "next_str") }
    runOverflowCase { vp -> vp.appendStateString("k", "_suffix") }
    runOverflowCase { vp -> vp.applyStateBoolean("k", true) }
    runOverflowCase { vp -> vp.applyStateFloat("k", 42.0) }
    runOverflowCase { vp -> vp.applyDataUpdate(mapOf("k" to "batch")) }
  }
}
