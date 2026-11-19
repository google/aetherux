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
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.os.LocaleListCompat
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AotEngine
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.DateTimeFormatOptions
import com.google.aetherux.render.IcuLocaleFormatter
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.NumberFormatOptions
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.bitmapCache
import com.google.aetherux.render.borderSidesVal
import com.google.aetherux.render.child
import com.google.aetherux.render.effectiveInsetLeftDp
import com.google.aetherux.render.effectiveInsetRightDp
import com.google.aetherux.render.id
import com.google.aetherux.render.isAutoLayoutDirectionVal
import com.google.aetherux.render.layoutDirectionVal
import com.google.aetherux.render.mirrorInRtlVal
import com.google.aetherux.render.packedTextSpans
import com.google.aetherux.render.resolveNodeCornerShape
import com.google.aetherux.render.resolves
import com.google.aetherux.render.transformVal
import com.google.common.truth.Truth.assertThat
import com.google.thirdparty.robolectric.screendiffing.captureToBitmap
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Locale and direction: Accept-Language, setLocale, logical and physical geometry in LTR and RTL,
 * ICU formatting, overlays and attributed text actions.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostLocaleTest : AetherHostTestBase() {

  @Test
  fun testBackWithinPageRouterReturnsToPreviousSubRoute() {
    val store = StateStore()
    val vp = trustedViewportState()
    val history = com.google.aetherux.render.NavigationHistory()
    vp.navigationHistory = history
    // What a `<Router initialPath="/home">` with `/home` and `/details` routes publishes.
    for (r in listOf("home", "/home", "details", "/details")) {
      store.setState("_aether_known_routes.$r", "true")
    }
    store.setState("sys.initial_route", "/home")
    store.setState("sys.active_route", "/home")
    fun dispatch(cmd: com.google.aetherux.protocol.Command) =
      handleProtoCommand(
        cmd = cmd,
        stateStore = store,
        scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
        currentPath = "/jsx/04_navigation_routing",
        viewportState = vp,
      )
    fun navigate(params: com.google.aetherux.protocol.NavigateParams.Builder) =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE)
        .setNavigateParams(params)
        .build()
    val back =
      navigate(com.google.aetherux.protocol.NavigateParams.newBuilder().setHistoryDelta(-1))

    dispatch(
      navigate(com.google.aetherux.protocol.NavigateParams.newBuilder().setScreenId("/details"))
    )
    assertThat(store.getState("sys.active_route")).isEqualTo("/details")
    // `router.back()` from the pushed sub-route returns to the initial route in place.
    dispatch(back)
    assertThat(store.getState("sys.active_route")).isEqualTo("/home")

    // Back from the initial route is not handled in place (it leaves the screen).
    dispatch(
      navigate(com.google.aetherux.protocol.NavigateParams.newBuilder().setScreenId("/details"))
    )
    dispatch(
      navigate(com.google.aetherux.protocol.NavigateParams.newBuilder().setScreenId("/home"))
    )
    dispatch(back)
    assertThat(store.getState("sys.active_route")).isEqualTo("/details")
    dispatch(back)
    assertThat(store.getState("sys.active_route")).isEqualTo("/home")
  }

  @Test
  fun testSetLocaleReloadsActiveRouteThroughHostRefresh() {
    val store = StateStore()
    val vp = trustedViewportState()
    vp.currentRoute = "/docs/i18n"
    val origAppLocales = com.google.aetherux.render.getAppCompatApplicationLocales()
    val refreshed = mutableListOf<Pair<String, String>>()
    try {
      com.google.aetherux.render.setAppCompatApplicationLocales(
        LocaleListCompat.getEmptyLocaleList()
      )
      composeTestRule.setContent {
        AetherHost(
          viewportState = vp,
          stateStore = store,
          activePath = "/docs/i18n",
          // A host whose NavigationListener ignores onNavigate (like the harness) still reloads.
          onRefreshRequired = { path ->
            refreshed.add(path to com.google.aetherux.render.resolveAcceptLanguageHeader())
          },
        )
      }
      composeTestRule.waitForIdle()
      val cmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
          .setSetLocaleParams(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder().setLocale("es").build()
          )
          .build()
      composeTestRule.runOnIdle {
        handleProtoCommand(
          cmd = cmd,
          stateStore = store,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          currentPath = "/docs/i18n",
          viewportState = vp,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(refreshed).containsExactly("/docs/i18n" to "es")
      assertThat(store.getState("sys.locale")).isEqualTo("es")
    } finally {
      com.google.aetherux.render.setAppCompatApplicationLocales(origAppLocales)
    }
  }

  @Test
  fun testM43SetLocaleCommandAndPluginCallUpdateApplicationLocalesAndRenderNewLocale() {
    val store = StateStore()
    val vp = trustedViewportState()
    vp.currentRoute = "/home"
    val origDefaultLocales = android.os.LocaleList.getDefault()
    val origAppLocales = com.google.aetherux.render.getAppCompatApplicationLocales()
    val navigatedRoutes = mutableListOf<String>()
    val navListener =
      object : com.google.aetherux.adapter.NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigatedRoutes.add(url)
          val activeTag =
            com.google.aetherux.render.resolveAcceptLanguageHeader().substringBefore(",")
          val screen =
            com.google.aetherux.protocol.UIScreen.newBuilder()
              .setRoot(
                TestNode(
                    id = "root_m43",
                    nodeType = ClientNodeType.TEXT,
                    testId = "m43_greeting",
                    transientProps =
                      mapOf(
                        "value" to
                          when (activeTag) {
                            "ar" -> "مرحبا"
                            "fr-CA" -> "Bonjour"
                            else -> "Hello"
                          }
                      ),
                  )
                  .toUiNode()
              )
              .build()
          val resp =
            com.google.aetherux.protocol.LayoutResponse.newBuilder()
              .setVisualTree(
                com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(screen))
              )
              .setLocale(activeTag)
              .setLayoutDirection(
                if (activeTag == "ar") {
                  com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL
                } else {
                  com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_LTR
                }
              )
              .build()
          applySerializedLayout(resp.toByteArray(), vp, store)
        }
      }
    try {
      android.os.LocaleList.setDefault(android.os.LocaleList.forLanguageTags("en-US"))
      com.google.aetherux.render.setAppCompatApplicationLocales(
        LocaleListCompat.getEmptyLocaleList()
      )
      navListener.onNavigate("/home", replace = false)
      navigatedRoutes.clear()

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()
      assertThat(store.getState("sys.locale")).isEqualTo("en-US")

      // 1. Static COMMAND_TYPE_SET_LOCALE ("ar") clears ResourceCacheManager, sets AppCompat
      // locales, and reloads
      com.google.aetherux.render.ResourceCacheManager.put(
        "prefetch:/home",
        "/home",
        "application/x-protobuf",
        byteArrayOf(1, 2, 3),
      )
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("prefetch:/home")).isNotNull()
      val staticCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
          .setSetLocaleParams(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder().setLocale("ar").build()
          )
          .build()
      composeTestRule.runOnIdle {
        handleProtoCommand(
          cmd = staticCmd,
          stateStore = store,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          navigationListener = navListener,
          currentPath = "/home",
          viewportState = vp,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("prefetch:/home")).isNull()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().toLanguageTags())
        .isEqualTo("ar")
      assertThat(com.google.aetherux.render.resolveAcceptLanguageHeader()).isEqualTo("ar")
      assertThat(navigatedRoutes).containsExactly("/home")
      assertThat(store.getState("sys.locale")).isEqualTo("ar")
      assertThat(store.getState("sys.dir")).isEqualTo("rtl")
      composeTestRule.onNodeWithTag("m43_greeting").assertExists()

      // 2. Dynamic locale_expr evaluates state expression ("fr_CA" -> normalized "fr-CA")
      store.setState("selectedLang", "fr_CA")
      val exprProto =
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setIdentExpr(
            com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("selectedLang")
          )
          .build()
      val dynCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
          .setSetLocaleParams(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder()
              .setLocaleExpr(exprProto)
              .build()
          )
          .build()
      composeTestRule.runOnIdle {
        handleProtoCommand(
          cmd = dynCmd,
          stateStore = store,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          navigationListener = navListener,
          currentPath = "/home",
          viewportState = vp,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().toLanguageTags())
        .isEqualTo("fr-CA")
      assertThat(store.getState("sys.locale")).isEqualTo("fr-CA")
      assertThat(store.getState("sys.dir")).isEqualTo("ltr")

      // 3. Invalid BCP-47 tag is ignored without mutating locales or reloading
      val navCountBeforeInvalid = navigatedRoutes.size
      val invalidCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
          .setSetLocaleParams(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder()
              .setLocale("not a valid tag!!")
              .build()
          )
          .build()
      composeTestRule.runOnIdle {
        handleProtoCommand(
          cmd = invalidCmd,
          stateStore = store,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          navigationListener = navListener,
          currentPath = "/home",
          viewportState = vp,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().toLanguageTags())
        .isEqualTo("fr-CA")
      assertThat(navigatedRoutes.size).isEqualTo(navCountBeforeInvalid)

      // 3b. An unresolved locale_expr is ignored, even when its own name ("lang") is shaped like
      // a language tag (the evaluator echoes unresolved expressions back verbatim).
      val unresolvedCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_LOCALE)
          .setSetLocaleParams(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder()
              .setLocaleExpr(
                com.google.api.expr.v1alpha1.Expr.newBuilder()
                  .setIdentExpr(
                    com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("lang")
                  )
                  .build()
              )
              .build()
          )
          .build()
      composeTestRule.runOnIdle {
        handleProtoCommand(
          cmd = unresolvedCmd,
          stateStore = store,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          navigationListener = navListener,
          currentPath = "/home",
          viewportState = vp,
        )
      }
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().toLanguageTags())
        .isEqualTo("fr-CA")
      assertThat(navigatedRoutes.size).isEqualTo(navCountBeforeInvalid)

      // 4. Empty locale via PluginCall (SET_LOCALE) clears AppCompat override back to system
      // default
      val engine = vp.getOrCreateEngine(store, null)
      val clearPluginCall =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_clear_locale")
          .setSetLocale(
            com.google.aetherux.protocol.SetLocaleParams.newBuilder().setLocale("").build()
          )
          .build()
      composeTestRule.runOnIdle {
        dispatchNativePluginCall(
          call = clearPluginCall,
          engine = engine,
          viewportState = vp,
          scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
          stateStore = store,
        )
        navListener.onNavigate("/home", replace = true)
      }
      composeTestRule.waitForIdle()
      assertThat(com.google.aetherux.render.getAppCompatApplicationLocales().isEmpty).isTrue()
      assertThat(com.google.aetherux.render.resolveAcceptLanguageHeader()).isEqualTo("en-US")
      assertThat(store.getState("sys.locale")).isEqualTo("en-US")
    } finally {
      com.google.aetherux.render.ResourceCacheManager.clear()
      android.os.LocaleList.setDefault(origDefaultLocales)
      com.google.aetherux.render.setAppCompatApplicationLocales(origAppLocales)
      vp.close()
      store.close()
    }
  }

  @Test
  fun testM22LogicalAndPhysicalGeometryInLtrAndRtl() {
    val vp = trustedViewportState()
    val store = StateStore()
    try {
      fun dpDim(v: Float) =
        com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v).build()

      // 1. Physical padding.left=20 vs Logical padding.start=20 vs Mixed (left=10, start=30)
      val physPadBox =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("phys_pad_box")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(100f))
              .setHeight(dpDim(20f))
              .setPadding(com.google.aetherux.protocol.EdgeInsets.newBuilder().setLeft(dpDim(20f)))
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("phys_pad_child")
              .setTestId("phys_pad_child")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpDim(10f))
                  .setHeight(dpDim(10f))
              )
          )
          .build()

      val logPadBox =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("log_pad_box")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(100f))
              .setHeight(dpDim(20f))
              .setPadding(com.google.aetherux.protocol.EdgeInsets.newBuilder().setStart(dpDim(20f)))
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("log_pad_child")
              .setTestId("log_pad_child")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpDim(10f))
                  .setHeight(dpDim(10f))
              )
          )
          .build()

      // R3.1: when both start (30dp) and left (10dp) are present, start wins.
      val mixedPadBox =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("mixed_pad_box")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(100f))
              .setHeight(dpDim(20f))
              .setPadding(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setLeft(dpDim(10f))
                  .setStart(dpDim(30f))
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("mixed_pad_child")
              .setTestId("mixed_pad_child")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpDim(10f))
                  .setHeight(dpDim(10f))
              )
          )
          .build()

      // 2. Physical margin.left=24 vs Logical margin.start=24
      val marginRow =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("margin_row")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
              .setWidth(dpDim(100f))
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("phys_margin_row")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                  )
                  .setWidth(dpDim(100f))
                  .setHeight(dpDim(20f))
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("phys_margin_child")
                  .setTestId("phys_margin_child")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(10f))
                      .setHeight(dpDim(10f))
                      .setMargin(
                        com.google.aetherux.protocol.EdgeInsets.newBuilder().setLeft(dpDim(24f))
                      )
                  )
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("log_margin_row")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                  )
                  .setWidth(dpDim(100f))
                  .setHeight(dpDim(20f))
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("log_margin_child")
                  .setTestId("log_margin_child")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(10f))
                      .setHeight(dpDim(10f))
                      .setMargin(
                        com.google.aetherux.protocol.EdgeInsets.newBuilder().setStart(dpDim(24f))
                      )
                  )
              )
          )
          .build()

      // 3. Physical inset.left=5 vs Logical inset.start=18, plus border_sides and radius
      val solid = com.google.aetherux.protocol.BorderStyle.BORDER_STYLE_SOLID
      val styledProbe =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("styled_probe")
          .setTestId("styled_probe")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(40f))
              .setHeight(dpDim(20f))
              .setInset(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setLeft(dpDim(5f))
                  .setStart(dpDim(18f))
                  .setRight(dpDim(9f))
              )
              .setBorderSides(
                com.google.aetherux.protocol.BorderInfo.newBuilder()
                  .setLeft(
                    com.google.aetherux.protocol.BorderSide.newBuilder()
                      .setWidth(1f)
                      .setStyle(solid)
                  )
                  .setStart(
                    com.google.aetherux.protocol.BorderSide.newBuilder()
                      .setWidth(4f)
                      .setStyle(solid)
                  )
                  .setRight(
                    com.google.aetherux.protocol.BorderSide.newBuilder()
                      .setWidth(2f)
                      .setStyle(solid)
                  )
              )
              .setRadius(
                com.google.aetherux.protocol.BorderRadiusInfo.newBuilder()
                  .setTopLeft(dpDim(2f))
                  .setTopStart(dpDim(12f))
                  .setTopRight(dpDim(6f))
              )
          )
          .build()

      // 4. Percentage corners (`border-radius: 50%`) and `translate(-50%, -25%)`.
      fun pctDim(v: Float) =
        com.google.aetherux.protocol.DimensionValue.newBuilder().setPercentage(v).build()
      val pctProbe =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("pct_probe")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(20f))
              .setHeight(dpDim(20f))
              .setRadius(
                com.google.aetherux.protocol.BorderRadiusInfo.newBuilder()
                  .setTopLeft(pctDim(0.5f))
                  .setTopRight(pctDim(0.5f))
                  .setBottomLeft(pctDim(0.5f))
                  .setBottomRight(pctDim(0.5f))
              )
              .setTransform(
                com.google.aetherux.protocol.TransformInfo.newBuilder()
                  .setTranslateX(pctDim(-0.5f))
                  .setTranslateY(pctDim(-0.25f))
              )
          )
          .build()

      val rootScreen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("root")
              .setTestId("m22_root")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setWidth(dpDim(100f))
              )
              .addChildren(physPadBox)
              .addChildren(logPadBox)
              .addChildren(mixedPadBox)
              .addChildren(marginRow)
              .addChildren(styledProbe)
              .addChildren(pctProbe)
          )
          .build()

      val ltrResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rootScreen))
          )
          .setLocale("en")
          .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_LTR)
          .build()

      val rtlResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rootScreen))
          )
          .setLocale("ar")
          .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL)
          .build()

      applySerializedLayout(ltrResp.toByteArray(), vp, store)

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()

      val density = composeTestRule.density.density
      val physPadLtrLeft =
        composeTestRule.onNodeWithTag("phys_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density
      val logPadLtrLeft =
        composeTestRule.onNodeWithTag("log_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density
      val mixedPadLtrLeft =
        composeTestRule.onNodeWithTag("mixed_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density
      val physMarginLtrLeft =
        composeTestRule.onNodeWithTag("phys_margin_child").fetchSemanticsNode().boundsInRoot.left /
          density
      val logMarginLtrLeft =
        composeTestRule.onNodeWithTag("log_margin_child").fetchSemanticsNode().boundsInRoot.left /
          density

      assertThat(physPadLtrLeft).isWithin(1f).of(20f)
      assertThat(logPadLtrLeft).isWithin(1f).of(20f)
      assertThat(mixedPadLtrLeft).isWithin(1f).of(30f)
      assertThat(physMarginLtrLeft).isWithin(1f).of(24f)
      assertThat(logMarginLtrLeft).isWithin(1f).of(24f)

      // Verify UpbNode logical/physical resolution helpers on styled_probe in LTR and RTL.
      val rawVp = vp.getRawHandleOrZero()
      val rootUpb = com.google.aetherux.render.upbRoot(rawVp)
      val probeUpb = rootUpb.child(rawVp, 4)
      assertThat(probeUpb.id(rawVp)).isEqualTo("styled_probe")

      assertThat(probeUpb.effectiveInsetLeftDp(rawVp, vp, LayoutDirection.Ltr)).isEqualTo(18.dp)
      assertThat(probeUpb.effectiveInsetRightDp(rawVp, vp, LayoutDirection.Ltr)).isEqualTo(9.dp)
      assertThat(probeUpb.effectiveInsetLeftDp(rawVp, vp, LayoutDirection.Rtl)).isEqualTo(5.dp)
      assertThat(probeUpb.effectiveInsetRightDp(rawVp, vp, LayoutDirection.Rtl)).isEqualTo(18.dp)

      val borderSides = probeUpb.borderSidesVal(rawVp)!!
      assertThat(borderSides.effectiveLeft(LayoutDirection.Ltr)?.width).isEqualTo(4.dp)
      assertThat(borderSides.effectiveRight(LayoutDirection.Ltr)?.width).isEqualTo(2.dp)
      assertThat(borderSides.effectiveLeft(LayoutDirection.Rtl)?.width).isEqualTo(1.dp)
      assertThat(borderSides.effectiveRight(LayoutDirection.Rtl)?.width).isEqualTo(4.dp)

      val (shapeLtr, hasShapeLtr) =
        resolveNodeCornerShape(
          probeUpb,
          rawVp,
          vp,
          hasRadius = true,
          interactionCornerRadius = null,
          effectiveLayoutDirection = LayoutDirection.Ltr,
        )
      val (shapeRtl, hasShapeRtl) =
        resolveNodeCornerShape(
          probeUpb,
          rawVp,
          vp,
          hasRadius = true,
          interactionCornerRadius = null,
          effectiveLayoutDirection = LayoutDirection.Rtl,
        )
      assertThat(hasShapeLtr).isTrue()
      assertThat(hasShapeRtl).isTrue()
      assertThat(shapeLtr)
        .isEqualTo(
          androidx.compose.foundation.shape.AbsoluteRoundedCornerShape(
            topLeft = 12.dp,
            topRight = 6.dp,
            bottomRight = 0.dp,
            bottomLeft = 0.dp,
          )
        )
      assertThat(shapeRtl)
        .isEqualTo(
          androidx.compose.foundation.shape.AbsoluteRoundedCornerShape(
            topLeft = 2.dp,
            topRight = 12.dp,
            bottomRight = 0.dp,
            bottomLeft = 0.dp,
          )
        )

      // A percentage radius is Compose's `CornerSize(percent)`; a percentage translate is a
      // fraction of the node's own size.
      val pctUpb = rootUpb.child(rawVp, 5)
      assertThat(pctUpb.id(rawVp)).isEqualTo("pct_probe")
      val (pctShape, hasPctShape) =
        resolveNodeCornerShape(
          pctUpb,
          rawVp,
          vp,
          hasRadius = true,
          interactionCornerRadius = null,
          effectiveLayoutDirection = LayoutDirection.Ltr,
        )
      assertThat(hasPctShape).isTrue()
      assertThat(pctShape)
        .isEqualTo(
          androidx.compose.foundation.shape.RoundedCornerShape(
            androidx.compose.foundation.shape.CornerSize(50f)
          )
        )
      val pctTransform = pctUpb.transformVal(rawVp, vp)!!
      assertThat(pctTransform.translateXFraction).isEqualTo(-0.5f)
      assertThat(pctTransform.translateYFraction).isEqualTo(-0.25f)
      assertThat(pctTransform.translateXDp).isEqualTo(0.dp)

      // Switch to RTL and verify physical stays on left while logical flips to right.
      composeTestRule.runOnIdle { applySerializedLayout(rtlResp.toByteArray(), vp, store) }
      composeTestRule.waitForIdle()

      // The 100dp root sits at the inline start of the RTL screen: the right edge under the Rust
      // solver (as in Chromium), the left edge under legacy layout. Measure from its left edge.
      val rootRtlLeft =
        composeTestRule.onNodeWithTag("m22_root").fetchSemanticsNode().boundsInRoot.left / density
      val physPadRtlLeft =
        composeTestRule.onNodeWithTag("phys_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density - rootRtlLeft
      val logPadRtlLeft =
        composeTestRule.onNodeWithTag("log_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density - rootRtlLeft
      val mixedPadRtlLeft =
        composeTestRule.onNodeWithTag("mixed_pad_child").fetchSemanticsNode().boundsInRoot.left /
          density - rootRtlLeft
      val physMarginRtlLeft =
        composeTestRule.onNodeWithTag("phys_margin_child").fetchSemanticsNode().boundsInRoot.left /
          density - rootRtlLeft
      val logMarginRtlLeft =
        composeTestRule.onNodeWithTag("log_margin_child").fetchSemanticsNode().boundsInRoot.left /
          density - rootRtlLeft

      // In RTL inside a 100dp horizontal stack, children start from the right edge (x = 90dp
      // without start padding). Physical left padding of 20dp leaves the right edge at 100dp, so
      // child is at x = 90dp. Logical start padding of 20dp pushes from the right edge, so child
      // is at x = 100 - 20 - 10 = 70dp. Mixed (left=10, start=30) uses start=30 -> x = 60dp.
      assertThat(physPadRtlLeft).isWithin(1f).of(90f)
      assertThat(logPadRtlLeft).isWithin(1f).of(70f)
      assertThat(mixedPadRtlLeft).isWithin(1f).of(60f)
      assertThat(physMarginRtlLeft).isWithin(1f).of(90f)
      assertThat(logMarginRtlLeft).isWithin(1f).of(66f)
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testM22LocaleListLayoutDirectionAutoAndMirrorInRtl() {
    val vp = trustedViewportState()
    val store = StateStore()
    try {
      fun dpDim(v: Float) =
        com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v).build()

      // Container with dir=AUTO and first-strong Arabic text should resolve to RTL and lay out
      // its horizontal children right-to-left.
      val autoRtlRow =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("auto_rtl_row")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(120f))
              .setLayoutDirection(
                com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_AUTO
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("auto_ar_first")
              .setTestId("auto_ar_first")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("مرحبا")
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setLayoutDirection(
                    com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_AUTO
                  )
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("auto_ar_second")
              .setTestId("auto_ar_second")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("Second")
          )
          .build()

      // Subtree with explicit language_tag="ar" and mirrored image.
      val subtreeWithLangAndMirror =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("subtree_lang")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLanguageTag("ar")
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(100f))
              .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL)
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("sub_text")
              .setTestId("sub_text")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("النص العربي")
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("mirrored_icon")
              .setTestId("mirrored_icon")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_IMAGE)
              .setUrl("asset://chevron_right")
              .setA11YLabel("Next")
              .setMirrorInRtl(true)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpDim(24f))
                  .setHeight(dpDim(24f))
              )
          )
          .build()

      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setLanguageTag("ja")
          .setRoot(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("root")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
              )
              .addChildren(autoRtlRow)
              .addChildren(subtreeWithLangAndMirror)
          )
          .build()

      val resp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(screen))
          )
          .setLocale("en")
          .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_LTR)
          .build()

      applySerializedLayout(resp.toByteArray(), vp, store)

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()

      val rawVp = vp.getRawHandleOrZero()
      val rootUpb = com.google.aetherux.render.upbRoot(rawVp)
      // UIScreen.language_tag="ja" propagates to root when root has no explicit language_tag.
      assertThat(rootUpb.languageTag(rawVp)).isEqualTo("ja")

      val autoRowUpb = rootUpb.child(rawVp, 0)
      assertThat(autoRowUpb.isAutoLayoutDirectionVal(rawVp)).isTrue()
      // First strong character in "مرحبا" is Arabic -> resolves to LayoutDirection.Rtl.
      assertThat(autoRowUpb.layoutDirectionVal(rawVp)).isEqualTo(LayoutDirection.Rtl)

      val autoFirstUpb = autoRowUpb.child(rawVp, 0)
      assertThat(autoFirstUpb.isAutoLayoutDirectionVal(rawVp)).isTrue()

      val subtreeUpb = rootUpb.child(rawVp, 1)
      assertThat(subtreeUpb.languageTag(rawVp)).isEqualTo("ar")
      val mirroredIconUpb = subtreeUpb.child(rawVp, 1)
      assertThat(mirroredIconUpb.mirrorInRtlVal(rawVp)).isTrue()

      // Because auto_rtl_row resolved to RTL, auto_ar_first is placed to the right of
      // auto_ar_second.
      val firstLeft =
        composeTestRule.onNodeWithTag("auto_ar_first").fetchSemanticsNode().boundsInRoot.left
      val secondLeft =
        composeTestRule.onNodeWithTag("auto_ar_second").fetchSemanticsNode().boundsInRoot.left
      assertThat(firstLeft).isGreaterThan(secondLeft)
    } finally {
      vp.close()
      store.close()
    }
  }

  private fun populateRtlTestIds(
    node: com.google.aetherux.protocol.UINode
  ): com.google.aetherux.protocol.UINode {
    val builder = node.toBuilder()
    if (builder.id.startsWith("rtl-") && builder.testId.isEmpty()) {
      builder.setTestId(builder.id)
    }
    for (i in 0 until builder.childrenCount) {
      builder.setChildren(i, populateRtlTestIds(builder.getChildren(i)))
    }
    return builder.build()
  }

  @Test
  @GraphicsMode(GraphicsMode.Mode.NATIVE)
  @Config(sdk = [35], qualifiers = "w480dp-h1200dp-mdpi")
  fun rtlLayoutParityGoldenRouteCapturesLogicalFlipAndPhysicalInvariance() {
    val rawPbBytes =
      TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb")
    val parsedScreen = com.google.aetherux.protocol.UIScreen.parseFrom(rawPbBytes)
    val pbBytes =
      parsedScreen.toBuilder().setRoot(populateRtlTestIds(parsedScreen.root)).build().toByteArray()

    val asymmetricBitmap = Bitmap.createBitmap(64, 40, Bitmap.Config.ARGB_8888)
    for (y in 0 until 40) {
      for (x in 0 until 64) {
        asymmetricBitmap.setPixel(x, y, if (x < 32) 0xFFDC2626.toInt() else 0xFF2563EB.toInt())
      }
    }
    bitmapCache["/images/bath.png"] = asymmetricBitmap

    val vp = trustedViewportState()
    val store = StateStore()
    try {
      applySerializedLayout(pbBytes, vp, store)
      assertThat(store.getState("sys.locale")).isEqualTo("ar")
      assertThat(store.getState("sys.dir")).isEqualTo("rtl")

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()

      // 1. Padding: logical paddingInlineStart (32dp) is on the RIGHT of the inner content in RTL,
      //    while physical paddingLeft (32dp) stays on the PHYSICAL LEFT of the inner content.
      val rootBmp = composeTestRule.onRoot().captureToBitmap()
      val logInnerBounds =
        composeTestRule.onNodeWithTag("rtl-padding-logical-inner").fetchSemanticsNode().boundsInRoot
      val physInnerBounds =
        composeTestRule
          .onNodeWithTag("rtl-padding-physical-inner")
          .fetchSemanticsNode()
          .boundsInRoot
      val padMidY = logInnerBounds.center.y.toInt()
      val logContentPx = Color(rootBmp.getPixel(logInnerBounds.left.toInt() + 8, padMidY))
      val logRightPadPx = Color(rootBmp.getPixel(logInnerBounds.right.toInt() + 16, padMidY))
      assertThat(logContentPx.blue).isGreaterThan(logContentPx.red + 0.3f)
      assertThat(logRightPadPx.red).isGreaterThan(0.75f)

      val physLeftPadPx = Color(rootBmp.getPixel(physInnerBounds.left.toInt() - 16, padMidY))
      val physContentPx = Color(rootBmp.getPixel(physInnerBounds.left.toInt() + 8, padMidY))
      assertThat(physLeftPadPx.green).isGreaterThan(0.85f)
      assertThat(physContentPx.green).isLessThan(0.55f)

      // 2. Margin: logical marginInlineStart (32dp) places child 4dp from left and 32dp from right
      //    in RTL (leaving track visible on the RIGHT), while physical marginLeft (32dp) places
      //    child 32dp from PHYSICAL LEFT (leaving track visible on the LEFT).
      val marginLogTrack =
        composeTestRule.onNodeWithTag("rtl-margin-logical-track").fetchSemanticsNode().boundsInRoot
      val marginLogChild =
        composeTestRule.onNodeWithTag("rtl-margin-logical").fetchSemanticsNode().boundsInRoot
      val marginPhysTrack =
        composeTestRule.onNodeWithTag("rtl-margin-physical-track").fetchSemanticsNode().boundsInRoot
      val marginPhysChild =
        composeTestRule.onNodeWithTag("rtl-margin-physical").fetchSemanticsNode().boundsInRoot
      assertThat(marginLogTrack.right - marginLogChild.right)
        .isGreaterThan(marginLogChild.left - marginLogTrack.left)
      assertThat(marginPhysChild.left - marginPhysTrack.left)
        .isGreaterThan(marginPhysTrack.right - marginPhysChild.right)
      val marginMidY = marginLogChild.center.y.toInt()
      val marginLogChildPx = Color(rootBmp.getPixel(marginLogChild.left.toInt() + 8, marginMidY))
      val marginLogRightTrackPx =
        Color(rootBmp.getPixel(marginLogChild.right.toInt() + 16, marginMidY))
      assertThat(marginLogChildPx.red).isLessThan(0.3f)
      assertThat(marginLogRightTrackPx.red).isGreaterThan(0.75f)
      val marginPhysLeftTrackPx =
        Color(rootBmp.getPixel(marginPhysChild.left.toInt() - 16, marginMidY))
      val marginPhysChildPx = Color(rootBmp.getPixel(marginPhysChild.left.toInt() + 8, marginMidY))
      assertThat(marginPhysLeftTrackPx.green).isGreaterThan(0.75f)
      assertThat(marginPhysChildPx.green).isLessThan(0.3f)

      // 3. Inset: logical start-[28px] places child near the RIGHT edge in RTL, while physical
      //    left-[28px] keeps child near the PHYSICAL LEFT edge.
      val insetLogicalTrackBounds =
        composeTestRule.onNodeWithTag("rtl-inset-logical-track").fetchSemanticsNode().boundsInRoot
      val insetLogicalChildBounds =
        composeTestRule.onNodeWithTag("rtl-inset-logical").fetchSemanticsNode().boundsInRoot
      val insetPhysicalTrackBounds =
        composeTestRule.onNodeWithTag("rtl-inset-physical-track").fetchSemanticsNode().boundsInRoot
      val insetPhysicalChildBounds =
        composeTestRule.onNodeWithTag("rtl-inset-physical").fetchSemanticsNode().boundsInRoot
      assertThat(insetLogicalChildBounds.left - insetLogicalTrackBounds.left)
        .isGreaterThan(insetLogicalTrackBounds.right - insetLogicalChildBounds.right)
      assertThat(insetPhysicalChildBounds.left - insetPhysicalTrackBounds.left)
        .isLessThan(insetPhysicalTrackBounds.right - insetPhysicalChildBounds.right)

      // 4. Border: logical borderInlineStart (16dp #0369a1) draws on the RIGHT edge in RTL, while
      //    physical borderLeft (16dp #be185d) draws on the PHYSICAL LEFT edge.
      val borderLogBounds =
        composeTestRule.onNodeWithTag("rtl-border-logical").fetchSemanticsNode().boundsInRoot
      val borderPhysBounds =
        composeTestRule.onNodeWithTag("rtl-border-physical").fetchSemanticsNode().boundsInRoot
      val borderMidY = borderLogBounds.center.y.toInt()
      assertThat(Color(rootBmp.getPixel(borderLogBounds.right.toInt() - 6, borderMidY)).red)
        .isLessThan(0.2f)
      assertThat(Color(rootBmp.getPixel(borderLogBounds.left.toInt() + 10, borderMidY)).red)
        .isGreaterThan(0.75f)
      assertThat(Color(rootBmp.getPixel(borderPhysBounds.left.toInt() + 6, borderMidY)).green)
        .isLessThan(0.25f)
      assertThat(Color(rootBmp.getPixel(borderPhysBounds.right.toInt() - 10, borderMidY)).green)
        .isGreaterThan(0.75f)

      // 5. Corner radius: logical rounded-ss-[20px] rounds top-right in RTL (leaving top-left
      //    sharp/dark), while physical rounded-tl-[20px] rounds top-left even in RTL.
      val radiusLogBounds =
        composeTestRule.onNodeWithTag("rtl-radius-logical").fetchSemanticsNode().boundsInRoot
      val radiusPhysBounds =
        composeTestRule.onNodeWithTag("rtl-radius-physical").fetchSemanticsNode().boundsInRoot
      assertThat(
          Color(rootBmp.getPixel(radiusLogBounds.left.toInt() + 2, radiusLogBounds.top.toInt() + 2))
            .red
        )
        .isLessThan(0.55f)
      assertThat(
          Color(
              rootBmp.getPixel(radiusLogBounds.right.toInt() - 3, radiusLogBounds.top.toInt() + 2)
            )
            .red
        )
        .isGreaterThan(0.7f)
      assertThat(
          Color(
              rootBmp.getPixel(radiusPhysBounds.left.toInt() + 2, radiusPhysBounds.top.toInt() + 2)
            )
            .red
        )
        .isGreaterThan(0.8f)
      assertThat(
          Color(
              rootBmp.getPixel(radiusPhysBounds.right.toInt() - 3, radiusPhysBounds.top.toInt() + 2)
            )
            .green
        )
        .isLessThan(0.4f)

      // 6. dir="auto" first-strong resolution in UPB arena.
      val rawVp = vp.getRawHandleOrZero()
      val autoAr = com.google.aetherux.render.upbFindById(rawVp, "rtl-dir-auto-ar")
      val autoEn = com.google.aetherux.render.upbFindById(rawVp, "rtl-dir-auto-en")
      val autoNeutral = com.google.aetherux.render.upbFindById(rawVp, "rtl-dir-auto-neutral")
      assertThat(autoAr.isAutoLayoutDirectionVal(rawVp)).isTrue()
      assertThat(autoAr.layoutDirectionVal(rawVp)).isEqualTo(LayoutDirection.Rtl)
      assertThat(autoEn.isAutoLayoutDirectionVal(rawVp)).isTrue()
      assertThat(autoEn.layoutDirectionVal(rawVp)).isEqualTo(LayoutDirection.Ltr)
      assertThat(autoNeutral.isAutoLayoutDirectionVal(rawVp)).isTrue()
      assertThat(autoNeutral.layoutDirectionVal(rawVp)).isEqualTo(LayoutDirection.Rtl)

      // 7. Mirrored image (`rtl:-scale-x-100`) and directional SVG (`mirrorInRtl`):
      //    In RTL, the left-red / right-blue bitmap is flipped so left is blue and right is red;
      //    similarly `#rtl-mirrored-svg` flips its red bar from left to right while
      //    `#rtl-unmirrored-svg` keeps its red bar on the left.
      val imgBounds =
        composeTestRule.onNodeWithTag("rtl-mirrored-img").fetchSemanticsNode().boundsInRoot
      val imgMidY = imgBounds.center.y.toInt()
      val imgLeftPx = Color(rootBmp.getPixel(imgBounds.left.toInt() + 8, imgMidY))
      val imgRightPx = Color(rootBmp.getPixel(imgBounds.right.toInt() - 8, imgMidY))
      assertThat(imgLeftPx.blue).isGreaterThan(imgLeftPx.red + 0.3f)
      assertThat(imgRightPx.red).isGreaterThan(imgRightPx.blue + 0.3f)

      val mirroredSvgBounds =
        composeTestRule.onNodeWithTag("rtl-mirrored-svg").fetchSemanticsNode().boundsInRoot
      val unmirroredSvgBounds =
        composeTestRule.onNodeWithTag("rtl-unmirrored-svg").fetchSemanticsNode().boundsInRoot
      val svgMidY = mirroredSvgBounds.center.y.toInt()
      val unmirroredLeft = Color(rootBmp.getPixel(unmirroredSvgBounds.left.toInt() + 6, svgMidY))
      val mirroredRight = Color(rootBmp.getPixel(mirroredSvgBounds.right.toInt() - 6, svgMidY))
      assertThat(unmirroredLeft.red).isGreaterThan(unmirroredLeft.blue + 0.3f)
      assertThat(mirroredRight.red).isGreaterThan(mirroredRight.blue + 0.3f)
    } finally {
      bitmapCache.remove("/images/bath.png")
      vp.close()
      store.close()
    }
  }

  @Test
  fun wholeAppArXbSmokeTestRendersGoldenRoutesInRtl() {
    val smokeRoutes =
      listOf(
        "compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/01_layout_fundamentals.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/03_design_tokens_theming.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
      )
    val activeSpec = mutableStateOf<Pair<AetherHostState, StateStore>?>(null)
    composeTestRule.setContent {
      val spec = activeSpec.value
      if (spec != null) {
        AetherHost(viewportState = spec.first, stateStore = spec.second)
      }
    }

    for (suffix in smokeRoutes) {
      val pbBytes = TestLinker.goldenRoute(suffix)
      val vp = trustedViewportState()
      val store = StateStore()
      try {
        applySerializedLayout(pbBytes, vp, store)
        store.setState("sys.locale", "ar-XB")
        store.setState("sys.dir", "rtl")
        composeTestRule.runOnUiThread { activeSpec.value = vp to store }
        composeTestRule.waitForIdle()
        val rawVp = vp.getRawHandleOrZero()
        val root = com.google.aetherux.render.upbRoot(rawVp)
        assertThat(root.resolves(rawVp)).isTrue()
      } finally {
        composeTestRule.runOnUiThread { activeSpec.value = null }
        composeTestRule.waitForIdle()
        vp.close()
        store.close()
      }
    }
  }

  @Test
  fun testM32IcuLocaleFormatterAndStateStoreNumberFormatting() {
    val formatter = IcuLocaleFormatter()

    // 1. Direct IcuLocaleFormatter across en-US, de-DE, ja-JP, and ar-EG
    val enDecimal =
      formatter.formatNumber(1234567.89, NumberFormatOptions(style = "decimal", locale = "en-US"))
    assertThat(enDecimal).isEqualTo("1,234,567.89")

    val enCurrency =
      formatter.formatNumber(
        42.5,
        NumberFormatOptions(style = "currency", currency = "USD", locale = "en-US"),
      )
    assertThat(enCurrency).isEqualTo("$42.50")

    val enPercent =
      formatter.formatNumber(0.42, NumberFormatOptions(style = "percent", locale = "en-US"))
    assertThat(enPercent).isEqualTo("42%")

    val enCompact =
      formatter.formatNumber(
        1500.0,
        NumberFormatOptions(style = "decimal", notation = "compact", locale = "en-US"),
      )
    assertThat(enCompact).isEqualTo("1.5K")

    val enHalfUp =
      formatter.formatNumber(
        1.25,
        NumberFormatOptions(style = "decimal", maximumFractionDigits = 1, locale = "en-US"),
      )
    assertThat(enHalfUp).isEqualTo("1.3")

    val deDecimal =
      formatter.formatNumber(1234567.89, NumberFormatOptions(style = "decimal", locale = "de-DE"))
    assertThat(deDecimal).isEqualTo("1.234.567,89")

    val deCurrency =
      formatter.formatNumber(
        42.5,
        NumberFormatOptions(style = "currency", currency = "EUR", locale = "de-DE"),
      )
    assertThat(deCurrency).contains("42,50")
    assertThat(deCurrency).contains("€")

    val jaCurrency =
      formatter.formatNumber(
        1234.0,
        NumberFormatOptions(style = "currency", currency = "JPY", locale = "ja-JP"),
      )
    assertThat(jaCurrency).contains("1,234")

    val arDecimal =
      formatter.formatNumber(1234.56, NumberFormatOptions(style = "decimal", locale = "ar-EG"))
    assertThat(arDecimal).isNotEmpty()

    // M3.5: Direct IcuLocaleFormatter.formatDateTime across de-DE, ar, and ja
    val sampleTs = 1711542600000.0 // 2024-03-27T12:30:00Z
    val deLongDate =
      formatter.formatDateTime(
        sampleTs,
        DateTimeFormatOptions(preset = "long_date", locale = "de-DE"),
      )
    assertThat(deLongDate).contains("März")
    assertThat(deLongDate).contains("2024")

    val jaDate =
      formatter.formatDateTime(sampleTs, DateTimeFormatOptions(preset = "date", locale = "ja-JP"))
    assertThat(jaDate).contains("2024")
    assertThat(jaDate).contains("27")

    val arDate =
      formatter.formatDateTime(sampleTs, DateTimeFormatOptions(preset = "date", locale = "ar-EG"))
    assertThat(arDate).isNotEmpty()

    val isoDate =
      formatter.formatDateTime(sampleTs, DateTimeFormatOptions(preset = "iso", locale = "de-DE"))
    assertThat(isoDate).isEqualTo("2024-03-27T12:30:00.000Z")

    val deRel =
      formatter.formatDateTime(
        System.currentTimeMillis() - 7200_000.0,
        DateTimeFormatOptions(preset = "relative", locale = "de-DE"),
      )
    assertThat(deRel).contains("2")

    // 2. StateStore + AotEngine integration (CEL & Boa script delegation + bumpLocaleGeneration)
    val store = StateStore()
    val cache = LayoutCache()
    val engine = AotEngine(store, cache)
    try {
      store.setState("sys.deviceLocale", "de-DE")
      engine.loadJsBundle(
        """
        globalThis.runFormatProbe = function() {
          Aether.state.deFormatted = Aether.formatNumber(1234567.89);
          Aether.state.enCurrency = formatNumber(42.5, "currency:USD", { locale: "en-US" });
          Aether.state.fixedVal = toFixed(1.25, 1);
          Aether.state.deDate = Aether.formatDateTime(1711542600000, "long_date");
          Aether.state.jaDate = formatDateTime(1711542600000, "date", { locale: "ja-JP" });
          Aether.state.isoDate = formatDateTime(1711542600000, "iso");
        };
        """
          .trimIndent()
      )
      engine.evaluateScript("runFormatProbe()", "default", isTrusted = true)
      assertThat(store.getState("deFormatted")).isEqualTo("1.234.567,89")
      assertThat(store.getState("enCurrency")).isEqualTo("$42.50")
      assertThat(store.getState("fixedVal")).isEqualTo("1.3")
      assertThat(store.getState("deDate")).contains("März")
      assertThat(store.getState("jaDate")).contains("2024")
      assertThat(store.getState("isoDate")).isEqualTo("2024-03-27T12:30:00.000Z")

      store.pollStateChanges()
      val gen1 = store.bumpLocaleGeneration()
      val gen2 = store.bumpLocaleGeneration()
      assertThat(gen2).isEqualTo(gen1 + 1L)
      val changes = store.pollStateChanges()
      assertThat(changes.any { it.key == "sys.deviceLocale" }).isTrue()
    } finally {
      engine.close()
      cache.close()
      store.close()
    }
  }

  @Test
  fun testAbsoluteOverlayAnchoringAndShrinkToFit() {
    val vp = trustedViewportState()
    val store = StateStore()
    try {
      val badgeWithAlignSelf =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("badge_align_self")
          .setTestId("badge_align_self")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_ABSOLUTE)
              .setAlignSelf(com.google.aetherux.protocol.CssAlign.CSS_ALIGN_FLEX_START)
              .setInset(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setBottom(dpDim(8f))
                  .setRight(dpDim(8f))
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("badge_align_self_text")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("12:34")
          )
          .build()

      val badgeNoAlignSelf =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("badge_no_align_self")
          .setTestId("badge_no_align_self")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_ABSOLUTE)
              .setInset(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setBottom(dpDim(8f))
                  .setRight(dpDim(8f))
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("badge_no_align_self_text")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("LIVE")
          )
          .build()

      val stackBadgeTopOnly =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("stack_badge_top_only")
          .setTestId("stack_badge_top_only")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_ABSOLUTE)
              .setInset(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setTop(dpDim(10f))
                  .setLeft(dpDim(12f))
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("stack_badge_top_only_text")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("NEW")
          )
          .build()

      val container1 =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("container_1")
          .setTestId("container_1")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(200f))
              .setHeight(dpDim(120f))
          )
          .addChildren(badgeWithAlignSelf)
          .addChildren(stackBadgeTopOnly)
          .build()

      val container2 =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("container_2")
          .setTestId("container_2")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpDim(200f))
              .setHeight(dpDim(120f))
          )
          .addChildren(badgeNoAlignSelf)
          .build()

      val rootScreen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("root")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
              )
              .addChildren(container1)
              .addChildren(container2)
          )
          .build()

      val resp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rootScreen))
          )
          .build()
      applySerializedLayout(resp.toByteArray(), vp, store)

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()

      val density = composeTestRule.density.density
      val c1Bounds = composeTestRule.onNodeWithTag("container_1").fetchSemanticsNode().boundsInRoot
      val badgeAlignBounds =
        composeTestRule.onNodeWithTag("badge_align_self").fetchSemanticsNode().boundsInRoot
      val stackTopBounds =
        composeTestRule.onNodeWithTag("stack_badge_top_only").fetchSemanticsNode().boundsInRoot
      val c2Bounds = composeTestRule.onNodeWithTag("container_2").fetchSemanticsNode().boundsInRoot
      val badgeNoAlignBounds =
        composeTestRule.onNodeWithTag("badge_no_align_self").fetchSemanticsNode().boundsInRoot

      // 1. `alignSelf: 'flex-start'` on `position: 'absolute', bottom: 8, right: 8` must NOT
      // override bottom-right corner anchoring, and must shrink to fit.
      assertThat((c1Bounds.right - badgeAlignBounds.right) / density).isWithin(1.5f).of(8f)
      assertThat((c1Bounds.bottom - badgeAlignBounds.bottom) / density).isWithin(1.5f).of(8f)
      assertThat(badgeAlignBounds.width).isLessThan(c1Bounds.width * 0.5f)
      assertThat(badgeAlignBounds.height).isLessThan(c1Bounds.height * 0.5f)

      // 2. `position: 'absolute', bottom: 8, right: 8` without `alignSelf` or explicit `width`
      // must also shrink to fit and anchor to bottom-right.
      assertThat((c2Bounds.right - badgeNoAlignBounds.right) / density).isWithin(1.5f).of(8f)
      assertThat((c2Bounds.bottom - badgeNoAlignBounds.bottom) / density).isWithin(1.5f).of(8f)
      assertThat(badgeNoAlignBounds.width).isLessThan(c2Bounds.width * 0.5f)
      assertThat(badgeNoAlignBounds.height).isLessThan(c2Bounds.height * 0.5f)

      // 3. `position: 'absolute', top: 10, left: 12` horizontal stack without `alignSelf` or
      // explicit `width` must shrink to fit on both axes and anchor to top-left.
      assertThat((stackTopBounds.left - c1Bounds.left) / density).isWithin(1.5f).of(12f)
      assertThat((stackTopBounds.top - c1Bounds.top) / density).isWithin(1.5f).of(10f)
      assertThat(stackTopBounds.width).isLessThan(c1Bounds.width * 0.5f)
      assertThat(stackTopBounds.height).isLessThan(c1Bounds.height * 0.5f)
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testVerticalThreadSpineInAutoHeightRow() {
    val vp = trustedViewportState()
    val store = StateStore()
    try {
      // Case 1: Auto-width left VStack (avatar 36x36 + flex:1 vertical spine) + flex:1 right VStack
      val rowAutoLeft =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("row_auto_left")
          .setTestId("row_auto_left")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(320f))
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("left_col_auto")
              .setTestId("left_col_auto")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setAlignItems(com.google.aetherux.protocol.CssAlign.CSS_ALIGN_CENTER)
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("avatar_auto")
                  .setTestId("avatar_auto")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(36f))
                      .setHeight(dpDim(36f))
                  )
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("spine_auto")
                  .setTestId("spine_auto")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(2f))
                      .setFlexGrow(1f)
                  )
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("right_col_auto")
              .setTestId("right_col_auto")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setFlexGrow(1f)
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("body_auto")
                  .setTestId("body_auto")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(200f))
                      .setHeight(dpDim(120f))
                  )
              )
          )
          .build()

      // Case 2: Explicit-width left VStack (width: 40dp, avatar 36x36 + flex:1 vertical spine) +
      // flex:1 right VStack (height: 120dp)
      val rowExplicitLeft =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("row_explicit_left")
          .setTestId("row_explicit_left")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
              .setWidth(dpDim(320f))
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("left_col_explicit")
              .setTestId("left_col_explicit")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setAlignItems(com.google.aetherux.protocol.CssAlign.CSS_ALIGN_CENTER)
                  .setWidth(dpDim(40f))
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("avatar_explicit")
                  .setTestId("avatar_explicit")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(36f))
                      .setHeight(dpDim(36f))
                  )
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("spine_explicit")
                  .setTestId("spine_explicit")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(2f))
                      .setFlexGrow(1f)
                  )
              )
          )
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("right_col_explicit")
              .setTestId("right_col_explicit")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setFlexGrow(1f)
              )
              .addChildren(
                com.google.aetherux.protocol.UINode.newBuilder()
                  .setId("body_explicit")
                  .setTestId("body_explicit")
                  .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
                  .setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setWidth(dpDim(200f))
                      .setHeight(dpDim(120f))
                  )
              )
          )
          .build()

      val rootScreen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("root")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
              .setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
              )
              .addChildren(rowAutoLeft)
              .addChildren(rowExplicitLeft)
          )
          .build()

      val resp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(rootScreen))
          )
          .build()
      applySerializedLayout(resp.toByteArray(), vp, store)

      composeTestRule.setContent { AetherHost(viewportState = vp, stateStore = store) }
      composeTestRule.waitForIdle()

      val density = composeTestRule.density.density

      // Verify Case 1 (auto-width left column)
      val leftAutoBounds =
        composeTestRule.onNodeWithTag("left_col_auto").fetchSemanticsNode().boundsInRoot
      val spineAutoBounds =
        composeTestRule.onNodeWithTag("spine_auto").fetchSemanticsNode().boundsInRoot
      val rightAutoBounds =
        composeTestRule.onNodeWithTag("right_col_auto").fetchSemanticsNode().boundsInRoot
      assertThat(leftAutoBounds.width / density).isWithin(1.5f).of(36f)
      assertThat(leftAutoBounds.height / density).isWithin(1.5f).of(120f)
      assertThat(rightAutoBounds.height / density).isWithin(1.5f).of(120f)
      assertThat(spineAutoBounds.width / density).isWithin(1.5f).of(2f)
      assertThat(spineAutoBounds.height / density).isWithin(1.5f).of(84f)

      // Verify Case 2 (explicit-width left column)
      val leftExplicitBounds =
        composeTestRule.onNodeWithTag("left_col_explicit").fetchSemanticsNode().boundsInRoot
      val spineExplicitBounds =
        composeTestRule.onNodeWithTag("spine_explicit").fetchSemanticsNode().boundsInRoot
      val rightExplicitBounds =
        composeTestRule.onNodeWithTag("right_col_explicit").fetchSemanticsNode().boundsInRoot
      assertThat(leftExplicitBounds.width / density).isWithin(1.5f).of(40f)
      assertThat(leftExplicitBounds.height / density).isWithin(1.5f).of(120f)
      assertThat(rightExplicitBounds.height / density).isWithin(1.5f).of(120f)
      assertThat(spineExplicitBounds.width / density).isWithin(1.5f).of(2f)
      assertThat(spineExplicitBounds.height / density).isWithin(1.5f).of(84f)
    } finally {
      vp.close()
      store.close()
    }
  }

  @Test
  fun testDynamicAttributedCommandRunExposesAccessibilityAction() {
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      stateStore.setState("bio", """{"t":"Hello @alice","r":[{"s":6,"l":6,"cmd":"tap_alice"}]}""")
      val root =
        uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { stack ->
          stack.addChildren(
            uiNode("attr_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { text ->
              text.addStateBindings(
                com.google.aetherux.protocol.StateBinding.newBuilder()
                  .setKey("__ae_attributed")
                  .setAst(identExpr("bio"))
              )
            }
          )
        }
      applyTestScreen(viewportState, stateStore, root)
      val vp = viewportState.getRawHandleOrZero()
      val node = com.google.aetherux.render.upbFindById(vp, "attr_text")
      assertThat(node.textValue(vp)).isEqualTo("Hello @alice")
      val spans = node.packedTextSpans(vp)
      assertThat(spans).isNotNull()
      assertThat(com.google.aetherux.render.packedSpansHaveActions(spans!!)).isTrue()
      val labels =
        com.google.aetherux.render.FlatNodeActions.runActionLabels(
          vp,
          node.handle,
          node.textValue(vp),
        )
      assertThat(labels).containsExactly(0 to "@alice")
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun testHostLayoutReplacementRemountsAndUpdatesLocalizedScreenText() {
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      fun buildLocalizedResponse(greetingTag: String, lfh: String): ByteArray {
        val root =
          uiNode("scroll_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
            sv.setLfh(lfh)
            sv.addChildren(
              uiNode("greeting_node", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { box ->
                box.setTestId(greetingTag)
              }
            )
          }
        val screen = com.google.aetherux.protocol.UIScreen.newBuilder().setRoot(root).build()
        return com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(screen))
          )
          .build()
          .toByteArray()
      }

      applySerializedLayout(
        buildLocalizedResponse("greeting_en", "lfh_en"),
        viewportState,
        stateStore,
      )
      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithTag("greeting_en").assertExists()

      composeTestRule.runOnIdle {
        applySerializedLayout(
          buildLocalizedResponse("greeting_es", "lfh_es"),
          viewportState,
          stateStore,
        )
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithTag("greeting_es").assertExists()
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }
}
