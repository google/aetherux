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

import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.LayoutBoundsProbe
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.child
import com.google.aetherux.render.upbRoot
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import java.util.Base64
import java.util.Locale
import kotlin.math.abs
import kotlin.math.max
import org.json.JSONObject
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Raster parity of the Compose renderer, the Android counterpart of `RenderParityTest.swift`.
 *
 * Every screen is rendered into a `360x640` dp canvas at mdpi (1 px per dp) with animations off,
 * then reduced to an **RGBA fingerprint**: the average R, G, B and A of each 10x10 px cell, a 36x64
 * grid of 4 bytes per cell, row-major. It is coarse on purpose: it catches anything that moves,
 * resizes, recolours (including tint, alpha and theme-token regressions, which a luminance grid
 * misses), shows or hides a region, and ignores sub-cell antialiasing and glyph rasterisation
 * noise.
 *
 * Gates:
 * - **Golden routes** match `test/raster_fingerprints.json` (Android's own renderer, so the strict
 *   same-platform tolerance applies: [MAX_MEAN_ABS_DIFF], [CHANGED_CELL_THRESHOLD],
 *   [MAX_CHANGED_CELL_FRACTION]). Every route is rendered twice; a route that is not deterministic
 *   fails on its own.
 * - **LTR vs RTL**: the unpinned content stack of `rtl_layout_parity` and every logical-property
 *   zoo case must render differently under `rtl` than under `ltr`, and golden routes must mirror
 *   under the `ar-XB` pseudo-locale with `sys.dir = rtl` (at least [MIN_RTL_CHANGED_FRACTION] of
 *   the cells), so a regression that stops logical edges or row order from mirroring fails.
 * - **Visual Style Zoo** (`conformance/testdata/visual_style_zoo_corpus.json`, text-free): every
 *   case matches the shared golden `visual_style_zoo_rgba.json`, which the iOS test compares
 *   against as well (with the cross-platform tolerance documented there).
 * - **Flat canvas vs native tree**: the zoo and the golden routes render the same with
 *   `flatCanvasLists` + `fastText` as with the native Compose tree: at least
 *   [MIN_FLAT_SIMILAR_FRACTION] of the cells within [MAX_FLAT_CELL_DELTA]/255 on every channel. The
 *   test asserts the flat canvas actually drew the zoo lists, so the comparison is not vacuous.
 *
 * Regenerating (only when a visual change is intended): run with
 * `--test_env=AETHER_UPDATE_RASTER_FINGERPRINTS=1` (route fingerprints) or
 * `--test_env=AETHER_UPDATE_VISUAL_ZOO_GOLDEN=1` (the shared zoo golden). The test then writes
 * `raster_fingerprints.json` / `visual_style_zoo_rgba.json` to its undeclared outputs and prints
 * `RASTER_FINGERPRINT_ANDROID <route> <hex>` / `VISUAL_ZOO_RGBA <case> <hex>` lines (also printed
 * for any mismatch); copy them into the checked-in files.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
// The window is taller than the 360x640 dp canvas so status and navigation bars never clip it.
@Config(sdk = [35], qualifiers = "w360dp-h800dp-mdpi")
class RenderParityTest {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private class MountSpec(
    val runId: Int,
    val rootId: String,
    val viewportState: AetherHostState,
    val stateStore: StateStore,
    val whiteSurface: Boolean = false,
  )

  /** Result of comparing two fingerprints. */
  private class Comparison(
    val meanAbsDiff: Double,
    val changedCellFraction: Double,
    val similarCellFraction: Double,
    val maxCellDelta: Int,
  ) {
    val matches: Boolean
      get() = meanAbsDiff <= MAX_MEAN_ABS_DIFF && changedCellFraction <= MAX_CHANGED_CELL_FRACTION

    val summary: String
      get() =
        String.format(
          Locale.US,
          "mean |d| %.2f, changed cells %.2f%%, cells within %d/255 %.2f%%, max cell delta %d",
          meanAbsDiff,
          changedCellFraction * 100,
          MAX_FLAT_CELL_DELTA,
          similarCellFraction * 100,
          maxCellDelta,
        )
  }

  /**
   * One zoo case. [screen] links it on every call: linking loads the process-wide style table, and
   * a golden route loads its own, so a screen is linked right before it is mounted.
   */
  private class ZooCase(val id: String, val dir: String, private val raw: ByteArray) {
    val screen: ByteArray
      get() = TestLinker.linked(raw)
  }

  private val activeMount = mutableStateOf<MountSpec?>(null)
  private var runCounter = 0
  private var hostInitialized = false

  @Before
  fun disableAnimations() {
    Settings.Global.putFloat(
      composeTestRule.activity.contentResolver,
      Settings.Global.ANIMATOR_DURATION_SCALE,
      0f,
    )
    composeTestRule.runOnUiThread { composeTestRule.activity.actionBar?.hide() }
  }

