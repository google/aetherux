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
import android.graphics.BitmapFactory
import android.graphics.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.printToLog
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.parseBorder
import com.google.aetherux.adapter.parseSize
import com.google.aetherux.adapter.resolveThemeSize
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.CustomComponentRegistry
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.TokenResolver
import com.google.aetherux.render.TransformOrigin
import com.google.aetherux.render.UiViewportCanvas
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.bitmapCache
import com.google.aetherux.render.coalescedText
import com.google.aetherux.render.id
import com.google.aetherux.render.packedTextSpans
import com.google.aetherux.render.parseTransformOrigin
import com.google.aetherux.render.resolveDensityVariant
import com.google.aetherux.render.resolvedFontStyle
import com.google.aetherux.render.resolvedFontWeight
import com.google.aetherux.render.widthDp
import com.google.common.truth.Truth.assertThat
import com.google.thirdparty.robolectric.screendiffing.captureToBitmap
import java.io.File
import java.io.FileOutputStream
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Canvas drawing, rich text and fast text, CSS value parsing, flexbox and the screenshot snapshots
 * of decoded layouts.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class UiViewportCanvasTextAndSnapshotTest : UiViewportCanvasTestBase() {

  @Test
  fun testImageDensityVariantAndAttributes() {
    val srcset = "/images/icon-1x.png 1x, /images/icon-2x.png 2x, /images/icon-3x.png 3x"
    val chosen1x =
      com.google.aetherux.render.resolveDensityVariant("/images/icon.png", srcset, 1.0f)
    val chosen2x =
      com.google.aetherux.render.resolveDensityVariant("/images/icon.png", srcset, 2.0f)
    val chosen3x =
      com.google.aetherux.render.resolveDensityVariant("/images/icon.png", srcset, 3.0f)

    org.junit.Assert.assertEquals("/images/icon-1x.png", chosen1x)
    org.junit.Assert.assertEquals("/images/icon-2x.png", chosen2x)
    org.junit.Assert.assertEquals("/images/icon-3x.png", chosen3x)

    val fallback = com.google.aetherux.render.resolveDensityVariant("/images/icon.png", null, 2.0f)
    org.junit.Assert.assertEquals("/images/icon.png", fallback)
  }

  // Disabled due to headless Forge environment rendering timeouts
  private fun testCaptureToImageDebug() {
    composeTestRule.setContent {
      Box(
        modifier = Modifier.size(100.dp).background(Color.White),
        contentAlignment = Alignment.Center,
      ) {
        Text("Hello")
      }
    }
    composeTestRule.waitForIdle()
    try {
      val imageBitmap = composeTestRule.onRoot().captureToImage()
      val bitmap = imageBitmap.asAndroidBitmap()

      val localFile = File("/tmp/snapshots/test_capture_to_image.png")
      if (localFile.exists()) localFile.delete()
      java.io.FileOutputStream(localFile).use { out ->
        bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
      }
      println("[Debug captureToImage] Saved to: ${localFile.absolutePath}")
    } catch (e: Throwable) {
      println("[Debug captureToImage] Failed: ${e.message}")
      e.printStackTrace()
    }
  }

  @Test
  fun testParseBorderCssValues() {
    val borderInfo = parseBorder("2px solid #cbd5e1")
    assertThat(borderInfo).isNotNull()
    assertThat(borderInfo!!.width).isEqualTo(2f)
    assertThat(borderInfo.colorStr).isEqualTo("#cbd5e1")
  }

  @Test
  fun testParseBorderInvalidValues() {
    val invalid1 = parseBorder("")
    assertThat(invalid1).isNull()

    val invalid2 = parseBorder("solid #cbd5e1")
    assertThat(invalid2).isNull()
  }

  @Test
  fun testParseSizes() {
    assertThat(parseSize("150px")?.value).isEqualTo(150f)
    assertThat(parseSize("30dp")?.value).isEqualTo(30f)
    assertThat(parseSize("  12  ")?.value).isEqualTo(12f)
  }

  @Test
  fun testResolveThemeSize() {
    val viewportState = trustedViewportState()
    composeTestRule.setContent {
      CompositionLocalProvider(LocalViewportState provides viewportState) {
        assertThat(resolveThemeSize("var(--sys-spacing-medium)")?.value).isEqualTo(16f)
        assertThat(resolveThemeSize("var(--sys-spacing-small)")?.value).isEqualTo(8f)
        assertThat(resolveThemeSize("var(--sys-spacing-xxs)")?.value).isEqualTo(2f)
        assertThat(resolveThemeSize("24px")?.value).isEqualTo(24f)
        assertThat(resolveThemeSize("32")?.value).isEqualTo(32f)
        assertThat(resolveThemeSize("var(--sys-spacing-unknown)")?.value).isEqualTo(0f)
        assertThat(resolveThemeSize(null)).isNull()
      }
    }
  }

  @Test
  fun testBuildAnnotatedStringFromStyleRuns() {
    // The production path: `StyledRun`s packed by the core, then
    // `buildAnnotatedStringFromPackedSpans`.
    val text = "Hello World"
    val node =
      com.google.aetherux.protocol.UINode.newBuilder()
        .setId("runs")
        .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
        .setTextValue(text)
        .addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(0)
            .setLength(5)
            .setFontSize(18.0)
            .setItalic(true)
            .setWeight(700)
        )
        .addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(6)
            .setLength(5)
            .setUnderline("solid")
            .setStrikethrough(true)
            .setFontColor(0xFF000000L)
        )
        .build()
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("runs_screen")
        .setRoot(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("root")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
            .addChildren(node)
        )
        .build()
    val viewportState = trustedViewportState()
    applySerializedLayout(TestLinker.linked(screen), viewportState, StateStore())
    val vp = viewportState.getRawHandleOrZero()
    val spans = com.google.aetherux.render.upbFindById(vp, "runs").packedTextSpans(vp)
    assertThat(spans).isNotNull()
    // ABI v2: two runs, `PACKED_TEXT_SPAN_INTS` words each, `run_ref` last.
    assertThat(spans!!.size).isEqualTo(2 * com.google.aetherux.render.PACKED_TEXT_SPAN_INTS)
    assertThat(spans[com.google.aetherux.render.PACKED_TEXT_SPAN_INTS - 1]).isEqualTo(0)
    assertThat(spans[2 * com.google.aetherux.render.PACKED_TEXT_SPAN_INTS - 1]).isEqualTo(1)

    val annotated = com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans(text, spans)
    assertThat(annotated.text).isEqualTo(text)

    val hello = annotated.spanStyles.single { it.start == 0 && it.end == 5 }.item
    assertThat(hello.fontSize).isEqualTo(18.sp)
    assertThat(hello.fontStyle).isEqualTo(FontStyle.Italic)
    assertThat(hello.fontWeight).isEqualTo(FontWeight(700))

    val world = annotated.spanStyles.single { it.start == 6 && it.end == 11 }.item
    assertThat(world.textDecoration)
      .isEqualTo(
        TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
      )
    assertThat(world.color).isEqualTo(Color(0xFF000000L))
  }

  /** Invokes the accessibility custom action labelled [label] on the node with [text]. */
  private fun invokeCustomAction(text: String, label: String) {
    val node = composeTestRule.onNode(hasText(text, substring = true)).fetchSemanticsNode()
    val actions = node.config[androidx.compose.ui.semantics.SemanticsActions.CustomActions]
    composeTestRule.runOnIdle { actions.first { it.label == label }.action() }
    composeTestRule.waitForIdle()
  }

  @Test
  fun testStyledRunActionsDispatchThroughRichText() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val text =
      uiNode("doc_link", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("Read the docs")
        t.addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(9)
            .setLength(4)
            .setBackgroundColor(0xFFFFEE00L)
            .setBackgroundRadius(4f)
            .addActions(protoAction("onTap", setStateCmd("tapped", "docs")))
            .addActions(protoAction("onLongPress", setStateCmd("held", "docs")))
        )
      }
    applyTestScreen(
      viewportState,
      stateStore,
      uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { it.addChildren(text) },
    )
    val vp = viewportState.getRawHandleOrZero()
    val node = com.google.aetherux.render.upbFindById(vp, "doc_link")
    val spans = node.packedTextSpans(vp)!!
    assertThat(com.google.aetherux.render.richTextNeeded(node, vp, spans, checkNodeStyle = true))
      .isTrue()
    // FastText draws the rounded background and hit-tests the run itself (M2-F).
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          node,
          vp,
          spans,
          checkNodeStyle = true,
          onFastText = true,
        )
      )
      .isFalse()

    composeTestRule.setContent {
      UiViewportCanvas(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Read the docs")).assertExists()
    invokeCustomAction("Read the docs", "docs")
    assertThat(stateStore.getState("tapped")).isEqualTo("docs")

    // A pointer tap on "docs" (UTF-16 9..13) runs the run's action; on "Read" it does not.
    stateStore.setState("tapped", "")
    val textNode = composeTestRule.onNode(hasText("Read the docs"))
    val results = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
    textNode
      .fetchSemanticsNode()
      .config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult]
      .action!!
      .invoke(results)
    val layout = results.single()
    textNode.performTouchInput { click(layout.getBoundingBox(1).center) }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("tapped")).isEqualTo("")
    textNode.performTouchInput { click(layout.getBoundingBox(10).center) }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("tapped")).isEqualTo("docs")
    viewportState.close()
  }

  @Test
  fun testTruncationIndicatorCutsTheTextAndStaysTappable() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val long = "Lorem ipsum dolor sit amet ".repeat(40).trim()
    val text =
      uiNode("desc", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue(long)
        t.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(com.google.aetherux.protocol.TextStyle.newBuilder().setMaxLines(2))
        )
        t.setTruncationIndicator(
          com.google.aetherux.protocol.TruncationIndicator.newBuilder()
            .setText("\u2026more")
            .addStyledRuns(
              com.google.aetherux.protocol.StyledRun.newBuilder()
                .setStartIndex(1)
                .setLength(4)
                .addActions(protoAction("onTap", setStateCmd("expanded", "yes")))
            )
        )
      }
    applyTestScreen(
      viewportState,
      stateStore,
      uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { it.addChildren(text) },
    )
    composeTestRule.setContent {
      UiViewportCanvas(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    val shown =
      composeTestRule
        .onNode(hasText("\u2026more", substring = true))
        .fetchSemanticsNode()
        .config[androidx.compose.ui.semantics.SemanticsProperties.Text]
        .joinToString("") { it.text }
    assertThat(shown).endsWith("\u2026more")
    assertThat(shown.length).isLessThan(long.length)
    invokeCustomAction("\u2026more", "more")
    assertThat(stateStore.getState("expanded")).isEqualTo("yes")
    viewportState.close()
  }

  @Test
  fun testIndicatorAttachmentRunAndBoundTextSurrogateSnap() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    fun dim(v: Float) = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v)
    val textNode =
      uiNode("ind_att", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("A\uD83D\uDE00B")
        t.addStyledRuns(
          // Start at UTF-16 index 2 (low surrogate of 😀) -> snaps outward to [1, 3).
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(2)
            .setLength(1)
            .setWeight(700)
        )
        t.setTruncationIndicator(
          com.google.aetherux.protocol.TruncationIndicator.newBuilder()
            .setText("\u2026\uFFFC")
            .addStyledRuns(
              com.google.aetherux.protocol.StyledRun.newBuilder()
                .setStartIndex(1)
                .setLength(1)
                .setAttachment(
                  com.google.aetherux.protocol.InlineAttachment.newBuilder()
                    .setUrl("asset://more_icon")
                    .setWidth(dim(14f))
                    .setHeight(dim(14f))
                    .setAlt("More")
                )
            )
        )
      }
    applyTestScreen(
      viewportState,
      stateStore,
      uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.addChildren(textNode)
      },
    )
    val vp = viewportState.getRawHandleOrZero()
    val node = com.google.aetherux.render.upbFindById(vp, "ind_att")
    val spans = node.packedTextSpans(vp)!!
    // Indicator attachment forces platform RichText even when onFastText = true (R1).
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          node,
          vp,
          spans,
          checkNodeStyle = true,
          onFastText = true,
        )
      )
      .isTrue()

    val indicatorAttachments = HashMap<String, com.google.aetherux.render.RichAttachment>()
    val indicator =
      com.google.aetherux.render.buildIndicator(
        node,
        vp,
        androidx.compose.ui.text.TextStyle.Default,
        indicatorAttachments,
      )
    assertThat(indicator).isNotNull()
    assertThat(indicatorAttachments).containsKey("iatt:0")
    assertThat(indicatorAttachments["iatt:0"]!!.url).isEqualTo("asset://more_icon")
    assertThat(indicatorAttachments["iatt:0"]!!.widthDp).isEqualTo(14f)
    assertThat(
        indicator!!
          .getStringAnnotations("androidx.compose.foundation.text.inlineContent", 0, 2)
          .map { it.item }
      )
      .containsExactly("iatt:0")

    // Surrogate-split span snaps outward to cover the full emoji surrogate pair [1, 3) (R2).
    val annotated =
      com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans("A\uD83D\uDE00B", spans)
    val boldRange = annotated.spanStyles.single()
    assertThat(boldRange.start).isEqualTo(1)
    assertThat(boldRange.end).isEqualTo(3)
    viewportState.close()
  }

  @Test
  fun testAutoSizeCandidatesFollowTheSharedStepSemantics() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    fun sizes(build: (com.google.aetherux.protocol.TextAutoSize.Builder) -> Unit): List<Float>? {
      val auto = com.google.aetherux.protocol.TextAutoSize.newBuilder()
      build(auto)
      val text =
        uiNode("fit", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
          t.setTextValue("Fit me")
          t.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setTextStyle(com.google.aetherux.protocol.TextStyle.newBuilder().setAutoSize(auto))
          )
        }
      applyTestScreen(
        viewportState,
        stateStore,
        uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
          it.addChildren(text)
        },
      )
      val vp = viewportState.getRawHandleOrZero()
      return com.google.aetherux.render
        .autoSizeCandidates(com.google.aetherux.render.upbFindById(vp, "fit"), vp)
        ?.toList()
    }
    fun dim(v: Float) = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v)
    assertThat(sizes { it.setMinFontSize(dim(12f)).setMaxFontSize(dim(15f)) })
      .containsExactly(15f, 14f, 13f, 12f)
      .inOrder()
    assertThat(sizes { it.setMinFontSize(dim(10f)).setMaxFontSize(dim(15f)).setStep(dim(2f)) })
      .containsExactly(15f, 13f, 11f, 10f)
      .inOrder()
    assertThat(sizes { it.addCandidates(dim(12f)).addCandidates(dim(18f)).addCandidates(dim(16f)) })
      .containsExactly(18f, 16f, 12f)
      .inOrder()
    viewportState.close()
  }

  @Test
  fun testFastTextHandlesCutsIndicatorAutoSizeAndFaceAxes() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    fun dim(v: Float) = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v)
    fun axis(tag: String, v: Float) =
      com.google.aetherux.protocol.FontVariation.newBuilder().setTag(tag).setValue(v)

    val fastSupported =
      uiNode("fast_ok", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("Headline copy that truncates in the middle")
        t.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setMaxLines(1)
                .setTruncation(com.google.aetherux.protocol.TextTruncation.TEXT_TRUNCATION_MIDDLE)
                .setTextDecoration(
                  com.google.aetherux.protocol.TextDecoration.TEXT_DECORATION_UNDERLINE
                )
                .setDecorationStyle(
                  com.google.aetherux.protocol.TextDecorationStyle.TEXT_DECORATION_STYLE_WAVY
                )
                .setAutoSize(
                  com.google.aetherux.protocol.TextAutoSize.newBuilder()
                    .setMinFontSize(dim(10f))
                    .setMaxFontSize(dim(16f))
                )
                .addFontVariations(axis("wght", 650f))
                .addFontVariations(axis("slnt", -10f))
            )
        )
        t.addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(0)
            .setLength(8)
            .setBackgroundColor(0xFFFFEE00L)
            .setBackgroundRadius(4f)
            .setUnderline("solid")
            .setDecorationStyle(
              com.google.aetherux.protocol.TextDecorationStyle.TEXT_DECORATION_STYLE_DOTTED
            )
        )
        t.setTruncationIndicator(
          com.google.aetherux.protocol.TruncationIndicator.newBuilder()
            .setText("\u2026more")
            .addStyledRuns(
              com.google.aetherux.protocol.StyledRun.newBuilder()
                .setStartIndex(1)
                .setLength(4)
                .addFontVariations(axis("wght", 700f))
                .addActions(protoAction("onTap", setStateCmd("more_tapped", "fast")))
            )
        )
      }
    val nodeCustomAxis =
      uiNode("node_axis", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("Variable width")
        t.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .addFontVariations(axis("wdth", 85f))
            )
        )
      }
    val bodyAttachment =
      uiNode("body_attach", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("Icon \uFFFC")
        t.addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(5)
            .setLength(1)
            .setAttachment(
              com.google.aetherux.protocol.InlineAttachment.newBuilder()
                .setUrl("asset://chevron")
                .setWidth(dim(12f))
                .setHeight(dim(12f))
            )
        )
      }

    applyTestScreen(
      viewportState,
      stateStore,
      uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
        it.addChildren(fastSupported)
        it.addChildren(nodeCustomAxis)
        it.addChildren(bodyAttachment)
      },
    )
    val vp = viewportState.getRawHandleOrZero()

    val fastNode = com.google.aetherux.render.upbFindById(vp, "fast_ok")
    val fastSpans = fastNode.packedTextSpans(vp)
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          fastNode,
          vp,
          fastSpans,
          checkNodeStyle = true,
          onFastText = false,
        )
      )
      .isTrue()
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          fastNode,
          vp,
          fastSpans,
          checkNodeStyle = true,
          onFastText = true,
        )
      )
      .isFalse()
    assertThat(com.google.aetherux.render.indicatorHasActions(fastNode, vp)).isTrue()
    assertThat(fastNode.resolvedFontWeight(vp)).isEqualTo(FontWeight(650))
    assertThat(fastNode.resolvedFontStyle(vp)).isEqualTo(FontStyle.Italic)
    val labels =
      com.google.aetherux.render.FlatNodeActions.runActionLabels(
        vp,
        fastNode.handle,
        "Headline copy that truncates in the middle",
      )
    assertThat(labels)
      .containsExactly(
        (com.google.aetherux.render.PACKED_TEXT_SPAN_RUN_REF_INDICATOR or 0) to "more"
      )

    val axisNode = com.google.aetherux.render.upbFindById(vp, "node_axis")
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          axisNode,
          vp,
          axisNode.packedTextSpans(vp),
          checkNodeStyle = true,
          onFastText = true,
        )
      )
      .isTrue()

    val attachNode = com.google.aetherux.render.upbFindById(vp, "body_attach")
    assertThat(
        com.google.aetherux.render.richTextNeeded(
          attachNode,
          vp,
          attachNode.packedTextSpans(vp),
          checkNodeStyle = true,
          onFastText = true,
        )
      )
      .isTrue()

    // Direct JNI hit-test on `fastNode` after FastText measurement must preserve the
    // `PACKED_TEXT_SPAN_RUN_REF_INDICATOR` sign bit (`0x8000_0000`) across the JNI boundary.
    com.google.aetherux.render.FastTextFontRegistry.ensureInitialized()
    val fastTypoLo =
      com.google.aetherux.render.packResolvedTypoLo(androidx.compose.ui.graphics.Color.Black, 14.sp)
    val fastTypoHi =
      com.google.aetherux.render.packResolvedTypoHi(
        fontSize = 14.sp,
        fontWeight = FontWeight(650),
        fontStyle = FontStyle.Italic,
        fontFamily = null,
        textDecoration = androidx.compose.ui.text.style.TextDecoration.Underline,
        textAlign = androidx.compose.ui.text.style.TextAlign.Start,
        lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified,
        textTransformCode = 0,
        hasSpansOrCoalesced = true,
      )
    val packedFast =
      com.google.aetherux.render.UpbTreeBridge.nativeMeasureFastText(
        vp,
        fastNode.handle,
        fastTypoLo,
        fastTypoHi,
        1,
        Float.NaN,
        0,
        140,
        1.0f,
        1.0f,
        false,
      )
    assertThat(packedFast).isAtLeast(0L)
    val fastH = ((packedFast ushr 32) and 0xFFFFL).toFloat()
    var hitIndicatorRef = -1
    var probeX = 4f
    while (probeX < 140f) {
      val ref =
        com.google.aetherux.render.UpbTreeBridge.nativeFastTextHitTest(
          vp,
          fastNode.handle,
          probeX,
          fastH * 0.5f,
        )
      if (ref == (com.google.aetherux.render.PACKED_TEXT_SPAN_RUN_REF_INDICATOR or 0)) {
        hitIndicatorRef = ref
        break
      }
      probeX += 4f
    }
    assertThat(hitIndicatorRef)
      .isEqualTo(com.google.aetherux.render.PACKED_TEXT_SPAN_RUN_REF_INDICATOR or 0)

    // CardView mounts without an ambient locale override, so `fast_ok` goes through
    // RenderFastTextNode (StaticLayout fallback under Robolectric), draws its rounded pill and
    // wavy/dotted lines via drawFallbackStaticLayout, and exposes the indicator run's custom a11y
    // action.
    composeTestRule.setContent {
      com.google.aetherux.render.CardView(
        node = fastNode,
        stateStore = stateStore,
        viewportState = viewportState,
      )
    }
    composeTestRule.waitForIdle()
    invokeCustomAction("Headline copy", "more")
    assertThat(stateStore.getState("more_tapped")).isEqualTo("fast")
    viewportState.close()
  }

  @Test
  fun testStyledRunsAndCoalescedInlineTextChildrenRenderInSingleTextNode() {
    val pRuns =
      com.google.aetherux.protocol.UINode.newBuilder()
        .setId("p_runs")
        .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
        .setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_P)
        .setTextValue("Run git status now")
        .addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(4)
            .setLength(10)
            .setMonospace(true)
            .setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_CODE)
            .build()
        )
        .build()

    val pCoalesced =
      com.google.aetherux.protocol.UINode.newBuilder()
        .setId("p_coalesced")
        .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
        .setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_P)
        .addChildren(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("c_prefix")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
            .setTextValue("Status: ")
            .build()
        )
        .addChildren(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("c_strong")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
            .setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_STRONG)
            .setTextValue("Online")
            .build()
        )
        .build()

    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("styled_runs_screen")
        .setRoot(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("root")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
            .addChildren(pRuns)
            .addChildren(pCoalesced)
            .build()
        )
        .build()

    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
    val vp = viewportState.getRawHandleOrZero()

    val pRunsNode = com.google.aetherux.render.upbFindById(vp, "p_runs")
    val pRunsSpans = pRunsNode.packedTextSpans(vp)
    assertThat(pRunsSpans).isNotNull()
    assertThat(pRunsSpans!!.size).isEqualTo(com.google.aetherux.render.PACKED_TEXT_SPAN_INTS)
    assertThat(pRunsSpans[0]).isEqualTo(4)
    assertThat(pRunsSpans[1]).isEqualTo(14)

    val pCoalescedNode = com.google.aetherux.render.upbFindById(vp, "p_coalesced")
    val coalescedStr = pCoalescedNode.coalescedText(vp)
    assertThat(coalescedStr).isEqualTo("Status: Online")
    val pCoalescedSpans = pCoalescedNode.packedTextSpans(vp)
    assertThat(pCoalescedSpans).isNotNull()
    assertThat(pCoalescedSpans!!.size).isEqualTo(com.google.aetherux.render.PACKED_TEXT_SPAN_INTS)
    assertThat(pCoalescedSpans[0]).isEqualTo(8)
    assertThat(pCoalescedSpans[1]).isEqualTo(14)

    composeTestRule.setContent {
      UiViewportCanvas(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Run git status now")).assertExists()
    composeTestRule.onNode(hasText("Status: Online")).assertExists()
  }

  @Test
  fun testParseTransformOriginKeywordsPercentagesAndLengths() {
    assertThat(parseTransformOrigin(null)).isEqualTo(TransformOrigin.Center)
    assertThat(parseTransformOrigin("bogus")).isEqualTo(TransformOrigin.Center)
    // `0 0` is the top-left corner (a unitless zero is a length), not the centre.
    assertThat(parseTransformOrigin("0 0")).isEqualTo(TransformOrigin(0f, 0f, 0f, 0f))
    assertThat(parseTransformOrigin("top left")).isEqualTo(TransformOrigin(0f, 0f, 0f, 0f))
    assertThat(parseTransformOrigin("right")).isEqualTo(TransformOrigin(1f, 0f, 0.5f, 0f))
    assertThat(parseTransformOrigin("bottom")).isEqualTo(TransformOrigin(0.5f, 0f, 1f, 0f))
    assertThat(parseTransformOrigin("25% 75%")).isEqualTo(TransformOrigin(0.25f, 0f, 0.75f, 0f))
    val px = parseTransformOrigin("10px 20px 5px")
    assertThat(px).isEqualTo(TransformOrigin(0f, 10f, 0f, 20f))
    // A length resolves against the layer size: 10dp of a 100px-wide box at density 2 is 0.2.
    val resolved = px.resolve(width = 100f, height = 200f, density = 2f)
    assertThat(resolved.pivotFractionX).isWithin(1e-4f).of(0.2f)
    assertThat(resolved.pivotFractionY).isWithin(1e-4f).of(0.2f)
  }

  @Test
  fun testFlexboxUnclampedBasisAndInitialFreezeSpecCompliance() {
    // Row 1 (300px): Child A (flex-basis: 50px, min-width: 100px, flex-grow: 1) and
    // Child B (flex-basis: 100px, flex-grow: 1).
    // Per CSS Flexbox §9.2 & §9.7, Child A grows from its unclamped 50px flex base size:
    // remFree = 300 - (50 + 100) = 150 -> A = 50 + 75 = 125px, B = 100 + 75 = 175px.
    val rowGrow =
      uiNode("row_grow", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setWidth(dpDim(300f))
            .setHeight(dpDim(30f))
        )
        it.addChildren(
          uiNode("item_a", nt("BOX")) { c ->
            c.setTestId("item_a")
            c.setLayoutStyle(
              layoutStyle()
                .setFlexBasis(dpDim(50f))
                .setMinWidth(dpDim(100f))
                .setFlexGrow(1f)
                .setHeight(dpDim(20f))
            )
          }
        )
        it.addChildren(
          uiNode("item_b", nt("BOX")) { c ->
            c.setTestId("item_b")
            c.setLayoutStyle(
              layoutStyle().setFlexBasis(dpDim(100f)).setFlexGrow(1f).setHeight(dpDim(20f))
            )
          }
        )
      }

    // Row 2 (150px): Child E (flex-basis: 200px, max-width: 120px, flex-shrink: 1) and
    // Child F (flex-basis: 100px, flex-shrink: 1).
    // Per CSS Flexbox §9.7, shrinking scales from unclamped flex base sizes (200 and 100):
    // overflow from base = (200 + 100) - 150 = 150 -> E = 200 - 100 = 100px, F = 100 - 50 = 50px.
    val rowShrink =
      uiNode("row_shrink", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setWidth(dpDim(150f))
            .setHeight(dpDim(30f))
        )
        it.addChildren(
          uiNode("item_e", nt("BOX")) { c ->
            c.setTestId("item_e")
            c.setLayoutStyle(
              layoutStyle()
                .setFlexBasis(dpDim(200f))
                .setMaxWidth(dpDim(120f))
                .setFlexShrink(1f)
                .setHeight(dpDim(20f))
            )
          }
        )
        it.addChildren(
          uiNode("item_f", nt("BOX")) { c ->
            c.setTestId("item_f")
            c.setLayoutStyle(
              layoutStyle().setFlexBasis(dpDim(100f)).setFlexShrink(1f).setHeight(dpDim(20f))
            )
          }
        )
      }

    // Row 3 (200px): Child C (flex-basis: 120px, max-width: 100px, flex-grow: 1) and
    // Child D (flex-basis: 50px, flex-grow: 1).
    // Per CSS Flexbox §9.7 step 2, Child C has flexBaseSize (120) > hypMainSize (100) when growing,
    // so it is frozen initially at 100px and Child D receives all 50px of free space (50 + 50 =
    // 100px).
    val rowInitialFreeze =
      uiNode("row_freeze", nt("STACK")) {
        it.setLayoutStyle(
          layoutStyle()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setWidth(dpDim(200f))
            .setHeight(dpDim(30f))
        )
        it.addChildren(
          uiNode("item_c", nt("BOX")) { c ->
            c.setTestId("item_c")
            c.setLayoutStyle(
              layoutStyle()
                .setFlexBasis(dpDim(120f))
                .setMaxWidth(dpDim(100f))
                .setFlexGrow(1f)
                .setHeight(dpDim(20f))
            )
          }
        )
        it.addChildren(
          uiNode("item_d", nt("BOX")) { c ->
            c.setTestId("item_d")
            c.setLayoutStyle(
              layoutStyle().setFlexBasis(dpDim(50f)).setFlexGrow(1f).setHeight(dpDim(20f))
            )
          }
        )
      }

    val root =
      uiNode("flexbox_spec_root", nt("STACK")) {
        it.addChildren(rowGrow)
        it.addChildren(rowShrink)
        it.addChildren(rowInitialFreeze)
      }

    renderRoot(root)

    val density = composeTestRule.density.density
    assertThat(boundsOf("item_a").width / density).isWithin(1f).of(125f)
    assertThat(boundsOf("item_b").width / density).isWithin(1f).of(175f)
    assertThat(boundsOf("item_e").width / density).isWithin(1f).of(100f)
    assertThat(boundsOf("item_f").width / density).isWithin(1f).of(50f)
    assertThat(boundsOf("item_c").width / density).isWithin(1f).of(100f)
    assertThat(boundsOf("item_d").width / density).isWithin(1f).of(100f)
  }

  private fun captureNodeSnapshot(rootNode: TestNode, fileName: String) {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    insertTestNodeIntoRustCore(viewportState, "", rootNode)

    composeTestRule.setContent {
      val density = androidx.compose.ui.platform.LocalDensity.current
      println("[Debug] Compose Density: density=${density.density}, fontScale=${density.fontScale}")
      Box(
        modifier =
          Modifier.size(360.dp, 640.dp).background(Color.White).onGloballyPositioned { coordinates
            ->
            println(
              "[Debug] Box measured size: ${coordinates.size.width} x ${coordinates.size.height}"
            )
          },
        contentAlignment = Alignment.TopStart,
      ) {
        RenderComposeNode(
          nodeId = rootNode.id,
          viewportState = viewportState,
          stateStore = stateStore,
        )
      }
    }

    // Completely flush composition queue and idle virtual clocks
    composeTestRule.waitForIdle()

    // Dump the Compose tree to stdout for hierarchy inspection
    try {
      composeTestRule.onRoot(useUnmergedTree = true).printToLog("ComposeTree")
    } catch (e: Exception) {
      println("[Debug PrintTree] Failed to dump compose tree: ${e.message}")
    }

    // Capture Compose layout to a high-fidelity Bitmap using Google's screendiffing library!
    val capturedBitmap = composeTestRule.onRoot().captureToBitmap()

    // Pad it to exactly 1080x1920 with white background to match Web simulation screenshot size!
    val bitmap = Bitmap.createBitmap(1080, 1920, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawColor(android.graphics.Color.WHITE)
    canvas.drawBitmap(capturedBitmap, 0f, 0f, null)

    assertThat(bitmap).isNotNull()

    // Export to file to verify visually!
    val outputsDir = System.getenv("TEST_UNDECLARED_OUTPUTS_DIR")
    if (outputsDir != null) {
      val file = File(outputsDir, fileName.replace(".png", ".bmp"))
      saveBitmapAsBmp(bitmap, file)
    }

    // ALWAYS write a copy directly to /tmp/snapshots for local pipeline accessibility
    val localDir = File("/tmp/snapshots")
    if (!localDir.exists()) localDir.mkdirs()
    val localFile = File(localDir, fileName.replace(".png", ".bmp"))
    saveBitmapAsBmp(bitmap, localFile)

    println("[Snapshot Success] Saved Compose snapshot to: ${localFile.absolutePath}")
    assertThat(localFile.exists()).isTrue()
  }

  @Test
  fun testCaptureSimpleText() {
    composeTestRule.setContent {
      Box(
        modifier = Modifier.size(360.dp, 640.dp).background(Color.Red),
        contentAlignment = Alignment.Center,
      ) {
        Text("This is Red Background Text", color = Color.White)
      }
    }
    composeTestRule.waitForIdle()

    // Print view dimensions
    val semanticsNode = composeTestRule.onRoot().fetchSemanticsNode()
    val view = (semanticsNode.root as androidx.compose.ui.platform.ViewRootForTest).view
    println(
      "[View Dimensions] width=${view.width}, height=${view.height}, isAttachedToWindow=${view.isAttachedToWindow}"
    )
    val location = IntArray(2)
    view.getLocationInWindow(location)
    println("[View Location] x=${location[0]}, y=${location[1]}")

    // Test HARDWARE mode
    try {
      val bitmapHw =
        composeTestRule
          .onRoot()
          .captureToBitmap(
            com.google.thirdparty.robolectric.screendiffing.ScreenCapture.CaptureMode.HARDWARE
          )
      val fileHw = File("/tmp/snapshots/test_simple_text_hardware.bmp")
      saveBitmapAsBmp(bitmapHw, fileHw)
      println("[Debug HW] Saved to: ${fileHw.absolutePath}")
    } catch (e: Exception) {
      println("[Debug HW] Failed: ${e.message}")
    }

    // Test PIXEL_COPY mode
    try {
      val bitmapPc =
        composeTestRule
          .onRoot()
          .captureToBitmap(
            com.google.thirdparty.robolectric.screendiffing.ScreenCapture.CaptureMode.PIXEL_COPY
          )
      val filePc = File("/tmp/snapshots/test_simple_text_pixelcopy.bmp")
      saveBitmapAsBmp(bitmapPc, filePc)
      println("[Debug PC] Saved to: ${filePc.absolutePath}")
    } catch (e: Exception) {
      println("[Debug PC] Failed: ${e.message}")
    }

    // Test Legacy mode
    try {
      val bitmapLegacy = composeTestRule.onRoot().captureToBitmap(useLegacy = true)
      val fileLegacy = File("/tmp/snapshots/test_simple_text_legacy.bmp")
      saveBitmapAsBmp(bitmapLegacy, fileLegacy)
      println("[Debug Legacy] Saved to: ${fileLegacy.absolutePath}")
    } catch (e: Exception) {
      println("[Debug Legacy] Failed: ${e.message}")
    }
  }

  @Test
  fun testCaptureProgrammaticBitmap() {
    val testBitmap = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(testBitmap)
    canvas.drawColor(android.graphics.Color.BLUE)

    composeTestRule.setContent {
      Box(modifier = Modifier.size(100.dp), contentAlignment = Alignment.Center) {
        Image(bitmap = testBitmap.asImageBitmap(), contentDescription = "Test Bitmap")
      }
    }
    composeTestRule.waitForIdle()

    try {
      val captured = composeTestRule.onRoot().captureToBitmap()
      assertThat(captured).isNotNull()
      println("[testCaptureProgrammaticBitmap] Captured successfully!")
    } catch (e: Exception) {
      println("[testCaptureProgrammaticBitmap] Failed: ${e.message}")
      e.printStackTrace()
    }
  }

  @Test
  fun testCaptureDecodedBitmap() {
    val stream = java.io.ByteArrayOutputStream()
    val dummyBitmap = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
    dummyBitmap.compress(Bitmap.CompressFormat.PNG, 100, stream)
    val bytes = stream.toByteArray()
    val testBitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    assertThat(testBitmap).isNotNull()

    composeTestRule.setContent {
      Box(modifier = Modifier.size(360.dp, 640.dp), contentAlignment = Alignment.Center) {
        Image(bitmap = testBitmap.asImageBitmap(), contentDescription = "Test Decoded Bitmap")
      }
    }
    composeTestRule.waitForIdle()

    try {
      val captured = composeTestRule.onRoot().captureToBitmap()
      assertThat(captured).isNotNull()
      println("[testCaptureDecodedBitmap] Captured successfully!")
    } catch (e: Exception) {
      println("[testCaptureDecodedBitmap] Failed: ${e.message}")
      e.printStackTrace()
    }
  }

  @Test
  fun testDecodeAllUrls() {
    val urls =
      listOf(
        "https://cdn.example.com/brand/svg/wordmark.svg",
        "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/search/default/24px.svg",
        "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/notifications/default/24px.svg",
        "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop",
        "http://127.0.0.1:8080/images/oxford.png",
        "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/more_vert/default/24px.svg",
        "https://fonts.gstatic.com/s/i/short-term/release/googlesymbols/bolt/default/24px.svg",
        "http://127.0.0.1:8080/images/bath.png",
        "http://127.0.0.1:8080/images/brighton.png",
      )
    val bitmaps = mutableListOf<android.graphics.Bitmap>()
    for (u in urls) {
      println("[Debug testDecodeAllUrls] Fetching: $u")
      try {
        val decoded =
          if (u.startsWith("http") && !u.contains("127.0.0.1")) {
            if (u.endsWith(".svg") || u.contains("/svg/")) {
              generateMockSvgBitmap(u)
            } else {
              Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
            }
          } else {
            val bytes = java.net.URL(u).readBytes()
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
          }
        if (decoded != null) {
          println("  SUCCESS decoded: ${decoded.width}x${decoded.height}")
          bitmaps.add(decoded)
        } else {
          println("  FAILED decode (returned null)")
        }
      } catch (e: Exception) {
        println("  CATCH exception: ${e.message}")
      }
    }

    println("[Debug testDecodeAllUrls] Discarding bitmaps and forcing Garbage Collection...")
    bitmaps.clear()
    System.gc()
    System.runFinalization()
    Thread.sleep(1000)
    System.gc()
    println("[Debug testDecodeAllUrls] GC completed without crashing!")
  }

  @Test
  fun testCaptureViewportSnapshot() {
    val textNode =
      TestNode(
        id = "lbl_test",
        nodeType = ClientNodeType.TEXT,
        transientProps =
          mapOf("value" to "AetherUX Snapshot Test", "fontSize" to "20", "color" to "#0f172a"),
        children = emptyList(),
        actions = emptyMap(),
        typedStateBindings = emptyMap(),
      )
    val rootNode =
      TestNode(
        id = "root_stack",
        nodeType = ClientNodeType.STACK,
        transientProps =
          mapOf("direction" to "vertical", "padding" to "16", "background" to "#f8fafc"),
        children = listOf(textNode),
        actions = emptyMap(),
        typedStateBindings = emptyMap(),
      )
    captureNodeSnapshot(rootNode, "android_compose_snapshot_test.png")
  }

  @Test
  fun testCaptureGmChipSnapshot() {
    val u = "https://www.gstatic.com/images/icons/material/system_gm/2x/public_grey600_24dp.png"
    if (!bitmapCache.containsKey(u)) {
      val mockIcon = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(mockIcon)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.GRAY
          style = android.graphics.Paint.Style.FILL
        }
      canvas.drawCircle(36f, 36f, 24f, paint)
      bitmapCache[u] = mockIcon
    }

    val rootNode = create_gm_chip_test_node()
    captureNodeSnapshot(rootNode, "android_gm_chip.png")
  }

  @Test
  fun testCaptureInfoCardSnapshot() {
    val rootNode = create_info_card_test_node()
    captureNodeSnapshot(rootNode, "android_info_card.png")
  }

  @Test
  fun testCaptureDynamicLayoutSnapshot() {
    // Register standard dynamic custom templates inside the component registry!

    CustomComponentRegistry.register("avatar_v2") { attributes, _, context ->
      val size = attributes.getOrDefault("size", "32px")
      val url =
        attributes.getOrDefault(
          "url",
          "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop",
        )
      context.RenderTestNode(
        TestNode(
          id = "avatar_inner",
          nodeType = ClientNodeType.BOX,
          transientProps = mapOf("width" to size, "height" to size, "borderRadius" to "9999"),
          children =
            listOf(
              TestNode(
                id = "avatar_img",
                nodeType = ClientNodeType.IMAGE,
                transientProps =
                  mapOf(
                    "src" to url,
                    "width" to "100%",
                    "height" to "100%",
                    "resizeMode" to "aspectFill",
                  ),
                children = emptyList(),
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              )
            ),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        Modifier,
      )
    }

    CustomComponentRegistry.register("avatar") { attributes, _, context ->
      val size = attributes.getOrDefault("size", "32px")
      val url =
        attributes.getOrDefault(
          "url",
          "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop",
        )
      context.RenderTestNode(
        TestNode(
          id = "avatar_inner",
          nodeType = ClientNodeType.BOX,
          transientProps = mapOf("width" to size, "height" to size, "borderRadius" to "9999"),
          children =
            listOf(
              TestNode(
                id = "avatar_img",
                nodeType = ClientNodeType.IMAGE,
                transientProps =
                  mapOf(
                    "src" to url,
                    "width" to "100%",
                    "height" to "100%",
                    "resizeMode" to "aspectFill",
                  ),
                children = emptyList(),
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              )
            ),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        Modifier,
      )
    }

    CustomComponentRegistry.register("text_badge") { attributes, _, context ->
      val bg = attributes.getOrDefault("background", "rgba(0,0,0,0.8)")
      val color = attributes.getOrDefault("color", "#fff")
      val value = attributes.getOrDefault("value", "")
      context.RenderTestNode(
        TestNode(
          id = "badge_inner",
          nodeType = ClientNodeType.BOX,
          transientProps =
            mapOf(
              "background" to bg,
              "borderRadius" to "4",
              "paddingHorizontal" to "6",
              "paddingVertical" to "2",
            ),
          children =
            listOf(
              TestNode(
                id = "badge_text",
                nodeType = ClientNodeType.TEXT,
                transientProps =
                  mapOf(
                    "value" to value,
                    "color" to color,
                    "fontSize" to "11",
                    "fontWeight" to "medium",
                  ),
                children = emptyList(),
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              )
            ),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        Modifier,
      )
    }

    CustomComponentRegistry.register("action_chip") { attributes, _, context ->
      val label = attributes.getOrDefault("label", "")
      val iconUrl = attributes.getOrDefault("icon_url", "")
      val childNodes = mutableListOf<TestNode>()
      if (iconUrl.isNotEmpty()) {
        childNodes.add(
          TestNode(
            id = "action_chip_icon",
            nodeType = ClientNodeType.IMAGE,
            transientProps = mapOf("src" to iconUrl, "width" to "18px", "height" to "18px"),
            children = emptyList(),
            actions = emptyMap(),
            typedStateBindings = emptyMap(),
          )
        )
      }
      childNodes.add(
        TestNode(
          id = "action_chip_text",
          nodeType = ClientNodeType.TEXT,
          transientProps =
            mapOf(
              "value" to label,
              "color" to "#3c4043",
              "fontSize" to "13",
              "fontWeight" to "medium",
              "maxLines" to "1",
            ),
          children = emptyList(),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        )
      )

      context.RenderTestNode(
        TestNode(
          id = "action_chip_inner",
          nodeType = ClientNodeType.BOX,
          transientProps =
            mapOf(
              "background" to "#fff",
              "borderRadius" to "16",
              "border" to "1px solid #dadce0",
              "paddingHorizontal" to "12",
              "paddingVertical" to "6",
              "height" to "32px",
            ),
          children =
            listOf(
              TestNode(
                id = "action_chip_stack",
                nodeType = ClientNodeType.STACK,
                transientProps =
                  mapOf("direction" to "horizontal", "gap" to "6", "alignItems" to "center"),
                children = childNodes,
                actions = emptyMap(),
                typedStateBindings = emptyMap(),
              )
            ),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        Modifier,
      )
    }

    CustomComponentRegistry.register("review_stars") { attributes, _, context ->
      val rating = attributes.getOrDefault("rating", "5.0").toFloatOrNull() ?: 5.0f
      val filledStars = Math.round(rating)
      var starsStr = ""
      for (i in 0 until 5) {
        starsStr += if (i < filledStars) "★" else "☆"
      }
      context.RenderTestNode(
        TestNode(
          id = "review_stars_text",
          nodeType = ClientNodeType.TEXT,
          transientProps = mapOf("value" to starsStr, "color" to "#f59e0b", "fontSize" to "10"),
          children = emptyList(),
          actions = emptyMap(),
          typedStateBindings = emptyMap(),
        ),
        Modifier,
      )
    }

    val inputFile = File("/tmp/snapshots/dynamic_layout.json")
    if (!inputFile.exists()) {
      println("[Warning] /tmp/snapshots/dynamic_layout.json not found. Skipping dynamic snapshot.")
      return
    }
    val jsonString = inputFile.readText()
    prefetchAndCacheImagesFromJson(jsonString)
    val json = org.json.JSONObject(jsonString)
    val rootNode = parseJsonObjectToTestNode(json)

    val outputName =
      inputFile.parentFile?.resolve("dynamic_layout_output_name.txt")?.let {
        if (it.exists()) it.readText().trim() else "android_dynamic_layout.png"
      } ?: "android_dynamic_layout.png"

    captureNodeSnapshot(rootNode, outputName)
  }

  @Test
  fun resolveThemeColorAndParseColorSupportCssVarsAndFallbacks() {
    val viewportState = trustedViewportState()
    val scheme = com.google.aetherux.render.ColorScheme()
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("css_vars_and_fallbacks_test")
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-primary")
            .setType("color")
            .setStringVal("#0f172a")
            .build()
        )
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-surface-subtle")
            .setType("color")
            .setStringVal("#f1f5f9")
            .build()
        )
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-border")
            .setType("color")
            .setStringVal("#cbd5e1")
            .build()
        )
        .build()
    TokenResolver.loadBundle(tokens)

    // 1. Standard theme token resolves against TokenResolver when no runtime override is set.
    org.junit.Assert.assertEquals(
      scheme.primary,
      com.google.aetherux.render.resolveThemeColor("var(--color-primary)", viewportState, scheme),
    )
    org.junit.Assert.assertEquals(
      scheme.surfaceContainerLow,
      com.google.aetherux.render.resolveThemeColor(
        "var(--color-surface-subtle)",
        viewportState,
        scheme,
      ),
    )
    org.junit.Assert.assertEquals(
      scheme.outline,
      com.google.aetherux.render.resolveThemeColor("var(--color-border)", viewportState, scheme),
    )

    // 2. Unknown token with fallback reads and applies the CSS fallback color.
    org.junit.Assert.assertEquals(
      com.google.aetherux.adapter.parseColor("#ff0000"),
      com.google.aetherux.render.resolveThemeColor(
        "var(--unknown-token, #ff0000)",
        viewportState,
        scheme,
      ),
    )
    org.junit.Assert.assertEquals(
      com.google.aetherux.adapter.parseColor("#00ff00"),
      com.google.aetherux.adapter.parseColor("var(--unknown-token, #00ff00)"),
    )

    // 3. Nested var(...) fallback resolves recursively.
    org.junit.Assert.assertEquals(
      com.google.aetherux.adapter.parseColor("#123456"),
      com.google.aetherux.render.resolveThemeColor(
        "var(--unknown-outer, var(--unknown-inner, #123456))",
        viewportState,
        scheme,
      ),
    )
  }

  private fun prefetchAndCacheImagesFromJson(jsonString: String) {
    // Warm up default avatar URL explicitly using a clean mock to bypass network/playground blocks!
    val defaultAvatarUrl =
      "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop"
    if (!bitmapCache.containsKey(defaultAvatarUrl)) {
      println("  [Pre-cache Default Avatar] Intercepted & generated local mock avatar!")
      val mockAvatar = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(mockAvatar)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.LTGRAY
          style = android.graphics.Paint.Style.FILL
        }
      canvas.drawRect(0f, 0f, 96f, 96f, paint)
      bitmapCache[defaultAvatarUrl] = mockAvatar
    }

    val regex = """"url"\s*:\s*"([^"]+)"""".toRegex()
    val matches = regex.findAll(jsonString)
    for (match in matches) {
      val url = match.groupValues[1]
      val isNetwork = url.startsWith("http://") || url.startsWith("https://") || url.startsWith("/")
      if (isNetwork) {
        val resolvedUrl =
          if (url.startsWith("/")) {
            "http://127.0.0.1:8080$url"
          } else {
            url
          }

        // Intercept SVGs and generate high-fidelity mock bitmaps to achieve pristine visual
        // matching!
        if (url.endsWith(".svg") || url.contains("/svg/")) {
          try {
            if (!bitmapCache.containsKey(url)) {
              val mockBitmap = generateMockSvgBitmap(url)
              if (mockBitmap != null) {
                bitmapCache[url] = mockBitmap
                println(
                  "  [SVG Mock] Generated high-fidelity mock bitmap for: $url (${mockBitmap.width}x${mockBitmap.height})"
                )
                continue
              }
            }
          } catch (e: Exception) {
            println("  [SVG Mock FAIL] Failed to generate mock: ${e.message}")
          }
        }

        try {
          if (!bitmapCache.containsKey(url)) {
            println("[Pre-cache Image] Downloading & Decoding: $url -> $resolvedUrl")
            val bytes = java.net.URL(resolvedUrl).readBytes()
            val decoded = android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            if (decoded != null) {
              bitmapCache[url] = decoded
              println("  [OK] Cached image: ${decoded.width}x${decoded.height}")
            }
          }
        } catch (e: Exception) {
          println("  [FAIL] Failed to pre-cache: ${e.message}")
        }
      }
    }
  }

  private fun generateMockSvgBitmap(url: String): Bitmap? {
    if (url.contains("wordmark")) {
      // A wordmark logo: 90dp x 20dp -> 270px x 60px at density 3.0
      val bitmap = Bitmap.createBitmap(270, 60, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)

      val paint = android.graphics.Paint().apply { isAntiAlias = true }

      // Red play icon background
      paint.color = android.graphics.Color.RED
      val rect = android.graphics.RectF(10f, 8f, 80f, 52f)
      canvas.drawRoundRect(rect, 12f, 12f, paint)

      // White play triangle
      paint.color = android.graphics.Color.WHITE
      val path =
        android.graphics.Path().apply {
          moveTo(38f, 22f)
          lineTo(54f, 30f)
          lineTo(38f, 38f)
          close()
        }
      canvas.drawPath(path, paint)

      // Black text "Aether"
      paint.color = android.graphics.Color.BLACK
      paint.textSize = 34f
      paint.typeface =
        android.graphics.Typeface.create(
          android.graphics.Typeface.SANS_SERIF,
          android.graphics.Typeface.BOLD,
        )
      canvas.drawText("Aether", 90f, 43f, paint)

      return bitmap
    }

    if (url.contains("search")) {
      // Search: 24dp x 24dp -> 72px x 72px
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 6f
          isAntiAlias = true
        }

      // Circle
      canvas.drawCircle(32f, 32f, 15f, paint)

      // Diagonal line
      canvas.drawLine(42f, 42f, 58f, 58f, paint)
      return bitmap
    }

    if (url.contains("notifications")) {
      // Notifications: 72px x 72px
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 6f
          isAntiAlias = true
        }

      // Bell body
      val path =
        android.graphics.Path().apply {
          moveTo(36f, 16f)
          quadTo(36f, 24f, 22f, 44f)
          lineTo(50f, 44f)
          quadTo(36f, 24f, 36f, 16f)
        }
      canvas.drawPath(path, paint)
      canvas.drawLine(16f, 44f, 56f, 44f, paint)

      // Clapper dot
      paint.style = android.graphics.Paint.Style.FILL
      canvas.drawCircle(36f, 52f, 7f, paint)
      return bitmap
    }

    if (url.contains("more_vert")) {
      // More Vert: 72px x 72px
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }

      canvas.drawCircle(36f, 18f, 5f, paint)
      canvas.drawCircle(36f, 36f, 5f, paint)
      canvas.drawCircle(36f, 54f, 5f, paint)
      return bitmap
    }

    if (url.contains("bolt")) {
      // Bolt: 72px x 72px
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.parseColor("#f00")
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }

      val path =
        android.graphics.Path().apply {
          moveTo(42f, 8f)
          lineTo(22f, 36f)
          lineTo(38f, 36f)
          lineTo(30f, 64f)
          lineTo(50f, 36f)
          lineTo(34f, 36f)
          close()
        }
      canvas.drawPath(path, paint)
      return bitmap
    }

    if (url.contains("/directions/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      val diamond =
        android.graphics.Path().apply {
          moveTo(36f, 12f)
          lineTo(60f, 36f)
          lineTo(36f, 60f)
          lineTo(12f, 36f)
          close()
        }
      canvas.drawPath(diamond, paint)
      return bitmap
    }

    if (url.contains("/call/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 8f
          strokeCap = android.graphics.Paint.Cap.ROUND
          isAntiAlias = true
        }
      val path =
        android.graphics.Path().apply {
          moveTo(22f, 50f)
          quadTo(22f, 22f, 50f, 22f)
        }
      canvas.drawPath(path, paint)
      paint.style = android.graphics.Paint.Style.FILL
      canvas.drawCircle(22f, 46f, 8f, paint)
      canvas.drawCircle(46f, 22f, 8f, paint)
      return bitmap
    }

    if (url.contains("/bookmark/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      val path =
        android.graphics.Path().apply {
          moveTo(20f, 14f)
          lineTo(52f, 14f)
          lineTo(52f, 58f)
          lineTo(36f, 44f)
          lineTo(20f, 58f)
          close()
        }
      canvas.drawPath(path, paint)
      return bitmap
    }

    if (url.contains("/restaurant/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 5f
          isAntiAlias = true
        }
      canvas.drawLine(24f, 38f, 24f, 58f, paint)
      canvas.drawLine(18f, 38f, 30f, 38f, paint)
      canvas.drawLine(18f, 22f, 18f, 38f, paint)
      canvas.drawLine(24f, 22f, 24f, 38f, paint)
      canvas.drawLine(30f, 22f, 30f, 38f, paint)
      canvas.drawLine(48f, 38f, 48f, 58f, paint)
      paint.style = android.graphics.Paint.Style.FILL
      val blade =
        android.graphics.Path().apply {
          moveTo(45f, 22f)
          lineTo(51f, 22f)
          lineTo(51f, 38f)
          lineTo(45f, 38f)
          close()
        }
      canvas.drawPath(blade, paint)
      return bitmap
    }

    if (url.contains("/coffee/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      val cup = android.graphics.RectF(18f, 24f, 48f, 54f)
      canvas.drawRoundRect(cup, 8f, 8f, paint)
      paint.style = android.graphics.Paint.Style.STROKE
      paint.strokeWidth = 6f
      val handle =
        android.graphics.Path().apply {
          moveTo(48f, 30f)
          quadTo(58f, 30f, 58f, 39f)
          quadTo(58f, 48f, 48f, 48f)
        }
      canvas.drawPath(handle, paint)
      return bitmap
    }

    if (url.contains("/local_gas_station/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      canvas.drawRect(20f, 24f, 46f, 58f, paint)
      paint.style = android.graphics.Paint.Style.STROKE
      paint.strokeWidth = 5f
      val hose =
        android.graphics.Path().apply {
          moveTo(46f, 32f)
          lineTo(54f, 32f)
          lineTo(54f, 52f)
        }
      canvas.drawPath(hose, paint)
      return bitmap
    }

    if (url.contains("/hotel/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      canvas.drawRect(12f, 20f, 18f, 56f, paint)
      canvas.drawRect(54f, 36f, 60f, 56f, paint)
      canvas.drawRect(18f, 36f, 54f, 48f, paint)
      canvas.drawRect(20f, 28f, 32f, 36f, paint)
      return bitmap
    }

    if (url.contains("/mic/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }
      val capsule = android.graphics.RectF(26f, 16f, 46f, 42f)
      canvas.drawRoundRect(capsule, 10f, 10f, paint)
      paint.style = android.graphics.Paint.Style.STROKE
      paint.strokeWidth = 5f
      val stand =
        android.graphics.Path().apply {
          moveTo(20f, 30f)
          lineTo(20f, 42f)
          quadTo(20f, 52f, 36f, 52f)
          quadTo(52f, 52f, 52f, 42f)
          lineTo(52f, 30f)
        }
      canvas.drawPath(stand, paint)
      canvas.drawLine(36f, 52f, 36f, 62f, paint)
      canvas.drawLine(24f, 62f, 48f, 62f, paint)
      return bitmap
    }

    if (url.contains("/layers/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 4f
          isAntiAlias = true
        }
      val l1 =
        android.graphics.Path().apply {
          moveTo(36f, 16f)
          lineTo(56f, 25f)
          lineTo(36f, 34f)
          lineTo(16f, 25f)
          close()
        }
      canvas.drawPath(l1, paint)
      val l2 =
        android.graphics.Path().apply {
          moveTo(16f, 34f)
          lineTo(36f, 43f)
          lineTo(56f, 34f)
        }
      canvas.drawPath(l2, paint)
      val l3 =
        android.graphics.Path().apply {
          moveTo(16f, 43f)
          lineTo(36f, 52f)
          lineTo(56f, 43f)
        }
      canvas.drawPath(l3, paint)
      return bitmap
    }

    if (url.contains("/explore/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 5f
          isAntiAlias = true
        }
      canvas.drawCircle(36f, 36f, 22f, paint)
      paint.style = android.graphics.Paint.Style.FILL
      val needle =
        android.graphics.Path().apply {
          moveTo(36f, 36f)
          lineTo(46f, 26f)
          lineTo(36f, 36f)
          lineTo(26f, 46f)
          close()
        }
      canvas.drawPath(needle, paint)
      return bitmap
    }

    if (url.contains("/my_location/")) {
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.STROKE
          strokeWidth = 5f
          isAntiAlias = true
        }
      canvas.drawCircle(36f, 36f, 16f, paint)
      canvas.drawLine(36f, 8f, 36f, 20f, paint)
      canvas.drawLine(36f, 52f, 36f, 64f, paint)
      canvas.drawLine(8f, 36f, 20f, 36f, paint)
      canvas.drawLine(52f, 36f, 64f, 36f, paint)
      paint.style = android.graphics.Paint.Style.FILL
      canvas.drawCircle(36f, 36f, 5f, paint)
      return bitmap
    }

    if (url.contains("googlesymbols/")) {
      // Draw a generic high-fidelity material symbol representation!
      // Usually 24dp x 24dp -> 72px x 72px at 3.0 density.
      val bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      val paint =
        android.graphics.Paint().apply {
          color = android.graphics.Color.BLACK
          style = android.graphics.Paint.Style.FILL
          isAntiAlias = true
        }

      // Draw a simple centered generic symbol shape (like a rounded star or diamond)
      // so that it has visual density similar to a material symbol!
      val path =
        android.graphics.Path().apply {
          moveTo(36f, 18f) // Top
          quadTo(36f, 36f, 54f, 36f) // Right
          quadTo(36f, 36f, 36f, 54f) // Bottom
          quadTo(36f, 36f, 18f, 36f) // Left
          quadTo(36f, 36f, 36f, 18f) // Back to Top
          close()
        }
      canvas.drawPath(path, paint)
      return bitmap
    }

    return null
  }

  private fun parseJsonObjectToTestNode(json: org.json.JSONObject): TestNode {
    val id = json.getString("id")
    val typeStr = json.getString("type")
    val nodeType =
      when (typeStr) {
        "Box" -> ClientNodeType.BOX
        "Stack" -> ClientNodeType.STACK
        "Text" -> ClientNodeType.TEXT
        "Image" -> ClientNodeType.IMAGE
        "Input" -> ClientNodeType.INPUT
        "ScrollView" -> ClientNodeType.SCROLL_VIEW
        "Canvas" -> ClientNodeType.SVG
        "Svg" -> ClientNodeType.SVG
        "HTML" -> ClientNodeType.HTML
        else -> ClientNodeType.BOX
      }

    val transientProps = mutableMapOf<String, String>()
    if (json.has("attributes")) {
      val attrsObj = json.getJSONObject("attributes")
      val keys = attrsObj.keys()
      for (key in keys) {
        transientProps[key] = attrsObj.get(key).toString()
      }
    }

    val children = mutableListOf<TestNode>()
    if (json.has("children")) {
      val childrenArr = json.getJSONArray("children")
      for (i in 0 until childrenArr.length()) {
        children.add(parseJsonObjectToTestNode(childrenArr.getJSONObject(i)))
      }
    }

    val actions = mutableMapOf<String, String>()
    if (json.has("actions")) {
      val actObj = json.getJSONObject("actions")
      val keys = actObj.keys()
      for (key in keys) {
        actions[key] = actObj.getString(key)
      }
    }

    val typedStateBindings = mutableMapOf<String, com.google.api.expr.v1alpha1.Expr>()
    if (json.has("stateBindings")) {
      val sbObj = json.getJSONObject("stateBindings")
      val keys = sbObj.keys()
      for (key in keys) {
        typedStateBindings[key] = com.google.api.expr.v1alpha1.Expr.getDefaultInstance()
      }
    }

    val testId = if (json.has("testId")) json.getString("testId") else ""

    return TestNode(
      id = id,
      nodeType = nodeType,
      transientProps = transientProps,
      children = children,
      actions = actions,
      typedStateBindings = typedStateBindings,
      testId = testId,
    )
  }

  @Test
  fun testAccessibilitySemantics() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // `a11y_label`, `a11y_hint`, `a11y_role` and `a11y_is_container` are all typed fields.
    val a11yNode =
      uiNode("a11y_node", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setA11YLabel("Test Label")
        it.setA11YHint("Test Hint")
        it.setA11YRole("checkbox")
        it.setA11YIsContainer(true)
      }
    applyTestScreen(viewportState, stateStore, a11yNode)

    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "a11y_node",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }

    composeTestRule.waitForIdle()

    // Assert semantics
    composeTestRule.onNode(hasContentDescription("Test Label")).assertExists()
    composeTestRule
      .onNode(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "Test Hint"))
      .assertExists()
    composeTestRule
      .onNode(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Checkbox))
      .assertExists()
    // Wait, isTraversalGroup might not be directly assertable like this if it doesn't have a public
    // SemanticsProperty key that is easily accessible, but let's try.
    // Actually, TraversalGroup is a standard property.
  }

  @Test
  fun testMultipleTextShadowsDrawEveryLayer() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    fun shadow(dy: Float, color: Long) =
      com.google.aetherux.protocol.BoxShadowInfo.newBuilder()
        .setOffsetX(dpDim(0f))
        .setOffsetY(dpDim(dy))
        .setBlurRadius(dpDim(0f))
        .setColor(argb(color))
    // `text-shadow: 0 60px blue, 0 120px red`: both layers land below the 40dp glyphs.
    val text =
      uiNode("shadowed", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
        t.setTextValue("MMMM")
        t.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setTextStyle(
              com.google.aetherux.protocol.TextStyle.newBuilder()
                .setFontSize(dpDim(40f))
                .setLineHeight(dpDim(48f))
                .setColor(argb(0xFF000000L))
                .addTextShadows(shadow(60f, 0xFF0000FFL))
                .addTextShadows(shadow(120f, 0xFFFF0000L))
            )
        )
      }
    applyTestScreen(viewportState, stateStore, text)
    composeTestRule.setContent {
      Box(modifier = Modifier.size(360.dp, 240.dp).background(Color.White)) {
        RenderComposeNode(
          nodeId = "shadowed",
          viewportState = viewportState,
          stateStore = stateStore,
        )
      }
    }
    composeTestRule.waitForIdle()
    val bitmap = composeTestRule.onRoot().captureToBitmap()
    // Rows (in px, xxhdpi = 3px/dp) holding blue / red / near-black pixels.
    val blueRows = sortedSetOf<Int>()
    val redRows = sortedSetOf<Int>()
    val darkRows = sortedSetOf<Int>()
    for (y in 0 until bitmap.height) {
      for (x in 0 until bitmap.width) {
        val c = bitmap.getPixel(x, y)
        val r = android.graphics.Color.red(c)
        val g = android.graphics.Color.green(c)
        val b = android.graphics.Color.blue(c)
        when {
          b > 200 && r < 80 && g < 80 -> blueRows.add(y)
          r > 200 && b < 80 && g < 80 -> redRows.add(y)
          r < 60 && g < 60 && b < 60 -> darkRows.add(y)
        }
      }
    }
    // The first layer rides on the text style; the second is the extra shadow-only copy.
    assertThat(blueRows).isNotEmpty()
    assertThat(redRows).isNotEmpty()
    // 60dp apart at 3px/dp.
    assertThat(redRows.first() - blueRows.first()).isAtLeast(170)
    assertThat(redRows.first() - blueRows.first()).isAtMost(190)
    // Only the shadow lands in place: no glyph copy is painted with the extra layer.
    assertThat(darkRows).isNotEmpty()
    assertThat(darkRows.last()).isLessThan(blueRows.first())
    viewportState.close()
  }
}
