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
import android.os.Handler
import android.os.Looper
import android.util.Base64
import com.google.aetherux.render.AetherBlobRegistry
import com.google.aetherux.render.AsyncHostFunction
import com.google.aetherux.render.BlobOwner
import com.google.aetherux.render.HostFunctionCall
import com.google.aetherux.render.HostFunctionCallback
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.HostFunctionReply
import com.google.aetherux.render.StateStore
import com.google.threelive.MiniJson
import com.google.threelive.ThreeCompiler
import java.io.ByteArrayOutputStream
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.WeakHashMap
import java.util.zip.DataFormatException
import java.util.zip.Deflater
import java.util.zip.Inflater
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

private const val MAX_SCENE_LINK_ENCODE_BYTES = 128 * 1024
private const val MAX_SCENE_LINK_DECODE_BYTES = 256 * 1024
private val BASE64URL_REGEX = Regex("^[A-Za-z0-9_-]+$")
private val exportScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

interface ThreeLiveViewHandle {
  val viewId: String
  val appContext: Context?

  fun readCamera(): Map<String, Any?>

  fun getBounds(meshes: Set<String>?): Map<String, Any?>

  fun capturePhoto(
    optionsJson: String,
    store: StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  )

  fun activateAR(): Map<String, Any?>

  fun currentGlbBytes(): ByteArray?

  fun roboticsOp(
    args: Map<String, Any?>,
    store: StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  )

  fun animationOp(args: Map<String, Any?>, allowStringCoercion: Boolean = false): Map<String, Any?>
}

/** Weak, per-[StateStore] registry of mounted `<ThreeLive>` views. */
object ThreeLiveViewRegistry {
  private val lock = Any()
  private val stores = WeakHashMap<StateStore, MutableList<WeakReference<ThreeLiveViewHandle>>>()

  fun register(store: StateStore, handle: ThreeLiveViewHandle) {
    synchronized(lock) {
      val list = stores.getOrPut(store) { mutableListOf() }
      list.removeAll { it.get() == null || it.get() === handle }
      list.add(WeakReference(handle))
    }
  }

  fun unregister(store: StateStore, handle: ThreeLiveViewHandle) {
    synchronized(lock) {
      val list = stores[store] ?: return
      list.removeAll { it.get() == null || it.get() === handle }
      if (list.isEmpty()) stores.remove(store)
    }
  }

  fun resolve(store: StateStore?, viewId: String?): ThreeLiveViewHandle {
    if (store == null) {
      throw IllegalStateException("threeLive: no active StateStore for host function call")
    }
    val live =
      synchronized(lock) {
        val list = stores[store] ?: return@synchronized emptyList()
        val kept = mutableListOf<ThreeLiveViewHandle>()
        val it = list.iterator()
        while (it.hasNext()) {
          val h = it.next().get()
          if (h == null) it.remove() else kept.add(h)
        }
        if (list.isEmpty()) stores.remove(store)
        kept
      }
    if (!viewId.isNullOrEmpty()) {
      val matches = live.filter { it.viewId == viewId }
      if (matches.isEmpty()) {
        throw IllegalStateException("No mounted <ThreeLive> view with id '$viewId'")
      }
      if (matches.size > 1) {
        throw IllegalStateException("Multiple mounted <ThreeLive> views match id '$viewId'")
      }
      return matches[0]
    }
    if (live.isEmpty()) {
      throw IllegalStateException("No mounted <ThreeLive> view")
    }
    if (live.size > 1) {
      throw IllegalStateException(
        "Multiple <ThreeLive> views are mounted (${live.size}); pass viewId"
      )
    }
    return live[0]
  }

  fun clear() {
    synchronized(lock) { stores.clear() }
  }
}