  private fun ensureHost() {
    if (hostInitialized) return
    hostInitialized = true
    composeTestRule.setContent {
      val spec = activeMount.value
      if (spec != null) {
        key(spec.runId) {
          // As AetherHost does, `sys.dir` sets the root layout direction.
          val dir =
            if (spec.stateStore.getState("sys.dir")?.trim()?.lowercase() == "rtl") {
              LayoutDirection.Rtl
            } else {
              LayoutDirection.Ltr
            }
          CompositionLocalProvider(
            LocalViewportState provides spec.viewportState,
            LocalViewportHandle provides spec.viewportState.getRawHandleOrZero(),
            LocalLayoutDirection provides dir,
          ) {
            Theme {
              val boxModifier =
                Modifier.wrapContentSize(align = Alignment.TopStart, unbounded = true)
                  .size(width = 360.dp, height = 640.dp)
                  .let { if (spec.whiteSurface) it.background(Color.White) else it }
                  .testTag(CANVAS_TAG)
              Box(modifier = boxModifier, contentAlignment = Alignment.TopStart) {
                RenderComposeNode(
                  nodeId = spec.rootId,
                  viewportState = spec.viewportState,
                  stateStore = spec.stateStore,
                )
              }
            }
          }
        }
      }
    }
    composeTestRule.waitForIdle()
  }

  /**
   * Mounts [screen] with [state] written first, renders it, and returns its RGBA fingerprint.
   * [flatHosts], if given, gets the number of flat canvas hosts that drew a scene.
   */
  private fun fingerprint(
    screen: ByteArray,
    state: Map<String, String> = emptyMap(),
    firstChild: Boolean = false,
    whiteSurface: Boolean = false,
    pixels: ((IntArray) -> Unit)? = null,
    flatHosts: ((Int) -> Unit)? = null,
  ): ByteArray {
    ensureHost()
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val viewportId = ScrollRegistry.idFor(viewportState)
    val scrollState = ScrollState(0)
    LayoutBoundsProbe.clear()
    try {
      ScrollRegistry.registerScrollState(viewportId, scrollState)
      stateStore.setState("sys.viewportWidth", "360")
      stateStore.setState("sys.viewportHeight", "640")
      applySerializedLayout(screen, viewportState, stateStore)
      for ((k, v) in state) stateStore.setState(k, v)
      val vp = viewportState.getRawHandleOrZero()
      val rootId =
        if (firstChild) {
          upbRoot(vp).child(vp, 0).id(vp)
        } else {
          viewportState.getRootNodeId()!!
        }
      assertWithMessage("mounted node has an id").that(rootId).isNotEmpty()
      runCounter += 1
      val spec = MountSpec(runCounter, rootId, viewportState, stateStore, whiteSurface)
      composeTestRule.runOnUiThread { activeMount.value = spec }
      composeTestRule.waitForIdle()
      composeTestRule.mainClock.advanceTimeBy(SETTLE_MS)
      composeTestRule.waitForIdle()
      val bitmap = composeTestRule.onNodeWithTag(CANVAS_TAG).captureToImage().asAndroidBitmap()
      assertThat(bitmap.width).isEqualTo(WIDTH)
      assertThat(bitmap.height).isEqualTo(HEIGHT)
      val argb = IntArray(WIDTH * HEIGHT)
      bitmap.getPixels(argb, 0, WIDTH, 0, 0, WIDTH, HEIGHT)
      pixels?.invoke(argb)
      if (flatHosts != null) {
        var n = 0
        composeTestRule.runOnUiThread { n = LayoutBoundsProbe.attachedFlatHostCount(vp) }
        flatHosts(n)
      }
      composeTestRule.runOnUiThread { activeMount.value = null }
      composeTestRule.waitForIdle()
      return rgbaGrid(argb)
    } finally {
      LayoutBoundsProbe.clear()
      ScrollRegistry.unregisterScrollState(viewportId, scrollState)
      ScrollRegistry.clear(viewportId)
      viewportState.close()
      stateStore.close()
    }
  }

  /**
   * Runs [block] with `flatCanvasLists` = [flat] and `fastText` = [fastText], then restores them.
   */
  private fun <T> withFlags(flat: Boolean, fastText: Boolean, block: () -> T): T {
    val prevFlat = PerfFlags.flatCanvasLists
    val prevFast = PerfFlags.fastText
    val prevProbe = LayoutBoundsProbe.enabled
    PerfFlags.flatCanvasLists = flat
    PerfFlags.fastText = fastText
    LayoutBoundsProbe.enabled = true
    try {
      return block()
    } finally {
      PerfFlags.flatCanvasLists = prevFlat
      PerfFlags.fastText = prevFast
      LayoutBoundsProbe.enabled = prevProbe
    }
  }

