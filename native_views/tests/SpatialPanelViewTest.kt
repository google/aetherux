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

package com.google.aetherux.views.spatialpanel

import androidx.compose.runtime.Composable
import com.google.aetherux.render.ComponentRegistry
import com.google.aetherux.render.NativeViewProps
import com.google.aetherux.render.StateStore
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SpatialPanelViewTest {

  private class FakeHost(override var isSpatialSessionActive: Boolean = true) : SpatialPanelHost {
    val mounted = LinkedHashMap<String, SpatialPanelSpec>()

    override fun mountPanel(spec: SpatialPanelSpec, content: @Composable () -> Unit) {
      mounted[spec.id] = spec
    }

    override fun updatePanel(spec: SpatialPanelSpec) {
      if (mounted.containsKey(spec.id)) mounted[spec.id] = spec
    }

    override fun unmountPanel(id: String) {
      mounted.remove(id)
    }
  }

  @Test
  fun parseSpatialPanelSpecClampsBoundsAndParsesAnchors() {
    val headProps =
      NativeViewProps(
        mapOf(
          "anchor" to "head",
          "distance" to "99.0",
          "offset" to "0.1, -0.2, NaN",
          "widthMeters" to "10.0",
          "maxHeightMeters" to "-1.0",
          "billboard" to "capsule",
          "movable" to "true",
          "dpi" to "99999",
        )
      )
    val headSpec = parseSpatialPanelSpec("  ", headProps)
    assertThat(headSpec.id).isEqualTo("spatial-panel")
    assertThat(headSpec.widthMeters).isWithin(1e-5f).of(4.0f)
    assertThat(headSpec.maxHeightMeters).isWithin(1e-5f).of(0.05f)
    assertThat(headSpec.billboard).isEqualTo(SpatialPanelBillboard.CAPSULE)
    assertThat(headSpec.movable).isTrue()
    assertThat(headSpec.dpi).isEqualTo(4096)
    val headAnchor = headSpec.anchor as SpatialPanelAnchor.Head
    assertThat(headAnchor.distance).isWithin(1e-5f).of(10.0f)
    assertThat(headAnchor.offsetX).isWithin(1e-5f).of(0.1f)
    assertThat(headAnchor.offsetY).isWithin(1e-5f).of(-0.2f)
    assertThat(headAnchor.offsetZ).isWithin(1e-5f).of(0.0f)

    val nodeSpec =
      parseSpatialPanelSpec(
        "lamp-hud",
        NativeViewProps(mapOf("anchor" to "node", "node" to " Lamp ", "offset" to "0 0.4 0")),
      )
    val nodeAnchor = nodeSpec.anchor as SpatialPanelAnchor.Node
    assertThat(nodeAnchor.name).isEqualTo("Lamp")
    assertThat(nodeAnchor.offsetY).isWithin(1e-5f).of(0.4f)

    val worldSpec =
      parseSpatialPanelSpec(
        "wall-card",
        NativeViewProps(
          mapOf("anchor" to "world", "position" to "1 2 -3", "rotation" to "10 45 0")
        ),
      )
    val worldAnchor = worldSpec.anchor as SpatialPanelAnchor.World
    assertThat(worldAnchor.x).isWithin(1e-5f).of(1f)
    assertThat(worldAnchor.y).isWithin(1e-5f).of(2f)
    assertThat(worldAnchor.z).isWithin(1e-5f).of(-3f)
    assertThat(worldAnchor.ryDeg).isWithin(1e-5f).of(45f)

    // Parity with Web/iOS: "spherical" maps to FULL and fractional dpi rounds to nearest Int.
    val roundedSpec =
      parseSpatialPanelSpec(
        "orb",
        NativeViewProps(mapOf("billboard" to "spherical", "dpi" to "850.6")),
      )
    assertThat(roundedSpec.billboard).isEqualTo(SpatialPanelBillboard.FULL)
    assertThat(roundedSpec.dpi).isEqualTo(851)
  }

  @Test
  fun hostRegistryResolvesExplicitAndSingleImplicitTargetPerStore() {
    val storeA = StateStore()
    val storeB = StateStore()
    val host1 = FakeHost(isSpatialSessionActive = true)
    val host2 = FakeHost(isSpatialSessionActive = false)

    val v0 = SpatialPanelHostRegistry.version
    SpatialPanelHostRegistry.register(storeA, "scene", host1)
    assertThat(SpatialPanelHostRegistry.version).isGreaterThan(v0)

    // Off-main-thread notifySessionStateChanged must not crash Snapshot state writes.
    var bgError: Throwable? = null
    val bg = Thread {
      try {
        SpatialPanelHostRegistry.notifySessionStateChanged()
      } catch (t: Throwable) {
        bgError = t
      }
    }
    bg.start()
    bg.join()
    assertThat(bgError).isNull()

    // Explicit match and single-host implicit resolution on storeA.
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "scene")).isSameInstanceAs(host1)
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "")).isSameInstanceAs(host1)
    assertThat(SpatialPanelHostRegistry.resolve(storeB, "scene")).isNull()

    // Registering a second host on storeA makes implicit resolution ambiguous (returns null).
    SpatialPanelHostRegistry.register(storeA, "secondary", host2)
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "")).isNull()
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "secondary")).isSameInstanceAs(host2)

    // Unregistering with wrong host instance does not clobber existing registration.
    SpatialPanelHostRegistry.unregister(storeA, "scene", host2)
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "scene")).isSameInstanceAs(host1)

    SpatialPanelHostRegistry.unregister(storeA, "scene", host1)
    SpatialPanelHostRegistry.unregister(storeA, "secondary", host2)
    assertThat(SpatialPanelHostRegistry.resolve(storeA, "scene")).isNull()
  }

  @Test
  fun registerSpatialPanelRegistersComponentAndAllowsUntrustedRoutes() {
    registerSpatialPanel()
    assertThat(ComponentRegistry.get("SpatialPanel")).isNotNull()
    assertThat(SpatialPanelFallbackMode.parse("projected"))
      .isEqualTo(SpatialPanelFallbackMode.PROJECTED)
    assertThat(SpatialPanelFallbackMode.parse("unknown"))
      .isEqualTo(SpatialPanelFallbackMode.BOTTOM_SHEET)
  }

  @Test
  fun threeLiveSpatialHostBridgeRegistersProjectsAndUnregisters() {
    val store = StateStore()
    val fakeRenderer =
      java.lang.reflect.Proxy.newProxyInstance(
        com.google.threelive.ThreeLiveRenderer::class.java.classLoader,
        arrayOf(com.google.threelive.ThreeLiveRenderer::class.java),
      ) { _, method, args ->
        if (method.name == "projectNodeToScreen" && args?.getOrNull(0) == "Lamp") {
          com.google.threelive.XRProjectedScreenPoint(140f, 90f, 0.25f, true)
        } else {
          null
        }
      } as com.google.threelive.ThreeLiveRenderer

    val reg =
      com.google.aetherux.views.threelive.ThreeLiveSpatialHostBridge.register(
        store,
        "scene",
        fakeRenderer,
      )
    assertThat(reg).isNotNull()
    val resolved = SpatialPanelHostRegistry.resolve(store, "scene")
    assertThat(resolved).isNotNull()
    assertThat(resolved!!.isSpatialSessionActive).isFalse()
    assertThat(resolved.projectNodeToScreen("Lamp"))
      .isEqualTo(SpatialProjectedPoint(140f, 90f, 0.25f, true))
    assertThat(resolved.projectNodeToScreen("Missing", 0f, 0f, 0f)).isNull()
    assertThat(resolved == resolved).isTrue()
    assertThat(resolved.toString()).contains("scene")

    // Closing unregisters, is idempotent, and stops forwarding to the renderer.
    reg!!.close()
    reg.close()
    assertThat(SpatialPanelHostRegistry.resolve(store, "scene")).isNull()
    assertThat(resolved.projectNodeToScreen("Lamp")).isNull()

    // Explicit host is never overwritten by ThreeLiveSpatialHostBridge.
    val explicit = FakeHost(isSpatialSessionActive = true)
    SpatialPanelHostRegistry.register(store, "scene", explicit)
    val skipped =
      com.google.aetherux.views.threelive.ThreeLiveSpatialHostBridge.register(
        store,
        "scene",
        fakeRenderer,
      )
    assertThat(skipped).isNull()
    assertThat(SpatialPanelHostRegistry.resolve(store, "scene")).isSameInstanceAs(explicit)
    SpatialPanelHostRegistry.unregister(store, "scene", explicit)
  }
}
