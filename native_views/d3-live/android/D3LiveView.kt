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

package com.google.aetherux.views.d3live

import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path as ComposePath
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.render.Ae2dCanvasPlayer
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.ScriptModules
import java.io.IOException
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt
import org.json.JSONArray
import org.json.JSONObject

internal const val D3_LIVE_MODULE_NAME = "@aether/d3-live"
internal const val D3_LIVE_LIMITS_JSON =
  """{"loopIterations":250000,"recursion":256,"stackSlots":262144,"callCeilingMs":1500,"loadCeilingMs":10000}"""

private const val BUNDLED_INDEX_ASSET = "aether_script_modules.json"
// The Boa-free native kernel extension (`d3-kernels`, C ABI v1 `include/d3_live_kernels.h`).
internal const val D3_LIVE_KERNEL_EXTENSION = "d3-live"
private const val D3_LIVE_KERNELS_LIBRARY = "d3_live_kernels_shared"
private const val D3_LIVE_KERNELS_TABLE = "d3_live_kernels_table"
private const val D3_LIVE_KERNELS_ABI = "d3_live_kernels_abi_version"
private const val D3_LIVE_KERNEL_FREE = "d3_live_kernel_free"
// `core/src/script_modules.rs` `LOAD_CHUNKS_FUNCTION`.
private const val D3_LIVE_LOAD_CHUNKS = "__aether_host__.loadChunks"
private val FALLBACK_ASSET_PATHS =
  listOf("aether_d3_live/d3-live-engine.min.js", "aether_d3_live/d3_live_host_bridge.js")
private val FALLBACK_CHUNK_IDS =
  listOf("behaviors", "chromatic", "data", "delaunay", "force", "geo", "hierarchy")

val D3_LIVE_POLICY =
  NativeViewPolicy(
    declaredCapabilities = setOf("scripts"),
    untrustedAllow = setOf("scripts"),
    untrustedBlocked = false,
    gatedProps = mapOf("code" to setOf("scripts"), "src" to setOf("scripts")),
  )

/** Registers `@aether/d3-live` (`component: "D3Live"`). */
fun registerD3Live() {
  NativeViews.register("D3Live", policy = D3_LIVE_POLICY) { modifier -> D3LiveView(modifier) }
}

data class D3PickItem(
  val id: String,
  val kind: String,
  val label: String,
  val x: Float,
  val y: Float,
  val width: Float,
  val height: Float,
  val tooltip: String,
  val datumJson: String,
  val polygon: List<Float> = emptyList(),
  val strokeSlop: Float = 0f,
  /** The engine node to target in dispatched events. */
  val nodeId: String = "",
  /** An edge's endpoints (`kind == "edge"`), else empty. */
  val from: String = "",
  val to: String = "",
  /** DOM event types the script listens for on this mark (or its ancestors). */
  val events: List<String> = emptyList(),
)

data class D3DiagnosticItem(
  val code: String,
  val severity: String,
  val message: String,
  val hint: String,
)

data class D3EmittedItem(val name: String, val payloadJson: String)

data class D3TooltipItem(val visible: Boolean, val text: String, val x: Float, val y: Float)

data class D3FrameResult(
  val ok: Boolean,
  val sceneId: String,
  val ae2d: ByteArray,
  val width: Float,
  val height: Float,
  val picks: List<D3PickItem>,
  val hasZoomBehavior: Boolean,
  val hasBrushBehavior: Boolean,
  val activeTweenCount: Int,
  val hasTimers: Boolean,
  val tooltip: D3TooltipItem?,
  val diagnostics: List<D3DiagnosticItem>,
  val emitted: List<D3EmittedItem>,
  val zoomTransform: Triple<Double, Double, Double>? = null,
  val brushSelectionJson: String? = null,
  val mutated: Boolean = true,
  /** `x`, `y` or `xy` for the script's brush. */
  val brushAxis: String = "x",
  val hasDragBehavior: Boolean = false,
)

/**
 * Hosted D3-Live client runtime executing `d3-live-engine.min.js` inside Aether's single Boa
 * runtime (`ScriptModules`) with zero extra JS engine, accelerated by the Boa-free `d3-live`
 * kernel extension when its library is packaged.
 */
object D3LiveHostedEngine {
  private val lock = Any()
  @Volatile private var appContext: Context? = null
  @Volatile private var moduleRegistered = false
  @Volatile private var kernelsRegistered = false
  private val nextSceneSeq = AtomicLong(1L)

  fun allocateSceneId(prefix: String = "d3"): String = "${prefix}_${nextSceneSeq.getAndIncrement()}"

  internal fun rememberApplicationContext(context: Context) {
    appContext = context.applicationContext ?: context
  }

  internal fun resetForTesting() {
    synchronized(lock) { moduleRegistered = false }
  }

