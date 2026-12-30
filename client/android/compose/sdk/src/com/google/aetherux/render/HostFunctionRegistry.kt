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
import java.util.concurrent.atomic.AtomicBoolean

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
  /**
   * Original JSON object payload passed to script `Aether.host(id, args)`, or empty when invoked
   * declaratively without JSON arguments. Lets handlers distinguish `null` from `"null"` and
   * non-string values from stringified entries in [args].
   */
  val rawArgsJson: String = "",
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
 * Reply produced by an [AsyncHostFunction]: optional JSON value resolved by
 * `await Aether.host(...)` in scripts (capped at 256 KiB UTF-8) and optional serialized
 * `StateDelta` bytes applied before the script Promise resolves.
 */
class HostFunctionReply(
  val resultJson: String? = null,
  val stateDelta: ByteArray? = null,
)

/**
 * Completion handle for an [AsyncHostFunction]. Invoking [complete] more than once is a no-op;
 * only the first outcome is delivered.
 */
fun interface HostFunctionCallback {
  fun complete(result: Result<HostFunctionReply?>)
}

/**
 * An asynchronous host function that may return both a JSON payload (resolved by
 * `await Aether.host(...)` in scripts) and a serialized `StateDelta`. Must invoke [callback] once
 * when finished (extra calls are ignored).
 */
fun interface AsyncHostFunction {
  fun invoke(call: HostFunctionCall, callback: HostFunctionCallback)
}

internal sealed class AsyncHostInvokeOutcome {
  data object Unregistered : AsyncHostInvokeOutcome()

  data object Denied : AsyncHostInvokeOutcome()

  class Completed(val reply: HostFunctionReply?) : AsyncHostInvokeOutcome()

  class Failed(val error: Throwable) : AsyncHostInvokeOutcome()
}

/**
 * The host functions `INVOKE_HOST_FUNCTION` commands and script `Aether.host(...)` calls can reach,
 * keyed by `function_id` (for example `app.feed.open`, or `<controller module>#<function>`).
 *
 * A call to an id with no registration is logged and skipped (resolving `undefined` in scripts),
 * never an error, so a layout that names a function an older app does not have degrades to a no-op.
 * A function is callable from an untrusted route only when registered with `allowUntrusted = true`:
 * a host function runs app code with app privileges, so a layout the client cannot vouch for does
 * not reach it by default.
 */
object HostFunctionRegistry {
  private class Entry(
    val sync: HostFunction?,
    val async: AsyncHostFunction?,
    val allowUntrusted: Boolean,
  )

  private val entries = ConcurrentHashMap<String, Entry>()

  @JvmStatic
  @JvmOverloads
  fun register(functionId: String, allowUntrusted: Boolean = false, function: HostFunction) {
    require(functionId.isNotEmpty()) { "functionId must not be empty" }
    entries[functionId] = Entry(sync = function, async = null, allowUntrusted = allowUntrusted)
  }

  /**
   * Registers an asynchronous [handler] under [functionId], replacing any existing sync or async
   * registration for that id. [allowUntrusted] defaults to `false`.
   */
  @JvmStatic
  @JvmOverloads
  fun registerAsync(
    functionId: String,
    allowUntrusted: Boolean = false,
    handler: AsyncHostFunction,
  ) {
    require(functionId.isNotEmpty()) { "functionId must not be empty" }
    entries[functionId] = Entry(sync = null, async = handler, allowUntrusted = allowUntrusted)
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
    val syncFn = entry.sync
    if (syncFn == null) {
      Log.w("INVOKE_HOST_FUNCTION: '${call.functionId}' is registered async and requires invokeAsync")
      return null
    }
    return try {
      syncFn.invoke(call)
    } catch (e: RuntimeException) {
      Log.w("INVOKE_HOST_FUNCTION: '${call.functionId}' threw: ${e.message}")
      null
    }
  }

  /**
   * Invokes either a synchronous or asynchronous handler for [call] and delivers exactly one
   * [AsyncHostInvokeOutcome] to [onDone]. Synchronous handlers invoke [onDone] inline.
   */
  internal fun invokeAsync(
    call: HostFunctionCall,
    isTrusted: Boolean,
    onDone: (AsyncHostInvokeOutcome) -> Unit,
  ) {
    val entry = entries[call.functionId]
    if (entry == null) {
      Log.w("INVOKE_HOST_FUNCTION: no host function registered for '${call.functionId}'")
      onDone(AsyncHostInvokeOutcome.Unregistered)
      return
    }
    if (!isTrusted && !entry.allowUntrusted) {
      Log.w("INVOKE_HOST_FUNCTION: '${call.functionId}' is not callable from an untrusted route")
      onDone(AsyncHostInvokeOutcome.Denied)
      return
    }
    val syncFn = entry.sync
    if (syncFn != null) {
      val outcome =
        try {
          val delta = syncFn.invoke(call)
          AsyncHostInvokeOutcome.Completed(
            if (delta != null) HostFunctionReply(stateDelta = delta) else null
          )
        } catch (e: Exception) {
          AsyncHostInvokeOutcome.Failed(e)
        }
      onDone(outcome)
      return
    }
    val asyncFn = entry.async ?: return
    val settled = AtomicBoolean(false)
    val callback = HostFunctionCallback { result ->
      if (!settled.compareAndSet(false, true)) return@HostFunctionCallback
      result.fold(
        onSuccess = { onDone(AsyncHostInvokeOutcome.Completed(it)) },
        onFailure = { onDone(AsyncHostInvokeOutcome.Failed(it)) },
      )
    }
    try {
      asyncFn.invoke(call, callback)
    } catch (e: Exception) {
      callback.complete(Result.failure(e))
    }
  }
}
