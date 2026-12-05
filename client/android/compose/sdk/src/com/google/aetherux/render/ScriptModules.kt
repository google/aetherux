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

package com.google.aetherux.render

import androidx.annotation.Keep
import androidx.annotation.VisibleForTesting
import androidx.annotation.WorkerThread
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Package script modules: JavaScript a native-view package ships (for example the Three-Live
 * compiler bundle) and runs in the Aether core's Boa, each module in its own realm with its own
 * limits, on a dedicated worker thread. See `core/src/script_modules.rs`.
 *
 * The byte formats match `core/src/script_module_wire.rs` and the Swift `ScriptModules`.
 */
object ScriptModules {
  init {
    JniSafe.ensureNativeLoaded()
  }

  /** An argument to [call]. */
  sealed interface Arg {
    data object Undefined : Arg

    data class Bool(val value: Boolean) : Arg

    data class Number(val value: Double) : Arg

    data class Str(val value: String) : Arg

    /** Becomes a `Uint8Array`. */
    class Bytes(val value: ByteArray) : Arg

    /** Parsed with `JSON.parse` in the module's realm. */
    data class Json(val text: String) : Arg
  }

  /** What [call] returned. */
  sealed interface Value {
    data object Undefined : Value

    data class Bool(val value: Boolean) : Value

    data class Number(val value: Double) : Value

    data class Str(val value: String) : Value

    class Bytes(val value: ByteArray) : Value

    /** Any other value, as `JSON.stringify` writes it. */
    data class Json(val text: String) : Value
  }

  /** A script error, a limit, or a bridge failure. */
  class ScriptModuleException(message: String) : RuntimeException(message)

  /**
   * Registers (or replaces) module [name]. [sources] are evaluated in order on first use;
   * [limitsJson] is Aether's limits object or Three-Live's `engine-requirements.json` (empty for
   * defaults); [kernelExtensions] are names registered with [registerKernelLibrary].
   */
  fun register(
    name: String,
    sources: List<String>,
    limitsJson: String = "",
    kernelExtensions: List<String> = emptyList(),
  ) {
    nativeRegister(name, encodeStrings(sources), limitsJson, encodeStrings(kernelExtensions))?.let {
      throw ScriptModuleException(it)
    }
  }

  fun unregister(name: String) = nativeUnregister(name)

  /** Calls `functionPath(...args)` in module [name]. Blocks until the call finishes. */
  @WorkerThread
  fun call(name: String, functionPath: String, args: List<Arg> = emptyList()): Value {
    val result =
      nativeCall(name, functionPath, encodeArgs(args))
        ?: throw ScriptModuleException("script module call returned no result")
    return decodeResult(result)
  }

  /**
   * Registers the kernel table a native library exports, under [extension]. Load the library with
   * `System.loadLibrary` first. [tableSymbol], [abiSymbol] and [freeSymbol] name the library's C
   * ABI v1 exports (`core/src/script_kernels.rs`); the package that ships the library supplies
   * them.
   */
  fun registerKernelLibrary(
    extension: String,
    library: String,
    tableSymbol: String,
    abiSymbol: String,
    freeSymbol: String,
  ) {
    nativeRegisterKernelLibrary(extension, library, tableSymbol, abiSymbol, freeSymbol)?.let {
      throw ScriptModuleException(it)
    }
  }

  /**
   * Registers the script modules the native-view resolver staged into the app's assets
   * (`aether_script_modules.json`). Returns false when the app has none.
   */
  @WorkerThread
  fun registerBundled(context: android.content.Context): Boolean {
    val assets = context.assets
    val index =
      try {
        assets.open(BUNDLED_INDEX).use { it.readBytes().decodeToString() }
      } catch (_: java.io.IOException) {
        return false
      }
    val paths =
      nativeIndexSourcePaths(index) ?: throw ScriptModuleException("malformed $BUNDLED_INDEX")
    val contents =
      Array(paths.size) { i -> assets.open(paths[i]).use { it.readBytes().decodeToString() } }
    nativeRegisterIndex(index, contents)?.let { throw ScriptModuleException(it) }
    return true
  }

  /**
   * Registers modules from an explicit `aether_script_modules.json` index payload and matching
   * file contents (in `sources` + sorted `chunks` order).
   */
  @WorkerThread
  fun registerIndex(indexJson: String, contents: List<String>) {
    nativeRegisterIndex(indexJson, contents.toTypedArray())?.let { throw ScriptModuleException(it) }
  }

