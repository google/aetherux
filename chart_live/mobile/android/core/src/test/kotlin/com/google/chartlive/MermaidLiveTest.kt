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

package com.google.chartlive

import com.google.chartlive.mermaid.AIChatMessage
import com.google.chartlive.mermaid.Diagnostic
import com.google.chartlive.mermaid.MermaidAIEditor
import com.google.chartlive.mermaid.MermaidLiveNative
import com.google.chartlive.mermaid.MermaidRenderer
import com.google.chartlive.mermaid.MermaidReport
import com.google.chartlive.mermaid.MermaidTheme
import com.google.chartlive.scene.ChartScene
import com.google.chartlive.scene.Cl2dException
import com.google.chartlive.scene.DarkTokens
import com.google.chartlive.scene.HitTarget
import com.google.chartlive.scene.SceneItem
import com.google.chartlive.scene.Viewport
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.JUnit4

/** The Kotlin layer over the real native library: JNI, CL2D decoding, hit tests, the AI editor. */
@RunWith(JUnit4::class)
class MermaidLiveTest {
  @Test
  fun everyFamilyRendersDecodesAndHasHitTargets() {
    for ((name, code) in FAMILIES) {
      val r = MermaidRenderer.render(code, MermaidTheme.LIGHT)
      val scene = requireNotNull(r.scene) { name }
      assertTrue(name, r.report.drawn)
      assertTrue(name, scene.items.isNotEmpty())
      assertTrue(name, scene.hits.isNotEmpty())
      assertEquals(name, r.report.hits.map { it.id }, scene.hits.map { it.id })
      assertTrue(name, scene.width > 0f && scene.viewBox[2] > 0f)
    }
  }

  @Test
  fun tapsResolveToTheAuthorsIds() {
    val scene = MermaidRenderer.render(FLOWCHART).scene!!
    val c = scene.hits.first { it.id == "C" }
    assertEquals("openDb", c.callback)
    assertEquals("Open", c.tooltip)
    assertEquals("C", scene.hitTest(c.x + c.width / 2, c.y + c.height / 2)?.id)
    assertNull(scene.hitTest(-1000f, -1000f))
  }

  @Test
  fun outlinesDecideTapsOnPieSlicesAndDiamonds() {
    val r = MermaidRenderer.render("pie\n  \"A\" : 1\n  \"B\" : 1\n  \"C\" : 1\n")
    val scene = r.scene!!
    val a = scene.hits.first { it.id == "A" }
    assertEquals(r.report.hits.map { it.polygon.size }, scene.hits.map { it.polygon.size })
    val cx = a.polygon[0]
    val cy = a.polygon[1]
    fun at(deg: Double, k: Double): String? {
      val t = Math.toRadians(deg)
      return scene
        .hitTest(cx + (k * 110 * Math.cos(t)).toFloat(), cy + (k * 110 * Math.sin(t)).toFloat())
        ?.id
    }
    // At 40 degrees both A's and B's boxes hold the point (A's is smaller); it is in B.
    assertEquals("B", at(40.0, 0.6))
    assertEquals("A", at(20.0, 0.6))
    assertNull(at(-45.0, 1.05))

    val flow = MermaidRenderer.render(FLOWCHART).scene!!
    val b = flow.hits.first { it.id == "B" }
    assertEquals(8, b.polygon.size)
    assertEquals("B", flow.hitTest(b.x + b.width / 2, b.y + b.height / 2)?.id)
    assertNull(flow.hitTest(b.x + 1f, b.y + 1f))
  }

  @Test
  fun edgesAreOptInAndLoseToNodes() {
    val code = "flowchart LR\n  A e1@-->|go| B\n"
    assertTrue(MermaidRenderer.render(code).scene!!.hits.none { it.kind == "edge" })
    val r = MermaidRenderer.render(code, edgeHits = true)
    val scene = r.scene!!
    val e = scene.hits.first { it.kind == "edge" }
    assertEquals(listOf("e1", "go", "A", "B"), listOf(e.id, e.label, e.from, e.to))
    assertEquals(r.report.hits.map { it.from to it.to }, scene.hits.map { it.from to it.to })
    assertEquals("e1", scene.hitTest((e.polygon[0] + e.polygon[2]) / 2, e.polygon[1])?.id)
    val tie =
      ChartScene(
        10f,
        10f,
        floatArrayOf(0f, 0f, 10f, 10f),
        emptyList(),
        listOf(
          HitTarget("subgraph", "g", "", 0f, 0f, 4f, 4f),
          HitTarget(
            "edge",
            "e",
            "",
            0f,
            0f,
            10f,
            4f,
            polygon = listOf(0f, 2f, 10f, 2f),
            strokeSlop = 2f,
          ),
          HitTarget("node", "n", "", 0f, 0f, 100f, 100f),
        ),
      )
    assertEquals("nodes beat edges", "n", tie.hitTest(1f, 2f)?.id)
    assertEquals(listOf(2, 1, 0), tie.hits.map { it.rank })
  }