  @Test
  fun goldenRoutesMatchRasterFingerprints() {
    val update = System.getenv("AETHER_UPDATE_RASTER_FINGERPRINTS") == "1"
    val fixture = JSONObject(readFixture(ROUTE_FINGERPRINTS).readText())
    val expected = fixture.optJSONObject("routes") ?: JSONObject()
    val fresh = JSONObject()
    val failures = mutableListOf<String>()
    val report =
      mutableListOf("", "=== ANDROID RENDER PARITY (vs test/raster_fingerprints.json) ===")
    for ((name, suffix) in goldenRoutes()) {
      val screen = TestLinker.goldenRoute(suffix)
      val first = fingerprint(screen)
      val second = fingerprint(screen)
      val self = compare(first, second)
      if (!self.matches) failures.add("$name does not render deterministically (${self.summary})")
      fresh.put(name, hex(first))
      val want = expected.optString(name, "")
      if (want.isEmpty()) {
        println("RASTER_FINGERPRINT_ANDROID $name ${hex(first)}")
        if (!update) failures.add("no fingerprint for $name; see RASTER_FINGERPRINT_ANDROID")
        continue
      }
      val c = compare(unhex(want), first)
      report.add("$name: ${c.summary} | self: ${self.summary}")
      if (!c.matches) {
        println("RASTER_FINGERPRINT_ANDROID $name ${hex(first)}")
        if (!update) failures.add("$name no longer matches its raster fingerprint (${c.summary})")
      }
    }
    println(report.joinToString("\n"))
    if (update) {
      writeOutput(ROUTE_FINGERPRINTS_OUT, fingerprintFile(fresh, "routes"))
      // Fails in update mode so the run keeps its log and outputs.
      failures.add("AETHER_UPDATE_RASTER_FINGERPRINTS=1: wrote raster_fingerprints.json")
    }
    assertThat(fresh.length()).isEqualTo(20)
    assertWithMessage(failures.joinToString("\n")).that(failures).isEmpty()
  }

  /**
   * Cross-platform golden-route raster reference (`conformance/testdata/golden_routes_rgba.json`),
   * rendered with the shared hermetic test fonts
   * (`compilers/jsx/native/testfonts/tokens.android.pb`
   * + `core:hermetic_test_fonts`) on an opaque `#FFFFFF` `360x640` canvas so iOS, Flutter, and
   *   Windows can compare all 20 golden routes against a single hermetic reference.
   */
  @Test
  fun goldenRoutesMatchSharedCrossPlatformReference() {
    val update = System.getenv("AETHER_UPDATE_GOLDEN_ROUTES_RGBA") == "1"
    val fixture = JSONObject(readFixture(CROSS_PLATFORM_ROUTES_GOLDEN).readText())
    val expected = fixture.optJSONObject("routes") ?: JSONObject()
    val fresh = JSONObject()
    val failures = mutableListOf<String>()
    val prevResolver = com.google.aetherux.render.Fonts.fontFileResolver
    try {
      com.google.aetherux.render.Fonts.fontFileResolver = { src -> findFixture(src) }
      com.google.aetherux.render.TokenResolver.loadBundle(
        readFixture(HERMETIC_TEST_TOKENS).readBytes()
      )
      assertWithMessage("the test fonts' default sans family")
        .that(com.google.aetherux.render.Fonts.family("Aether Test Sans"))
        .isNotNull()
      for ((name, suffix) in goldenRoutes()) {
        val screen = TestLinker.goldenRoute(suffix)
        val first = fingerprint(screen, whiteSurface = true)
        val second = fingerprint(screen, whiteSurface = true)
        val self = compare(first, second)
        if (!self.matches) {
          failures.add("$name does not render deterministically (${self.summary})")
        }
        fresh.put(name, hex(first))
        val want = expected.optString(name, "")
        if (want.isEmpty()) {
          println("GOLDEN_ROUTES_RGBA $name ${hex(first)}")
          if (!update) failures.add("no cross-platform golden for $name; see GOLDEN_ROUTES_RGBA")
          continue
        }
        val c = compare(unhex(want), first)
        if (!c.matches) {
          println("GOLDEN_ROUTES_RGBA $name ${hex(first)}")
          if (!update) {
            failures.add("$name no longer matches golden_routes_rgba.json (${c.summary})")
          }
        }
      }
    } finally {
      com.google.aetherux.render.Fonts.fontFileResolver = prevResolver
      com.google.aetherux.render.TokenResolver.loadBundle(ByteArray(0))
    }
    if (update) {
      val outObj =
        JSONObject(fingerprintFile(fresh, "routes"))
          .put("source", "android_robolectric_native_mdpi_hermetic_test_fonts")
          .put("platform_floors", fixture.optJSONObject("platform_floors") ?: JSONObject())
      writeOutput(CROSS_PLATFORM_ROUTES_GOLDEN_OUT, outObj.toString(1))
      failures.add("AETHER_UPDATE_GOLDEN_ROUTES_RGBA=1: wrote golden_routes_rgba.json")
    }
    assertThat(fresh.length()).isEqualTo(20)
    assertWithMessage(failures.joinToString("\n")).that(failures).isEmpty()
  }