  private const val BUNDLED_INDEX = "aether_script_modules.json"

  private const val TAG_UNDEFINED: Byte = 0
  private const val TAG_BOOL: Byte = 1
  private const val TAG_NUMBER: Byte = 2
  private const val TAG_STRING: Byte = 3
  private const val TAG_BYTES: Byte = 4
  private const val TAG_JSON: Byte = 5
  private const val TAG_ERROR: Byte = -1

  private fun blobSize(bytes: ByteArray) = 4 + bytes.size

  @VisibleForTesting
  fun encodeStrings(items: List<String>): ByteArray {
    val encoded = items.map { it.encodeToByteArray() }
    val buf = ByteBuffer.allocate(4 + encoded.sumOf(::blobSize)).order(ByteOrder.LITTLE_ENDIAN)
    buf.putInt(encoded.size)
    for (b in encoded) buf.putInt(b.size).put(b)
    return buf.array()
  }

  @VisibleForTesting
  fun encodeArgs(args: List<Arg>): ByteArray {
    val parts = args.map { arg ->
      when (arg) {
        Arg.Undefined -> byteArrayOf(TAG_UNDEFINED)
        is Arg.Bool -> byteArrayOf(TAG_BOOL, if (arg.value) 1 else 0)
        is Arg.Number ->
          ByteBuffer.allocate(9)
            .order(ByteOrder.LITTLE_ENDIAN)
            .put(TAG_NUMBER)
            .putDouble(arg.value)
            .array()
        is Arg.Str -> tagged(TAG_STRING, arg.value.encodeToByteArray())
        is Arg.Bytes -> tagged(TAG_BYTES, arg.value)
        is Arg.Json -> tagged(TAG_JSON, arg.text.encodeToByteArray())
      }
    }
    val buf = ByteBuffer.allocate(4 + parts.sumOf { it.size }).order(ByteOrder.LITTLE_ENDIAN)
    buf.putInt(parts.size)
    for (p in parts) buf.put(p)
    return buf.array()
  }

  private fun tagged(tag: Byte, payload: ByteArray): ByteArray =
    ByteBuffer.allocate(1 + blobSize(payload))
      .order(ByteOrder.LITTLE_ENDIAN)
      .put(tag)
      .putInt(payload.size)
      .put(payload)
      .array()

  @VisibleForTesting
  fun decodeResult(bytes: ByteArray): Value {
    val buf = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    fun blob(): ByteArray {
      val n = buf.int
      if (n < 0 || n > buf.remaining()) throw ScriptModuleException("malformed script result")
      return ByteArray(n).also { buf.get(it) }
    }
    if (!buf.hasRemaining()) throw ScriptModuleException("empty script result")
    return when (buf.get()) {
      TAG_UNDEFINED -> Value.Undefined
      TAG_BOOL -> Value.Bool(buf.get() != 0.toByte())
      TAG_NUMBER -> Value.Number(buf.double)
      TAG_STRING -> Value.Str(blob().decodeToString())
      TAG_BYTES -> Value.Bytes(blob())
      TAG_JSON -> Value.Json(blob().decodeToString())
      TAG_ERROR -> throw ScriptModuleException(blob().decodeToString())
      else -> throw ScriptModuleException("unknown script result tag")
    }
  }

  @JvmStatic
  @Keep
  private external fun nativeRegister(
    name: String,
    sources: ByteArray,
    limitsJson: String,
    kernelExtensions: ByteArray,
  ): String?

  @JvmStatic @Keep private external fun nativeUnregister(name: String)

  @JvmStatic
  @Keep
  private external fun nativeCall(name: String, functionPath: String, args: ByteArray): ByteArray?

  @JvmStatic
  @Keep
  private external fun nativeRegisterKernelLibrary(
    extension: String,
    library: String,
    tableSymbol: String,
    abiSymbol: String,
    freeSymbol: String,
  ): String?

  @JvmStatic @Keep private external fun nativeIndexSourcePaths(indexJson: String): Array<String>?

  @JvmStatic
  @Keep
  private external fun nativeRegisterIndex(indexJson: String, contents: Array<String>): String?
}
