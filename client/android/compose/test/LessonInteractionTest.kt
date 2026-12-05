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
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.SemanticsNodeInteractionCollection
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.filter
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.ResolvedRoute
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applyResolvedRoute
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.Collections
import org.junit.After
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLooper

/**
 * End-to-end interaction tests over the real compiled aetherux lessons, the Android counterpart of
 * the Flutter SDK's `route_interaction_test.dart`.
 *
 * Each test mounts a lesson's compiled route in a [AetherHost] and drives it the way a user would
 * -- taps, typing, the keyboard's action key, drags -- through Compose's pointer input and text
 * input, then asserts what the screen shows. A fake HTTP layer serves
 * `apps/aetherux/src/resources/` for resource fetches and server actions (as the dev server does)
 * and the other compiled lessons for navigations, trusted as the app's own server's routes are.
 * Mid-flow screenshots are written to `TEST_UNDECLARED_OUTPUTS_DIR` as `aetherux_flow_<name>.png`,
 * named like the Flutter ones so the two can be compared side by side.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w430dp-h932dp-xhdpi")
class LessonInteractionTest {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private lateinit var stateStore: StateStore
  private lateinit var viewportState: AetherHostState
  private val activePath = mutableStateOf("")

  /** Every request path the fake server answered, in order (`GET /x` or `POST /x`). */
  private val requests: MutableList<String> = Collections.synchronizedList(mutableListOf())
  private var savedFactory: ((URL) -> HttpURLConnection)? = null
  private var savedRouteFactory: ((URL) -> HttpURLConnection)? = null
  private var savedBaseUrl: String? = null

  @Before
  fun setUp() {
    // Loads the style table every compiled route links into.
    TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb")
    savedFactory = urlConnectionFactory
    savedRouteFactory = RouteResolver.connectionFactory
    savedBaseUrl = RuntimeEnv.baseUrl
    urlConnectionFactory = { url -> LessonConnection(url) }
    RouteResolver.connectionFactory = { url -> LessonConnection(url) }
    RuntimeEnv.baseUrl = ORIGIN
  }

  @After
  fun tearDown() {
    if (::viewportState.isInitialized) viewportState.close()
    if (::stateStore.isInitialized) stateStore.close()
    savedFactory?.let { urlConnectionFactory = it }
    savedRouteFactory?.let { RouteResolver.connectionFactory = it }
    RuntimeEnv.baseUrl = savedBaseUrl
  }

  // --- Lessons ----------------------------------------------------------------------------------

  @Test
  fun lesson02_counterTextInputsAndDerivedValidation() {
    open("02_interactive_states")
    assertThat(stateStore.getState("count")).isEqualTo("0")

    tapText("Increment")
    tapText("Increment")
    tapText("Decrement")
    awaitState("count", "1")

    typeInto(0, "Ada", submit = true)
    awaitText("Ada!", "the greeting follows the name")
    assertThat(shows("Stranger")).isFalse()

    typeInto(1, "12", submit = true)
    awaitText("Enter a five-digit ZIP code", "a short ZIP code shows the derived error")
    typeInto(1, "94043", submit = true)
    awaitNoText("Enter a five-digit ZIP code", "the derived error clears for a valid ZIP code")

    typeInto(2, "Ships SDUI on Android.")
    tapText("Increment") // A tap elsewhere commits the multiline field, as a blur does.
    awaitText("Ships SDUI on Android.", "the bio preview follows the field")
    assertThat(shows("No bio provided")).isFalse()
    capture("02_interactive_states")
  }

  @Test
  fun lesson02_headerNextAndPreviousNavigateBetweenLessons() {
    open("02_interactive_states")
    tapText("Next", substring = true)
    awaitText("Lesson 3", "Next opens the following lesson", substring = true)
    assertThat(requests.any { it.endsWith("03_design_tokens_theming.pb") }).isTrue()
    tapText("Previous", substring = true)
    awaitText("Lesson 2: State and user inputs", "Previous returns")
  }

  @Test
  // Tall enough that both feeds are composed (the repeater is lazy).
  @Config(qualifiers = "w430dp-h2600dp-xhdpi")
  fun lesson05_typingFiltersTheClientSideRepeater() {
    open("05_scroll_repeating_feeds")
    val google = "Google Announces Aether UX: A New Approach to SDUI"
    val kotlin = "Understanding Dynamic Layout Loops in UI Frameworks"
    // Each story is in the static feed and in the filtered repeater.
    awaitCount(google, 2)
    awaitCount(kotlin, 2)

    typeInto(0, "kotlin")
    awaitState("searchQuery", "kotlin")
    awaitCount(google, 1, "only the static copy remains")
    awaitCount(kotlin, 2, "the matching story stays")

    typeInto(0, "")
    awaitCount(google, 2, "clearing the filter restores it")
  }

  @Test
  fun lesson09_todoMvcAddCompleteFilterAndDelete() {
    open("09_todomvc")
    awaitText("2 items left", "the seeded list has two active todos")

    typeInto(0, "Write interaction tests", submit = true)
    awaitText("Write interaction tests", "Enter adds the todo")
    awaitText("3 items left", "the counter counts it")
    capture("09_todomvc_added_android")

    // Complete the first todo.
    checkboxes()[0].performScrollTo().performClick()
    awaitText("2 items left", "completing a todo updates the counter")

    tapText("Active")
    awaitNoText("Learn Aether fundamentals", "Active hides completed todos")
    assertThat(shows("Write interaction tests")).isTrue()
    tapText("Completed")
    awaitText("Learn Aether fundamentals", "Completed shows them")
    assertThat(shows("Write interaction tests")).isFalse()
    tapText("All")

    tapText("Clear completed")
    awaitNoText("Learn Aether fundamentals", "Clear completed removes them")
    assertThat(shows("Deploy dev server on Cloudtop")).isFalse()

    // Delete the first remaining row with its trash button.
    composeTestRule
      .onAllNodes(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button))
      .filter(
        SemanticsMatcher("content description 'Delete todo item'") {
          it.config
            .getOrElse(SemanticsProperties.ContentDescription) { emptyList() }
            .contains("Delete todo item")
        }
      )
      .onFirst()
      .performClick()
    settle()
    awaitNoText("Verify hot reload sync", "the trash button deletes its row")
    awaitText("1 item left", "the counter follows")
    capture("09_todomvc_done_android")
  }

  @Test
  fun lesson13_everyFormControlWritesItsState() {
    open("13_component_gallery")

    val switch = toggles(Role.Switch)[0]
    val switchBefore = switch.isOn()
    switch.performScrollTo().performClick()
    settle()
    assertThat(toggles(Role.Switch)[0].isOn()).isEqualTo(!switchBefore)

    val syncBefore = toggles(Role.Checkbox)[0].isOn()
    toggles(Role.Checkbox)[0].performScrollTo().performClick()
    settle()
    assertThat(toggles(Role.Checkbox)[0].isOn()).isEqualTo(!syncBefore)
    val metricsBefore = toggles(Role.Checkbox)[1].isOn()
    tapText("Share anonymous performance metrics")
    assertWithMessage("tapping the label toggles its checkbox")
      .that(toggles(Role.Checkbox)[1].isOn())
      .isEqualTo(!metricsBefore)

    assertThat(stateStore.getState("sliderVolume")).isEqualTo("75")
    val slider =
      composeTestRule
        .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
        .onFirst()
    slider.performScrollTo()
    slider.performTouchInput {
      val y = centerY
      val startX = left + width * 0.75f
      down(Offset(startX, y))
      for (step in 1..10) moveTo(Offset(startX - width * 0.03f * step, y))
      up()
    }
    settle()
    assertWithMessage("dragging the slider moves the volume")
      .that(stateStore.getState("sliderVolume"))
      .isNotEqualTo("75")

    tapText("Monthly")
    awaitState("selectedFrequency", "Monthly")

    // The picker shows its value; tapping it opens the menu of options.
    tapText("Enterprise")
    tapText("Starter", last = true)
    awaitState("selectedPlan", "Starter")

    tapText("Open inspector sheet")
    awaitText("Cluster inspector", "the sheet opens")
    capture("13_component_gallery_sheet_android")
    tapText("Close inspector")
    awaitNoText("Cluster inspector", "the sheet closes")
  }

  @Test
  fun lesson11_anchorLinksScrollToTheirSection() {
    open("11_inpage_navigation")
    val before = scrollOffset()
    tapText("FAQ")
    awaitCondition("the page scrolls (offset ${scrollOffset()}, was $before)") {
      scrollOffset() > before
    }
    val root = composeTestRule.onRoot().fetchSemanticsNode().boundsInRoot
    val heading = textNodes("Frequently asked questions").fetchSemanticsNodes().first()
    assertWithMessage("the FAQ heading is on screen")
      .that(heading.boundsInRoot.top)
      .isAtLeast(root.top)
    assertWithMessage("the FAQ heading is on screen")
      .that(heading.boundsInRoot.top)
      .isLessThan(root.bottom)
    assertWithMessage("anchors stay in-page")
      .that(requests.filter { it.startsWith("GET") && !it.contains("/resources/") })
      .isEmpty()
  }

  @Test
  fun lesson15_resourceMountDeltaAddUpdateDeleteAndReload() {
    open("15_async_resources")
    // Fetched on mount, or hydrated from the entity arena when an earlier screen loaded the set.
    awaitText("Coffee Maker Pro", "the catalog loads on mount")
    awaitText("Wireless Noise-Canceling Earbuds", "every item shows")

    tapText("Add")
    awaitText("Appended Smart Watch Series 5", "the delta's status shows", substring = true)
    awaitText("Smart Watch Series 5", "the appended item shows")

    tapText("Update")
    awaitText("Coffee Maker Pro (20% OFF Sale!)", "the updated title shows")
    awaitText("\$63.99", "the updated price shows")

    tapText("Delete")
    awaitNoText("Wireless Noise-Canceling Earbuds", "the removed item goes")
    capture("15_async_resources_mutated")

    tapText("Reload from server")
    awaitText("Wireless Noise-Canceling Earbuds", "reloading restores the catalog")
    awaitText("Coffee Maker Pro", "with its original title")
  }

  @Test
  fun lesson16_optimisticSaveRollbackOn404AndCrossScreenSync() {
    open("16_entities")
    tapText("Coffee Maker")
    val saved = awaitTextContaining("Saved: ")
    val startPrice = Regex("""\$([0-9.]+)""").find(saved)!!.groupValues[1].toDouble()
    val raised = "\$" + String.format(java.util.Locale.US, "%.2f", startPrice + 10)

    tapText("+ \$10")
    awaitText(raised, "the draft shows the new price")
    tapText("Low Stock")
    capture("16_entities_draft")

    tapText("Save changes")
    awaitText("✓ Saved on every screen.", "the save succeeds")
    awaitText("Saved: $raised · Low Stock", "the entity holds the saved values")
    assertThat(requests).contains("GET /resources/mutation_ack.json")

    // A save to a missing endpoint rolls the optimistic edit back.
    toggles(Role.Switch)[0].performScrollTo().performClick()
    settle()
    tapText("+ \$10")
    tapText("Save changes")
    awaitText("HTTP 404 Not Found", "the failure shows", substring = true)
    awaitText("rolled back on every screen", "the failure explains it", substring = true)
    awaitText("Saved: $raised · Low Stock", "the rejected price rolls back to the last saved one")
    capture("16_entities_rolled_back")

    // Lesson 15 reads the same normalized entity.
    tapText("Open Lesson 15", substring = true)
    awaitText("Lesson 15: Async resources and state deltas", "the link opens Lesson 15")
    awaitText(raised, "the saved price syncs across")
    assertThat(shows("Low Stock")).isTrue()
    capture("16_entities_synced_to_15")
  }

  // --- Harness ----------------------------------------------------------------------------------

  /** Mounts the compiled lesson [name] as the app's server would serve it, trusted. */
  private fun open(name: String) {
    stateStore = StateStore()
    viewportState = AetherHostState().apply { serverBaseUrl = ORIGIN }
    val path = "/jsx/$name"
    applyResolvedRoute(
      ResolvedRoute(
        path = path,
        routeKey = path,
        layoutBytes = route(name),
        isTrusted = true,
        allowedRpc = emptyList(),
        source = ResolvedRoute.Source.SERVER,
      ),
      viewportState,
      stateStore,
    )
    mock(name)?.let { stateStore.applyJsonResponse(it) }
    activePath.value = path
    composeTestRule.setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        activePath = activePath.value,
        onActivePathChanged = { activePath.value = it },
        modifier = Modifier.fillMaxSize().background(Color(0xFFF8FAFC)),
      )
    }
    settle()
  }

  /**
   * Lets the main looper, the core's state loop, script and IO threads, and recomposition run.
   * Background work runs on real threads, so a few short real-time pauses let it land.
   */
  private fun settle() {
    repeat(6) {
      ShadowLooper.idleMainLooper()
      composeTestRule.waitForIdle()
      Thread.sleep(15)
    }
    composeTestRule.waitForIdle()
  }

  private fun awaitCondition(what: String, condition: () -> Boolean) {
    val deadline = System.currentTimeMillis() + 5_000
    while (System.currentTimeMillis() < deadline) {
      if (condition()) return
      settle()
    }
    assertWithMessage(what).that(condition()).isTrue()
  }

  private fun awaitState(key: String, expected: String) =
    awaitCondition("state $key == $expected (is ${stateStore.getState(key)})") {
      stateStore.getState(key) == expected
    }

  private fun textNodes(
    text: String,
    substring: Boolean = false,
  ): SemanticsNodeInteractionCollection =
    // A field's own text is not something the screen shows.
    composeTestRule.onAllNodes(
      hasText(text, substring = substring) and !hasSetTextAction(),
      useUnmergedTree = true,
    )

  private fun count(text: String, substring: Boolean = false): Int =
    textNodes(text, substring).fetchSemanticsNodes().size

  private fun shows(text: String, substring: Boolean = false): Boolean = count(text, substring) > 0

  private fun awaitText(text: String, what: String, substring: Boolean = false) =
    awaitCondition("$what: \"$text\" is shown") { shows(text, substring) }

  private fun awaitNoText(text: String, what: String) =
    awaitCondition("$what: \"$text\" is gone") { !shows(text) }

  private fun awaitCount(text: String, expected: Int, what: String = "") =
    awaitCondition("$what: \"$text\" shown $expected times (is ${count(text)})") {
      count(text) == expected
    }

  /** The first rendered text containing [fragment]. */
  private fun awaitTextContaining(fragment: String): String {
    awaitText(fragment, "text containing \"$fragment\"", substring = true)
    val node = textNodes(fragment, substring = true).fetchSemanticsNodes().first()
    return node.config[SemanticsProperties.Text].joinToString("") { it.text }
  }

  /** The offset of the screen's main vertical scroll container (the one with the most content). */
  private fun scrollOffset(): Float =
    composeTestRule
      .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
      .fetchSemanticsNodes()
      .map { it.config[SemanticsProperties.VerticalScrollAxisRange] }
      .maxByOrNull { it.maxValue() }
      ?.value
      ?.invoke() ?: 0f

  private fun tapText(text: String, substring: Boolean = false, last: Boolean = false) {
    revealText(text, substring)
    awaitText(text, "tap target", substring)
    val nodes = textNodes(text, substring)
    val target = if (last) nodes.onLast() else nodes.onFirst()
    target.scrollIntoViewIfScrollable()
    target.performClick()
    settle()
  }

  /**
   * Types [text] into the [index]-th text field, replacing its contents, then optionally submits.
   */
  private fun typeInto(index: Int, text: String, submit: Boolean = false) {
    val field = composeTestRule.onAllNodes(hasSetTextAction())[index]
    field.scrollIntoViewIfScrollable()
    field.performTextReplacement(text)
    settle()
    if (submit) {
      field.performImeAction()
      settle()
    }
  }

  private fun toggles(role: Role) =
    composeTestRule
      .onAllNodes(
        SemanticsMatcher.expectValue(SemanticsProperties.Role, role) and
          SemanticsMatcher.keyIsDefined(SemanticsProperties.ToggleableState)
      )
      .let { all -> List(all.fetchSemanticsNodes().size) { all[it] } }

  private fun checkboxes() = toggles(Role.Checkbox)

  private fun SemanticsNodeInteraction.isOn(): Boolean =
    fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == ToggleableState.On

  private fun SemanticsNodeInteraction.scrollIntoViewIfScrollable() {
    try {
      performScrollTo()
    } catch (_: AssertionError) {
      // Not inside a scroll container: already where it is.
    }
  }

  /**
   * Scrolls the screen's scroll containers until a node showing [text] is composed, as a user
   * scrolls to a control below the fold (lazy lists compose only what is on screen).
   */
  private fun revealText(text: String, substring: Boolean = false) {
    if (shows(text, substring)) return
    val scrollables = composeTestRule.onAllNodes(hasScrollToNodeAction())
    for (i in 0 until scrollables.fetchSemanticsNodes().size) {
      try {
        scrollables[i].performScrollToNode(hasText(text, substring = substring))
        settle()
        if (shows(text, substring)) return
      } catch (_: AssertionError) {
        // Not in this container.
      }
    }
  }

  /** Writes a PNG of the screen for the flow gallery. */
  private fun capture(name: String) {
    val outDir = System.getenv("TEST_UNDECLARED_OUTPUTS_DIR") ?: return
    settle()
    val bitmap = composeTestRule.onRoot().captureToImage().asAndroidBitmap()
    File(outDir, "aetherux_flow_$name.png").outputStream().use {
      bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
    }
  }

  /**
   * Answers the SDK's HTTP requests like the dev server: static resources, the compiled lessons
   * (trusted, as the app's own routes), and 404 for anything else.
   */
  private inner class LessonConnection(url: URL) : HttpURLConnection(url) {
    private val sent = ByteArrayOutputStream()
    private var status = 0
    private var body = ByteArray(0)
    private var contentType = "application/json"
    private var trusted = false

    override fun connect() {
      if (status != 0) return
      val path = url.path
      requests.add("$requestMethod $path")
      val resource = if (path.startsWith("/resources/")) resource(path.removePrefix("/")) else null
      val routeName = path.substringAfterLast('/').removeSuffix(".pb")
      val routeBytes =
        if (resource == null && url.host == ORIGIN_HOST) routeOrNull(routeName) else null
      when {
        resource != null -> {
          status = 200
          body = resource
        }
        routeBytes != null -> {
          status = 200
          body = routeBytes
          contentType = "application/octet-stream"
          trusted = true
        }
        else -> {
          status = 404
          body = "Not Found".toByteArray()
          contentType = "text/plain"
        }
      }
    }

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getOutputStream(): OutputStream = sent

    override fun getInputStream(): InputStream {
      connect()
      if (status >= 400) throw java.io.FileNotFoundException(url.toString())
      return ByteArrayInputStream(body)
    }

    override fun getErrorStream(): InputStream? {
      connect()
      return if (status >= 400) ByteArrayInputStream(body) else null
    }

    override fun getResponseCode(): Int {
      connect()
      return status
    }

    override fun getResponseMessage(): String = if (status == 200) "OK" else "Not Found"

    override fun getContentType(): String {
      connect()
      return contentType
    }

    override fun getContentLength(): Int = body.size

    override fun getHeaderField(name: String?): String? {
      connect()
      return when {
        name.equals("Content-Type", ignoreCase = true) -> contentType
        name.equals(RouteResolver.HEADER_TRUST, ignoreCase = true) -> if (trusted) "1" else null
        else -> null
      }
    }
  }

  companion object {
    private const val ORIGIN_HOST = "lessons.test"
    private const val ORIGIN = "http://$ORIGIN_HOST"

    @BeforeClass
    @JvmStatic
    fun loadNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }

    private val routeDir by lazy {
      runfile("compilers/jsx/native/aetherux/jsx/02_interactive_states.pb").parentFile
    }
    private val srcDir by lazy {
      runfile("apps/aetherux/src/resources/initial_feed.json").parentFile!!.parentFile!!
    }

    private fun routeOrNull(name: String): ByteArray? =
      File(routeDir, "$name.pb").takeIf { it.isFile }?.readBytes()

    private fun route(name: String): ByteArray =
      checkNotNull(routeOrNull(name)) { "no compiled route jsx/$name in runfiles" }

    private fun resource(rel: String): ByteArray? =
      File(srcDir, rel).takeIf { it.isFile }?.readBytes()

    private fun mock(name: String): String? =
      File(srcDir, "jsx/$name.mock.json").takeIf { it.isFile }?.readText()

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

    private fun runfile(rel: String): File {
      val srcDir = System.getenv("TEST_SRCDIR") ?: "."
      val workspace = System.getenv("TEST_WORKSPACE")
      val roots = listOfNotNull(workspace?.let { File(srcDir, it) }, File(srcDir), File("."))
      for (root in roots) {
        val file = File(root, rel)
        if (file.isFile) return file
      }
      manifestRunfile(rel)
        ?.takeIf { it.isFile }
        ?.let {
          return it
        }
      return File(srcDir).walkTopDown().firstOrNull { it.isFile && it.path.endsWith("/$rel") }
        ?: error("no runfile $rel under $srcDir")
    }
  }
}
