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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.views.threelive

import android.content.Context
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.ScriptModules
import com.google.threelive.MiniJson
import com.google.threelive.ThreeCompiler
import com.google.threelive.ThreeCompilerBackend
import com.google.threelive.ThreeCompilerException
import com.google.threelive.ThreeLiveCapabilities
import com.google.threelive.ThreeLiveKernels
import com.google.threelive.ai.AIChatMessage
import com.google.threelive.ai.AIChatProvider
import com.google.threelive.ai.AIEditException
import com.google.threelive.ai.AIProvider
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal const val THREE_LIVE_MODULE_NAME = "@aether/three-live"
internal const val THREE_LIVE_KERNEL_EXTENSION = "three-live"

// The kernel library's C ABI v1 exports (`three_live_kernels.h`).
private const val THREE_LIVE_KERNELS_TABLE = "three_live_kernels_table"
private const val THREE_LIVE_KERNELS_ABI = "three_live_kernels_abi_version"
private const val THREE_LIVE_KERNEL_FREE = "three_live_kernel_free"
internal const val THREE_LIVE_LIMITS_JSON =
  """{"loopIterations":250000,"recursion":256,"stackSlots":262144,"callCeilingMs":5000,"loadCeilingMs":10000}"""

private const val BUNDLED_INDEX_ASSET = "aether_script_modules.json"
private val FALLBACK_ASSET_PATHS =
  listOf(
    "aether_three_live/three_live_host_bridge.js",
    "aether_three_live/three-live-compiler-bundle.min.js",
    "aether_three_live/three-live-kits.min.js",
    "aether_three_live/three_live_host_init.js",
  )

/**
 * Installs [AetherThreeCompilerBackend] as the active [ThreeCompilerBackend] so
 * `@aether/three-live` compiles GLB / USDZ scenes and runs AI protocol calls inside Aether's single
 * Boa runtime.
 */
fun installHostedThreeCompilerBackend(context: Context? = null) {
  context?.applicationContext?.let { AetherThreeCompilerBackend.rememberApplicationContext(it) }
  ThreeCompiler.setBackend(AetherThreeCompilerBackend)
}

/**
 * Creates a Three-Live [AIProvider] bound to an Aether [NativeViewScope]'s capability grants.
 *
 * Outbound model endpoint requests require both `ai` and `network` capabilities on the active route
 * and must pass [NativeViewScope.isNetworkUrlAllowed] (enforcing concrete origin allowlists on
 * untrusted routes and disabling HTTP redirects).
 */
fun createAetherAIProvider(
  scope: NativeViewScope,
  endpoint: String,
  model: String? = null,
  headers: Map<String, String> = emptyMap(),
): AIProvider =
  createAetherAIProviderWithGrants(
    hasCapability = scope::hasCapability,
    isNetworkUrlAllowed = scope::isNetworkUrlAllowed,
    capabilitySpec = scope::capabilitySpec,
    endpoint = endpoint,
    model = model,
    headers = headers,
  )

internal fun createAetherAIProviderWithGrants(
  hasCapability: (String) -> Boolean,
  isNetworkUrlAllowed: (String) -> Boolean,
  capabilitySpec: () -> String,
  endpoint: String,
  model: String? = null,
  headers: Map<String, String> = emptyMap(),
  openConnection: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection },
): AIProvider {
  val provider =
    AIChatProvider(
      endpoint = endpoint,
      model = model,
      headers = headers,
      openConnection = { url ->
        val rawUrl = url.toString()
        if (!hasCapability("ai") || !hasCapability("network") || !isNetworkUrlAllowed(rawUrl)) {
          throw AIEditException(
            "ThreeLive AI endpoint denied by Aether route capability policy (requires 'ai' and 'network')."
          )
        }
        openConnection(url).apply { instanceFollowRedirects = false }
      },
      capabilities = ThreeLiveCapabilities.parse(capabilitySpec()),
    )
  return AIProvider { messages: List<AIChatMessage> ->
    if (!hasCapability("ai") || !hasCapability("network") || !isNetworkUrlAllowed(endpoint)) {
      throw AIEditException(
        "ThreeLive AI endpoint denied by Aether route capability policy (requires 'ai' and 'network')."
      )
    }
    provider.capabilities = ThreeLiveCapabilities.parse(capabilitySpec())
    provider.complete(messages)
  }
}