  /**
   * `style_effects_parity`: CSS `z-index` orders siblings. In the track, DOM order A, B, C with z
   * 2, -1, 1 paints B, C, A; among in-flow siblings the raised first box stays above the second.
   * Probes are placed relative to each fixture box, found by its unique color.
   */
  @Test
  fun styleEffectsParityStacksSiblingsByZIndex() {
    var argb = IntArray(0)
    fingerprint(TestLinker.goldenRoute(FX_FIXTURE), pixels = { argb = it })
    val scale = WIDTH / 360f
    fun origin(rgb: Int): Pair<Int, Int> {
      var minX = Int.MAX_VALUE
      var minY = Int.MAX_VALUE
      for (i in argb.indices) {
        if ((argb[i] and 0xFFFFFF) == rgb) {
          minX = minOf(minX, i % WIDTH)
          minY = minOf(minY, i / WIDTH)
        }
      }
      assertWithMessage("no #%06X pixel in style_effects_parity".format(rgb))
        .that(minX)
        .isLessThan(Int.MAX_VALUE)
      return minX to minY
    }
    fun near(expected: Int, actual: Int): Boolean {
      val dr = kotlin.math.abs(((expected shr 16) and 0xFF) - ((actual shr 16) and 0xFF))
      val dg = kotlin.math.abs(((expected shr 8) and 0xFF) - ((actual shr 8) and 0xFF))
      val db = kotlin.math.abs((expected and 0xFF) - (actual and 0xFF))
      return dr + dg + db <= 24
    }
    fun probe(from: Pair<Int, Int>, dx: Float, dy: Float): Int {
      val x = from.first + (dx * scale).toInt()
      val y = from.second + (dy * scale).toInt()
      return argb[y * WIDTH + x]
    }
    val track = origin(0xE2E8F0)
    val checks =
      listOf(
        Triple(probe(track, 120f, 50f), 0xDC2626, "A (z 2) over B (z -1)"),
        Triple(probe(track, 200f, 70f), 0x16A34A, "C (z 1) over B (z -1)"),
        Triple(probe(track, 120f, 95f), 0x2563EB, "B above its parent's background"),
      )
    val flow = origin(0x7C3AED)
    val flowChecks =
      listOf(
        Triple(probe(flow, 100f, 20f), 0x7C3AED, "raised in-flow box over its later sibling"),
        Triple(probe(flow, 160f, 20f), 0xF59E0B, "later sibling outside the overlap"),
      )
    for ((actual, expected, what) in checks + flowChecks) {
      assertWithMessage("$what: expected #%06X, got #%06X".format(expected, actual and 0xFFFFFF))
        .that(near(expected, actual))
        .isTrue()
    }
  }