  fun ensureModuleRegistered(context: Context? = null): Boolean {
    context?.let { rememberApplicationContext(it) }
    if (moduleRegistered) return true
    synchronized(lock) {
      if (moduleRegistered) return true
      ensureKernelsRegisteredLocked()
      val resolved = appContext ?: discoverApplicationContext()
      if (resolved != null && tryRegisterFromStagedIndex(resolved)) {
        moduleRegistered = true
        return true
      }
      val sources = loadFallbackSources(resolved) ?: return false
      val chunks = loadFallbackChunks(resolved)
      return try {
        if (chunks.isNotEmpty()) {
          val sortedChunks = chunks.entries.sortedBy { it.key }
          val srcArr = JSONArray()
          for (i in sources.indices) {
            srcArr.put("aether_script_modules/d3/$i.js")
          }
          val chunksObj = JSONObject()
          val allContents = ArrayList<String>(sources.size + sortedChunks.size)
          allContents.addAll(sources)
          for ((chunkId, chunkSrc) in sortedChunks) {
            chunksObj.put(
              chunkId,
              JSONArray().put("aether_script_modules/d3/chunks/$chunkId.js"),
            )
            allContents.add(chunkSrc)
          }
          val modObj =
            JSONObject()
              .put("name", D3_LIVE_MODULE_NAME)
              .put("sources", srcArr)
              .put("chunks", chunksObj)
              .put("limits", JSONObject(D3_LIVE_LIMITS_JSON))
              .put("kernel_extensions", JSONArray().put(D3_LIVE_KERNEL_EXTENSION))
          val indexJson =
            JSONObject().put("version", 1).put("modules", JSONArray().put(modObj)).toString()
          ScriptModules.registerIndex(indexJson, allContents)
        } else {
          ScriptModules.register(
            name = D3_LIVE_MODULE_NAME,
            sources = sources,
            limitsJson = D3_LIVE_LIMITS_JSON,
            kernelExtensions = listOf(D3_LIVE_KERNEL_EXTENSION),
          )
        }
        moduleRegistered = true
        true
      } catch (_: ScriptModules.ScriptModuleException) {
        false
      } catch (_: UnsatisfiedLinkError) {
        false
      }
    }
  }

  /**
   * Registers the native Delaunay / contours kernels once. Without the library (pure-JVM tests,
   * apps that drop it) the engine runs upstream D3 unaccelerated.
   */
  private fun ensureKernelsRegisteredLocked() {
    if (kernelsRegistered) return
    try {
      System.loadLibrary(D3_LIVE_KERNELS_LIBRARY)
      ScriptModules.registerKernelLibrary(
        extension = D3_LIVE_KERNEL_EXTENSION,
        library = "lib$D3_LIVE_KERNELS_LIBRARY.so",
        tableSymbol = D3_LIVE_KERNELS_TABLE,
        abiSymbol = D3_LIVE_KERNELS_ABI,
        freeSymbol = D3_LIVE_KERNEL_FREE,
      )
      kernelsRegistered = true
    } catch (_: UnsatisfiedLinkError) {
      // No native kernels: JS fallbacks.
    } catch (_: ScriptModules.ScriptModuleException) {
      // No native kernels: JS fallbacks.
    }
  }

  fun compile(
    sceneId: String,
    code: String,
    dataRaw: String?,
    stateRaw: String?,
    width: Double,
    height: Double,
    theme: String,
    trusted: Boolean,
    currentColorArgb: Int,
    context: Context? = null,
  ): D3FrameResult {
    if (!ensureModuleRegistered(context)) {
      return emptyErrorResult(sceneId, "DL100", "D3-Live script module assets unavailable.")
    }
    val req =
      JSONObject()
        .put("sceneId", sceneId)
        .put("code", code)
        .put("width", width)
        .put("height", height)
        .put("theme", theme)
        .put("trusted", trusted)
        .put("currentColor", currentColorArgb.toLong() and 0xFFFFFFFFL)
    if (!dataRaw.isNullOrBlank()) req.put("data", dataRaw)
    if (!stateRaw.isNullOrBlank()) req.put("state", stateRaw)

    // Load the chunks the script needs as top-level scripts with their own (load) budget, so a
    // cold chunk load never runs inside, or eats into, the chart's call. Failures surface from
    // `compile` as a DL305 diagnostic.
    try {
      val missing =
        ScriptModules.call(D3_LIVE_MODULE_NAME, "D3LiveHost.missingChunks", listOf(ScriptModules.Arg.Str(code)))
      if (missing is ScriptModules.Value.Json && missing.text != "[]") {
        ScriptModules.call(
          D3_LIVE_MODULE_NAME,
          D3_LIVE_LOAD_CHUNKS,
          listOf(ScriptModules.Arg.Json(missing.text)),
        )
      }
    } catch (_: ScriptModules.ScriptModuleException) {}

    return invokePacket(
      sceneId,
      "D3LiveHost.compile",
      listOf(ScriptModules.Arg.Str(req.toString())),
    )
  }

  fun dispatch(sceneId: String, eventJson: String, context: Context? = null): D3FrameResult {
    if (!ensureModuleRegistered(context)) {
      return emptyErrorResult(sceneId, "DL100", "D3-Live script module assets unavailable.")
    }
    return invokePacket(
      sceneId,
      "D3LiveHost.dispatch",
      listOf(ScriptModules.Arg.Str(sceneId), ScriptModules.Arg.Str(eventJson)),
    )
  }

  fun step(sceneId: String, dtMs: Double, context: Context? = null): D3FrameResult {
    if (!ensureModuleRegistered(context)) {
      return emptyErrorResult(sceneId, "DL100", "D3-Live script module assets unavailable.")
    }
    return invokePacket(
      sceneId,
      "D3LiveHost.step",
      listOf(ScriptModules.Arg.Str(sceneId), ScriptModules.Arg.Number(dtMs)),
    )
  }