/**
 * Hosted [ThreeCompilerBackend] executing `three-live-compiler-bundle.min.js` inside an isolated
 * realm of Aether's Boa runtime, accelerated by Boa-free C-ABI v1 `three_live_kernels`.
 */
object AetherThreeCompilerBackend : ThreeCompilerBackend {
  private val lock = Any()
  @Volatile private var appContext: Context? = null
  @Volatile private var kernelsRegistered = false
  @Volatile private var moduleRegistered = false

  internal fun rememberApplicationContext(context: Context) {
    appContext = context.applicationContext ?: context
  }

  internal fun resetForTesting() {
    synchronized(lock) { moduleRegistered = false }
  }

  private fun ensureKernelsRegisteredLocked() {
    if (kernelsRegistered) return
    if (ThreeLiveKernels.ensureLoaded()) {
      try {
        ScriptModules.registerKernelLibrary(
          extension = THREE_LIVE_KERNEL_EXTENSION,
          library = "libthree_live_kernels.so",
          tableSymbol = THREE_LIVE_KERNELS_TABLE,
          abiSymbol = THREE_LIVE_KERNELS_ABI,
          freeSymbol = THREE_LIVE_KERNEL_FREE,
        )
        kernelsRegistered = true
        return
      } catch (_: ScriptModules.ScriptModuleException) {
        // Fall through to Bazel shared library name or pure-JS fallback.
      }
    }
    try {
      System.loadLibrary("three_live_kernels_shared")
      ScriptModules.registerKernelLibrary(
        extension = THREE_LIVE_KERNEL_EXTENSION,
        library = "libthree_live_kernels_shared.so",
        tableSymbol = THREE_LIVE_KERNELS_TABLE,
        abiSymbol = THREE_LIVE_KERNELS_ABI,
        freeSymbol = THREE_LIVE_KERNEL_FREE,
      )
      kernelsRegistered = true
    } catch (_: UnsatisfiedLinkError) {
      // Missing native kernels are normal in pure-JVM environments: ThreeEngine uses JS fallbacks.
    } catch (_: ScriptModules.ScriptModuleException) {
      // Pure-JS fallbacks remain active.
    }
  }

  internal fun ensureModuleRegistered(context: Context? = null) {
    context?.let { rememberApplicationContext(it) }
    if (moduleRegistered) return
    synchronized(lock) {
      if (moduleRegistered) return
      ensureKernelsRegisteredLocked()
      val resolvedContext = appContext ?: discoverApplicationContext()
      if (resolvedContext != null && tryRegisterFromStagedIndex(resolvedContext)) {
        moduleRegistered = true
        return
      }
      val sources =
        loadFallbackSources(resolvedContext)
          ?: throw ThreeCompilerException(
            "Three-Live hosted compiler bundle assets are missing; stage script_modules or link three_live_android assets."
          )
      try {
        ScriptModules.register(
          name = THREE_LIVE_MODULE_NAME,
          sources = sources,
          limitsJson = THREE_LIVE_LIMITS_JSON,
          kernelExtensions = listOf(THREE_LIVE_KERNEL_EXTENSION),
        )
        moduleRegistered = true
      } catch (e: ScriptModules.ScriptModuleException) {
        throw ThreeCompilerException(e.message ?: "Failed to register @aether/three-live module", e)
      }
    }
  }