  /**
   * `style_effects_parity`: inset box shadows shade the inner edge (and a spread-only one draws a
   * solid ring), and `background-size` repeats the gradient. The stripes box (`#0EA5E9`, found by
   * color) anchors the row of tiles; the other boxes sit at their fixed 104dp + 12dp pitch.
   */
  @Test
  fun styleEffectsParityDrawsInsetShadowsAndTiles() {
    var argb = IntArray(0)
    fingerprint(TestLinker.goldenRoute(FX_FIXTURE), pixels = { argb = it })
    val scale = WIDTH / 360f
    var sx = Int.MAX_VALUE
    var sy = Int.MAX_VALUE
    for (i in argb.indices) {
      if ((argb[i] and 0xFFFFFF) == 0x0EA5E9) {
        sx = minOf(sx, i % WIDTH)
        sy = minOf(sy, i / WIDTH)
      }
    }
    assertWithMessage("no stripes in style_effects_parity").that(sx).isLessThan(Int.MAX_VALUE)
    fun px(x: Float, y: Float): Int =
      argb[(sy + (y * scale).toInt()) * WIDTH + sx + (x * scale).toInt()]
    fun luma(c: Int) =
      (((c shr 16) and 0xFF) * 299 + ((c shr 8) and 0xFF) * 587 + (c and 0xFF) * 114) / 1000
    fun near(expected: Int, actual: Int): Boolean =
      kotlin.math.abs(((expected shr 16) and 0xFF) - ((actual shr 16) and 0xFF)) +
        kotlin.math.abs(((expected shr 8) and 0xFF) - ((actual shr 8) and 0xFF)) +
        kotlin.math.abs((expected and 0xFF) - (actual and 0xFF)) <= 24
    val pitch = 116f
    val insetRowY = -68f
    // Recessed field (`inset 0 3px 6px`), left of the card above the stripes.
    val fieldEdge = luma(px(-pitch + 52f, insetRowY + 1f))
    val fieldCenter = luma(px(-pitch + 52f, insetRowY + 40f))
    assertWithMessage("field center stays white ($fieldCenter)").that(fieldCenter).isAtLeast(245)
    assertWithMessage("field top inner edge is shaded ($fieldEdge vs $fieldCenter)")
      .that(fieldEdge)
      .isLessThan(fieldCenter - 25)
    // Spread-only ring: a solid band of the shadow color, the light interior inside it.
    val ringBand = px(pitch + 52f, insetRowY + 1.5f)
    val ringInside = px(pitch + 52f, insetRowY + 20f)
    assertWithMessage("ring band #%06X".format(ringBand and 0xFFFFFF))
      .that(near(0x2563EB, ringBand))
      .isTrue()
    assertWithMessage("ring interior #%06X".format(ringInside and 0xFFFFFF))
      .that(near(0xEFF6FF, ringInside))
      .isTrue()
    // 20dp stripes repeat; 16dp dots repeat.
    assertWithMessage("stripe 0 light half").that(near(0xE0F2FE, px(15f, 40f))).isTrue()
    assertWithMessage("stripe 1 blue half").that(near(0x0EA5E9, px(25f, 40f))).isTrue()
    assertWithMessage("dot at tile (0,0)").that(near(0x64748B, px(-pitch + 8f, 8f))).isTrue()
    assertWithMessage("dot at tile (2,3)").that(near(0x64748B, px(-pitch + 40f, 56f))).isTrue()
    assertWithMessage("between dots").that(near(0xFFFFFF, px(-pitch + 16f, 16f))).isTrue()
  }

  /**
   * Mirrors iOS `testRtlLayoutParityFlipsLogicalAndPreservesPhysical`: mounts the unpinned content
   * stack child (`#node_2`) of `rtl_layout_parity.pb` under `sys.dir = rtl` and `sys.dir = ltr` and
   * verifies that both render deterministically and differ across at least
   * [MIN_RTL_CHANGED_FRACTION] of cells.
   */
  @Test
  fun rtlLayoutParityFlipsLogicalAndPreservesPhysical() {
    val screen = TestLinker.goldenRoute(RTL_FIXTURE)
    val rtlState = mapOf("sys.dir" to "rtl")
    val ltrState = mapOf("sys.dir" to "ltr")
    val rtlFirst = fingerprint(screen, rtlState, firstChild = true)
    val rtlSecond = fingerprint(screen, rtlState, firstChild = true)
    assertWithMessage("RTL render must be deterministic")
      .that(compare(rtlFirst, rtlSecond).matches)
      .isTrue()
    val ltrFirst = fingerprint(screen, ltrState, firstChild = true)
    val ltrSecond = fingerprint(screen, ltrState, firstChild = true)
    assertWithMessage("LTR render must be deterministic")
      .that(compare(ltrFirst, ltrSecond).matches)
      .isTrue()
    val rtlVsLtr = compare(rtlFirst, ltrFirst)
    println("RTL vs LTR parity diff: ${rtlVsLtr.summary}")
    assertWithMessage("RTL and LTR renders of rtl_layout_parity content stack must differ")
      .that(rtlVsLtr.changedCellFraction)
      .isAtLeast(MIN_RTL_CHANGED_FRACTION)
  }

  /**
   * Every golden route mounted in the `ar-XB` pseudo-locale under RTL renders deterministically.
   */
  @Test
  fun wholeAppArXbRendersDeterministically() {
    val rtlState = mapOf("sys.locale" to "ar-XB", "sys.dir" to "rtl")
    var differing = 0
    for ((name, suffix) in goldenRoutes()) {
      val screen = TestLinker.goldenRoute(suffix)
      val first = fingerprint(screen, rtlState)
      val self = compare(first, fingerprint(screen, rtlState))
      assertWithMessage("$name under ar-XB (${self.summary})").that(self.matches).isTrue()
      if (compare(first, fingerprint(screen)).changedCellFraction >= MIN_RTL_CHANGED_FRACTION) {
        differing += 1
      }
    }
    println("AR_XB routes mirrored: $differing")
    // Most routes mirror visibly under RTL; a renderer that ignores `sys.dir` mirrors none.
    assertThat(differing).isAtLeast(MIN_ROUTES_MIRRORED_UNDER_RTL)
  }

