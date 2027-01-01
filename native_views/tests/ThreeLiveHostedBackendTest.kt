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
import android.net.Uri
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
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import kotlin.concurrent.thread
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
    assertThat(genericMeta.threeLiveJson).isEqualTo("{}")

    val rich =
      packGlbJson(
        """
        {
          "asset":{"version":"2.0"},
          "scene":0,
          "scenes":[{"nodes":[0,3,4],"extras":{
            "bookmarks":[{"name":"Living Room"},{"name":"Kitchen"}],
            "xr":{"solar":{"latitude":37.77,"longitude":-122.42}},
            "threeLive":{
              "title":"Modern Residence",
              "subtitle":"San Francisco, CA",
              "cameraOptions":{"cameraOrbit":"30deg 80deg 18m","fieldOfView":"38deg"},
              "viewer":{"toneMapping":"aces","exposure":"auto"},
              "buildCmd":"echo should-strip"
            }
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
    assertThat(richMeta.threeLiveJson).contains("Modern Residence")
    assertThat(richMeta.threeLiveJson).contains("San Francisco, CA")
    assertThat(richMeta.threeLiveJson).contains("30deg 80deg 18m")
    assertThat(richMeta.threeLiveJson).contains("aces")
    assertThat(richMeta.threeLiveJson).doesNotContain("buildCmd")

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

  @Test
  fun sceneUrlAcceptsHttpsLoopbackHttpAndFileOnly() {
    val accepted =
      listOf(
        "https://example.com/model.glb",
        "HTTPS://EXAMPLE.COM/model.glb?v=1",
        "http://127.0.0.1:4310/project/model.glb",
        "http://localhost/model.glb",
        "http://localhost:8080/a/b.glb?v=2",
        "http://[::1]:4310/model.glb",
        "file:///data/user/0/app/cache/model.glb",
        "file:///data/user/0/app/files/my%20model.glb?v=3",
      )
    for (url in accepted) {
      assertThat(ThreeLiveConfig(sceneSrc = "  $url  ").sceneUrl).isEqualTo(url)
    }

    val rejected =
      listOf(
        "",
        "   ",
        "http://example.com/model.glb",
        "http://localhost.evil.com/model.glb",
        "http://127.0.0.1.evil.com/model.glb",
        "http://user@127.0.0.1:4310/model.glb",
        "http://localhost:4310@example.com/model.glb",
        "https://example.com/model.usdz",
        "https://example.com/model.USDZ?token=1",
        "http://127.0.0.1:4310/model.usdz#frag",
        "file:///data/user/0/app/cache/model.usdz",
        "javascript:alert(1)",
        "content://com.example.provider/model.glb",
        "data:model/gltf-binary;base64,AAAA",
      )
    for (url in rejected) {
      assertThat(ThreeLiveConfig(sceneSrc = url).sceneUrl).isEmpty()
    }
  }

  @Test
  fun resolveAppLocalGlbFileConfinesToCacheAndFilesDirs() {
    val context: Context = RuntimeEnvironment.getApplication()
    val payload = byteArrayOf(0x67, 0x6C, 0x54, 0x46, 0x02, 0x00)

    val cacheDir = File(context.cacheDir, "studio models").apply { mkdirs() }
    val cachedFile = File(cacheDir, "my model.glb").apply { writeBytes(payload) }
    val cachedUri = Uri.fromFile(cachedFile).toString() + "?v=2"
    assertThat(readAppLocalGlbBytes(cachedUri, context)).isEqualTo(payload)

    val filesFile = File(context.filesDir, "saved.glb").apply { writeBytes(payload) }
    assertThat(readAppLocalGlbBytes(Uri.fromFile(filesFile).toString(), context)).isEqualTo(payload)

    // Oversized file is rejected.
    assertThat(resolveAppLocalGlbFile(cachedUri, context, maxBytes = 4)).isNull()
    assertThat(readAppLocalGlbBytes(cachedUri, context, maxBytes = 4)).isNull()

    // Directory, missing file, .usdz, and non-empty file:// authority are rejected.
    assertThat(resolveAppLocalGlbFile(Uri.fromFile(context.cacheDir).toString(), context)).isNull()
    assertThat(
        resolveAppLocalGlbFile(Uri.fromFile(File(context.cacheDir, "missing.glb")).toString(), context)
      )
      .isNull()
    val usdzFile = File(context.cacheDir, "scene.usdz").apply { writeBytes(payload) }
    assertThat(resolveAppLocalGlbFile(Uri.fromFile(usdzFile).toString(), context)).isNull()
    assertThat(resolveAppLocalGlbFile("file://evil/share/model.glb", context)).isNull()

    // Outside directory, sibling prefix, traversal, and escaping symlinks are rejected.
    val siblingDir =
      File(context.cacheDir.parentFile, context.cacheDir.name + "_evil").apply { mkdirs() }
    val siblingFile = File(siblingDir, "secret.glb").apply { writeBytes(payload) }
    try {
      assertThat(resolveAppLocalGlbFile(Uri.fromFile(siblingFile).toString(), context)).isNull()
      val traversal =
        "file://${context.cacheDir.canonicalPath}/../${siblingDir.name}/secret.glb"
      assertThat(resolveAppLocalGlbFile(traversal, context)).isNull()

      val escapeLink = File(context.cacheDir, "escape.glb").apply { delete() }
      Files.createSymbolicLink(escapeLink.toPath(), siblingFile.toPath())
      assertThat(resolveAppLocalGlbFile(Uri.fromFile(escapeLink).toString(), context)).isNull()
      escapeLink.delete()

      val usdzLink = File(context.cacheDir, "disguised.glb").apply { delete() }
      Files.createSymbolicLink(usdzLink.toPath(), usdzFile.toPath())
      assertThat(resolveAppLocalGlbFile(Uri.fromFile(usdzLink).toString(), context)).isNull()
      usdzLink.delete()
    } finally {
      siblingFile.delete()
      siblingDir.delete()
      cachedFile.delete()
      cacheDir.delete()
      filesFile.delete()
      usdzFile.delete()
    }
  }

  @Test
  fun loadGlbBytesEnforcesCapabilitiesForFileAndLoopbackHttp() = runBlocking {
    val context: Context = RuntimeEnvironment.getApplication()
    val payload = "glTF-test-bytes".toByteArray(Charsets.UTF_8)
    val localFile = File(context.cacheDir, "cap_check.glb").apply { writeBytes(payload) }
    val localUri = Uri.fromFile(localFile).toString()

    try {
      assertThat(
          loadGlbBytes(ThreeLiveConfig(sceneSrc = localUri), ThreeLiveCapabilities.parse("all"), context)
        )
        .isEqualTo(payload)
      assertThat(
          loadGlbBytes(
            ThreeLiveConfig(sceneSrc = localUri),
            ThreeLiveCapabilities.parse("storage"),
            context,
          )
        )
        .isEqualTo(payload)
      // Untrusted routes hold only `scripts`, and `remote_content` alone must not read app storage.
      assertThat(
          loadGlbBytes(
            ThreeLiveConfig(sceneSrc = localUri),
            ThreeLiveCapabilities.parse("scripts"),
            context,
          )
        )
        .isNull()
      assertThat(
          loadGlbBytes(
            ThreeLiveConfig(sceneSrc = localUri),
            ThreeLiveCapabilities.parse("remote_content"),
            context,
          )
        )
        .isNull()
    } finally {
      localFile.delete()
    }

    ServerSocket(0, 4, InetAddress.getByName("127.0.0.1")).use { server ->
      val worker =
        thread(isDaemon = true) {
          repeat(2) {
            server.accept().use { sock ->
              val reqLine = sock.getInputStream().bufferedReader().readLine().orEmpty()
              val out = sock.getOutputStream()
              if (reqLine.startsWith("GET /redirect")) {
                out.write(
                  "HTTP/1.1 302 Found\r\nLocation: http://example.com/x.glb\r\nContent-Length: 0\r\n\r\n"
                    .toByteArray(Charsets.US_ASCII)
                )
              } else {
                out.write(
                  "HTTP/1.1 200 OK\r\nContent-Length: ${payload.size}\r\nConnection: close\r\n\r\n"
                    .toByteArray(Charsets.US_ASCII)
                )
                out.write(payload)
              }
              out.flush()
            }
          }
        }
      val okUrl = "http://127.0.0.1:${server.localPort}/model.glb"
      val redirUrl = "http://127.0.0.1:${server.localPort}/redirect"
      assertThat(
          loadGlbBytes(ThreeLiveConfig(sceneSrc = okUrl), ThreeLiveCapabilities.parse("scripts"), context)
        )
        .isNull()
      assertThat(
          loadGlbBytes(
            ThreeLiveConfig(sceneSrc = okUrl),
            ThreeLiveCapabilities.parse("network:https remote_content"),
            context,
          )
        )
        .isNull()
      assertThat(
          loadGlbBytes(ThreeLiveConfig(sceneSrc = okUrl), ThreeLiveCapabilities.parse("all"), context)
        )
        .isEqualTo(payload)
      assertThat(
          loadGlbBytes(ThreeLiveConfig(sceneSrc = redirUrl), ThreeLiveCapabilities.parse("all"), context)
        )
        .isNull()
      worker.join(5_000)
    }
  }

  @Test
  fun parsesNumericAndBooleanBloomAttributes() {
    assertThat(parseBloomAttr(null)).isEqualTo(ParsedBloom(false, 0f, false))
    assertThat(parseBloomAttr("")).isEqualTo(ParsedBloom(false, 0f, false))
    assertThat(parseBloomAttr("0")).isEqualTo(ParsedBloom(false, 0f, false))
    assertThat(parseBloomAttr("0.0")).isEqualTo(ParsedBloom(false, 0f, false))
    assertThat(parseBloomAttr("false")).isEqualTo(ParsedBloom(false, 0f, true))
    assertThat(parseBloomAttr("off")).isEqualTo(ParsedBloom(false, 0f, true))
    assertThat(parseBloomAttr("none")).isEqualTo(ParsedBloom(false, 0f, true))
    assertThat(parseBloomAttr("true")).isEqualTo(ParsedBloom(true, 0.35f, false))
    assertThat(parseBloomAttr("on")).isEqualTo(ParsedBloom(true, 0.35f, false))
    assertThat(parseBloomAttr("0.02")).isEqualTo(ParsedBloom(true, 0.02f, false))
    assertThat(parseBloomAttr("0.75")).isEqualTo(ParsedBloom(true, 0.75f, false))
    assertThat(parseBloomAttr("9.5")).isEqualTo(ParsedBloom(true, 5f, false))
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

  @Test
  fun hostFunctionsRegisterTrustedOnlyAndIsolateByStateStore() {
    val expected =
      listOf(
        "threeLive.readCamera",
        "threeLive.getBounds",
        "threeLive.capturePhoto",
        "threeLive.activateAR",
        "threeLive.exportModel",
        "threeLive.encodeSceneLink",
        "threeLive.decodeSceneLink",
        "threeLive.robotics",
      )
    for (id in expected) {
      assertThat(com.google.aetherux.render.HostFunctionRegistry.isRegistered(id)).isTrue()
      assertThat(com.google.aetherux.render.HostFunctionRegistry.isCallable(id, isTrusted = false))
        .isFalse()
      assertThat(com.google.aetherux.render.HostFunctionRegistry.isCallable(id, isTrusted = true))
        .isTrue()
    }

    val storeA = com.google.aetherux.render.StateStore()
    val storeB = com.google.aetherux.render.StateStore()
    ThreeLiveViewRegistry.clear()
    try {
      val handleA =
        object : ThreeLiveViewHandle {
          override val viewId = "main"
          override val appContext: Context? = RuntimeEnvironment.getApplication()
          override fun readCamera() = mapOf("orbit" to "10deg 80deg 2m")
          override fun getBounds(meshes: Set<String>?) = mapOf("radius" to 1.0)
          override fun capturePhoto(
            optionsJson: String,
            store: com.google.aetherux.render.StateStore,
            onDone: (Result<Map<String, Any?>>) -> Unit,
          ) = onDone(Result.success(mapOf("blobId" to "blob_x")))
          override fun activateAR() = mapOf("supported" to false)
          override fun currentGlbBytes(): ByteArray? = null
          override fun roboticsOp(
            args: Map<String, Any?>,
            store: com.google.aetherux.render.StateStore,
            onDone: (Result<Map<String, Any?>>) -> Unit,
          ) = onDone(Result.success(mapOf("ok" to false, "supported" to false, "ready" to false)))
        }
      val handleA2 =
        object : ThreeLiveViewHandle by handleA {
          override val viewId = "aux"
        }
      ThreeLiveViewRegistry.register(storeA, handleA)
      assertThat(ThreeLiveViewRegistry.resolve(storeA, null)).isSameInstanceAs(handleA)
      assertThrows(IllegalStateException::class.java) {
        ThreeLiveViewRegistry.resolve(storeB, null)
      }
      assertThrows(IllegalStateException::class.java) {
        ThreeLiveViewRegistry.resolve(storeB, "main")
      }
      ThreeLiveViewRegistry.register(storeA, handleA2)
      assertThrows(IllegalStateException::class.java) {
        ThreeLiveViewRegistry.resolve(storeA, null)
      }
      assertThat(ThreeLiveViewRegistry.resolve(storeA, "aux")).isSameInstanceAs(handleA2)
      ThreeLiveViewRegistry.unregister(storeA, handleA)
      ThreeLiveViewRegistry.unregister(storeA, handleA2)
      assertThrows(IllegalStateException::class.java) {
        ThreeLiveViewRegistry.resolve(storeA, null)
      }
    } finally {
      ThreeLiveViewRegistry.clear()
      storeA.close()
      storeB.close()
    }
  }

  @Test
  fun sceneLinkCodecMatchesRustVectorAndRejectsBombs() {
    val sample = "scene.add(new THREE.Mesh());"
    val enc = ThreeLiveSceneLinkCodec.encode(sample)
    val param = enc["param"] as String
    assertThat(param).startsWith("s=z:")
    assertThat(ThreeLiveSceneLinkCodec.decode(enc["hash"] as String)["code"]).isEqualTo(sample)
    assertThat(
        ThreeLiveSceneLinkCodec.decode("#s=z:K05OzUvVS0xJ0chLLVcI8QhyddXzTS3O0NDUtAYA")["code"]
      )
      .isEqualTo(sample)

    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.encode("x".repeat(128 * 1024 + 1))
    }
    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.decode("s=z:bad+char/pad=")
    }
    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.decode("s=v2:AAAA")
    }
    val deflater = java.util.zip.Deflater(java.util.zip.Deflater.BEST_COMPRESSION, true)
    val raw = ByteArray(300 * 1024) { 'A'.code.toByte() }
    val out = ByteArrayOutputStream()
    val buf = ByteArray(16 * 1024)
    deflater.setInput(raw)
    deflater.finish()
    while (!deflater.finished()) {
      val n = deflater.deflate(buf)
      if (n > 0) out.write(buf, 0, n)
    }
    deflater.end()
    val bombB64 =
      android.util.Base64.encodeToString(
        out.toByteArray(),
        android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP,
      )
    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.decode("s=z:$bombB64")
    }

    // Empty string and non-ASCII UTF-8 round-trip.
    val emptyEnc = ThreeLiveSceneLinkCodec.encode("")
    assertThat(ThreeLiveSceneLinkCodec.decode(emptyEnc["payload"] as String)["code"]).isEqualTo("")
    val unicode = "// café 日本語 🚀"
    val unicodeEnc = ThreeLiveSceneLinkCodec.encode(unicode)
    assertThat(ThreeLiveSceneLinkCodec.decode(unicodeEnc["param"] as String)["code"])
      .isEqualTo(unicode)

    // Invalid UTF-8 payload rejected.
    val badUtf8Def = java.util.zip.Deflater(java.util.zip.Deflater.DEFAULT_COMPRESSION, true)
    val badUtf8Out = ByteArrayOutputStream()
    badUtf8Def.setInput(byteArrayOf(0xFF.toByte(), 0xFE.toByte(), 0x80.toByte()))
    badUtf8Def.finish()
    while (!badUtf8Def.finished()) {
      val n = badUtf8Def.deflate(buf)
      if (n > 0) badUtf8Out.write(buf, 0, n)
    }
    badUtf8Def.end()
    val badUtf8B64 =
      android.util.Base64.encodeToString(
        badUtf8Out.toByteArray(),
        android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP,
      )
    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.decode("s=z:$badUtf8B64")
    }

    // Truncated DEFLATE payload rejected.
    val truncated =
      android.util.Base64.encodeToString(
        byteArrayOf(0x78.toByte(), 0x9C.toByte(), 0x05.toByte()),
        android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP,
      )
    assertThrows(IllegalArgumentException::class.java) {
      ThreeLiveSceneLinkCodec.decode("s=z:$truncated")
    }

    // parseMeshesArg validation.
    assertThat(parseMeshesArg(null)).isNull()
    assertThat(parseMeshesArg("  ")).isNull()
    assertThat(parseMeshesArg("[]")).isNull()
    assertThat(parseMeshesArg("""["Chair","Table"]""")).containsExactly("Chair", "Table")
    assertThrows(IllegalArgumentException::class.java) { parseMeshesArg("Chair") }
    assertThrows(IllegalArgumentException::class.java) { parseMeshesArg("[1, 2]") }
  }

  @Test
  fun hostFunctionHandlersExecuteEndToEndAndRespectRawArgsAndOverrides() {
    val handlers = createThreeLiveHostFunctions()
    fun invoke(
      id: String,
      store: com.google.aetherux.render.StateStore? = null,
      args: Map<String, String> = emptyMap(),
      rawArgsJson: String = "",
    ): Result<com.google.aetherux.render.HostFunctionReply?> {
      val latch = java.util.concurrent.CountDownLatch(1)
      var outcome: Result<com.google.aetherux.render.HostFunctionReply?>? = null
      val call =
        com.google.aetherux.render.HostFunctionCall(
          functionId = id,
          instanceId = "",
          args = args,
          payload = ByteArray(0),
          payloadType = "",
          stateStore = store,
          rawArgsJson = rawArgsJson,
        )
      handlers.getValue(id).invoke(call) { r ->
        outcome = r
        latch.countDown()
      }
      assertThat(latch.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      return outcome!!
    }

    // encodeSceneLink / decodeSceneLink with rawArgsJson type checking.
    val encRes =
      invoke(
        "threeLive.encodeSceneLink",
        args = mapOf("code" to "const x = 1;"),
        rawArgsJson = """{"code":"const x = 1;"}""",
      )
    val encObj = MiniJson.parseObjectOrNull(encRes.getOrThrow()!!.resultJson!!)!!
    val decRes =
      invoke(
        "threeLive.decodeSceneLink",
        args = mapOf("payload" to (encObj["hash"] as String)),
        rawArgsJson = MiniJson.stringify(mapOf("payload" to encObj["hash"])),
      )
    assertThat(MiniJson.parseObjectOrNull(decRes.getOrThrow()!!.resultJson!!)!!["code"])
      .isEqualTo("const x = 1;")
    assertThat(
        invoke(
          "threeLive.encodeSceneLink",
          args = mapOf("code" to "null"),
          rawArgsJson = """{"code":null}""",
        ).exceptionOrNull()?.message
      )
      .contains("TypeError")
    assertThat(
        invoke(
          "threeLive.encodeSceneLink",
          args = mapOf("code" to "123"),
          rawArgsJson = """{"code":123}""",
        ).exceptionOrNull()?.message
      )
      .contains("TypeError")
    assertThat(
        invoke(
          "threeLive.decodeSceneLink",
          args = mapOf("payload" to "42"),
          rawArgsJson = """{"payload":42}""",
        ).exceptionOrNull()?.message
      )
      .contains("TypeError")

    val store = com.google.aetherux.render.StateStore()
    ThreeLiveViewRegistry.clear()
    try {
      // Missing view fails cleanly.
      assertThat(invoke("threeLive.readCamera", store = store).exceptionOrNull()?.message)
        .contains("No mounted")
      assertThat(
          invoke(
            "threeLive.exportModel",
            store = store,
            args = mapOf("format" to "obj"),
            rawArgsJson = """{"format":"obj"}""",
          ).exceptionOrNull()?.message
        )
        .contains("glb")

      var seenMeshes: Set<String>? = setOf("UNSET")
      val handle =
        object : ThreeLiveViewHandle {
          override val viewId = "main"
          override val appContext: Context? = RuntimeEnvironment.getApplication()
          override fun readCamera() = mapOf("orbit" to "10deg 80deg 2m", "fovDeg" to 30.0)
          override fun getBounds(meshes: Set<String>?): Map<String, Any?> {
            seenMeshes = meshes
            return mapOf("radius" to 2.5)
          }
          override fun capturePhoto(
            optionsJson: String,
            store: com.google.aetherux.render.StateStore,
            onDone: (Result<Map<String, Any?>>) -> Unit,
          ) = onDone(Result.success(mapOf("blobId" to "blob_test", "options" to optionsJson)))
          override fun activateAR() = mapOf("supported" to true, "activated" to true)
          override fun currentGlbBytes(): ByteArray? = byteArrayOf(0x67, 0x6C, 0x54, 0x46)
          override fun roboticsOp(
            args: Map<String, Any?>,
            store: com.google.aetherux.render.StateStore,
            onDone: (Result<Map<String, Any?>>) -> Unit,
          ) = onDone(Result.success(mapOf("ok" to true, "supported" to true, "ready" to true)))
        }
      ThreeLiveViewRegistry.register(store, handle)

      // { viewId: null } and { meshes: null } are treated as omitted (not string "null").
      val cam = invoke("threeLive.readCamera", store = store, rawArgsJson = """{"viewId":null}""")
      assertThat(cam.getOrThrow()!!.resultJson).contains("10deg 80deg 2m")
      assertThat(
          invoke("threeLive.readCamera", store = store, rawArgsJson = """{"viewId":99}""")
            .exceptionOrNull()?.message
        )
        .contains("TypeError")
      val bnd =
        invoke(
          "threeLive.getBounds",
          store = store,
          rawArgsJson = """{"viewId":null,"meshes":null}""",
        )
      assertThat(bnd.getOrThrow()!!.resultJson).contains("2.5")
      assertThat(seenMeshes).isNull()
      assertThat(
          invoke("threeLive.getBounds", store = store, rawArgsJson = """{"meshes":[123]}""")
            .exceptionOrNull()?.message
        )
        .contains("TypeError")
      assertThat(invoke("threeLive.activateAR", store = store).getOrThrow()!!.resultJson)
        .contains("\"activated\":true")
      val exp =
        invoke(
          "threeLive.exportModel",
          store = store,
          rawArgsJson = """{"format":"glb","viewId":null}""",
        )
      val expObj = MiniJson.parseObjectOrNull(exp.getOrThrow()!!.resultJson!!)!!
      assertThat(expObj["mimeType"]).isEqualTo("model/gltf-binary")
      assertThat((expObj["byteLength"] as Number).toInt()).isEqualTo(4)

      // Ambiguous view lookup fails when two handles are registered.
      val second = object : ThreeLiveViewHandle by handle { override val viewId = "aux" }
      ThreeLiveViewRegistry.register(store, second)
      assertThat(invoke("threeLive.readCamera", store = store).exceptionOrNull()?.message)
        .contains("pass viewId")

      // App-authored override is preserved when registerThreeLiveHostFunctions() runs again.
      val sentinel = byteArrayOf(7, 8, 9)
      com.google.aetherux.render.HostFunctionRegistry.register("threeLive.readCamera") { sentinel }
      registerThreeLiveHostFunctions()
      val got =
        com.google.aetherux.render.HostFunctionRegistry.invoke(
          com.google.aetherux.render.HostFunctionCall(
            "threeLive.readCamera",
            "",
            emptyMap(),
            ByteArray(0),
            "",
          ),
          isTrusted = true,
        )
      assertThat(got).isSameInstanceAs(sentinel)
    } finally {
      com.google.aetherux.render.HostFunctionRegistry.unregister("threeLive.readCamera")
      registerThreeLiveHostFunctions()
      ThreeLiveViewRegistry.clear()
      com.google.aetherux.render.AetherBlobRegistry.releaseAll(store)
      store.close()
    }
  }
}