  private fun tryRegisterFromStagedIndex(context: Context): Boolean {
    val indexText =
      try {
        context.assets.open(BUNDLED_INDEX_ASSET).use { it.readBytes().decodeToString() }
      } catch (_: IOException) {
        return false
      }
    if (!indexText.contains(THREE_LIVE_MODULE_NAME)) return false
    return try {
      ScriptModules.registerBundled(context)
    } catch (e: ScriptModules.ScriptModuleException) {
      throw ThreeCompilerException(
        e.message ?: "Failed to register staged @aether/three-live script module",
        e,
      )
    }
  }

  private fun loadFallbackSources(context: Context?): List<String>? {
    if (context != null) {
      val fromAssets =
        try {
          FALLBACK_ASSET_PATHS.map { path ->
            context.assets.open(path).use { it.readBytes().decodeToString() }
          }
        } catch (_: IOException) {
          null
        }
      if (fromAssets != null) return fromAssets
    }
    val loader = AetherThreeCompilerBackend::class.java.classLoader ?: return null
    return try {
      FALLBACK_ASSET_PATHS.map { path ->
        val stream =
          loader.getResourceAsStream(path) ?: loader.getResourceAsStream("/$path") ?: return null
        stream.use { it.readBytes().decodeToString() }
      }
    } catch (_: IOException) {
      null
    }
  }

  private fun discoverApplicationContext(): Context? =
    try {
      val cls = Class.forName("android.app.ActivityThread")
      cls.getMethod("currentApplication").invoke(null) as? Context
    } catch (_: Throwable) {
      null
    }

  private fun callBytes(functionPath: String, args: List<ScriptModules.Arg>): ByteArray {
    ensureModuleRegistered()
    val value =
      try {
        ScriptModules.call(THREE_LIVE_MODULE_NAME, functionPath, args)
      } catch (e: ScriptModules.ScriptModuleException) {
        throw ThreeCompilerException(e.message ?: "Three-Live compilation failed", e)
      }
    val bytes =
      (value as? ScriptModules.Value.Bytes)?.value
        ?: throw ThreeCompilerException(
          "Three-Live $functionPath returned unexpected value type ${value::class.simpleName}"
        )
    if (bytes.isEmpty()) {
      throw ThreeCompilerException("Three-Live $functionPath produced empty output")
    }
    return bytes
  }

  override suspend fun compileToGlb(script: String): ByteArray =
    withContext(Dispatchers.IO) {
      callBytes("ThreeEngine.compileToGLB", listOf(ScriptModules.Arg.Str(script)))
    }

  override suspend fun compileToUsdz(script: String): ByteArray =
    withContext(Dispatchers.IO) {
      callBytes("ThreeEngine.compileToUSDZ", listOf(ScriptModules.Arg.Str(script)))
    }

  override suspend fun glbToUsdz(glbBytes: ByteArray): ByteArray =
    withContext(Dispatchers.IO) {
      if (glbBytes.isEmpty()) {
        throw ThreeCompilerException("Null or empty GLB data provided")
      }
      callBytes("ThreeEngine.glbToUSDZ", listOf(ScriptModules.Arg.Bytes(glbBytes)))
    }

  override suspend fun aiCall(requestJson: String, usesEngine: Boolean): String =
    withContext(Dispatchers.IO) {
      try {
        ensureModuleRegistered()
        when (
          val value =
            ScriptModules.call(
              THREE_LIVE_MODULE_NAME,
              "ThreeEngine.aiCall",
              listOf(ScriptModules.Arg.Str(requestJson)),
            )
        ) {
          is ScriptModules.Value.Str -> value.value
          is ScriptModules.Value.Json -> value.text
          else -> MiniJson.stringify(mapOf("error" to "unexpected aiCall return type"))
        }
      } catch (e: ThreeCompilerException) {
        MiniJson.stringify(mapOf("error" to (e.message ?: "aiCall failed")))
      } catch (e: ScriptModules.ScriptModuleException) {
        MiniJson.stringify(mapOf("error" to (e.message ?: "aiCall failed")))
      }
    }
}