  @Test
  fun visualStyleZooMatchesSharedGolden() {
    val update = System.getenv("AETHER_UPDATE_VISUAL_ZOO_GOLDEN") == "1"
    val golden =
      JSONObject(readFixture(ZOO_GOLDEN).readText()).optJSONObject("cases") ?: JSONObject()
    val fresh = JSONObject()
    val failures = mutableListOf<String>()
    val prints = zooCases()
    for (case in prints) {
      val state = mapOf("sys.dir" to case.dir)
      val first = fingerprint(case.screen, state)
      val self = compare(first, fingerprint(case.screen, state))
      if (!self.matches) {
        failures.add("${case.id} does not render deterministically (${self.summary})")
      }
      fresh.put(case.id, hex(first))
      val want = golden.optString(case.id, "")
      val c = if (want.isEmpty()) null else compare(unhex(want), first)
      println("ZOO ${case.id}: ${c?.summary ?: "no golden"}")
      if (c == null || !c.matches) {
        println("VISUAL_ZOO_RGBA ${case.id} ${hex(first)}")
        if (!update) {
          failures.add("${case.id} does not match visual_style_zoo_rgba.json (${c?.summary})")
        }
      }
    }
    // Logical properties mirror: each LTR case and its RTL twin differ.
    for (ltr in prints.filter { it.id.endsWith("_ltr") }) {
      val rtlId = ltr.id.removeSuffix("_ltr") + "_rtl"
      val a = unhex(fresh.getString(ltr.id))
      val b = unhex(fresh.getString(rtlId))
      val d = compare(a, b)
      if (d.changedCellFraction < MIN_RTL_CHANGED_FRACTION) {
        failures.add(
          "${ltr.id} and $rtlId render alike (${d.summary}); logical styles did not mirror"
        )
      }
    }
    if (update) {
      writeOutput(ZOO_GOLDEN_OUT, zooGoldenFile(fresh))
      failures.add("AETHER_UPDATE_VISUAL_ZOO_GOLDEN=1: wrote visual_style_zoo_rgba.json")
    }
    assertThat(prints.size).isAtLeast(24)
    assertWithMessage(failures.joinToString("\n")).that(failures).isEmpty()
  }

  /**
   * The flat canvas list path draws what the native Compose tree draws, for every zoo case and
   * golden route, in two comparisons:
   * - **flat**: `flatCanvasLists` off vs on with `fastText` on in both, so only the flat canvas
   *   differs (it always draws text with FastText);
   * - **fast_path** (plan WS5.3 as written): `flatCanvasLists` + `fastText` both off vs both on,
   *   which also compares FastText against the platform text stack.
   *
   * Each must reach [MIN_FLAT_SIMILAR_FRACTION] of the cells within [MAX_FLAT_CELL_DELTA]/255.
   * Known divergences are listed in `conformance/testdata/flat_canvas_render_allowlist.json` as
   * `android/<comparison>/<screen>` with the similarity they must not fall below and a reason; an
   * entry that reaches the threshold fails, so the list only shrinks.
   */
  @Test
  fun testFlatCanvasMatchesNativeTreeRender() {
    val allowlist = JSONObject(readFixture(FLAT_ALLOWLIST).readText()).getJSONObject("divergences")
    val failures = mutableListOf<String>()
    val seen = mutableSetOf<String>()
    var flatDrawnCases = 0
    // Screens are (re)linked right before each mount: see [ZooCase].
    val screens: List<Triple<String, () -> ByteArray, Map<String, String>>> =
      zooCases().map { z -> Triple("zoo:${z.id}", { z.screen }, mapOf("sys.dir" to z.dir)) } +
        goldenRoutes().map { (name, suffix) ->
          Triple("route:$name", { TestLinker.goldenRoute(suffix) }, emptyMap<String, String>())
        }
    fun check(comparison: String, name: String, native: ByteArray, flat: ByteArray) {
      val c = compare(native, flat)
      val key = "android/$comparison/$name"
      println("FLAT_VS_NATIVE $key ${c.summary}")
      val entry = allowlist.optJSONObject(key)
      if (entry != null) seen.add(key)
      if (c.similarCellFraction >= MIN_FLAT_SIMILAR_FRACTION) {
        if (entry != null) {
          failures.add("$key now matches (${c.summary}); delete its allowlist entry")
        }
        return
      }
      println("FLAT_DIFF_RGBA $key ${hex(native)} ${hex(flat)}")
      val floor = entry?.optDouble("min_similar", 1.0) ?: 1.0
      if (entry == null) {
        failures.add("$key: flat canvas differs from the native tree (${c.summary})")
      } else if (c.similarCellFraction < floor - SIMILARITY_SLACK) {
        failures.add("$key regressed below its allowlisted similarity $floor (${c.summary})")
      }
    }
    for ((name, screen, state) in screens) {
      val standard = withFlags(flat = false, fastText = false) { fingerprint(screen(), state) }
      val fastTextNative = withFlags(flat = false, fastText = true) { fingerprint(screen(), state) }
      var hosts = 0
      val flat =
        withFlags(flat = true, fastText = true) { fingerprint(screen(), state) { hosts = it } }
      println("FLAT_HOSTS $name $hosts")
      if (hosts > 0) flatDrawnCases += 1
      check("flat", name, fastTextNative, flat)
      check("fast_path", name, standard, flat)
    }
    for (key in allowlist.keys().asSequence().filter { it.startsWith("android/") }) {
      if (key !in seen) failures.add("$key names no screen; delete it")
    }
    assertWithMessage("the flat canvas drew too few screens; the comparison would be vacuous")
      .that(flatDrawnCases)
      .isAtLeast(MIN_FLAT_DRAWN_CASES)
    assertWithMessage(failures.joinToString("\n")).that(failures).isEmpty()
  }