  @Test
  fun polylinesHitWithinTheirSlop() {
    val edge =
      HitTarget(
        "message",
        "m",
        "",
        -2f,
        -2f,
        14f,
        14f,
        polygon = listOf(0f, 0f, 10f, 0f, 10f, 10f),
        strokeSlop = 2f,
      )
    assertTrue(edge.contains(5f, 1.9f))
    assertFalse(edge.contains(5f, 5f))
    assertFalse("open: no closing segment", edge.contains(0f, 10f))
    assertEquals(80f, edge.area, 1e-3f)
    val tie =
      ChartScene(
        10f,
        10f,
        floatArrayOf(0f, 0f, 10f, 10f),
        emptyList(),
        listOf(
          HitTarget("node", "under", "", 0f, 0f, 4f, 4f),
          HitTarget("node", "over", "", 0f, 0f, 4f, 4f),
          HitTarget("subgraph", "group", "", 0f, 0f, 4f, 4f),
        ),
      )
    assertEquals("ties go to the topmost target", "over", tie.hitTest(1f, 1f)?.id)
    val malformed = HitTarget("node", "n", "", 0f, 0f, 10f, 10f, polygon = listOf(1f, 1f, 2f))
    assertTrue(malformed.contains(0.5f, 0.5f))
    assertEquals(100f, malformed.area, 0f)
  }

  @Test
  fun autoThemeKeepsTokensThatResolveDark() {
    val scene = MermaidRenderer.render(FLOWCHART, MermaidTheme.AUTO).scene!!
    val rect = scene.items.filterIsInstance<SceneItem.Rect>().first { it.fill?.token != null }
    val fill = rect.fill!!
    val light = DarkTokens.resolve(fill, dark = false)
    val dark = DarkTokens.resolve(fill, dark = true)
    assertEquals(fill.argb, light)
    assertNotEquals(light, dark)
    assertEquals(
      0xFF102030.toInt(),
      DarkTokens.resolve(fill, true, mapOf(fill.token!! to 0xFF102030.toInt())),
    )
  }

  @Test
  fun errorsDrawNothingAndCarryDiagnostics() {
    val r = MermaidRenderer.render("flowchrt LR\n  A --> B\n")
    assertNull(r.scene)
    assertFalse(r.report.drawn)
    val d = r.report.diagnostics.first()
    assertEquals("ML102", d.code)
    assertEquals(Diagnostic.Severity.ERROR, d.severity)
    assertEquals(1, d.line)
    assertTrue(d.suggestedFix!!.contains("flowchart"))
  }

  @Test
  fun streamingPrefixesDraw() {
    val code = FAMILIES.getValue("sequence") + "  loop Every minute\n    Alice->>Bob: ping\n  end\n"
    for (i in "sequenceDiagram\n".length + 1..code.length) {
      val report = MermaidRenderer.validate(code.substring(0, i), streaming = true)
      assertTrue(code.substring(0, i), report.errors.isEmpty())
    }
  }

  @Test
  fun unicodeSurvivesJni() {
    val r = MermaidRenderer.render("flowchart LR\n  A[\"日本語 ✓ 😀\"] --> B[\"مرحبا\"]\n")
    val texts = r.scene!!.items.filterIsInstance<SceneItem.Text>().map { it.text }
    assertTrue(texts.toString(), texts.any { it.contains("日本語 ✓ 😀") })
    assertTrue(texts.any { it.contains("مرحبا") })
    assertEquals("日本語 ✓ 😀", r.report.hits.first { it.id == "A" }.label)
  }

  @Test
  fun rawOutputsMatchTheBundle() {
    val flags = MermaidRenderer.flags(MermaidTheme.DARK, streaming = false)
    val svg = String(MermaidLiveNative.render(FLOWCHART, flags, MermaidLiveNative.OUTPUT_SVG)!!)
    assertTrue(svg.startsWith("<svg"))
    val cl2d = MermaidLiveNative.render(FLOWCHART, flags, MermaidLiveNative.OUTPUT_CL2D)!!
    assertEquals(
      ChartScene.decode(cl2d).items.size,
      MermaidRenderer.render(FLOWCHART, MermaidTheme.DARK).scene!!.items.size,
    )
  }

  @Test
  fun malformedCl2dThrowsInsteadOfCrashing() {
    val good = MermaidLiveNative.render(FLOWCHART, 0, MermaidLiveNative.OUTPUT_CL2D)!!
    assertThrows(Cl2dException::class.java) { ChartScene.decode(byteArrayOf(1, 2, 3)) }
    assertThrows(Cl2dException::class.java) {
      ChartScene.decode("XXXX".toByteArray() + good.copyOfRange(4, good.size))
    }
    for (cut in listOf(8, 20, good.size / 2, good.size - 1)) {
      assertThrows(Cl2dException::class.java) { ChartScene.decode(good.copyOf(cut)) }
    }
    val badVersion = good.copyOf().also { it[4] = 9 }
    assertThrows(Cl2dException::class.java) { ChartScene.decode(badVersion) }
    assertThrows(IllegalArgumentException::class.java) {
      MermaidRenderer.decodeBundle(byteArrayOf(-1, -1, -1, 127))
    }
  }

