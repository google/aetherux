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

package com.google.aetherux.views.threelive

import android.content.Context
import com.google.common.truth.Truth.assertThat
import com.google.threelive.MiniJson
import com.google.threelive.SceneEditOp
import com.google.threelive.SceneEditOptions
import com.google.threelive.SceneEditor
import com.google.threelive.ThreeCompiler
import com.google.threelive.ThreeCompilerException
import com.google.threelive.ThreeLiveCapabilities
import com.google.threelive.ThreeLiveKernels
import com.google.threelive.ai.AIChatMessage
import com.google.threelive.ai.AIEditException
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * End-to-end Android verification for `@aether/three-live`'s hosted [ThreeCompilerBackend]: runs
 * `ThreeCompiler` through Aether's single Boa JNI runtime + Boa-free `libthree_live_kernels`
 * without linking `libthree_live_compiler`.
 */
@RunWith(RobolectricTestRunner::class)
class ThreeLiveHostedBackendTest {
  companion object {
    @BeforeClass
    @JvmStatic
    fun loadNativeCore() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  @Before
  fun setUp() {
    val context: Context = RuntimeEnvironment.getApplication()
    registerThreeLive()
    installHostedThreeCompilerBackend(context)
  }

  @Test
  fun installsHostedBackendWithoutNativeCompilerAndLoadsBoaFreeKernels() {
    assertThat(ThreeCompiler.getBackend()).isSameInstanceAs(AetherThreeCompilerBackend)
    assertThat(ThreeCompiler.isNativeLibraryLoaded).isFalse()
    assertThat(ThreeLiveKernels.ensureLoaded()).isTrue()
    assertThat(ThreeLiveKernels.abiVersion()).isEqualTo(1)
    assertThat(ThreeLiveKernels.kernelCount()).isAtLeast(20)
  }

  @Test
  fun compilesGlbUsdzAndAiProtocolThroughAetherBoa() = runBlocking {
    val script =
      """
      const gear = new THREE.Mesh(
        new THREE.Mechanical.SpurGearGeometry({ teeth: 12, module: 0.05, thickness: 0.04 }),
        new THREE.MeshStandardMaterial(THREE.ProceduralTexture.brushedMetal({ size: 16 }))
      );
      gear.name = 'HostedGear';
      scene.add(gear);
      """
        .trimIndent()

    val scriptsOnly = ThreeLiveCapabilities.parse("scripts")
    val glbBytes =
      ThreeCompiler.compile(script, capabilities = scriptsOnly).use { it.toByteArray() }
    assertThat(glbBytes.size).isGreaterThan(500)
    assertThat(glbBytes.sliceArray(0 until 4).decodeToString()).isEqualTo("glTF")

    val usdzBytes = ThreeCompiler.compileToUsdz(script, capabilities = scriptsOnly)
    assertThat(usdzBytes.size).isGreaterThan(256)
    assertThat(usdzBytes.sliceArray(0 until 4))
      .isEqualTo(byteArrayOf('P'.code.toByte(), 'K'.code.toByte(), 3, 4))
    val fnLen = (usdzBytes[26].toInt() and 0xFF) or ((usdzBytes[27].toInt() and 0xFF) shl 8)
    val extraLen = (usdzBytes[28].toInt() and 0xFF) or ((usdzBytes[29].toInt() and 0xFF) shl 8)
    assertThat((30 + fnLen + extraLen) % 64).isEqualTo(0)

    val transcodedUsdz = ThreeCompiler.glbToUsdz(glbBytes)
    assertThat(transcodedUsdz.sliceArray(0 until 4))
      .isEqualTo(byteArrayOf('P'.code.toByte(), 'K'.code.toByte(), 3, 4))

    val aiReply =
      ThreeCompiler.aiCall(MiniJson.stringify(mapOf("op" to "validate", "code" to script)))
    val parsed = MiniJson.parseObjectOrNull(aiReply)
    assertThat(parsed).isNotNull()
    assertThat(parsed!!["ok"]).isEqualTo(true)
    assertThat((parsed["meshCount"] as Number).toInt()).isEqualTo(1)
  }

  @Test
  fun enforcesScriptsCapabilityOnCompileAndAiNetworkCapabilitiesOnModelEndpoint() {
    assertThrows(ThreeCompilerException::class.java) {
      runBlocking {
        ThreeCompiler.compile(
          "scene.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial()));",
          capabilities = ThreeLiveCapabilities.NONE,
        )
      }
    }

    var connectionOpened = false
    val fakeConnFactory: (URL) -> HttpURLConnection = { url ->
      connectionOpened = true
      FakeJsonHttpURLConnection(url, """{"choices":[{"message":{"content":"const box = 1;"}}]}""")
    }

    // 1. Untrusted route with only `scripts` (no `ai`, no `network`): refused before opening
    // socket.
    val deniedProvider =
      createAetherAIProviderWithGrants(
        hasCapability = { it == "scripts" },
        isNetworkUrlAllowed = { false },
        capabilitySpec = { "scripts" },
        endpoint = "https://ai.example.com/v1/chat/completions",
        openConnection = fakeConnFactory,
      )
    assertThrows(AIEditException::class.java) {
      runBlocking { deniedProvider.complete(listOf(AIChatMessage("user", "add a sphere"))) }
    }
    assertThat(connectionOpened).isFalse()

    // 2. Disallowed origin even when `ai` + `network` are granted: refused before opening socket.
    val wrongOriginProvider =
      createAetherAIProviderWithGrants(
        hasCapability = { it in setOf("scripts", "ai", "network") },
        isNetworkUrlAllowed = { it.startsWith("https://allowed.example.com") },
        capabilitySpec = { "ai network:https@https://allowed.example.com scripts" },
        endpoint = "https://evil.example.com/v1/chat/completions",
        openConnection = fakeConnFactory,
      )
    assertThrows(AIEditException::class.java) {
      runBlocking { wrongOriginProvider.complete(listOf(AIChatMessage("user", "add a sphere"))) }
    }
    assertThat(connectionOpened).isFalse()

    // 3. Allowed origin with `ai` + `network` granted: succeeds and disables redirects.
    val allowedProvider =
      createAetherAIProviderWithGrants(
        hasCapability = { it in setOf("scripts", "ai", "network") },
        isNetworkUrlAllowed = { it.startsWith("https://allowed.example.com") },
        capabilitySpec = { "ai network:https@https://allowed.example.com scripts" },
        endpoint = "https://allowed.example.com/v1/chat/completions",
        openConnection = fakeConnFactory,
      )
    val reply = runBlocking {
      allowedProvider.complete(listOf(AIChatMessage("user", "add a sphere")))
    }
    assertThat(connectionOpened).isTrue()
    assertThat(reply).isEqualTo("const box = 1;")
  }

  private fun packGlbJson(json: String): ByteArray {
    val raw = json.toByteArray(Charsets.UTF_8)
    val pad = (4 - (raw.size % 4)) % 4
    val chunkLen = raw.size + pad
    val total = 12 + 8 + chunkLen
    val bb = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
    bb.putInt(0x46546c67)
    bb.putInt(2)
    bb.putInt(total)
    bb.putInt(chunkLen)
    bb.putInt(0x4e4f534a)
    bb.put(raw)
    repeat(pad) { bb.put(0x20.toByte()) }
    return bb.array()
  }

  @Test
  fun extractsSceneMetadataMatchingWebPrecedenceAndSupportsSceneEditor() = runBlocking {
    val generic =
      packGlbJson(
        """
        {
          "asset":{"version":"2.0"},
          "scene":0,
          "scenes":[{"nodes":[0]}],
          "nodes":[{"name":"EspressoBody","mesh":0}],
          "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],
          "accessors":[{"count":24},{"count":36}]
        }
        """
          .trimIndent()
      )
    val genericMeta = extractSceneMetadataFromGlb(generic)
    assertThat(genericMeta.hasWalkable).isFalse()
    assertThat(genericMeta.hasBookmarks).isFalse()
    assertThat(genericMeta.bookmarkNamesJson).isEqualTo("[]")
    assertThat(genericMeta.hasSolar).isFalse()
    assertThat(genericMeta.solarMetaJson).isEqualTo("{}")
    assertThat(genericMeta.layerNamesJson).isEqualTo("""["EspressoBody"]""")
    assertThat(genericMeta.meshCount).isEqualTo(1)
    assertThat(genericMeta.triCount).isEqualTo(12)

    val rich =
      packGlbJson(
        """
        {
          "asset":{"version":"2.0"},
          "scene":0,
          "scenes":[{"nodes":[0,3,4],"extras":{
            "bookmarks":[{"name":"Living Room"},{"name":"Kitchen"}],
            "xr":{"solar":{"latitude":37.77,"longitude":-122.42}}
          }}],
          "nodes":[
            {"name":"FloorGroup","extras":{"layer":"Structure"},"children":[1,2]},
            {"name":"OakFloor","mesh":0,"extras":{"walkable":true}},
            {"name":"__internalCollider","mesh":0},
            {"name":"PatioNode","extras":{"bookmark":{"name":"Patio"}}},
            {"name":"DisabledBookmark","extras":{"bookmark":false}}
          ],
          "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
          "accessors":[{"count":18}]
        }
        """
          .trimIndent()
      )
    val richMeta = extractSceneMetadataFromGlb(rich)
    assertThat(richMeta.hasWalkable).isTrue()
    assertThat(richMeta.hasBookmarks).isTrue()
    assertThat(richMeta.bookmarkNamesJson).isEqualTo("""["Living Room","Kitchen","Patio"]""")
    assertThat(richMeta.hasSolar).isTrue()
    assertThat(richMeta.solarMetaJson).contains("37.77")
    assertThat(richMeta.layerNamesJson).isEqualTo("""["Structure"]""")
    assertThat(richMeta.meshCount).isEqualTo(1)
    assertThat(richMeta.triCount).isEqualTo(6)

    // SceneEditor append -> accept -> remove -> accept round-trip on hosted Boa-compiled GLBs.
    val caps = ThreeLiveCapabilities.parse("scripts")
    val baseGlb =
      ThreeCompiler.compile(
          "const b = new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshStandardMaterial()); b.name='Base'; scene.add(b);",
          capabilities = caps,
        )
        .use { it.toByteArray() }
    val addGlb =
      ThreeCompiler.compile(
          "const s = new THREE.Mesh(new THREE.BoxGeometry(0.5,0.5,0.5), new THREE.MeshStandardMaterial()); s.name='Added'; scene.add(s);",
          capabilities = caps,
        )
        .use { it.toByteArray() }
    val editor = SceneEditor(baseGlb)
    val appended = editor.previewNodeEdit(addGlb, SceneEditOptions(op = SceneEditOp.APPEND))
    assertThat(appended.applied).isTrue()
    assertThat(editor.acceptNodeEdit().applied).isTrue()
    val removed =
      editor.previewNodeEdit(null, SceneEditOptions(target = "Added", op = SceneEditOp.REMOVE))
    assertThat(removed.applied).isTrue()
    assertThat(editor.acceptNodeEdit().applied).isTrue()
  }

  private class FakeJsonHttpURLConnection(url: URL, private val responseBody: String) :
    HttpURLConnection(url) {
    private val requestBytes = ByteArrayOutputStream()

    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getOutputStream(): OutputStream = requestBytes

    override fun getResponseCode(): Int {
      check(!instanceFollowRedirects) { "Expected redirects to be disabled" }
      return HTTP_OK
    }

    override fun getInputStream(): InputStream =
      ByteArrayInputStream(responseBody.toByteArray(Charsets.UTF_8))
  }
}