  // ---------------------------------------------------------------------------------------------
  // Helpers
  // ---------------------------------------------------------------------------------------------

  /**
   * `(route_name, compiled .pb suffix)` of the 18 golden routes plus the RTL and style-effects
   * parity fixtures.
   */
  private fun goldenRoutes(): List<Pair<String, String>> {
    val routes = JSONObject(readFixture(FLEX_CORPUS).readText()).getJSONArray("golden_routes")
    val out =
      (0 until routes.length()).map {
        val r = routes.getJSONObject(it)
        r.getString("route_name") to r.getString("suffix")
      }
    return out + ("rtl_layout_parity" to RTL_FIXTURE) + ("style_effects_parity" to FX_FIXTURE)
  }

  private fun zooCases(): List<ZooCase> {
    val cases = JSONObject(readFixture(ZOO_CORPUS).readText()).getJSONArray("cases")
    return (0 until cases.length()).map {
      val c = cases.getJSONObject(it)
      ZooCase(
        c.getString("id"),
        c.getString("dir"),
        Base64.getDecoder().decode(c.getString("screen_pb_base64")),
      )
    }
  }

  private fun fingerprintFile(entries: JSONObject, key: String): String =
    JSONObject()
      .put("version", 2)
      .put("grid", org.json.JSONArray(listOf(GRID_W, GRID_H)))
      .put("cell", CELL)
      .put("channels", "rgba")
      .put(key, entries)
      .toString(1)

  private fun zooGoldenFile(entries: JSONObject): String =
    JSONObject(fingerprintFile(entries, "cases"))
      .put("source", "android_robolectric_native_mdpi")
      .toString(1)

  private fun writeOutput(name: String, text: String) {
    System.getenv("TEST_UNDECLARED_OUTPUTS_DIR")?.let { File(it, name).writeText(text) }
  }

