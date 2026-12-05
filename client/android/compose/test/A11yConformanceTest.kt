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
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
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
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import java.util.Base64
import org.json.JSONArray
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
 * Cross-platform accessibility-tree conformance, Android side
 * (`conformance/testdata/a11y_conformance_corpus.json`; the iOS side is
 * `A11yConformanceTest.swift`).
 *
 * Each corpus case is mounted, and the accessibility tree TalkBack would see is reduced to
 * normalized records `{nodeId, role, label, value, heading, states, customActions}` for every node
 * carrying a `data-testid`:
 * - Compose nodes come from the merged semantics tree ([SemanticsNode]): the test tag is the node
 *   id, `Role` / `Heading` the role, `ContentDescription` (else `Text`) the label,
 *   `StateDescription` the value, `Disabled` / `ToggleableState` / `Selected` / `LiveRegion` /
 *   Expanded-Collapsed state text the states, and `CustomActions` the custom actions.
 * - Nodes a flat canvas draws come from its virtual view hierarchy (`FlatA11yHelper`, an
 *   `ExploreByTouchHelper`), read through the host's
 *   [android.view.accessibility.AccessibilityNodeProvider] exactly as TalkBack reads it:
 *   `viewIdResourceName` is the node id, `className` the role, and so on.
 *
 * Every case runs in the standard tree and in flat-canvas mode (`flatCanvasLists` + `fastText`) and
 * must match the corpus's `expected` records exactly, and its `absent` nodes must not be in the
 * tree. Known gaps are listed per platform, mode, case and node in
 * `conformance/testdata/a11y_conformance_allowlist.json` with a reason; an entry that starts
 * matching fails the test, so the list only shrinks. Every record is printed as an `A11Y_ACTUAL`
 * line.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h800dp-mdpi")
