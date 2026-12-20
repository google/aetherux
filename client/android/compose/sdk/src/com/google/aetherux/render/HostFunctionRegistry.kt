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

import java.util.concurrent.ConcurrentHashMap

/**
 * One `COMMAND_TYPE_INVOKE_HOST_FUNCTION` call, with its `args` already evaluated to strings (the
 * store's representation; structured values are JSON text).
 */
class HostFunctionCall(
  val functionId: String,
  val instanceId: String,
  val args: Map<String, String>,
  /** Opaque message bytes of type [payloadType], e.g. a serialized app command. */
  val payload: ByteArray,
  val payloadType: String,
  /**
   * With `InvokeHostFunctionParams.pass_event`: the dispatch-time `$event` payload as a serialized
   * `LiteralStruct` (STATE_SEMANTICS.md §10); empty otherwise.
   */
  val event: ByteArray = ByteArray(0),
  /**
   * The store of the surface that dispatched the call, or null when the call didn't come from a
   * surface. The registry is process-wide, so a host with several surfaces uses it to tell which one
   * called.
   */
  val stateStore: StateStore? = null,
)

/**
 * A function the host app exposes to layouts. Called on the dispatching thread; a handler that
 * needs the main thread or I/O must hop itself. It may return a serialized `StateDelta`, which the
 * client applies like a server delta, or null.
 */
fun interface HostFunction {
  fun invoke(call: HostFunctionCall): ByteArray?
}

/**
 * The host functions `INVOKE_HOST_FUNCTION` commands can reach, keyed by `function_id` (for example
 * `app.feed.open`, or `<controller module>#<function>`).
 *
 * A call to an id with no registration is logged and skipped, never an error, so a layout that
 * names a function an older app does not have degrades to a no-op. A function is callable from an
 * untrusted route only when registered with `allowUntrusted = true`: a host function runs app code
 * with app privileges, so a layout the client cannot vouch for does not reach it by default.
 */
object HostFunctionRegistry {
  private class Entry(val function: HostFunction, val allowUntrusted: Boolean)

  private val entries = ConcurrentHashMap<String, Entry>()

  @JvmStatic
  @JvmOverloads
  fun register(functionId: String, allowUntrusted: Boolean = false, function: HostFunction) {
    require(functionId.isNotEmpty()) { "functionId must not be empty" }
    entries[functionId] = Entry(function, allowUntrusted)
  }

  @JvmStatic
  fun unregister(functionId: String) {
    entries.remove(functionId)
  }

  @JvmStatic fun isRegistered(functionId: String): Boolean = entries.containsKey(functionId)

  @JvmStatic
  fun isCallable(functionId: String, isTrusted: Boolean): Boolean {
    val entry = entries[functionId] ?: return false
    return isTrusted || entry.allowUntrusted
  }

  /** Test hook: drops every registration. */
  @JvmStatic
  fun clear() {
    entries.clear()
  }

  /**
   * Runs [call] if a function is registered under its id and may run for a route of [isTrusted].
   * Returns the handler's `StateDelta` bytes, or null when nothing ran or it returned none.
   */
  @JvmStatic
  fun invoke(call: HostFunctionCall, isTrusted: Boolean): ByteArray? {
    val entry = entries[call.functionId]
    if (entry == null) {
      Log.w("INVOKE_HOST_FUNCTION: no host function registered for '${call.functionId}'")
      return null
    }
    if (!isTrusted && !entry.allowUntrusted) {
      Log.w("INVOKE_HOST_FUNCTION: '${call.functionId}' is not callable from an untrusted route")
      return null
    }
    return try {
      entry.function.invoke(call)
    } catch (e: RuntimeException) {
      Log.w("INVOKE_HOST_FUNCTION: '${call.functionId}' threw: ${e.message}")
      null
    }
  }
}