  companion object {
    private const val WIDTH = 360
    private const val HEIGHT = 640
    private const val CELL = 10
    private const val CANVAS_TAG = "render_parity_canvas"
    private const val GRID_W = WIDTH / CELL
    private const val GRID_H = HEIGHT / CELL
    /** Lets mount-time effects (image placeholders, scroll registration) land before capture. */
    private const val SETTLE_MS = 100L

    /** Same-platform match: mean absolute byte difference over the whole grid. */
    private const val MAX_MEAN_ABS_DIFF = 2.0
    /** A cell whose largest channel difference exceeds this counts as changed. */
    private const val CHANGED_CELL_THRESHOLD = 24
    /** Same-platform match: largest fraction of changed cells. */
    private const val MAX_CHANGED_CELL_FRACTION = 0.015
    /** Flat vs native: a cell is "similar" when every channel is within this (plan WS5.3). */
    private const val MAX_FLAT_CELL_DELTA = 8
    /** Flat vs native: smallest fraction of similar cells (plan WS5.3). */
    private const val MIN_FLAT_SIMILAR_FRACTION = 0.98
    /** Zoo cases the flat canvas must actually draw for the flat-vs-native gate to count. */
    private const val MIN_FLAT_DRAWN_CASES = 20
    /** LTR vs RTL renders of a direction-sensitive screen must differ in this many cells. */
    private const val MIN_RTL_CHANGED_FRACTION = 0.10
    private const val MIN_ROUTES_MIRRORED_UNDER_RTL = 15

    private const val FLEX_CORPUS = "conformance/testdata/flex_layout_corpus.json"
    private const val ZOO_CORPUS = "conformance/testdata/visual_style_zoo_corpus.json"
    private const val ZOO_GOLDEN = "conformance/testdata/visual_style_zoo_rgba.json"
    private const val ZOO_GOLDEN_OUT = "visual_style_zoo_rgba.json"
    private const val FLAT_ALLOWLIST = "conformance/testdata/flat_canvas_render_allowlist.json"
    /**
     * An allowlisted similarity may drift this much (one cell in 2304 is 0.0004) before failing.
     */
    private const val SIMILARITY_SLACK = 0.005
    private const val ROUTE_FINGERPRINTS = "client/android/compose/test/raster_fingerprints.json"
    private const val ROUTE_FINGERPRINTS_OUT = "raster_fingerprints.json"
    private const val CROSS_PLATFORM_ROUTES_GOLDEN = "conformance/testdata/golden_routes_rgba.json"
    private const val CROSS_PLATFORM_ROUTES_GOLDEN_OUT = "golden_routes_rgba.json"
    private const val HERMETIC_TEST_TOKENS = "compilers/jsx/native/testfonts/tokens.android.pb"
    private const val RTL_FIXTURE =
      "compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb"
    private const val FX_FIXTURE =
      "compilers/jsx/testdata/golden/aetherux/jsx/style_effects_parity.pb"

    /** Averages [argb] over [CELL]x[CELL] blocks: R, G, B, A per cell, row-major. */
    private fun rgbaGrid(argb: IntArray): ByteArray {
      val out = ByteArray(GRID_W * GRID_H * 4)
      for (gy in 0 until GRID_H) {
        for (gx in 0 until GRID_W) {
          var r = 0
          var g = 0
          var b = 0
          var a = 0
          for (y in gy * CELL until (gy + 1) * CELL) {
            for (x in gx * CELL until (gx + 1) * CELL) {
              val p = argb[y * WIDTH + x]
              a += (p ushr 24) and 0xFF
              r += (p ushr 16) and 0xFF
              g += (p ushr 8) and 0xFF
              b += p and 0xFF
            }
          }
          val n = CELL * CELL
          val o = (gy * GRID_W + gx) * 4
          out[o] = (r / n).toByte()
          out[o + 1] = (g / n).toByte()
          out[o + 2] = (b / n).toByte()
          out[o + 3] = (a / n).toByte()
        }
      }
      return out
    }

    private fun compare(expected: ByteArray, actual: ByteArray): Comparison {
      if (expected.size != actual.size || expected.isEmpty()) {
        return Comparison(255.0, 1.0, 0.0, 255)
      }
      var total = 0L
      var changed = 0
      var similar = 0
      var maxDelta = 0
      val cells = expected.size / 4
      for (c in 0 until cells) {
        var cellMax = 0
        for (ch in 0 until 4) {
          val i = c * 4 + ch
          val d = abs((expected[i].toInt() and 0xFF) - (actual[i].toInt() and 0xFF))
          total += d
          cellMax = max(cellMax, d)
        }
        if (cellMax > CHANGED_CELL_THRESHOLD) changed += 1
        if (cellMax <= MAX_FLAT_CELL_DELTA) similar += 1
        maxDelta = max(maxDelta, cellMax)
      }
      return Comparison(
        meanAbsDiff = total.toDouble() / expected.size,
        changedCellFraction = changed.toDouble() / cells,
        similarCellFraction = similar.toDouble() / cells,
        maxCellDelta = maxDelta,
      )
    }

    private fun hex(bytes: ByteArray): String =
      buildString(bytes.size * 2) {
        for (b in bytes) append(String.format("%02x", b.toInt() and 0xFF))
      }

    private fun unhex(s: String): ByteArray =
      ByteArray(s.length / 2) {
        ((Character.digit(s[2 * it], 16) shl 4) or Character.digit(s[2 * it + 1], 16)).toByte()
      }

    /**
     * The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in the runfiles
     * manifest.
     */
    private fun manifestRunfile(rel: String): File? {
      val srcDir = System.getenv("TEST_SRCDIR")
      val manifest =
        listOfNotNull(System.getenv("RUNFILES_DIR"), srcDir)
          .map { File(it, "MANIFEST") }
          .firstOrNull { it.isFile } ?: return null
      manifest.useLines { lines ->
        for (line in lines) {
          val fields = line.split(' ', limit = 2)
          if (fields[0] == rel || fields[0].endsWith("/$rel")) {
            val linked = srcDir?.let { File(it, fields[0]) }
            return linked?.takeIf { it.exists() } ?: fields.getOrNull(1)?.let(::File) ?: linked
          }
        }
      }
      return null
    }

    private fun findFixture(relativeSuffix: String): File? {
      File(relativeSuffix)
        .takeIf { it.exists() }
        ?.let {
          return it
        }
      manifestRunfile(relativeSuffix)
        ?.takeIf { it.exists() }
        ?.let {
          return it
        }
      val srcDir = System.getenv("TEST_SRCDIR") ?: return null
      val normalized = relativeSuffix.replace('\\', '/')
      return File(srcDir).walkTopDown().firstOrNull {
        it.isFile && it.path.replace('\\', '/').endsWith(normalized)
      }
    }

    private fun readFixture(relativeSuffix: String): File {
      val f = findFixture(relativeSuffix)
      assertWithMessage("$relativeSuffix not found in runfiles").that(f).isNotNull()
      return f!!
    }

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }
}