  @Test
  fun viewportFitsCentersZoomsAndRoundTrips() {
    // A 100x50 scene in a 200x200 view: scale 2, 50px bars top and bottom.
    val v = Viewport(200f, 200f, floatArrayOf(0f, 0f, 100f, 50f))
    assertEquals(2f, v.scale, 0f)
    assertEquals(Pair(0f, 0f), v.toScene(0f, 50f))
    assertEquals(Pair(100f, 50f), v.toScene(200f, 150f))
    val z = v.zoomedAround(2f, 100f, 100f)
    assertEquals(4f, z.scale, 0f)
    assertEquals(Pair(50f, 25f), z.toScene(100f, 100f))
    assertEquals(Viewport.MAX_ZOOM, v.zoomedAround(1000f, 0f, 0f).zoom, 0f)
    val (x, y) = z.toView(30f, 40f)
    assertEquals(Pair(30f, 40f), z.toScene(x, y))
  }

  @Test
  fun reportJsonHandlesEscapesAndNulls() {
    val r =
      MermaidReport.parse(
        """{"kind":"flowchart","drawn":true,"width":1.5,"height":2,"nodeCount":1,"edgeCount":0,""" +
          """"diagnostics":[],"hits":[{"kind":"node","id":"A","label":"say \"hi\"\n\u00e9\ud83d\ude00",""" +
          """"x":-1,"y":2e1,"width":3,"height":4,"callback":null,"tooltip":"t"}]}"""
      )
    assertEquals("say \"hi\"\né😀", r.hits[0].label)
    assertEquals(-1f, r.hits[0].x, 0f)
    assertEquals(20f, r.hits[0].y, 0f)
    assertNull(r.hits[0].callback)
    assertEquals(1.5f, r.width, 0f)
  }

  @Test
  fun aiEditorAppliesAValidReply() {
    runBlocking {
      val sent = mutableListOf<List<AIChatMessage>>()
      val editor =
        MermaidAIEditor({ messages ->
          sent += messages
          "Sure!\n```mermaid\nflowchart LR\n  A --> Cache --> B\n```\n"
        })
      val result = editor.edit("flowchart LR\n  A --> B\n", "add a cache")
      assertTrue(result.applied)
      assertEquals(1, result.attempts)
      assertEquals("flowchart LR\n  A --> Cache --> B\n", result.code)
      assertTrue(sent[0].last().content.contains("add a cache"))
      assertTrue(sent[0].last().content.contains("A --> B"))
    }
  }

  @Test
  fun aiEditorRepairsOnceWithTheDiagnostics() {
    runBlocking {
      val replies =
        ArrayDeque(
          listOf("```\nflowchrt LR\n  A --> B\n```", "```mermaid\nflowchart LR\n  A --> B\n```")
        )
      val sent = mutableListOf<List<AIChatMessage>>()
      val editor =
        MermaidAIEditor({ messages ->
          sent += messages
          replies.removeFirst()
        })
      val result = editor.edit("", "two boxes")
      assertTrue(result.applied)
      assertEquals(2, result.attempts)
      assertTrue(sent[1].last().content.contains("ML102"))
    }
  }

  @Test
  fun aiEditorKeepsTheOriginalWhenRepairFails() {
    runBlocking {
      val editor = MermaidAIEditor({ "not a diagram" })
      val original = "flowchart LR\n  A --> B\n"
      val result = editor.edit(original, "break it")
      assertFalse(result.applied)
      assertEquals(original, result.code)
      assertEquals(2, result.attempts)
      assertTrue(result.diagnostics.isNotEmpty())
    }
  }

  @Test
  fun extractMermaidFindsTheFence() {
    assertEquals(
      "pie\n  \"a\" : 1\n",
      MermaidAIEditor.extractMermaid("x\n```Mermaid\npie\n  \"a\" : 1\n```\ny"),
    )
    assertEquals("graph TD\n  A\n", MermaidAIEditor.extractMermaid("graph TD\n  A"))
  }

  companion object {
    const val FLOWCHART =
      "flowchart LR\n  A[Client] -->|gRPC| B{Auth}\n  B --> C[(DB)]\n  click C openDb \"Open\"\n"

    val FAMILIES =
      mapOf(
        "flowchart" to FLOWCHART,
        "sequence" to "sequenceDiagram\n  Alice->>Bob: hi\n  Bob-->>Alice: hello\n",
        "state" to "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy\n",
        "class" to "classDiagram\n  Animal <|-- Dog\n",
        "er" to "erDiagram\n  USER ||--o{ ORDER : places\n",
        "pie" to "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2\n",
        "xychart" to "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n",
      )
  }
}