  fun drop(sceneId: String) {
    if (!moduleRegistered) return
    try {
      ScriptModules.call(
        D3_LIVE_MODULE_NAME,
        "D3LiveHost.drop",
        listOf(ScriptModules.Arg.Str(sceneId)),
      )
    } catch (_: Throwable) {}
  }

  private fun invokePacket(
    sceneId: String,
    fnPath: String,
    args: List<ScriptModules.Arg>,
  ): D3FrameResult {
    val value =
      try {
        ScriptModules.call(D3_LIVE_MODULE_NAME, fnPath, args)
      } catch (e: ScriptModules.ScriptModuleException) {
        val msg = e.message ?: "D3-Live execution failed"
        val code =
          when {
            msg.contains("DL204") || msg.contains("loop iteration") || msg.contains("ceiling") ->
              "DL204"
            msg.contains("DL203") || msg.contains("work units") -> "DL203"
            else -> "DL102"
          }
        return emptyErrorResult(sceneId, code, msg)
      }
    val packet =
      (value as? ScriptModules.Value.Bytes)?.value
        ?: return emptyErrorResult(sceneId, "DL100", "Unexpected non-byte D3LiveHost packet")
    if (packet.size < 4) {
      return emptyErrorResult(sceneId, "DL100", "Truncated D3LiveHost packet")
    }
    val ae2dLen =
      (packet[0].toInt() and 0xFF) or
        ((packet[1].toInt() and 0xFF) shl 8) or
        ((packet[2].toInt() and 0xFF) shl 16) or
        ((packet[3].toInt() and 0xFF) shl 24)
    if (ae2dLen < 0 || 4 + ae2dLen > packet.size) {
      return emptyErrorResult(sceneId, "DL100", "Malformed D3LiveHost packet bounds")
    }
    val ae2d = packet.copyOfRange(4, 4 + ae2dLen)
    val metaJson = packet.copyOfRange(4 + ae2dLen, packet.size).decodeToString()
    return parseMeta(sceneId, ae2d, metaJson)
  }

  private fun parseMeta(sceneId: String, ae2d: ByteArray, metaJson: String): D3FrameResult {
    val root =
      try {
        JSONObject(metaJson)
      } catch (_: Throwable) {
        return emptyErrorResult(sceneId, "DL100", "Invalid JSON metadata from D3LiveHost")
      }
    val ok = root.optBoolean("ok", false)
    val mutated = root.optBoolean("mutated", true)
    val diags = mutableListOf<D3DiagnosticItem>()
    val diagArr = root.optJSONArray("diagnostics") ?: JSONArray()
    for (i in 0 until diagArr.length()) {
      val d = diagArr.optJSONObject(i) ?: continue
      diags +=
        D3DiagnosticItem(
          code = d.optString("code", "DL102"),
          severity = d.optString("severity", "error"),
          message = d.optString("message", ""),
          hint = d.optString("hint", ""),
        )
    }

    val emitted = mutableListOf<D3EmittedItem>()
    val emitArr = root.optJSONArray("emitted") ?: JSONArray()
    for (i in 0 until emitArr.length()) {
      val e = emitArr.optJSONObject(i) ?: continue
      val payloadVal = e.opt("payload")
      val payloadJson =
        when (payloadVal) {
          null,
          JSONObject.NULL -> "null"
          is JSONObject,
          is JSONArray -> payloadVal.toString()
          is Number,
          is Boolean -> payloadVal.toString()
          else -> JSONObject.quote(payloadVal.toString())
        }
      emitted += D3EmittedItem(name = e.optString("name", ""), payloadJson = payloadJson)
    }

    val scene = root.optJSONObject("scene")
    if (!ok || scene == null) {
      return D3FrameResult(
        ok = false,
        sceneId = sceneId,
        ae2d = ByteArray(0),
        width = 0f,
        height = 0f,
        picks = emptyList(),
        hasZoomBehavior = false,
        hasBrushBehavior = false,
        activeTweenCount = 0,
        hasTimers = false,
        tooltip = null,
        diagnostics = diags,
        emitted = emitted,
        mutated = false,
      )
    }

    val picks = mutableListOf<D3PickItem>()
    val pickArr = scene.optJSONArray("picks") ?: JSONArray()
    for (i in 0 until pickArr.length()) {
      val p = pickArr.optJSONObject(i) ?: continue
      val polyArr = p.optJSONArray("polygon")
      val poly =
        if (polyArr != null) {
          List(polyArr.length()) { idx -> polyArr.optDouble(idx, 0.0).toFloat() }
        } else {
          emptyList()
        }
      val datumObj = p.opt("datum")
      val datumStr =
        when (datumObj) {
          null,
          JSONObject.NULL -> ""
          is JSONObject,
          is JSONArray -> datumObj.toString()
          else -> datumObj.toString()
        }
      picks +=
        D3PickItem(
          id = p.optString("id", ""),
          kind = p.optString("kind", "mark"),
          label = p.optString("label", ""),
          x = p.optDouble("x", 0.0).toFloat(),
          y = p.optDouble("y", 0.0).toFloat(),
          width = p.optDouble("width", 0.0).toFloat(),
          height = p.optDouble("height", 0.0).toFloat(),
          tooltip = p.optString("tooltip", ""),
          datumJson = datumStr,
          polygon = poly,
          strokeSlop = p.optDouble("strokeSlop", 0.0).toFloat(),
          nodeId = p.optString("nodeId", ""),
          from = p.optString("from", ""),
          to = p.optString("to", ""),
          events = p.optJSONArray("events").let { a -> List(a?.length() ?: 0) { a!!.optString(it) } },
        )
    }

    var hasZoom = false
    var hasBrush = false
    var hasDrag = false
    var brushAxis = "x"
    var zoomTriple: Triple<Double, Double, Double>? = null
    var brushJson: String? = null
    val behArr = scene.optJSONArray("behaviors") ?: JSONArray()
    for (i in 0 until behArr.length()) {
      val b = behArr.optJSONObject(i) ?: continue
      when (b.optString("kind", "")) {
        "zoom" -> {
          hasZoom = true
          val zt = b.optJSONObject("zoomTransform")
          if (zt != null) {
            zoomTriple =
              Triple(zt.optDouble("k", 1.0), zt.optDouble("x", 0.0), zt.optDouble("y", 0.0))
          }
        }
        "drag" -> hasDrag = true
        "brush" -> {
          hasBrush = true
          brushAxis = b.optString("brushAxis", "x")
          val sel = b.opt("selection")
          if (sel != null && sel != JSONObject.NULL) {
            brushJson = sel.toString()
          }
        }
      }
    }

    val tweensLen = scene.optJSONArray("tweens")?.length() ?: 0
    val hasTimers = scene.optBoolean("hasTimers", false)
    val tipObj = scene.optJSONObject("tooltip")
    val tooltip =
      if (tipObj != null) {
        D3TooltipItem(
          visible = tipObj.optBoolean("visible", false),
          text = tipObj.optString("text", ""),
          x = tipObj.optDouble("x", 0.0).toFloat(),
          y = tipObj.optDouble("y", 0.0).toFloat(),
        )
      } else {
        null
      }

    return D3FrameResult(
      ok = true,
      sceneId = sceneId,
      ae2d = ae2d,
      width = scene.optDouble("width", 640.0).toFloat(),
      height = scene.optDouble("height", 400.0).toFloat(),
      picks = picks,
      hasZoomBehavior = hasZoom,
      hasBrushBehavior = hasBrush,
      activeTweenCount = tweensLen,
      hasTimers = hasTimers,
      tooltip = tooltip,
      diagnostics = diags,
      emitted = emitted,
      zoomTransform = zoomTriple,
      brushSelectionJson = brushJson,
      mutated = mutated,
      brushAxis = brushAxis,
      hasDragBehavior = hasDrag,
    )
  }