object ThreeLiveSceneLinkCodec {
  fun encode(code: String): Map<String, Any?> {
    val input = code.toByteArray(Charsets.UTF_8)
    if (input.size > MAX_SCENE_LINK_ENCODE_BYTES) {
      throw IllegalArgumentException(
        "Script is ${input.size} bytes; a scene link carries at most " +
          "$MAX_SCENE_LINK_ENCODE_BYTES bytes"
      )
    }
    val deflater = Deflater(Deflater.BEST_COMPRESSION, /* nowrap= */ true)
    val out = ByteArrayOutputStream()
    val buf = ByteArray(16 * 1024)
    try {
      deflater.setInput(input)
      deflater.finish()
      while (!deflater.finished()) {
        val n = deflater.deflate(buf)
        if (n > 0) {
          if (out.size() + n > MAX_SCENE_LINK_DECODE_BYTES) {
            throw IllegalArgumentException(
              "Encoded scene link exceeds maximum size of $MAX_SCENE_LINK_DECODE_BYTES bytes"
            )
          }
          out.write(buf, 0, n)
        } else if (deflater.needsInput()) {
          break
        }
      }
    } finally {
      deflater.end()
    }
    val b64 = Base64.encodeToString(out.toByteArray(), Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    val payload = "z:$b64"
    val param = "s=$payload"
    return linkedMapOf(
      "param" to param,
      "hash" to "#$param",
      "payload" to payload,
      "byteLength" to input.size,
      "encodedLength" to param.length,
    )
  }

  fun decode(rawPayload: String): Map<String, Any?> {
    if (rawPayload.length > MAX_SCENE_LINK_DECODE_BYTES ||
      rawPayload.toByteArray(Charsets.UTF_8).size > MAX_SCENE_LINK_DECODE_BYTES
    ) {
      throw IllegalArgumentException(
        "Scene link payload exceeds maximum size of $MAX_SCENE_LINK_DECODE_BYTES bytes"
      )
    }
    var trimmed = rawPayload.trim()
    if (trimmed.startsWith("#")) trimmed = trimmed.substring(1)
    if (trimmed.startsWith("s=")) {
      val amp = trimmed.indexOf('&')
      trimmed = if (amp >= 0) trimmed.substring(2, amp) else trimmed.substring(2)
    }
    if (!trimmed.startsWith("z:")) {
      throw IllegalArgumentException("Unsupported scene link format (expected s=z: or z:)")
    }
    val b64 = trimmed.substring(2)
    if (b64.isEmpty() || b64.length % 4 == 1 || !BASE64URL_REGEX.matches(b64)) {
      throw IllegalArgumentException("Invalid base64url scene link payload")
    }
    val compressed =
      try {
        Base64.decode(b64, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
      } catch (e: IllegalArgumentException) {
        throw IllegalArgumentException("Invalid base64url scene link payload", e)
      }
    if (compressed.isEmpty()) {
      throw IllegalArgumentException("Empty compressed scene link payload")
    }
    val inflater = Inflater(/* nowrap= */ true)
    val out = ByteArrayOutputStream()
    val buf = ByteArray(16 * 1024)
    try {
      // JDK `Inflater(nowrap = true)` requires a trailing dummy byte (per its Javadoc) so
      // short raw DEFLATE streams such as the 2-byte empty stream `03 00` finish cleanly.
      inflater.setInput(compressed.copyOf(compressed.size + 1))
      while (!inflater.finished()) {
        val n =
          try {
            inflater.inflate(buf)
          } catch (e: DataFormatException) {
            throw IllegalArgumentException("Invalid DEFLATE scene link payload", e)
          }
        if (n > 0) {
          if (out.size() + n > MAX_SCENE_LINK_DECODE_BYTES) {
            throw IllegalArgumentException(
              "Decoded scene link exceeds maximum size of $MAX_SCENE_LINK_DECODE_BYTES bytes"
            )
          }
          out.write(buf, 0, n)
        } else {
          if (inflater.needsDictionary() || inflater.needsInput()) {
            throw IllegalArgumentException("Truncated DEFLATE scene link payload")
          }
        }
      }
    } finally {
      inflater.end()
    }
    val bytes = out.toByteArray()
    val decoder =
      Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
    val code =
      try {
        decoder.decode(ByteBuffer.wrap(bytes)).toString()
      } catch (e: CharacterCodingException) {
        throw IllegalArgumentException("Decoded scene link is not valid UTF-8", e)
      }
    return linkedMapOf("code" to code, "byteLength" to bytes.size)
  }
}

private fun runOnMain(onRejected: () -> Unit, block: () -> Unit) {
  val looper = Looper.getMainLooper()
  if (looper == null || Looper.myLooper() == looper) {
    block()
  } else if (!Handler(looper).post(block)) {
    onRejected()
  }
}

private fun completeJson(cb: HostFunctionCallback, value: Map<String, Any?>) {
  try {
    cb.complete(Result.success(HostFunctionReply(resultJson = MiniJson.stringify(value))))
  } catch (e: Exception) {
    cb.complete(Result.failure(e))
  }
}

private fun parseRawArgs(call: HostFunctionCall): Map<String, Any?>? {
  val raw = call.rawArgsJson
  if (raw.isEmpty()) return null
  return MiniJson.parseObjectOrNull(raw)
}

private fun optionalStringArg(call: HostFunctionCall, key: String, fnName: String): String? {
  val raw = parseRawArgs(call)
  if (raw != null) {
    if (!raw.containsKey(key)) return null
    val v = raw[key] ?: return null
    return v as? String
      ?: throw IllegalArgumentException("TypeError: threeLive.$fnName: $key must be a string")
  }
  return call.args[key]
}

private fun requiredStringArg(call: HostFunctionCall, key: String, fnName: String): String {
  val raw = parseRawArgs(call)
  if (raw != null) {
    val v = raw[key]
    return v as? String
      ?: throw IllegalArgumentException("TypeError: threeLive.$fnName: $key must be a string")
  }
  return call.args[key]
    ?: throw IllegalArgumentException("TypeError: threeLive.$fnName: $key must be a string")
}

private fun optionalOptionsJsonArg(call: HostFunctionCall): String {
  val raw = parseRawArgs(call)
  if (raw != null) {
    if (!raw.containsKey("options") || raw["options"] == null) return ""
    val v = raw["options"]
    if (v !is Map<*, *>) {
      throw IllegalArgumentException(
        "TypeError: threeLive.capturePhoto: options must be an object"
      )
    }
    return MiniJson.stringify(v)
  }
  return call.args["options"] ?: ""
}

private fun optionalMeshesArg(call: HostFunctionCall): Set<String>? {
  val raw = parseRawArgs(call)
  if (raw != null) {
    if (!raw.containsKey("meshes")) return null
    val v = raw["meshes"] ?: return null
    val arr =
      v as? List<*>
        ?: throw IllegalArgumentException(
          "TypeError: threeLive.getBounds: meshes must be a string[]"
        )
    if (arr.isEmpty()) return null
    val out = LinkedHashSet<String>(arr.size)
    for (item in arr) {
      val s =
        item as? String
          ?: throw IllegalArgumentException(
            "TypeError: threeLive.getBounds: meshes entries must be strings"
          )
      out.add(s)
    }
    return out
  }
  return parseMeshesArg(call.args["meshes"])
}

fun parseMeshesArg(raw: String?): Set<String>? {
  if (raw == null || raw.isBlank()) return null
  val trimmed = raw.trim()
  if (!trimmed.startsWith("[")) {
    throw IllegalArgumentException("threeLive.getBounds: meshes must be a JSON string array")
  }
  val arr =
    MiniJson.parse(trimmed) as? List<*>
      ?: throw IllegalArgumentException("threeLive.getBounds: meshes must be a JSON string array")
  if (arr.isEmpty()) return null
  val out = LinkedHashSet<String>(arr.size)
  for (item in arr) {
    val s =
      item as? String
        ?: throw IllegalArgumentException("threeLive.getBounds: meshes entries must be strings")
    out.add(s)
  }
  return out
}

/** Returns `@aether/three-live`'s standard async host function handlers keyed by function ID. */
fun createThreeLiveHostFunctions(): Map<String, AsyncHostFunction> = linkedMapOf(
  "threeLive.readCamera" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val viewId =
      try {
        optionalStringArg(call, "viewId", "readCamera")
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
        return@AsyncHostFunction
      }
    val store = call.stateStore
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive: main looper is shutting down")))
      }
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.readCamera())
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
  "threeLive.getBounds" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val viewId: String?
    val filter: Set<String>?
    try {
      viewId = optionalStringArg(call, "viewId", "getBounds")
      filter = optionalMeshesArg(call)
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
      return@AsyncHostFunction
    }
    val store = call.stateStore
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive: main looper is shutting down")))
      }
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.getBounds(filter))
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
  "threeLive.capturePhoto" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val viewId: String?
    val optionsJson: String
    try {
      viewId = optionalStringArg(call, "viewId", "capturePhoto")
      optionsJson = optionalOptionsJsonArg(call)
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
      return@AsyncHostFunction
    }
    val store = call.stateStore
    if (store == null) {
      cb.complete(
        Result.failure(IllegalStateException("threeLive: no active StateStore for host call"))
      )
      return@AsyncHostFunction
    }
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive: main looper is shutting down")))
      }
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        handle.capturePhoto(optionsJson, store) { result ->
          result.fold(
            onSuccess = { completeJson(cb, it) },
            onFailure = { cb.complete(Result.failure(it)) },
          )
        }
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
  "threeLive.activateAR" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val viewId =
      try {
        optionalStringArg(call, "viewId", "activateAR")
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
        return@AsyncHostFunction
      }
    val store = call.stateStore
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive: main looper is shutting down")))
      }
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.activateAR())
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
  "threeLive.exportModel" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val format: String?
    val viewId: String?
    try {
      format = optionalStringArg(call, "format", "exportModel")
      viewId = optionalStringArg(call, "viewId", "exportModel")
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
      return@AsyncHostFunction
    }
    if (format != "glb" && format != "usdz") {
      cb.complete(
        Result.failure(
          IllegalArgumentException("threeLive.exportModel: format must be 'glb' or 'usdz'")
        )
      )
      return@AsyncHostFunction
    }
    val store = call.stateStore
    if (store == null) {
      cb.complete(
        Result.failure(IllegalStateException("threeLive: no active StateStore for host call"))
      )
      return@AsyncHostFunction
    }
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive: main looper is shutting down")))
      }
    ) {
      val snapshot: Pair<ByteArray, Context?> =
        try {
          val handle = ThreeLiveViewRegistry.resolve(store, viewId)
          val glb = handle.currentGlbBytes()
          if (glb == null || glb.isEmpty()) {
            throw IllegalStateException("No loaded 3D scene to export")
          }
          glb to handle.appContext
        } catch (e: Exception) {
          cb.complete(Result.failure(e))
          return@runOnMain
        }
      exportScope.launch {
        try {
          val (outBytes, mime, name) =
            if (format == "glb") {
              Triple(snapshot.first, "model/gltf-binary", "scene.glb")
            } else {
              val usdz =
                try {
                  ThreeCompiler.glbToUsdz(snapshot.first)
                } catch (e: Exception) {
                  throw IllegalStateException(
                    "Unsupported export format: usdz (${e.message ?: "failed"})",
                    e,
                  )
                }
              Triple(usdz, "model/vnd.usdz+zip", "scene.usdz")
            }
          val blob =
            AetherBlobRegistry.register(
              store = store,
              data = outBytes,
              mimeType = mime,
              name = name,
              context = snapshot.second,
              owner = BlobOwner(isTrusted = true, isMcpGuest = false, sessionOrigin = null),
            )
          val out = linkedMapOf<String, Any?>(
            "blobId" to blob.blobId,
            "mimeType" to blob.mimeType,
            "byteLength" to blob.byteLength,
          )
          if (blob.name.isNotEmpty()) out["name"] = blob.name
          completeJson(cb, out)
        } catch (e: Exception) {
          cb.complete(Result.failure(e))
        }
      }
    }
  },
  "threeLive.encodeSceneLink" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    try {
      val code = requiredStringArg(call, "code", "encodeSceneLink")
      completeJson(cb, ThreeLiveSceneLinkCodec.encode(code))
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
    }
  },
  "threeLive.decodeSceneLink" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    try {
      val payload = requiredStringArg(call, "payload", "decodeSceneLink")
      completeJson(cb, ThreeLiveSceneLinkCodec.decode(payload))
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
    }
  },
  "threeLive.robotics" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val store = call.stateStore
    if (store == null) {
      cb.complete(Result.failure(IllegalStateException("threeLive.robotics: no active StateStore")))
      return@AsyncHostFunction
    }
    val rawArgs = parseRawArgs(call) ?: call.args
    val viewId =
      try {
        optionalStringArg(call, "viewId", "robotics")
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
        return@AsyncHostFunction
      }
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive.robotics: main looper unavailable")))
      },
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        handle.roboticsOp(rawArgs, store) { res ->
          res.fold(
            onSuccess = { map -> completeJson(cb, map) },
            onFailure = { err -> cb.complete(Result.failure(err)) },
          )
        }
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
  "threeLive.animation" to AsyncHostFunction { call: HostFunctionCall, cb: HostFunctionCallback ->
    val store = call.stateStore
    if (store == null) {
      cb.complete(Result.failure(IllegalStateException("threeLive.animation: no active StateStore")))
      return@AsyncHostFunction
    }
    val parsedRaw = parseRawArgs(call)
    val rawArgs = parsedRaw ?: call.args
    val allowStringCoercion = parsedRaw == null
    val viewId =
      try {
        optionalStringArg(call, "viewId", "animation")
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
        return@AsyncHostFunction
      }
    runOnMain(
      onRejected = {
        cb.complete(Result.failure(IllegalStateException("threeLive.animation: main looper unavailable")))
      },
    ) {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.animationOp(rawArgs, allowStringCoercion))
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  },
)

/**
 * Registers `@aether/three-live`'s standard async host functions with [HostFunctionRegistry]
 * (`allowUntrusted = false` for every entry). Idempotent and preserves any handler already
 * registered by the host app (e.g. across activity recreation).
 */
fun registerThreeLiveHostFunctions() {
  for ((id, handler) in createThreeLiveHostFunctions()) {
    if (!HostFunctionRegistry.isRegistered(id)) {
      HostFunctionRegistry.registerAsync(id, allowUntrusted = false, handler = handler)
    }
  }
}
