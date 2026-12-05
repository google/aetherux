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

package com.google.aetherux.views.mermaidlive

import android.graphics.Bitmap
import android.graphics.Canvas
import com.google.aetherux.render.Ae2dCanvasPlayer
import com.google.chartlive.mermaid.MermaidLiveFfi
import com.google.common.truth.Truth.assertThat
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * End-to-end Android JNI + Robolectric verification for `@aether/mermaid-live` Tier-3 rendering:
 * compiles Mermaid source via `libmermaid_live_jni` into `AE2D` + JSON report and plays back the
 * `AE2D` command stream onto a real Android `Canvas`.
 */
@RunWith(RobolectricTestRunner::class)
class MermaidLiveViewTest {
  companion object {
    @BeforeClass
    @JvmStatic
    fun loadLibraries() {
      System.loadLibrary("aether_client_core_shared")
      assertThat(MermaidLiveFfi.isAvailable).isTrue()
    }
  }

  @Test
  fun registersPolicyAndRendersAe2dAndHitsAcrossThemesAndStreaming() {
    registerMermaidLive()
    assertThat(MERMAID_LIVE_POLICY.untrustedBlocked).isFalse()
    assertThat(MERMAID_LIVE_POLICY.untrustedAllow).containsExactly("diagrams")

    val light =
      compileNative(
        "flowchart LR\n  Client[Web App] --> API[Gateway]\n  API --> DB[(Database)]",
        MermaidLiveFfi.THEME_LIGHT,
      )
    assertThat(light.drawn).isTrue()
    val frame = checkNotNull(light.frame)
    assertThat(frame.width).isGreaterThan(100f)
    assertThat(frame.height).isGreaterThan(40f)
    assertThat(frame.hits.map { it.id }).containsAtLeast("Client", "API", "DB")

    // Play back AE2D command stream into a real Bitmap Canvas.
    val bitmap = Bitmap.createBitmap(400, 240, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    Ae2dCanvasPlayer.render(frame.ae2d, canvas)

    // Streaming incomplete tail still draws the settled prefix without errors.
    val streaming =
      compileNative(
        "flowchart TD\n  Start --> Ready\n  Ready --",
        MermaidLiveFfi.THEME_DARK or MermaidLiveFfi.FLAG_STREAMING,
      )
    assertThat(streaming.drawn).isTrue()
    assertThat(checkNotNull(streaming.frame).hits.map { it.id }).containsAtLeast("Start", "Ready")

    // Invalid header reports structured diagnostic with suggestedFix.
    val invalid = compileNative("flowchar TD\n  A --> B", MermaidLiveFfi.THEME_LIGHT)
    assertThat(invalid.drawn).isFalse()
    assertThat(invalid.diagnostics).isNotEmpty()
    assertThat(invalid.diagnostics.first().suggestedFix).contains("flowchart")

    // RTL direction mirroring swaps LR <-> RL on flowchart headers.
    assertThat(mirrorMermaidDirection("flowchart LR\n  A --> B"))
      .isEqualTo("flowchart RL\n  A --> B")
  }

  @Test
  fun tapsFollowPieSliceAndDiamondOutlines() {
    val pie =
      checkNotNull(
        compileNative("pie\n  \"A\" : 1\n  \"B\" : 1\n  \"C\" : 1\n", MermaidLiveFfi.THEME_LIGHT)
          .frame
      )
    val a = pie.hits.first { it.id == "A" }
    val cx = a.polygon[0]
    val cy = a.polygon[1]
    fun at(deg: Double, k: Double): String? {
      val t = Math.toRadians(deg)
      return hitTestMermaid(
          pie.hits,
          cx + (k * 110 * Math.cos(t)).toFloat(),
          cy + (k * 110 * Math.sin(t)).toFloat(),
        )
        ?.id
    }
    // At 40 degrees both A's and B's boxes hold the point (A's is smaller); it is in B.
    assertThat(at(40.0, 0.6)).isEqualTo("B")
    assertThat(at(20.0, 0.6)).isEqualTo("A")
    assertThat(at(-45.0, 1.05)).isNull()

    val flow =
      checkNotNull(
        compileNative("flowchart TD\n  A{Ok?} --> B[Done]\n", MermaidLiveFfi.THEME_LIGHT).frame
      )
    val d = flow.hits.first { it.id == "A" }
    assertThat(d.polygon).hasSize(8)
    assertThat(flow.hits.first { it.id == "B" }.polygon).isEmpty()
    assertThat(hitTestMermaid(flow.hits, d.x + 1f, d.y + 1f)).isNull()
    assertThat(hitTestMermaid(flow.hits, d.x + d.width / 2, d.y + d.height / 2)?.id).isEqualTo("A")
  }

  @Test
  fun edgesAreHitTargetsOnlyWithTheEdgeFlag() {
    val code = "flowchart LR\n  A e1@-->|go| B\n"
    val plain = checkNotNull(compileNative(code, MermaidLiveFfi.THEME_LIGHT).frame)
    assertThat(plain.hits.none { it.kind == "edge" }).isTrue()
    val frame =
      checkNotNull(
        compileNative(code, MermaidLiveFfi.THEME_LIGHT or MermaidLiveFfi.FLAG_EDGE_HITS).frame
      )
    val e = frame.hits.first { it.kind == "edge" }
    assertThat(listOf(e.id, e.label, e.from, e.to)).containsExactly("e1", "go", "A", "B").inOrder()
    val mid = (e.polygon[0] + e.polygon[2]) / 2
    assertThat(hitTestMermaid(frame.hits, mid, e.polygon[1])?.id).isEqualTo("e1")
    // Where the edge meets B, B wins.
    val b = frame.hits.first { it.id == "B" }
    assertThat(hitTestMermaid(frame.hits, b.x + 1f, e.polygon[1])?.id).isEqualTo("B")
  }
}