  private fun emptyErrorResult(sceneId: String, code: String, message: String): D3FrameResult =
    D3FrameResult(
      ok = false,
      sceneId = sceneId,
      ae2d = ByteArray(0),
      width = 0f,
      height = 0f,
      picks = emptyList(),
      hasZoomBehavior = false,
      hasBrushBehavior = false,
      activeTweenCount = 0,
      hasTimers = false,
      tooltip = null,
      diagnostics =
        listOf(D3DiagnosticItem(code = code, severity = "error", message = message, hint = "")),
      emitted = emptyList(),
      mutated = false,
    )

  private fun tryRegisterFromStagedIndex(context: Context): Boolean {
    val indexText =
      try {
        context.assets.open(BUNDLED_INDEX_ASSET).use { it.readBytes().decodeToString() }
      } catch (_: IOException) {
        return false
      }
    if (!indexText.contains(D3_LIVE_MODULE_NAME)) return false
    return try {
      ScriptModules.registerBundled(context)
    } catch (_: Throwable) {
      false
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
    val loader = D3LiveHostedEngine::class.java.classLoader ?: return null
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

  private fun loadFallbackChunks(context: Context?): Map<String, String> {
    val out = LinkedHashMap<String, String>()
    val loader = D3LiveHostedEngine::class.java.classLoader
    for (id in FALLBACK_CHUNK_IDS) {
      val path = "aether_d3_live/d3-live-chunk-$id.min.js"
      val fromAsset =
        if (context != null) {
          try {
            context.assets.open(path).use { it.readBytes().decodeToString() }
          } catch (_: IOException) {
            null
          }
        } else {
          null
        }
      val text =
        fromAsset
          ?: try {
            val stream = loader?.getResourceAsStream(path) ?: loader?.getResourceAsStream("/$path")
            stream?.use { it.readBytes().decodeToString() }
          } catch (_: IOException) {
            null
          }
      if (text != null) out[id] = text
    }
    return out
  }

  private fun discoverApplicationContext(): Context? =
    try {
      val cls = Class.forName("android.app.ActivityThread")
      cls.getMethod("currentApplication").invoke(null) as? Context
    } catch (_: Throwable) {
      null
    }
}

internal fun d3HitAreaAt(hit: D3PickItem, x: Float, y: Float): Float {
  if (x < hit.x || x > hit.x + hit.width || y < hit.y || y > hit.y + hit.height) return -1f
  val v = hit.polygon
  val n = v.size
  val slop = hit.strokeSlop
  var area = 0f
  if (slop > 0f && n >= 4 && n % 2 == 0) {
    var near = false
    for (i in 0 until n - 3 step 2) {
      val dx = v[i + 2] - v[i]
      val dy = v[i + 3] - v[i + 1]
      val len2 = dx * dx + dy * dy
      area += sqrt(len2) * 2f * slop
      val t =
        if (len2 > 0f) (((x - v[i]) * dx + (y - v[i + 1]) * dy) / len2).coerceIn(0f, 1f) else 0f
      val qx = v[i] + t * dx - x
      val qy = v[i + 1] + t * dy - y
      if (qx * qx + qy * qy <= slop * slop) near = true
    }
    if (!near) return -1f
  } else if (!(slop > 0f) && n >= 6 && n % 2 == 0) {
    var inside = false
    var twice = 0f
    var j = n - 2
    for (i in 0 until n step 2) {
      val xi = v[i]
      val yi = v[i + 1]
      val xj = v[j]
      val yj = v[j + 1]
      if ((yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) inside = !inside
      twice += xj * yi - xi * yj
      j = i
    }
    if (!inside) return -1f
    area = abs(twice / 2f)
  }
  return if (area > 0f) area else hit.width * hit.height
}

internal fun hitTestD3Picks(picks: List<D3PickItem>, x: Float, y: Float): D3PickItem? {
  var best: D3PickItem? = null
  var bestRank = Int.MAX_VALUE
  var bestArea = Float.POSITIVE_INFINITY
  for (hit in picks) {
    val area = d3HitAreaAt(hit, x, y)
    if (area < 0f) continue
    val rank =
      when (hit.kind) {
        "edge" -> 1
        "subgraph" -> 2
        else -> 0
      }
    if (rank < bestRank || (rank == bestRank && area <= bestArea * 4f)) {
      best = hit
      bestRank = rank
      bestArea = area
    }
  }
  return best
}

/** Whether [hit] is a target here: edges only with edge clicks bound or script listeners. */
internal fun d3PickInteractive(hit: D3PickItem, edgeHits: Boolean): Boolean =
  hit.kind != "edge" || edgeHits || hit.events.isNotEmpty()

/** Parses `selectedMarks`: a JSON array or comma-separated ids. */
internal fun parseSelectedMarks(raw: String?): List<String> {
  val s = raw?.trim().orEmpty()
  if (s.isEmpty()) return emptyList()
  if (s.startsWith("[")) {
    return try {
      val a = JSONArray(s)
      List(a.length()) { a.optString(it) }.filter { it.isNotEmpty() }
    } catch (_: Throwable) {
      emptyList()
    }
  }
  return s.split(',').map { it.trim() }.filter { it.isNotEmpty() }
}

/** The selection after activating [id]: toggles with [toggle] in multi-select, else replaces. */
internal fun d3SelectionAfter(current: List<String>, id: String, multi: Boolean, toggle: Boolean): List<String> =
  when {
    multi && toggle -> if (id in current) current - id else current + id
    else -> listOf(id)
  }

/** A brush selection JSON for a drag from [start] to [end] (chart units) on [axis]. */
internal fun d3BrushSelection(axis: String, start: Pair<Float, Float>, end: Pair<Float, Float>): JSONArray {
  val (x0, x1) = min(start.first, end.first).toDouble() to max(start.first, end.first).toDouble()
  val (y0, y1) = min(start.second, end.second).toDouble() to max(start.second, end.second).toDouble()
  return when (axis) {
    "x" -> JSONArray().put(x0).put(x1)
    "y" -> JSONArray().put(y0).put(y1)
    else -> JSONArray().put(JSONArray().put(x0).put(y0)).put(JSONArray().put(x1).put(y1))
  }
}

/** Outline-following selection (solid) and focus (dashed) rings, in chart units. */
private fun DrawScope.drawD3Rings(
  picks: List<D3PickItem>,
  selected: List<String>,
  focusedId: String?,
  scale: Float,
  color: Color,
) {
  val w = 2f * density / scale
  fun ring(hit: D3PickItem, focus: Boolean) {
    val v = hit.polygon
    val n = v.size - v.size % 2
    val open = hit.strokeSlop > 0f
    val style =
      Stroke(
        width = if (open && !focus) w * 2f else w,
        cap = StrokeCap.Round,
        join = StrokeJoin.Round,
        pathEffect = if (focus) PathEffect.dashPathEffect(floatArrayOf(4f * w, 3f * w)) else null,
      )
    if (n >= (if (open) 4 else 6)) {
      val path = ComposePath()
      path.moveTo(v[0], v[1])
      for (i in 2 until n step 2) path.lineTo(v[i], v[i + 1])
      if (!open) path.close()
      if (!open && !focus) drawPath(path, color.copy(alpha = 0.12f))
      drawPath(path, if (open && !focus) color.copy(alpha = 0.7f) else color, style = style)
    } else {
      val pad = 2f / scale
      val tl = Offset(hit.x - pad, hit.y - pad)
      val sz = Size(hit.width + 2 * pad, hit.height + 2 * pad)
      if (!focus) drawRect(color.copy(alpha = 0.12f), tl, sz)
      drawRect(color, tl, sz, style = style)
    }
  }
  for (id in selected) picks.firstOrNull { it.id == id }?.let { ring(it, focus = false) }
  focusedId?.let { id -> picks.firstOrNull { it.id == id }?.let { ring(it, focus = true) } }
}

@Composable
private fun NativeViewScope.D3LiveView(modifier: Modifier) {
  val context = LocalContext.current
  val density = LocalDensity.current
  val propCode = props.string("code") ?: ""
  val dataRaw = props.string("data")
  val stateRaw = props.string("state")
  val reqWidth = props.number("width") ?: 640.0
  val reqHeight = props.number("height") ?: 400.0
  val themeProp = props.string("theme") ?: "auto"
  val streaming = props.boolean("streaming") == true
  val panZoom = props.boolean("panZoom") == true
  val multiSelect = props.boolean("multiSelect") == true
  val selectable = props.boolean("selectable") == true || multiSelect || hasAction("onSelect")
  val edgeHits = hasAction("onEdgeClick")
  val selectedProp = props.string("selectedMarks")

  if (
    propCode.isBlank() ||
      !hasCapability("scripts") ||
      !D3LiveHostedEngine.ensureModuleRegistered(context)
  ) {
    Fallback(modifier)
    return
  }

  val systemDark = isSystemInDarkTheme()
  val isDark =
    when (themeProp.trim().lowercase()) {
      "dark" -> true
      "light" -> false
      else -> systemDark
    }
  val effectiveTheme = if (isDark) "dark" else "light"
  val currentColorArgb = if (isDark) 0xFFFAFAFA.toInt() else 0xFF18181B.toInt()
  val sceneId = remember { D3LiveHostedEngine.allocateSceneId(nodeId.ifBlank { "d3" }) }

  DisposableEffect(sceneId) { onDispose { D3LiveHostedEngine.drop(sceneId) } }

  val compiled =
    remember(sceneId, propCode, dataRaw, stateRaw, reqWidth, reqHeight, effectiveTheme, isTrusted) {
      D3LiveHostedEngine.compile(
        sceneId = sceneId,
        code = propCode,
        dataRaw = dataRaw,
        stateRaw = stateRaw,
        width = reqWidth,
        height = reqHeight,
        theme = effectiveTheme,
        trusted = isTrusted,
        currentColorArgb = currentColorArgb,
        context = context,
      )
    }
  // Atomic swap: a failed compile keeps the last good frame on screen.
  var lastGood by remember { mutableStateOf<D3FrameResult?>(null) }
  if (compiled.ok && compiled.ae2d.isNotEmpty()) lastGood = compiled
  val initialResult = if (compiled.ok) compiled else lastGood ?: compiled

  var liveFrame by remember(initialResult) { mutableStateOf(initialResult) }
  var selectedIds by remember(selectedProp) { mutableStateOf(parseSelectedMarks(selectedProp)) }
  var focusedId by remember { mutableStateOf<String?>(null) }
  var hoveredId by remember { mutableStateOf<String?>(null) }
  var viewZoom by remember(initialResult.sceneId) { mutableStateOf(1f) }
  var viewPan by remember(initialResult.sceneId) { mutableStateOf(Offset.Zero) }
  val scopeRef by rememberUpdatedState(this)

  fun dispatchSideEffects(res: D3FrameResult) {
    for (diag in res.diagnostics) {
      if (diag.severity == "error" && !streaming) {
        scopeRef.dispatch(
          "onError",
          "code" to diag.code,
          "message" to diag.message,
          "hint" to diag.hint,
        )
      }
    }
    for (em in res.emitted) {
      scopeRef.dispatch("onEmit", "name" to em.name, "payload" to em.payloadJson)
    }
  }

  fun send(event: JSONObject): D3FrameResult? {
    val next = D3LiveHostedEngine.dispatch(sceneId, event.toString(), context)
    if (!next.ok) return null
    if (next.mutated || next.emitted.isNotEmpty()) {
      liveFrame = if (next.ae2d.isNotEmpty()) next else next.copy(ae2d = liveFrame.ae2d)
      dispatchSideEffects(next)
    } else {
      liveFrame =
        liveFrame.copy(
          activeTweenCount = next.activeTweenCount,
          hasTimers = next.hasTimers,
          zoomTransform = next.zoomTransform ?: liveFrame.zoomTransform,
          brushSelectionJson = next.brushSelectionJson ?: liveFrame.brushSelectionJson,
        )
    }
    return next
  }

  fun pickEvent(hit: D3PickItem): Array<Pair<String, Any?>> =
    arrayOf(
      "id" to hit.id,
      "kind" to hit.kind,
      "label" to hit.label,
      "tooltip" to hit.tooltip,
      "datum" to hit.datumJson,
      "from" to hit.from,
      "to" to hit.to,
    )

  fun setSelection(next: List<String>, source: String) {
    if (next == selectedIds) return
    selectedIds = next
    scopeRef.dispatch(
      "onSelect",
      "ids" to JSONArray(next).toString(),
      "primaryId" to next.lastOrNull().orEmpty(),
      "source" to source,
    )
  }

  fun activate(hit: D3PickItem, toggle: Boolean, source: String) {
    val edge = hit.kind == "edge" && edgeHits
    scopeRef.dispatch(if (edge) "onEdgeClick" else "onMarkClick", *pickEvent(hit))
    if (selectable) setSelection(d3SelectionAfter(selectedIds, hit.id, multiSelect, toggle), source)
  }

  LaunchedEffect(compiled) { dispatchSideEffects(compiled) }

  LaunchedEffect(liveFrame.sceneId, liveFrame.activeTweenCount, liveFrame.hasTimers) {
    if (!liveFrame.ok || (liveFrame.activeTweenCount <= 0 && !liveFrame.hasTimers)) {
      return@LaunchedEffect
    }
    var prevNanos = withFrameNanos { it }
    while (liveFrame.activeTweenCount > 0 || liveFrame.hasTimers) {
      val nowNanos = withFrameNanos { it }
      val dtMs = ((nowNanos - prevNanos).coerceAtLeast(0L) / 1_000_000.0).coerceIn(1.0, 50.0)
      prevNanos = nowNanos
      val stepped = D3LiveHostedEngine.step(sceneId, dtMs, context)
      if (stepped.ok && (stepped.mutated || stepped.emitted.isNotEmpty())) {
        liveFrame = if (stepped.ae2d.isNotEmpty()) stepped else stepped.copy(ae2d = liveFrame.ae2d)
        dispatchSideEffects(stepped)
      } else if (stepped.ok) {
        liveFrame = liveFrame.copy(activeTweenCount = stepped.activeTweenCount, hasTimers = stepped.hasTimers)
      }
      if (stepped.activeTweenCount <= 0 && !stepped.hasTimers) break
    }
  }

  if (!liveFrame.ok || liveFrame.ae2d.isEmpty()) {
    Fallback(modifier)
    return
  }

  val chartW = max(liveFrame.width, 1f)
  val chartH = max(liveFrame.height, 1f)
  val ringColor = if (isDark) Color(0xFF60A5FA) else Color(0xFF2563EB)

  BoxWithConstraints(modifier = modifier.size(chartW.dp, chartH.dp).clipToBounds()) {
    val boxW = max(constraints.maxWidth.toFloat(), 1f)
    val boxH = max(constraints.maxHeight.toFloat(), 1f)
    val fit = max(min(boxW / chartW, boxH / chartH), 0.001f)
    val scale = fit * viewZoom
    val offsetX = (boxW - chartW * fit) * 0.5f + viewPan.x
    val offsetY = (boxH - chartH * fit) * 0.5f + viewPan.y
    fun toChart(p: Offset) = Pair((p.x - offsetX) / scale, (p.y - offsetY) / scale)
    fun hitAt(p: Offset): D3PickItem? {
      val (sx, sy) = toChart(p)
      return hitTestD3Picks(liveFrame.picks, sx, sy)?.takeIf { d3PickInteractive(it, edgeHits) }
    }

    val gestures =
      Modifier.fillMaxSize()
        .pointerInput(sceneId, liveFrame.picks, scale, offsetX, offsetY, selectable, edgeHits) {
          detectTapGestures { pos ->
            val (sx, sy) = toChart(pos)
            send(JSONObject().put("type", "click").put("x", sx.toDouble()).put("y", sy.toDouble()))
            val hit = hitAt(pos)
            if (hit != null) {
              focusedId = hit.id
              activate(hit, toggle = false, source = "pointer")
            } else if (selectable && selectedIds.isNotEmpty()) {
              setSelection(emptyList(), "pointer")
            }
          }
        }
        .pointerInput(sceneId, liveFrame.picks, scale, offsetX, offsetY) {
          // Mouse / trackpad hover (ChromeOS, desktop, stylus).
          awaitPointerEventScope {
            while (true) {
              val e = awaitPointerEvent()
              if (e.type != PointerEventType.Move && e.type != PointerEventType.Exit) continue
              val pos = e.changes.firstOrNull()?.position ?: continue
              val hit = if (e.type == PointerEventType.Exit) null else hitAt(pos)
              if (hit?.id != hoveredId) {
                hoveredId = hit?.id
                if (hit != null) {
                  val (sx, sy) = toChart(pos)
                  send(JSONObject().put("type", "pointermove").put("x", sx.toDouble()).put("y", sy.toDouble()))
                  scopeRef.dispatch("onMarkHover", *pickEvent(hit).filter { it.first != "datum" }.toTypedArray())
                } else {
                  scopeRef.dispatch("onMarkHover", "id" to "", "kind" to "", "label" to "", "tooltip" to "", "from" to "", "to" to "")
                }
              }
            }
          }
        }
        .then(
          when {
            liveFrame.hasDragBehavior ->
              Modifier.pointerInput(sceneId, scale, offsetX, offsetY) {
                var target: String? = null
                var last = Pair(0f, 0f)
                detectDragGestures(
                  onDragStart = { start ->
                    last = toChart(start)
                    target = hitTestD3Picks(liveFrame.picks, last.first, last.second)?.nodeId
                    val ev = JSONObject().put("type", "dragstart").put("x", last.first.toDouble()).put("y", last.second.toDouble())
                    target?.let { ev.put("targetId", it) }
                    send(ev)
                  },
                  onDragEnd = {
                    val ev = JSONObject().put("type", "dragend").put("x", last.first.toDouble()).put("y", last.second.toDouble())
                    target?.let { ev.put("targetId", it) }
                    send(ev)
                  },
                  onDrag = { change, _ ->
                    val p = toChart(change.position)
                    val ev =
                      JSONObject()
                        .put("type", "drag")
                        .put("x", p.first.toDouble())
                        .put("y", p.second.toDouble())
                        .put("dx", (p.first - last.first).toDouble())
                        .put("dy", (p.second - last.second).toDouble())
                    target?.let { ev.put("targetId", it) }
                    last = p
                    send(ev)
                  },
                )
              }
            liveFrame.hasZoomBehavior ->
              Modifier.pointerInput(sceneId, scale, offsetX, offsetY) {
                detectTransformGestures { centroid, pan, zoomChange, _ ->
                  val (cx, cy) = toChart(centroid)
                  val evJson =
                    JSONObject()
                      .put("type", "zoom")
                      .put("cx", cx.toDouble())
                      .put("cy", cy.toDouble())
                      .put("dx", (pan.x / scale).toDouble())
                      .put("dy", (pan.y / scale).toDouble())
                      .put("dk", zoomChange.toDouble())
                  val next = send(evJson)
                  (next?.zoomTransform ?: liveFrame.zoomTransform)?.let { (k, x, y) ->
                    scopeRef.dispatch("onZoom", "k" to k, "x" to x, "y" to y)
                  }
                }
              }
            liveFrame.hasBrushBehavior ->
              Modifier.pointerInput(sceneId, scale, offsetX, offsetY, liveFrame.brushAxis) {
                var start = Pair(0f, 0f)
                detectDragGestures(
                  onDragStart = { p -> start = toChart(p) },
                  onDrag = { change, _ ->
                    val sel = d3BrushSelection(liveFrame.brushAxis, start, toChart(change.position))
                    val next = send(JSONObject().put("type", "brush").put("selection", sel))
                    if (next != null) scopeRef.dispatch("onBrush", "selection" to sel.toString())
                  },
                )
              }
            panZoom ->
              Modifier.pointerInput(sceneId) {
                detectTransformGestures { centroid, pan, zoomChange, _ ->
                  val nz = (viewZoom * zoomChange).coerceIn(1f, 8f)
                  val k = nz / viewZoom
                  viewPan = Offset(centroid.x - (centroid.x - viewPan.x) * k + pan.x, centroid.y - (centroid.y - viewPan.y) * k + pan.y)
                  viewZoom = nz
                }
              }
            else -> Modifier
          }
        )

    Canvas(modifier = gestures) {
      val native = drawContext.canvas.nativeCanvas
      val saveCount = native.save()
      try {
        native.translate(offsetX, offsetY)
        native.scale(scale, scale)
        Ae2dCanvasPlayer.render(liveFrame.ae2d, native)
      } finally {
        native.restoreToCount(saveCount)
      }
      if (selectedIds.isNotEmpty() || focusedId != null) {
        withTransform({
          translate(offsetX, offsetY)
          scale(scale, scale, pivot = Offset.Zero)
        }) {
          drawD3Rings(liveFrame.picks, selectedIds, focusedId, scale, ringColor)
        }
      }
    }

    // Accessibility: one node per target, placed where it is drawn (chart units -> px -> dp).
    if (hasAction("onMarkClick") || edgeHits || selectable) {
      for (hit in liveFrame.picks.filter { d3PickInteractive(it, edgeHits) }) {
        val base = hit.tooltip.ifBlank { hit.label.ifBlank { hit.id } }
        val desc = if (hit.kind == "edge" && hit.from.isNotEmpty()) "$base, ${hit.from} to ${hit.to}" else base
        val isSelected = hit.id in selectedIds
        with(density) {
          Box(
            modifier =
              Modifier.absoluteOffset(x = (offsetX + hit.x * scale).toDp(), y = (offsetY + hit.y * scale).toDp())
                .size(max(hit.width * scale, 1f).toDp(), max(hit.height * scale, 1f).toDp())
                .semantics {
                  contentDescription = desc
                  role = Role.Button
                  if (selectable) selected = isSelected
                  onClick {
                    focusedId = hit.id
                    send(JSONObject().put("type", "click").put("targetId", hit.nodeId))
                    activate(hit, toggle = multiSelect, source = "keyboard")
                    true
                  }
                }
          )
        }
      }
    }

    val tip = liveFrame.tooltip
    if (tip != null && tip.visible && tip.text.isNotBlank()) {
      val tipBg = if (isDark) Color(0xEE18181B) else Color(0xEEFFFFFF)
      val tipBorder = if (isDark) Color(0xFF3F3F46) else Color(0xFFD4D4D8)
      val tipText = if (isDark) Color(0xFFFAFAFA) else Color(0xFF18181B)
      val clampedX = tip.x.coerceIn(4f, max(4f, chartW - 140f))
      val clampedY = tip.y.coerceIn(4f, max(4f, chartH - 36f))
      Box(
        modifier =
          Modifier.absoluteOffset(x = clampedX.dp, y = clampedY.dp)
            .background(tipBg, RoundedCornerShape(6.dp))
            .border(1.dp, tipBorder, RoundedCornerShape(6.dp))
            .padding(horizontal = 8.dp, vertical = 4.dp)
      ) {
        BasicText(text = tip.text, style = TextStyle(color = tipText, fontSize = 11.sp))
      }
    }
  }
}
