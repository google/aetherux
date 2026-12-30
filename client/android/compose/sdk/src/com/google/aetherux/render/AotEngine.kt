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

/**
 * High-performance, JNA-free JNI wrapper for the native Rust AotEngine (serving core). Implements
 * [AutoCloseable] for explicit, deterministic native lifetime management.
 *
 * The `Long` this class holds is a generation-tagged handle into a native side table, not a heap
 * address. A stale handle resolves to nothing and the call becomes a no-op, rather than
 * dereferencing freed memory.
 */
class AotEngine(
  private val stateStore: StateStore,
  private val layoutCache: Any? = null, // Dummy parameter for API compatibility
) : AutoCloseable {
  private var nativeHandle: Long

  /**
   * Cached [Router] peer.
   *
   * Each `nativeGetRouter` call installs a new entry in the native router table, so handing out a
   * fresh wrapper per call would accumulate entries that nothing closes. One wrapper per engine,
   * closed in [close].
   */
  private var router: Router? = null

  init {
    val handle = nativeCreate(stateStore.getRawHandle())
    if (handle == 0L) throw OutOfMemoryError("Failed to allocate native AotEngine")
    nativeHandle = handle
  }

  internal fun getRawHandle(): Long {
    val handle = nativeHandle
    if (handle == 0L) throw IllegalStateException("AotEngine has been closed!")
    return handle
  }

  /**
   * Updates the environmental context (dark mode, screen dimensions, etc.) in the native engine.
   */
  fun updateEnvironment(
    colorScheme: String,
    fontScale: Double,
    viewportWidth: Double,
    viewportHeight: Double,
    platform: String,
  ) {
    val handle = getRawHandle()
    try {
      nativeUpdateEnvironment(
        handle,
        colorScheme,
        fontScale,
        viewportWidth,
        viewportHeight,
        platform,
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates a script inside the Boa engine.
   *
   * [isTrusted] and [allowedRpc] are the route's trust level and RPC allowlist: an untrusted script
   * has its state writes confined to the sandbox prefix and its plugin calls filtered through the
   * allowlist, the same enforcement its typed commands receive. [rowScope] is the dispatching
   * action's `Action.row_scope`: its variables (a list row's item and index, `$event`) are in
   * scope for the script.
   */
  fun evaluateScript(
    script: String,
    namespaceId: String,
    isTrusted: Boolean = true,
    allowedRpc: List<String> = emptyList(),
    rowScope: ClientRowScope = ClientRowScope.NONE,
  ): ClientScriptExecutionResponse {
    val handle = getRawHandle()
    try {
      val bytes =
        nativeEvaluateScript(
          handle,
          script,
          namespaceId,
          isTrusted,
          allowedRpc.toTypedArray(),
          rowScope.bytes,
        )
      return ClientScriptExecutionResponse.parseFrom(bytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates a Protobuf Expr AST directly against the native Rust AstEvaluator.
   *
   * Each entry of [locals] is a string-valued variable the expression can read. A local shadows the
   * state key of the same name, which is how a rule is evaluated against a candidate value without
   * writing it to the store.
   */
  fun evaluateAst(astBytes: ByteArray, locals: Map<String, String> = emptyMap()): String {
    val handle = getRawHandle()
    val flattened = arrayOfNulls<String>(locals.size * 2)
    var i = 0
    for ((name, value) in locals) {
      flattened[i++] = name
      flattened[i++] = value
    }
    try {
      return nativeEvaluateAst(handle, astBytes, flattened)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates a Protobuf Expr AST with the list-row loop variables of [rowScope] (an action's
   * `Action.row_scope`) in scope. [ClientRowScope.NONE] binds nothing.
   */
  fun evaluateAstInRowScope(astBytes: ByteArray, rowScope: ClientRowScope): String {
    val handle = getRawHandle()
    try {
      return nativeEvaluateAstInRowScope(handle, astBytes, rowScope.bytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * [rowScope] with [name] bound to the value of [astBytes] (a `LET` binding); a value that does
   * not evaluate binds null.
   */
  fun rowScopeWith(rowScope: ClientRowScope, name: String, astBytes: ByteArray): ClientRowScope {
    val handle = getRawHandle()
    try {
      return ClientRowScope(nativeRowScopeWith(handle, rowScope.bytes, name, astBytes))
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * One row scope per element of [listAst]'s list (a `FOR_EACH`), each [rowScope] plus
   * [itemBinding] (and [indexBinding], when non-empty). A value that is not a list yields none; at
   * most 256 elements are returned.
   */
  fun forEachRowScopes(
    rowScope: ClientRowScope,
    listAst: ByteArray,
    itemBinding: String,
    indexBinding: String,
  ): List<ClientRowScope> {
    val handle = getRawHandle()
    try {
      val buf = nativeForEachRowScopes(handle, rowScope.bytes, listAst, itemBinding, indexBinding)
      if (buf == null || buf.isEmpty()) return emptyList()
      val cursor = UpbBinaryCursor(buf)
      val count = cursor.readInt()
      val out = ArrayList<ClientRowScope>(count.coerceAtLeast(0))
      repeat(count) { out.add(ClientRowScope(cursor.readBytes())) }
      return out
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Resolves an `Action.commands_ref` AST against the screen's command table (`UIScreen
   * .command_table`, as amended by state deltas) and returns the commands to run, in order. A null,
   * empty or unknown key resolves to nothing. [rowScope] is the action's `Action.row_scope`, so a
   * ref inside a list row can read the row's item.
   */
  fun resolveCommandsRef(
    astBytes: ByteArray,
    rowScope: ClientRowScope = ClientRowScope.NONE,
  ): List<ClientCommand> {
    if (astBytes.isEmpty()) return emptyList()
    val handle = getRawHandle()
    try {
      val buf = nativeResolveCommandsRef(handle, astBytes, rowScope.bytes)
      if (buf == null || buf.isEmpty()) return emptyList()
      return ClientProtocolDecoder.readCommandList(UpbBinaryCursor(buf))
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * A state-write expression's result, formatted for the store. [value] is the whole result's
   * stored string (top-level null is `"null"`); when the result is an object, [isObject] is set and
   * [entries] holds its fields sorted by key, each formatted the same way except that a null field
   * is the empty string.
   */
  data class EvaluatedStateWrites(
    val isObject: Boolean,
    val value: String,
    val entries: List<StateChange>,
  ) {
    companion object {
      val EMPTY = EvaluatedStateWrites(false, "", emptyList())
    }
  }

  /**
   * Evaluates a state-write AST (`SET_STATE.value_expr`, `SERVER_ACTION.optimistic_state`) with
   * [rowScope]'s loop variables in scope. An empty or unparseable AST, or an evaluation error, is
   * [EvaluatedStateWrites.EMPTY].
   */
  fun evaluateStateWrites(
    astBytes: ByteArray,
    rowScope: ClientRowScope = ClientRowScope.NONE,
  ): EvaluatedStateWrites {
    if (astBytes.isEmpty()) return EvaluatedStateWrites.EMPTY
    val handle = getRawHandle()
    try {
      val buf = nativeEvaluateStateWrites(handle, astBytes, rowScope.bytes)
      if (buf == null || buf.isEmpty()) return EvaluatedStateWrites.EMPTY
      val cursor = UpbBinaryCursor(buf)
      val isObject = cursor.readBool()
      val value = cursor.readString()
      val count = cursor.readInt()
      val entries = ArrayList<StateChange>(count.coerceAtLeast(0))
      repeat(count) { entries.add(StateChange(cursor.readString(), cursor.readString())) }
      return EvaluatedStateWrites(isObject, value, entries)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Resolves an asynchronous plugin result proto back into the Boa runtime. */
  fun resolvePluginResult(result: ClientPluginResult) {
    val handle = getRawHandle()
    try {
      nativeResolvePluginResult(handle, result.toByteArray())
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Resolves an asynchronous plugin result proto back into the Boa runtime and drains any plugin
   * calls queued by the resumed continuation.
   */
  fun resolvePluginResultAndFlush(result: ClientPluginResult): ClientScriptExecutionResponse {
    val handle = getRawHandle()
    try {
      val bytes = nativeResolvePluginResultAndFlush(handle, result.toByteArray())
      return ClientScriptExecutionResponse.parseFrom(bytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Retrieves the high-performance JNI Router peer.
   *
   * The peer is created once and cached: each native call allocates a new entry in the native
   * router table, and [close] only closes the one this engine remembers.
   */
  @Synchronized
  fun getRouter(): Router {
    router?.let {
      return it
    }
    val handle = getRawHandle()
    try {
      val routerHandle = nativeGetRouter(handle)
      if (routerHandle == 0L) throw IllegalStateException("Failed to retrieve native Router")
      val created = Router(routerHandle, this)
      router = created
      return created
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Executes the state derivation process inside the native engine. */
  fun runStateDerivation(viewportState: AetherHostState) {
    val handle = getRawHandle()
    try {
      nativeRunStateDerivation(handle, viewportState.getRawHandle())
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(viewportState)
    }
  }

  /**
   * Executes state derivation inside [namespaceId] (when untrusted) and drains any plugin calls
   * queued during derivation or earlier callbacks.
   */
  fun runStateDerivationAndFlush(
    viewportState: AetherHostState,
    namespaceId: String = viewportState.currentRoute,
  ): ClientScriptExecutionResponse {
    val handle = getRawHandle()
    try {
      val bytes =
        nativeRunStateDerivationAndFlush(handle, viewportState.getRawHandle(), namespaceId)
      return ClientScriptExecutionResponse.parseFrom(bytes)
    } finally {
      JniSafe.reachabilityFence(this)
      JniSafe.reachabilityFence(viewportState)
    }
  }

  /** Natively triggers a viewport refresh. */
  fun refreshViewport() {
    val handle = getRawHandle()
    try {
      nativeRefreshViewport(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Natively loads and evaluates a JavaScript helper bundle in the persistent engine context. */
  fun loadJsBundle(bundleJs: String) {
    val handle = getRawHandle()
    try {
      nativeLoadJsBundle(handle, bundleJs)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Evaluates a screen's companion `script_module` at top level (`wrap = false`) with explicit
   * route trust and namespace isolation.
   */
  fun evaluateScriptModule(
    script: String,
    namespaceId: String,
    isTrusted: Boolean = true,
  ): ClientScriptExecutionResponse {
    val handle = getRawHandle()
    try {
      val bytes = nativeEvaluateScriptModule(handle, script, namespaceId, isTrusted)
      return ClientScriptExecutionResponse.parseFrom(bytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Delivers a JSON-RPC reply to a pending `Aether.mcpApp.*` Promise (`callbackId`). */
  internal fun mcpAppResolveGuestReply(
    callbackId: String,
    replyJson: String,
  ): ClientScriptExecutionResponse? {
    if (callbackId.isEmpty()) return null
    val handle = nativeHandle
    if (handle == 0L) return null
    try {
      val bytes = nativeMcpAppResolveGuestReply(handle, callbackId, replyJson) ?: return null
      return ClientScriptExecutionResponse.parseFrom(bytes)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Runs `Aether.mcpApp.onTeardown` callbacks, marks `mcp.active = false`, and retires the guest
   * realm.
   */
  internal fun mcpAppInvokeGuestTeardown() {
    val handle = nativeHandle
    if (handle == 0L) return
    try {
      nativeMcpAppInvokeGuestTeardown(handle)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Compatibility alias for explicit disposal. */
  fun destroy() {
    close()
  }

  override fun close() {
    synchronized(this) {
      router?.close()
      router = null
      if (nativeHandle != 0L) {
        nativeDestroy(nativeHandle)
        nativeHandle = 0L
      }
    }
  }

  // No finalizer. Finalizers are deprecated for removal, cost every instance
  // a trip through the finalizer queue whether or not they are needed, cannot
  // be cancelled once close() has already run, and stall WeakReference reads
  // long enough to drop frames. A native peer's lifetime is managed by
  // close(), not by the garbage collector.

  companion object {
    init {
      JniSafe.ensureClassRegistered("com/google/aetherux/render/AotEngine", AotEngine::class.java)
    }

    // Plain native: registers the full plugin set, so it allocates without
    // a useful bound. Was @CriticalNative.
    @JvmStatic @Keep private external fun nativeCreate(stateStoreHandle: Long): Long

    // Plain native: releases the engine's table slot, which drops the last
    // Arc and runs Drop for the whole engine graph. Was @CriticalNative.
    @JvmStatic @Keep private external fun nativeDestroy(handle: Long)

    // Plain native: each published environment key notifies state
    // listeners, and on Android a listener is a CallVoidMethod back into
    // Kotlin. Calling into the JVM is not permitted from @FastNative's
    // stricter sibling and is unbounded here regardless.
    @JvmStatic
    @Keep
    private external fun nativeUpdateEnvironment(
      handle: Long,
      colorScheme: String,
      fontScale: Double,
      viewportWidth: Double,
      viewportHeight: Double,
      platform: String,
    )

    // Plain native: runs the Boa interpreter over attacker-influenced
    // script. @FastNative blocks GC for the duration of the call, which
    // here is "as long as the page's script takes".
    @JvmStatic
    @Keep
    private external fun nativeEvaluateScript(
      handle: Long,
      script: String,
      namespaceId: String,
      isTrusted: Boolean,
      allowedRpc: Array<String>,
      rowScope: ByteArray,
    ): ByteArray

    // Plain native: unbounded AST evaluation. `locals` is flattened
    // `[name0, value0, name1, value1, ...]`.
    @JvmStatic
    @Keep
    private external fun nativeEvaluateAst(
      handle: Long,
      astBytes: ByteArray,
      locals: Array<String?>,
    ): String

    // Plain native: `Action.commands_ref` to a cursor command list. `rowScope` is a serialized
    // `LiteralStruct` (`Action.row_scope`); empty binds nothing.
    @JvmStatic
    @Keep
    private external fun nativeResolveCommandsRef(
      handle: Long,
      astBytes: ByteArray,
      rowScope: ByteArray,
    ): ByteArray?

    // Plain native: `rowScope` plus `name` bound to the value of `astBytes`.
    @JvmStatic
    @Keep
    private external fun nativeRowScopeWith(
      handle: Long,
      rowScope: ByteArray,
      name: String,
      astBytes: ByteArray,
    ): ByteArray

    // Plain native: `i32 n`, then `n` row scopes, one per element of `listAst`.
    @JvmStatic
    @Keep
    private external fun nativeForEachRowScopes(
      handle: Long,
      rowScope: ByteArray,
      listAst: ByteArray,
      itemBinding: String,
      indexBinding: String,
    ): ByteArray?

    // Plain native: unbounded expression evaluation with `rowScope` as above.
    @JvmStatic
    @Keep
    private external fun nativeEvaluateAstInRowScope(
      handle: Long,
      astBytes: ByteArray,
      rowScope: ByteArray,
    ): String

    // Plain native: unbounded expression evaluation with `rowScope` as above; returns the
    // `EvaluatedStateWrites` cursor (`bool isObject, str value, i32 n, n x (str key, str value)`).
    @JvmStatic
    @Keep
    private external fun nativeEvaluateStateWrites(
      handle: Long,
      astBytes: ByteArray,
      rowScope: ByteArray,
    ): ByteArray?

    // Plain native: resumes a Boa continuation with a serialized PluginResult.
    @JvmStatic
    @Keep
    private external fun nativeResolvePluginResult(handle: Long, resultBytes: ByteArray)

    @JvmStatic
    @Keep
    private external fun nativeResolvePluginResultAndFlush(
      handle: Long,
      resultBytes: ByteArray,
    ): ByteArray

    // Plain native: the router handle table's insert takes its allocator
    // mutex and linearly probes up to HANDLE_TABLE_CAPACITY slots while
    // holding it, so this is neither as short nor as uncontended as the
    // old comment claimed. A fast native that blocks on a lock stretches
    // every GC pause by the hold time, because the thread never leaves
    // native state and so never reaches a safepoint.
    @JvmStatic @Keep private external fun nativeGetRouter(handle: Long): Long

    // Plain native: runs the viewport's script module through Boa, which
    // can call Aether.setState and thus reach Java. Was @CriticalNative,
    // which made the callback undefined behavior.
    @JvmStatic
    @Keep
    private external fun nativeRunStateDerivation(handle: Long, viewportHandle: Long)

    @JvmStatic
    @Keep
    private external fun nativeRunStateDerivationAndFlush(
      handle: Long,
      viewportHandle: Long,
      namespaceId: String,
    ): ByteArray

    // Plain native: the push itself is bounded, but it takes the router's
    // command-queue mutex, and that same mutex is held by the plain natives
    // that drain and serialize the queue. Blocking on it from a fast native
    // would hold a non-suspendable thread for the length of somebody else's
    // unbounded work, so the bounded-looking body is not the thing that
    // decides the tier. This is the borderline case the JNI review flags.
    @JvmStatic @Keep private external fun nativeRefreshViewport(handle: Long)

    // Plain native: evaluates an entire JS bundle.
    @JvmStatic @Keep private external fun nativeLoadJsBundle(handle: Long, bundleJs: String)

    // Plain native: evaluates a screen's script_module with route trust & namespace isolation.
    @JvmStatic
    @Keep
    private external fun nativeEvaluateScriptModule(
      handle: Long,
      script: String,
      namespaceId: String,
      isTrusted: Boolean,
    ): ByteArray

    @JvmStatic
    @Keep
    private external fun nativeMcpAppResolveGuestReply(
      handle: Long,
      callbackId: String,
      replyJson: String,
    ): ByteArray?

    @JvmStatic @Keep private external fun nativeMcpAppInvokeGuestTeardown(handle: Long)
  }
}