class A11yConformanceTest {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private class MountSpec(
    val runId: Int,
    val rootId: String,
    val viewportState: AetherHostState,
    val stateStore: StateStore,
  )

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
  }

  private fun ensureHost() {
    if (hostInitialized) return
    hostInitialized = true
    composeTestRule.setContent {
      val spec = activeMount.value
      if (spec != null) {
        key(spec.runId) {
          CompositionLocalProvider(
            LocalViewportState provides spec.viewportState,
            LocalViewportHandle provides spec.viewportState.getRawHandleOrZero(),
          ) {
            Theme {
              Box(
                modifier =
                  Modifier.wrapContentSize(align = Alignment.TopStart, unbounded = true)
                    .size(width = 360.dp, height = 640.dp),
                contentAlignment = Alignment.TopStart,
              ) {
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
   * Mounts [screen], returns the normalized records by node id and how many came from a flat
   * canvas.
   */
  private fun extract(screen: ByteArray): Pair<Map<String, JSONObject>, Int> {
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
      runCounter += 1
      val spec = MountSpec(runCounter, viewportState.getRootNodeId()!!, viewportState, stateStore)
      composeTestRule.runOnUiThread { activeMount.value = spec }
      composeTestRule.waitForIdle()
      val records = LinkedHashMap<String, JSONObject>()
      // A flat canvas list hosts Compose fallbacks in their own ComposeViews: one root each.
      for (root in composeTestRule.onAllNodes(isRoot()).fetchSemanticsNodes()) {
        walkSemantics(root, records)
      }
      var flat = 0
      composeTestRule.runOnUiThread {
        flat = collectFlatVirtualNodes(composeTestRule.activity.window.decorView, records)
      }
      composeTestRule.runOnUiThread { activeMount.value = null }
      composeTestRule.waitForIdle()
      return records to flat
    } finally {
      LayoutBoundsProbe.clear()
      ScrollRegistry.unregisterScrollState(viewportId, scrollState)
      ScrollRegistry.clear(viewportId)
      viewportState.close()
      stateStore.close()
    }
  }

  private fun walkSemantics(node: SemanticsNode, out: MutableMap<String, JSONObject>) {
    val config = node.config
    val tag = config.getOrNull(SemanticsProperties.TestTag)
    val hidden = config.getOrNull(SemanticsProperties.HideFromAccessibility) != null
    if (hidden) return
    if (!tag.isNullOrEmpty()) {
      val role =
        when (config.getOrNull(SemanticsProperties.Role)) {
          Role.Button -> "button"
          Role.Checkbox -> "checkbox"
          Role.Switch -> "switch"
          Role.RadioButton -> "radio"
          Role.Tab -> "tab"
          Role.Image -> "image"
          Role.DropdownList -> "combobox"
          else ->
            config.getOrNull(com.google.aetherux.render.RoleDescriptionKey)
              ?: when {
                config.getOrNull(SemanticsProperties.ProgressBarRangeInfo) != null &&
                  config.getOrNull(SemanticsActions.SetProgress) != null -> "slider"
                config.contains(SemanticsProperties.Heading) -> "heading"
                else -> ""
              }
        }
      // TalkBack names a node by its content description, else its text, else (a container) the
      // text of its descendants.
      val label =
        config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
          ?: config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
          ?: descendantText(node)
      val value = config.getOrNull(SemanticsProperties.StateDescription) ?: ""
      val states = sortedSetOf<String>()
      if (config.contains(SemanticsProperties.Disabled)) states.add("disabled")
      if (config.getOrNull(SemanticsProperties.ToggleableState) == ToggleableState.On) {
        states.add("checked")
      }
      if (config.getOrNull(SemanticsProperties.Selected) == true) states.add("selected")
      when (config.getOrNull(SemanticsProperties.LiveRegion)) {
        LiveRegionMode.Polite -> states.add("live-polite")
        LiveRegionMode.Assertive -> states.add("live-assertive")
        else -> {}
      }
      stateFromValue(value)?.let(states::add)
      val actions =
        config.getOrNull(SemanticsActions.CustomActions)?.map { it.label }?.sorted() ?: emptyList()
      out[tag] =
        record(
          tag,
          role,
          label,
          value,
          config.contains(SemanticsProperties.Heading),
          states,
          actions,
        )
    }
    for (child in node.children) walkSemantics(child, out)
  }

  private fun descendantText(node: SemanticsNode): String =
    node.children
      .flatMap { child ->
        val own =
          child.config.getOrNull(SemanticsProperties.ContentDescription)
            ?: child.config.getOrNull(SemanticsProperties.Text)?.map { it.text }
        own ?: listOf(descendantText(child))
      }
      .filter { it.isNotBlank() }
      .joinToString(" ")

  /** Adds the virtual nodes of every flat canvas host under [root]; returns how many it added. */
  private fun collectFlatVirtualNodes(root: View, out: MutableMap<String, JSONObject>): Int {
    var added = 0
    fun visit(v: View) {
      // Only hosts on screen: a RecyclerView keeps scrapped holders attached but hidden.
      if (
        v is com.google.aetherux.render.FlatHostView &&
          v.scene != null &&
          v.isAttachedToWindow &&
          v.isShown
      ) {
        val provider = v.accessibilityNodeProvider ?: return
        for (id in 0 until MAX_VIRTUAL_NODES) {
          val info = runCatching { provider.createAccessibilityNodeInfo(id) }.getOrNull() ?: break
          val tag = info.viewIdResourceName ?: continue
          if (out.containsKey(tag)) continue
          out[tag] = recordOf(tag, info)
          added += 1
        }
      }
      if (v is ViewGroup) for (i in 0 until v.childCount) visit(v.getChildAt(i))
    }
    visit(root)
    return added
  }

  private fun recordOf(tag: String, info: AccessibilityNodeInfo): JSONObject {
    val cls = info.className?.toString().orEmpty()
    val heading = info.isHeading
    val roleDesc =
      androidx.core.view.accessibility.AccessibilityNodeInfoCompat.wrap(info)
        .roleDescription
        ?.toString()
        .orEmpty()
    val role =
      when {
        roleDesc.isNotEmpty() -> roleDesc
        cls == "android.widget.Button" -> "button"
        cls == "android.widget.ImageView" -> "image"
        cls == "android.widget.CheckBox" -> "checkbox"
        cls == "android.widget.Switch" -> "switch"
        cls == "android.widget.RadioButton" -> "radio"
        cls == "android.widget.SeekBar" -> "slider"
        cls == "android.widget.Spinner" -> "combobox"
        heading -> "heading"
        else -> ""
      }
    val label = (info.contentDescription ?: info.text)?.toString().orEmpty()
    val value = info.stateDescription?.toString().orEmpty()
    val states = sortedSetOf<String>()
    if (!info.isEnabled) states.add("disabled")
    @Suppress("DEPRECATION") if (info.isChecked) states.add("checked")
    if (info.isSelected) states.add("selected")
    when (info.liveRegion) {
      View.ACCESSIBILITY_LIVE_REGION_POLITE -> states.add("live-polite")
      View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE -> states.add("live-assertive")
      else -> {}
    }
    stateFromValue(value)?.let(states::add)
    val actions =
      info.actionList
        .filter { it.id !in STANDARD_ACTION_IDS && it.label != null }
        .map { it.label.toString() }
    return record(tag, role, label, value, heading, states, actions.sorted())
  }

  private fun runCorpus(flatCanvas: Boolean) {
    val mode = if (flatCanvas) "flat_canvas" else "standard"
    val corpus = JSONObject(readFixture(CORPUS).readText())
    val allowlist =
      JSONObject(readFixture(ALLOWLIST).readText()).getJSONObject("divergences").let { all ->
        all
          .keys()
          .asSequence()
          .filter { it.startsWith("android/$mode/") }
          .associateWith { all.getString(it) }
      }
    val prevFlat = PerfFlags.flatCanvasLists
    val prevFast = PerfFlags.fastText
    val prevProbe = LayoutBoundsProbe.enabled
    PerfFlags.flatCanvasLists = flatCanvas
    PerfFlags.fastText = flatCanvas
    LayoutBoundsProbe.enabled = true
    val failures = mutableListOf<String>()
    val diverged = mutableSetOf<String>()
    var compared = 0
    var fromFlat = 0
    try {
      val cases = corpus.getJSONArray("cases")
      for (i in 0 until cases.length()) {
        val c = cases.getJSONObject(i)
        val caseId = c.getString("id")
        val screen = TestLinker.linked(Base64.getDecoder().decode(c.getString("screen_pb_base64")))
        val (actual, flat) = extract(screen)
        fromFlat += flat
        for (rec in actual.values) println("A11Y_ACTUAL android $mode $caseId $rec")
        val expected = c.getJSONArray("expected")
        for (j in 0 until expected.length()) {
          val want = expected.getJSONObject(j)
          val nodeId = want.getString("nodeId")
          val key = "android/$mode/$caseId/$nodeId"
          compared += 1
          val got = actual[nodeId]
          val mismatch =
            when {
              got == null -> "missing from the accessibility tree"
              !sameRecord(want, got) -> "expected $want, got $got"
              else -> null
            }
          if (mismatch != null) {
            diverged.add(key)
            if (key !in allowlist) failures.add("$key: $mismatch")
          }
        }
        val absent = c.getJSONArray("absent")
        for (j in 0 until absent.length()) {
          val nodeId = absent.getString(j)
          val key = "android/$mode/$caseId/$nodeId"
          if (actual.containsKey(nodeId)) {
            diverged.add(key)
            if (key !in allowlist) failures.add("$key: hidden node is in the accessibility tree")
          }
        }
      }
    } finally {
      PerfFlags.flatCanvasLists = prevFlat
      PerfFlags.fastText = prevFast
      LayoutBoundsProbe.enabled = prevProbe
    }
    for (key in allowlist.keys.sorted()) {
      if (key !in diverged) failures.add("$key now conforms; delete it from the allowlist")
    }
    println("A11Y android $mode: compared=$compared diverged=${diverged.size} fromFlat=$fromFlat")
    assertThat(compared).isAtLeast(20)
    if (flatCanvas) {
      assertWithMessage(
          "too few records came from a flat canvas; flat-canvas mode would not test the flat path"
        )
        .that(fromFlat)
        .isAtLeast(MIN_FLAT_RECORDS)
    }
    assertWithMessage(failures.joinToString("\n")).that(failures).isEmpty()
  }

  @Test
  fun standardTreeMatchesA11yCorpus() {
    runCorpus(flatCanvas = false)
  }

  @Test
  fun flatCanvasMatchesA11yCorpus() {
    runCorpus(flatCanvas = true)
  }

  companion object {
    private const val CORPUS = "conformance/testdata/a11y_conformance_corpus.json"
    private const val ALLOWLIST = "conformance/testdata/a11y_conformance_allowlist.json"
    private const val MAX_VIRTUAL_NODES = 256
    private const val MIN_FLAT_RECORDS = 20

    private val STANDARD_ACTION_IDS =
      setOf(
        AccessibilityNodeInfo.ACTION_CLICK,
        AccessibilityNodeInfo.ACTION_LONG_CLICK,
        AccessibilityNodeInfo.ACTION_FOCUS,
        AccessibilityNodeInfo.ACTION_CLEAR_FOCUS,
        AccessibilityNodeInfo.ACTION_SELECT,
        AccessibilityNodeInfo.ACTION_CLEAR_SELECTION,
        AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,
        AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS,
        AccessibilityNodeInfo.ACTION_SCROLL_FORWARD,
        AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD,
      )

    /** `expanded` / `collapsed` from the Compose / iOS state text `Expanded[, ...]`. */
    private fun stateFromValue(value: String): String? =
      when (value.substringBefore(',').trim()) {
        "Expanded" -> "expanded"
        "Collapsed" -> "collapsed"
        else -> null
      }

    private fun record(
      nodeId: String,
      role: String,
      label: String,
      value: String,
      heading: Boolean,
      states: Collection<String>,
      actions: List<String>,
    ): JSONObject =
      JSONObject()
        .put("nodeId", nodeId)
        .put("role", role)
        .put("label", label.trim())
        .put("value", value)
        .put("heading", heading)
        .put("states", JSONArray(states.sorted()))
        .put("customActions", JSONArray(actions))

    private fun sameRecord(a: JSONObject, b: JSONObject): Boolean =
      listOf("nodeId", "role", "label", "value").all { a.optString(it) == b.optString(it) } &&
        a.optBoolean("heading") == b.optBoolean("heading") &&
        a.getJSONArray("states").toString() == b.getJSONArray("states").toString() &&
        a.getJSONArray("customActions").toString() == b.getJSONArray("customActions").toString()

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
      return File(srcDir).walkTopDown().firstOrNull {
        it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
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
