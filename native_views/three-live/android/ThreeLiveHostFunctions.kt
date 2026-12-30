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
      inflater.setInput(compressed)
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

private fun runOnMain(block: () -> Unit) {
  val looper = Looper.getMainLooper()
  if (looper == null || Looper.myLooper() == looper) {
    block()
  } else {
    Handler(looper).post(block)
  }
}

private fun completeJson(cb: HostFunctionCallback, value: Map<String, Any?>) {
  cb.complete(Result.success(HostFunctionReply(resultJson = MiniJson.stringify(value))))
}

private fun parseMeshesArg(raw: String?): Set<String>? {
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

/**
 * Registers `@aether/three-live`'s standard async host functions with [HostFunctionRegistry]
 * (`allowUntrusted = false` for every entry). Idempotent; safe to call multiple times.
 */
fun registerThreeLiveHostFunctions() {
  HostFunctionRegistry.registerAsync("threeLive.readCamera", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    val viewId = call.args["viewId"]
    val store = call.stateStore
    runOnMain {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.readCamera())
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  }

  HostFunctionRegistry.registerAsync("threeLive.getBounds", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    val viewId = call.args["viewId"]
    val meshesRaw = call.args["meshes"]
    val store = call.stateStore
    val filter =
      try {
        parseMeshesArg(meshesRaw)
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
        return@registerAsync
      }
    runOnMain {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.getBounds(filter))
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  }

  HostFunctionRegistry.registerAsync("threeLive.capturePhoto", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    val viewId = call.args["viewId"]
    val optionsJson = call.args["options"] ?: ""
    val store = call.stateStore
    if (store == null) {
      cb.complete(
        Result.failure(IllegalStateException("threeLive: no active StateStore for host call"))
      )
      return@registerAsync
    }
    runOnMain {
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
  }

  HostFunctionRegistry.registerAsync("threeLive.activateAR", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    val viewId = call.args["viewId"]
    val store = call.stateStore
    runOnMain {
      try {
        val handle = ThreeLiveViewRegistry.resolve(store, viewId)
        completeJson(cb, handle.activateAR())
      } catch (e: Exception) {
        cb.complete(Result.failure(e))
      }
    }
  }

  HostFunctionRegistry.registerAsync("threeLive.exportModel", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    val format = call.args["format"]
    if (format != "glb" && format != "usdz") {
      cb.complete(
        Result.failure(
          IllegalArgumentException("threeLive.exportModel: format must be 'glb' or 'usdz'")
        )
      )
      return@registerAsync
    }
    val viewId = call.args["viewId"]
    val store = call.stateStore
    if (store == null) {
      cb.complete(
        Result.failure(IllegalStateException("threeLive: no active StateStore for host call"))
      )
      return@registerAsync
    }
    runOnMain {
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
  }

  HostFunctionRegistry.registerAsync("threeLive.encodeSceneLink", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    try {
      val code =
        call.args["code"]
          ?: throw IllegalArgumentException("threeLive.encodeSceneLink: code must be a string")
      completeJson(cb, ThreeLiveSceneLinkCodec.encode(code))
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
    }
  }

  HostFunctionRegistry.registerAsync("threeLive.decodeSceneLink", allowUntrusted = false) {
    call: HostFunctionCall,
    cb: HostFunctionCallback ->
    try {
      val payload =
        call.args["payload"]
          ?: throw IllegalArgumentException("threeLive.decodeSceneLink: payload must be a string")
      completeJson(cb, ThreeLiveSceneLinkCodec.decode(payload))
    } catch (e: Exception) {
      cb.complete(Result.failure(e))
    }
  }
}
